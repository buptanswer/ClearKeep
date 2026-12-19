use crate::cache::CacheDb;
use crate::models::{
    CleanupBatchRecord, CleanupEntry, CleanupMode, CleanupRequest, RestoreResult, ScanResult,
};
use chrono::Utc;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use uuid::Uuid;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

pub fn execute_cleanup(req: &CleanupRequest, cache: &CacheDb) -> Result<CleanupBatchRecord, String> {
    let batch_id = format!(
        "{}-{}",
        Utc::now().format("%Y%m%d_%H%M%S"),
        &Uuid::new_v4().to_string()[..8]
    );
    let created_at = Utc::now().to_rfc3339();

    let quarantine_batch_dir = match req.mode {
        CleanupMode::Quarantine => {
            let base = req
                .quarantine_dir
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(default_quarantine_dir);
            let dir = base.join(&batch_id);
            fs::create_dir_all(&dir).map_err(|e| format!("无法创建隔离目录: {e}"))?;
            Some(dir)
        }
        CleanupMode::RecycleBin => None,
    };

    let mut entries = Vec::with_capacity(req.targets.len());
    let mut freed_bytes = 0u64;
    let mut failed_count = 0usize;

    for target in &req.targets {
        let src = PathBuf::from(&target.path);
        if !src.exists() {
            failed_count += 1;
            entries.push(CleanupEntry {
                original_path: target.path.clone(),
                stored_path: None,
                size: target.size,
                category: target.category,
                status: "missing".to_string(),
                error: Some("文件不存在或已被移动".to_string()),
            });
            continue;
        }

        let actual_size = fs::metadata(&src).map(|m| m.len()).unwrap_or(target.size);

        match req.mode {
            CleanupMode::RecycleBin => match trash::delete(&src) {
                Ok(()) => {
                    freed_bytes += actual_size;
                    entries.push(CleanupEntry {
                        original_path: target.path.clone(),
                        stored_path: None,
                        size: actual_size,
                        category: target.category,
                        status: "recycled".to_string(),
                        error: None,
                    });
                }
                Err(e) => {
                    failed_count += 1;
                    entries.push(CleanupEntry {
                        original_path: target.path.clone(),
                        stored_path: None,
                        size: actual_size,
                        category: target.category,
                        status: "failed".to_string(),
                        error: Some(format!("移至回收站失败: {e}")),
                    });
                }
            },
            CleanupMode::Quarantine => {
                let batch_dir = quarantine_batch_dir.as_ref().unwrap();
                let safe_rel = sanitize_relative_path(&target.relative_path, &src);
                let mut dest = batch_dir.join(safe_rel);
                dest = ensure_unique_dest(dest);
                if let Some(parent) = dest.parent() {
                    if let Err(e) = fs::create_dir_all(parent) {
                        failed_count += 1;
                        entries.push(CleanupEntry {
                            original_path: target.path.clone(),
                            stored_path: None,
                            size: actual_size,
                            category: target.category,
                            status: "failed".to_string(),
                            error: Some(format!("创建子目录失败: {e}")),
                        });
                        continue;
                    }
                }
                match move_file_cross_volume(&src, &dest) {
                    Ok(()) => {
                        freed_bytes += actual_size;
                        entries.push(CleanupEntry {
                            original_path: target.path.clone(),
                            stored_path: Some(dest.to_string_lossy().to_string()),
                            size: actual_size,
                            category: target.category,
                            status: "quarantined".to_string(),
                            error: None,
                        });
                    }
                    Err(e) => {
                        failed_count += 1;
                        entries.push(CleanupEntry {
                            original_path: target.path.clone(),
                            stored_path: None,
                            size: actual_size,
                            category: target.category,
                            status: "failed".to_string(),
                            error: Some(format!("移至隔离区失败: {e}")),
                        });
                    }
                }
            }
        }
    }

    let success_count = entries.len().saturating_sub(failed_count);
    let record = CleanupBatchRecord {
        batch_id,
        created_at,
        mode: req.mode,
        quarantine_dir: quarantine_batch_dir.map(|p| p.to_string_lossy().to_string()),
        item_count: success_count,
        failed_count,
        freed_bytes,
        restored: false,
        entries,
    };

    cache.save_cleanup_batch(&record)?;
    Ok(record)
}

pub fn restore_cleanup_batch(batch_id: &str, cache: &CacheDb) -> Result<RestoreResult, String> {
    let batch = cache
        .get_cleanup_batch(batch_id)?
        .ok_or_else(|| "未找到对应的清理批次记录".to_string())?;
    if batch.mode != CleanupMode::Quarantine {
        return Err("回收站清理的文件请直接在 Windows 回收站中还原".to_string());
    }
    if batch.restored {
        return Err("该批次此前已完成还原".to_string());
    }

    let mut restored_count = 0usize;
    let mut skipped_count = 0usize;
    let mut failed_count = 0usize;
    let mut messages = Vec::new();

    for entry in &batch.entries {
        if entry.status != "quarantined" {
            continue;
        }
        let Some(ref stored_str) = entry.stored_path else {
            skipped_count += 1;
            continue;
        };
        let stored = PathBuf::from(stored_str);
        if !stored.exists() {
            failed_count += 1;
            messages.push(format!("隔离文件已丢失: {}", stored.display()));
            continue;
        }
        let orig = PathBuf::from(&entry.original_path);
        let dest = if orig.exists() {
            let fallback = ensure_unique_dest(orig.clone());
            messages.push(format!(
                "原路径已存在同名文件，已安全恢复为: {}",
                fallback.display()
            ));
            fallback
        } else {
            orig
        };
        if let Some(parent) = dest.parent() {
            if let Err(e) = fs::create_dir_all(parent) {
                failed_count += 1;
                messages.push(format!("创建原目录失败 {}: {e}", parent.display()));
                continue;
            }
        }
        match move_file_cross_volume(&stored, &dest) {
            Ok(()) => {
                restored_count += 1;
            }
            Err(e) => {
                failed_count += 1;
                messages.push(format!("恢复失败 {}: {e}", dest.display()));
            }
        }
    }

    // Attempt to remove empty quarantine batch folder
    if let Some(ref qdir) = batch.quarantine_dir {
        remove_empty_dirs(Path::new(qdir));
    }

    if failed_count == 0 {
        cache.mark_batch_restored(batch_id)?;
    }

    Ok(RestoreResult {
        batch_id: batch_id.to_string(),
        restored_count,
        skipped_count,
        failed_count,
        messages,
    })
}

pub fn default_quarantine_dir() -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        PathBuf::from(local).join("ClearKeep").join("_ClearKeep_Quarantine")
    } else {
        PathBuf::from("_ClearKeep_Quarantine")
    }
}

fn sanitize_relative_path(rel: &str, src: &Path) -> PathBuf {
    let cleaned: PathBuf = Path::new(rel)
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => Some(s),
            _ => None,
        })
        .collect();
    if cleaned.as_os_str().is_empty() {
        src.file_name()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("file.bin"))
    } else {
        cleaned
    }
}

fn ensure_unique_dest(dest: PathBuf) -> PathBuf {
    if !dest.exists() {
        return dest;
    }
    let parent = dest.parent().map(Path::to_path_buf).unwrap_or_default();
    let stem = dest
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".to_string());
    let ext = dest
        .extension()
        .map(|s| format!(".{}", s.to_string_lossy()))
        .unwrap_or_default();
    for i in 1..10_000 {
        let candidate = parent.join(format!("{} ({}){}", stem, i, ext));
        if !candidate.exists() {
            return candidate;
        }
    }
    parent.join(format!("{}_{}{}", stem, Uuid::new_v4(), ext))
}

fn move_file_cross_volume(src: &Path, dest: &Path) -> std::io::Result<()> {
    match fs::rename(src, dest) {
        Ok(()) => Ok(()),
        Err(_) => {
            let src_len = fs::metadata(src)?.len();
            let copied = fs::copy(src, dest)?;
            if copied != src_len {
                let _ = fs::remove_file(dest);
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    "跨盘复制校验长度不一致",
                ));
            }
            fs::remove_file(src)?;
            Ok(())
        }
    }
}

fn remove_empty_dirs(root: &Path) {
    if !root.is_dir() {
        return;
    }
    if let Ok(rd) = fs::read_dir(root) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                remove_empty_dirs(&p);
            }
        }
    }
    let _ = fs::remove_dir(root);
}

pub fn reveal_in_explorer(path: &str) -> Result<(), String> {
    let p = Path::new(path);
    if !p.exists() {
        return Err("文件不存在".to_string());
    }
    #[cfg(windows)]
    {
        let escaped = path.replace('/', "\\");
        Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{}\"", escaped))
            .spawn()
            .map_err(|e| format!("打开资源管理器失败: {e}"))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = p;
        Err("仅支持 Windows 资源管理器".to_string())
    }
}

pub fn export_report(scan_result: &ScanResult, format: &str, save_path: &str) -> Result<(), String> {
    let file = File::create(save_path).map_err(|e| format!("创建导出文件失败: {e}"))?;
    let mut w = BufWriter::new(file);

    match format.to_lowercase().as_str() {
        "csv" => {
            // Write UTF-8 BOM so Microsoft Excel renders Chinese cleanly on Windows
            w.write_all(&[0xEF, 0xBB, 0xBF])
                .map_err(|e| e.to_string())?;
            writeln!(
                w,
                "分组ID,类别,匹配类型,处理状态,相似度,建议操作,文件名,相对路径,完整路径,大小(字节),分辨率/属性,原因"
            )
            .map_err(|e| e.to_string())?;
            for g in &scan_result.groups {
                for item in &g.items {
                    let action = if item.recommended_keep {
                        "保留"
                    } else if item.selected_for_delete {
                        "待清理"
                    } else {
                        "暂不删除"
                    };
                    let spec = item
                        .media
                        .as_ref()
                        .map(|m| {
                            if let Some(d) = m.duration_secs {
                                format!("{}x{} {:.1}s {}", m.width, m.height, d, m.video_codec.clone().unwrap_or_default())
                            } else {
                                format!("{}x{} {}", m.width, m.height, m.format)
                            }
                        })
                        .unwrap_or_default();
                    let row = [
                        g.group_id.clone(),
                        format!("{:?}", g.category),
                        format!("{:?}", g.match_kind),
                        format!("{:?}", g.decision),
                        format!("{:.1}%", item.similarity_to_best * 100.0),
                        action.to_string(),
                        item.file_name.clone(),
                        item.relative_path.clone(),
                        item.path.clone(),
                        item.size.to_string(),
                        spec,
                        item.reasons.join("; "),
                    ]
                    .into_iter()
                    .map(|s| csv_escape(&s))
                    .collect::<Vec<_>>()
                    .join(",");
                    writeln!(w, "{row}").map_err(|e| e.to_string())?;
                }
            }
        }
        _ => {
            writeln!(w, "# ClearKeep 扫描报告\n").map_err(|e| e.to_string())?;
            writeln!(w, "- 扫描目录：{}", scan_result.roots.join("；")).map_err(|e| e.to_string())?;
            writeln!(w, "- 扫描文件总数：{}", scan_result.summary.total_files_scanned).map_err(|e| e.to_string())?;
            writeln!(
                w,
                "- 发现重复组：照片 {} 组 / 视频 {} 组 / 其他文件 {} 组",
                scan_result.summary.photo_groups,
                scan_result.summary.video_groups,
                scan_result.summary.other_groups
            )
            .map_err(|e| e.to_string())?;
            writeln!(
                w,
                "- 潜在可释放空间：{:.2} MB\n",
                scan_result.summary.potential_reclaim_bytes as f64 / (1024.0 * 1024.0)
            )
            .map_err(|e| e.to_string())?;

            for (idx, g) in scan_result.groups.iter().enumerate() {
                writeln!(
                    w,
                    "## {}、[{}] {:?} · 相似度 {:.1}%",
                    idx + 1,
                    g.summary_reason,
                    g.match_kind,
                    g.similarity * 100.0
                )
                .map_err(|e| e.to_string())?;
                for item in &g.items {
                    let tag = if item.recommended_keep {
                        "★ 保留"
                    } else if item.selected_for_delete {
                        "清理"
                    } else {
                        "待定"
                    };
                    writeln!(
                        w,
                        "- [{}] `{}` ({:.2} MB) — {}",
                        tag,
                        item.relative_path,
                        item.size as f64 / (1024.0 * 1024.0),
                        item.reasons.join(" / ")
                    )
                    .map_err(|e| e.to_string())?;
                }
                writeln!(w).map_err(|e| e.to_string())?;
            }
        }
    }

    w.flush().map_err(|e| e.to_string())?;
    Ok(())
}

fn csv_escape(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}
