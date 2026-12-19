pub mod exact;
pub mod matcher;
pub mod office;
pub mod photo;
pub mod ranker;
pub mod video;
pub mod walker;

use crate::cache::CacheDb;
use crate::models::{
    DuplicateGroup, FileCategory, FileItem, GroupDecision, MatchKind, MediaMetadata, ScanConfig,
    ScanProgressEvent, ScanResult, ScanSummary,
};
use crate::scanner::exact::{find_exact_hashes, hex_full, hex_short};
use crate::scanner::matcher::{match_photos, match_videos, split_by_anchor, DisjointSet};
use crate::scanner::office::compute_office_content_hash;
use crate::scanner::photo::{compute_photo_fingerprint, PhotoFingerprint};
use crate::scanner::ranker::{
    compare_photos, compare_videos, describe_photo_winner, describe_video_winner,
    photo_quality_score, video_quality_score,
};
use crate::scanner::video::{compute_video_fingerprint, discover_ffmpeg, VideoFingerprint};
use crate::scanner::walker::{is_ooxml_ext, walk_roots, DiscoveredFile};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;
use uuid::Uuid;

pub struct ScanOutput {
    pub result: ScanResult,
    pub path_map: HashMap<u64, PathBuf>,
    pub thumb_map: HashMap<u64, PathBuf>,
}

pub fn run_scan(
    config: &ScanConfig,
    cache: &CacheDb,
    cancel: &AtomicBool,
    on_progress: impl Fn(ScanProgressEvent) + Sync,
) -> Result<ScanOutput, String> {
    let start = Instant::now();
    let emit = |stage_index: u8, label: &str, current: usize, total: usize, file: &str| {
        on_progress(ScanProgressEvent {
            stage_index,
            total_stages: 5,
            stage_label: label.to_string(),
            current,
            total,
            current_file: file.to_string(),
            elapsed_ms: start.elapsed().as_millis() as u64,
        });
    };

    let ffmpeg_status = discover_ffmpeg(config.ffmpeg_path.as_deref());
    let ffmpeg_path = ffmpeg_status.ffmpeg_path.as_ref().map(PathBuf::from);
    let ffprobe_path = ffmpeg_status.ffprobe_path.as_ref().map(PathBuf::from);
    let mut warnings = Vec::new();
    if config.scan_videos && !ffmpeg_status.available {
        warnings.push(
            "未检测到 FFmpeg/ffprobe：视频当前仅执行完全一致（哈希）查重，无法识别压缩/转码差异。安装 FFmpeg（如 winget install Gyan.FFmpeg）后即可解锁视频画质去重与 HEIC 解码。"
                .to_string(),
        );
    }

    // Stage 1: Walk folders
    emit(1, "扫描目录与文件分类", 0, 0, "");
    let (files, skipped_files) = walk_roots(
        &config.roots,
        config.include_subfolders,
        config.scan_photos,
        config.scan_videos,
        config.scan_other_files,
        config.min_file_size_bytes,
        &config.excluded_dirs,
        cancel,
        |count, path| {
            emit(1, "扫描目录与文件分类", count, 0, &path.to_string_lossy());
        },
    );
    if cancel.load(Ordering::Relaxed) {
        return Err("扫描已取消".to_string());
    }

    let photo_files: Vec<&DiscoveredFile> = files
        .iter()
        .filter(|f| f.category == FileCategory::Photo)
        .collect();
    let video_files: Vec<&DiscoveredFile> = files
        .iter()
        .filter(|f| f.category == FileCategory::Video)
        .collect();
    let other_files: Vec<&DiscoveredFile> = files
        .iter()
        .filter(|f| !f.category.is_media())
        .collect();

    // Stage 2: Exact BLAKE3 hashes + Office normalized content hashes
    emit(2, "精确哈希与文档内容查重", 0, files.len(), "");
    let exact_hashes = find_exact_hashes(&files, cache, cancel, &|cur, tot, name| {
        emit(2, "精确哈希与文档内容查重", cur, tot, name);
    });
    if cancel.load(Ordering::Relaxed) {
        return Err("扫描已取消".to_string());
    }

    let mut office_hashes: HashMap<u64, [u8; 32]> = HashMap::new();
    if config.scan_other_files && config.enable_office_content_match {
        // Only parse Office files that aren't already collapsed into identical byte hashes
        let ooxml_candidates: Vec<&DiscoveredFile> = other_files
            .iter()
            .copied()
            .filter(|f| is_ooxml_ext(&f.extension))
            .collect();
        if ooxml_candidates.len() >= 2 {
            let done = AtomicUsize::new(0);
            let total = ooxml_candidates.len();
            let computed: Vec<(u64, [u8; 32])> = ooxml_candidates
                .par_iter()
                .filter_map(|f| {
                    if cancel.load(Ordering::Relaxed) {
                        return None;
                    }
                    let cached = cache.get_hashes(&f.path_key, f.size, f.mtime_ns);
                    let h = if let Some(oh) = cached.as_ref().and_then(|c| c.office_hash) {
                        oh
                    } else {
                        let oh = compute_office_content_hash(&f.path)?;
                        cache.upsert_hashes(
                            &f.path_key,
                            f.size,
                            f.mtime_ns,
                            None,
                            None,
                            Some(&oh),
                        );
                        oh
                    };
                    let cur = done.fetch_add(1, Ordering::Relaxed) + 1;
                    emit(2, "解析 Office 文档内部内容", cur, total, &f.file_name);
                    Some((f.id, h))
                })
                .collect();
            office_hashes = computed.into_iter().collect();
        }
    }

    let file_by_id: HashMap<u64, &DiscoveredFile> = files.iter().map(|f| (f.id, f)).collect();
    let mut path_map = HashMap::new();
    for f in &files {
        path_map.insert(f.id, f.path.clone());
    }
    let mut thumb_map = HashMap::new();

    // Stage 3: Photo perceptual fingerprints (one representative per exact hash saves time!)
    let mut photo_fps: HashMap<u64, PhotoFingerprint> = HashMap::new();
    if config.scan_photos && !photo_files.is_empty() {
        let mut seen_exact: HashMap<[u8; 32], u64> = HashMap::new();
        let mut unique_photo_files: Vec<&DiscoveredFile> = Vec::new();
        let mut alias_pairs: Vec<(u64, u64)> = Vec::new();

        for &f in &photo_files {
            if let Some(h) = exact_hashes.get(&f.id) {
                if let Some(&rep_id) = seen_exact.get(h) {
                    alias_pairs.push((f.id, rep_id));
                    continue;
                }
                seen_exact.insert(*h, f.id);
            }
            unique_photo_files.push(f);
        }

        let total = unique_photo_files.len();
        let done = AtomicUsize::new(0);
        emit(3, "照片感知指纹与画质分析", 0, total, "");
        let ff_ref: Option<&Path> = ffmpeg_path.as_deref();
        let computed: Vec<(u64, PhotoFingerprint)> = unique_photo_files
            .par_iter()
            .filter_map(|f| {
                if cancel.load(Ordering::Relaxed) {
                    return None;
                }
                let fp = compute_photo_fingerprint(f, cache, ff_ref)?;
                let cur = done.fetch_add(1, Ordering::Relaxed) + 1;
                if cur % 4 == 0 || cur == total {
                    emit(3, "照片感知指纹与画质分析", cur, total, &f.file_name);
                }
                Some((f.id, fp))
            })
            .collect();

        for (id, fp) in computed {
            if let Some(ref tp) = fp.thumb_path {
                thumb_map.insert(id, PathBuf::from(tp));
            }
            photo_fps.insert(id, fp);
        }
        // Copy fingerprint to byte-exact aliases so UI cards show dims/EXIF/thumb
        for (alias_id, rep_id) in alias_pairs {
            if let Some(fp) = photo_fps.get(&rep_id).cloned() {
                if let Some(ref tp) = fp.thumb_path {
                    thumb_map.insert(alias_id, PathBuf::from(tp));
                }
                photo_fps.insert(alias_id, fp);
            }
        }
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("扫描已取消".to_string());
    }

    // Stage 4: Video frame extraction & stream probing
    let mut video_fps: HashMap<u64, VideoFingerprint> = HashMap::new();
    if config.scan_videos && !video_files.is_empty() && ffmpeg_path.is_some() && ffprobe_path.is_some()
    {
        let ff = ffmpeg_path.as_deref().unwrap();
        let fp_bin = ffprobe_path.as_deref().unwrap();

        let mut seen_exact: HashMap<[u8; 32], u64> = HashMap::new();
        let mut unique_video_files: Vec<&DiscoveredFile> = Vec::new();
        let mut alias_pairs: Vec<(u64, u64)> = Vec::new();

        for &f in &video_files {
            if let Some(h) = exact_hashes.get(&f.id) {
                if let Some(&rep_id) = seen_exact.get(h) {
                    alias_pairs.push((f.id, rep_id));
                    continue;
                }
                seen_exact.insert(*h, f.id);
            }
            unique_video_files.push(f);
        }

        let total = unique_video_files.len();
        let done = AtomicUsize::new(0);
        emit(4, "视频抽帧指纹与流信息分析", 0, total, "");
        let computed: Vec<(u64, VideoFingerprint)> = unique_video_files
            .par_iter()
            .filter_map(|f| {
                if cancel.load(Ordering::Relaxed) {
                    return None;
                }
                let fp = compute_video_fingerprint(f, cache, ff, fp_bin)?;
                let cur = done.fetch_add(1, Ordering::Relaxed) + 1;
                emit(4, "视频抽帧指纹与流信息分析", cur, total, &f.file_name);
                Some((f.id, fp))
            })
            .collect();

        for (id, fp) in computed {
            if let Some(ref tp) = fp.thumb_path {
                thumb_map.insert(id, PathBuf::from(tp));
            }
            video_fps.insert(id, fp);
        }
        for (alias_id, rep_id) in alias_pairs {
            if let Some(fp) = video_fps.get(&rep_id).cloned() {
                if let Some(ref tp) = fp.thumb_path {
                    thumb_map.insert(alias_id, PathBuf::from(tp));
                }
                video_fps.insert(alias_id, fp);
            }
        }
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("扫描已取消".to_string());
    }

    // Stage 5: Smart clustering & quality ranking
    emit(5, "智能聚类与最佳画质评分", 0, 3, "");
    let mut groups: Vec<DuplicateGroup> = Vec::new();

    if config.scan_photos {
        groups.extend(build_photo_groups(
            &photo_files,
            &exact_hashes,
            &photo_fps,
            config.sensitivity,
            cache,
        ));
    }
    emit(5, "智能聚类与最佳画质评分", 1, 3, "照片分组完成");

    if config.scan_videos {
        groups.extend(build_video_groups(
            &video_files,
            &exact_hashes,
            &video_fps,
            config.sensitivity,
            cache,
        ));
    }
    emit(5, "智能聚类与最佳画质评分", 2, 3, "视频分组完成");

    if config.scan_other_files {
        groups.extend(build_other_groups(
            &other_files,
            &exact_hashes,
            &office_hashes,
            cache,
        ));
    }
    emit(5, "智能聚类与最佳画质评分", 3, 3, "分析完成");

    // Sort groups by reclaimable bytes descending (within UI tabs users can re-sort)
    groups.sort_by(|a, b| b.reclaimable_bytes.cmp(&a.reclaimable_bytes));

    let photo_groups = groups
        .iter()
        .filter(|g| g.category == FileCategory::Photo)
        .count();
    let video_groups = groups
        .iter()
        .filter(|g| g.category == FileCategory::Video)
        .count();
    let other_groups = groups.iter().filter(|g| !g.category.is_media()).count();
    let ignored_groups = groups
        .iter()
        .filter(|g| g.decision == GroupDecision::KeepAllIgnored)
        .count();
    let potential_reclaim_bytes: u64 = groups
        .iter()
        .filter(|g| g.decision != GroupDecision::KeepAllIgnored)
        .map(|g| g.reclaimable_bytes)
        .sum();
    let auto_selected_reclaim_bytes: u64 = groups
        .iter()
        .flat_map(|g| g.items.iter())
        .filter(|i| i.selected_for_delete)
        .map(|i| i.size)
        .sum();

    let _ = file_by_id;

    let result = ScanResult {
        scan_id: Uuid::new_v4().to_string(),
        roots: config.roots.clone(),
        groups,
        summary: ScanSummary {
            total_files_scanned: files.len(),
            photo_count: photo_files.len(),
            video_count: video_files.len(),
            other_count: other_files.len(),
            photo_groups,
            video_groups,
            other_groups,
            ignored_groups,
            skipped_files,
            potential_reclaim_bytes,
            auto_selected_reclaim_bytes,
            duration_ms: start.elapsed().as_millis() as u64,
            video_perceptual_enabled: ffmpeg_status.available,
            heic_fallback_enabled: ffmpeg_status.available,
            warnings,
        },
    };

    Ok(ScanOutput {
        result,
        path_map,
        thumb_map,
    })
}

fn compute_group_signature(prefix: &str, items: &[&DiscoveredFile]) -> String {
    let mut keys: Vec<String> = items.iter().map(|f| f.path_key.clone()).collect();
    keys.sort();
    let mut hasher = blake3::Hasher::new();
    hasher.update(prefix.as_bytes());
    for k in keys {
        hasher.update(k.as_bytes());
        hasher.update(b"\0");
    }
    hex_short(hasher.finalize().as_bytes())
}

fn build_photo_groups(
    photo_files: &[&DiscoveredFile],
    exact_hashes: &HashMap<u64, [u8; 32]>,
    photo_fps: &HashMap<u64, PhotoFingerprint>,
    sensitivity: crate::models::Sensitivity,
    cache: &CacheDb,
) -> Vec<DuplicateGroup> {
    // 1. Group exact-hash duplicates into representatives
    let mut exact_buckets: HashMap<[u8; 32], Vec<&DiscoveredFile>> = HashMap::new();
    let mut unique_reps: Vec<&DiscoveredFile> = Vec::new();
    let mut rep_members: HashMap<u64, Vec<&DiscoveredFile>> = HashMap::new();

    for &f in photo_files {
        if let Some(h) = exact_hashes.get(&f.id) {
            exact_buckets.entry(*h).or_default().push(f);
        } else {
            rep_members.insert(f.id, vec![f]);
            unique_reps.push(f);
        }
    }
    for members in exact_buckets.values() {
        let rep = members[0];
        rep_members.insert(rep.id, members.clone());
        unique_reps.push(rep);
    }

    // 2. Pairwise perceptual matching on unique representatives with fingerprints
    let fp_reps: Vec<&DiscoveredFile> = unique_reps
        .iter()
        .copied()
        .filter(|f| photo_fps.contains_key(&f.id))
        .collect();
    let n = fp_reps.len();
    let mut ds = DisjointSet::new(n);

    for i in 0..n {
        let fp_i = &photo_fps[&fp_reps[i].id];
        for j in (i + 1)..n {
            let fp_j = &photo_fps[&fp_reps[j].id];
            if match_photos(fp_i, fp_j, sensitivity).is_some() {
                ds.union(i, j);
            }
        }
    }

    let mut components: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..n {
        components.entry(ds.find(i)).or_default().push(i);
    }

    let mut groups = Vec::new();
    let mut handled_rep_ids = HashSet::new();

    for comp in components.into_values() {
        if comp.len() == 1 {
            // Possibly an exact-hash-only group
            let rep = fp_reps[comp[0]];
            let members = &rep_members[&rep.id];
            if members.len() >= 2 {
                handled_rep_ids.insert(rep.id);
                groups.push(finalize_photo_group(
                    members.clone(),
                    exact_hashes,
                    photo_fps,
                    true,
                    false,
                    1.0,
                    cache,
                ));
            }
            continue;
        }

        // Anti-chaining split against highest-quality anchor
        let clusters = split_by_anchor(
            &comp,
            |idx| {
                let f = fp_reps[idx];
                photo_quality_score(f, &photo_fps[&f.id])
            },
            |a_idx, b_idx| {
                match_photos(
                    &photo_fps[&fp_reps[a_idx].id],
                    &photo_fps[&fp_reps[b_idx].id],
                    sensitivity,
                )
            },
        );

        for cluster in clusters {
            let mut members = Vec::new();
            let mut any_near_only = false;
            let mut min_sim = 1.0f32;
            for (idx, outcome) in &cluster {
                let rep = fp_reps[*idx];
                handled_rep_ids.insert(rep.id);
                members.extend_from_slice(&rep_members[&rep.id]);
                if let Some(o) = outcome {
                    min_sim = min_sim.min(o.similarity);
                    if o.near_similar_only {
                        any_near_only = true;
                    }
                }
            }
            if members.len() >= 2 {
                let all_same_exact = members
                    .first()
                    .and_then(|f| exact_hashes.get(&f.id))
                    .map(|h0| members.iter().all(|m| exact_hashes.get(&m.id) == Some(h0)))
                    .unwrap_or(false);
                groups.push(finalize_photo_group(
                    members,
                    exact_hashes,
                    photo_fps,
                    all_same_exact,
                    any_near_only,
                    if all_same_exact { 1.0 } else { min_sim },
                    cache,
                ));
            }
        }
    }

    // Exact-hash-only photo groups that failed decode (e.g. HEIC without FFmpeg)
    for rep in unique_reps {
        if handled_rep_ids.contains(&rep.id) {
            continue;
        }
        let members = &rep_members[&rep.id];
        if members.len() >= 2 {
            groups.push(finalize_photo_group(
                members.clone(),
                exact_hashes,
                photo_fps,
                true,
                false,
                1.0,
                cache,
            ));
        }
    }

    groups
}

fn finalize_photo_group(
    mut members: Vec<&DiscoveredFile>,
    exact_hashes: &HashMap<u64, [u8; 32]>,
    photo_fps: &HashMap<u64, PhotoFingerprint>,
    is_exact: bool,
    near_similar_only: bool,
    similarity: f32,
    cache: &CacheDb,
) -> DuplicateGroup {
    members.sort_by(|a, b| match (photo_fps.get(&a.id), photo_fps.get(&b.id)) {
        (Some(fa), Some(fb)) => compare_photos(b, fb, a, fa),
        _ => b.size.cmp(&a.size),
    });

    let winner = members[0];
    let runner = members[1];
    let (winner_reasons, has_quality_diff) = match (photo_fps.get(&winner.id), photo_fps.get(&runner.id)) {
        (Some(wf), Some(rf)) => describe_photo_winner(winner, wf, runner, rf, is_exact),
        _ => (vec!["完全一致".to_string()], false),
    };

    let match_kind = if is_exact {
        MatchKind::Exact
    } else if near_similar_only {
        MatchKind::NearSimilar
    } else if has_quality_diff {
        MatchKind::QualityDiff
    } else {
        MatchKind::FormatDiff
    };

    let signature = compute_group_signature("photo:", &members);
    let ignored = cache.is_group_ignored(&signature);
    let decision = if ignored {
        GroupDecision::KeepAllIgnored
    } else if match_kind == MatchKind::NearSimilar {
        GroupDecision::PendingDecision
    } else {
        GroupDecision::AutoClean
    };

    let auto_select = decision == GroupDecision::AutoClean;
    let reclaimable_bytes: u64 = members[1..].iter().map(|m| m.size).sum();

    let items: Vec<FileItem> = members
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let is_win = i == 0;
            let fp = photo_fps.get(&f.id);
            let q_score = fp.map(|p| photo_quality_score(f, p)).unwrap_or(0.0);
            let item_reasons = if is_win {
                winner_reasons.clone()
            } else if is_exact {
                vec!["与保留项完全一致".to_string()]
            } else if let (Some(wf), Some(cf)) = (photo_fps.get(&winner.id), fp) {
                let mut rs = Vec::new();
                if (wf.width as f64 * wf.height as f64) > (cf.width as f64 * cf.height as f64) * 1.12 {
                    rs.push(format!("较低分辨率 ({}×{})", cf.width, cf.height));
                } else if wf.detail512 > cf.detail512 * 1.08 {
                    rs.push("疑似压缩/较模糊".to_string());
                } else if f.extension != winner.extension {
                    rs.push(format!("仅格式不同 ({})", f.extension.to_uppercase()));
                } else {
                    rs.push("重复副本".to_string());
                }
                if wf.has_camera_exif && !cf.has_camera_exif {
                    rs.push("缺少原始 EXIF".to_string());
                }
                rs
            } else {
                vec!["重复副本".to_string()]
            };

            FileItem {
                id: f.id,
                path: f.path.to_string_lossy().to_string(),
                relative_path: f.relative_path.clone(),
                folder_path: f.folder_path.clone(),
                file_name: f.file_name.clone(),
                extension: f.extension.clone(),
                size: f.size,
                modified_ms: f.modified_ms,
                category: FileCategory::Photo,
                quality_score: q_score,
                recommended_keep: is_win,
                selected_for_delete: !is_win && auto_select,
                reasons: item_reasons,
                similarity_to_best: if is_win { 1.0 } else { similarity },
                media: fp.map(|p| MediaMetadata {
                    width: p.width,
                    height: p.height,
                    format: f.extension.to_uppercase(),
                    sharpness_score: p.sharpness_native,
                    detail_energy: p.detail512,
                    has_camera_exif: p.has_camera_exif,
                    camera_model: p.camera_model.clone(),
                    date_taken: p.date_taken.clone(),
                    duration_secs: None,
                    fps: None,
                    video_codec: None,
                    video_bitrate: None,
                    has_audio: None,
                    filmstrip_ready: p.thumb_path.is_some(),
                }),
                exact_hash: exact_hashes.get(&f.id).map(hex_full),
            }
        })
        .collect();

    let summary_reason = winner_reasons.join(" · ");
    DuplicateGroup {
        group_id: Uuid::new_v4().to_string(),
        signature,
        category: FileCategory::Photo,
        match_kind,
        decision,
        similarity,
        reclaimable_bytes,
        summary_reason,
        items,
    }
}

fn build_video_groups(
    video_files: &[&DiscoveredFile],
    exact_hashes: &HashMap<u64, [u8; 32]>,
    video_fps: &HashMap<u64, VideoFingerprint>,
    sensitivity: crate::models::Sensitivity,
    cache: &CacheDb,
) -> Vec<DuplicateGroup> {
    let mut exact_buckets: HashMap<[u8; 32], Vec<&DiscoveredFile>> = HashMap::new();
    let mut unique_reps: Vec<&DiscoveredFile> = Vec::new();
    let mut rep_members: HashMap<u64, Vec<&DiscoveredFile>> = HashMap::new();

    for &f in video_files {
        if let Some(h) = exact_hashes.get(&f.id) {
            exact_buckets.entry(*h).or_default().push(f);
        } else {
            rep_members.insert(f.id, vec![f]);
            unique_reps.push(f);
        }
    }
    for members in exact_buckets.values() {
        let rep = members[0];
        rep_members.insert(rep.id, members.clone());
        unique_reps.push(rep);
    }

    let fp_reps: Vec<&DiscoveredFile> = unique_reps
        .iter()
        .copied()
        .filter(|f| video_fps.contains_key(&f.id))
        .collect();
    let n = fp_reps.len();
    let mut ds = DisjointSet::new(n);

    for i in 0..n {
        let fp_i = &video_fps[&fp_reps[i].id];
        for j in (i + 1)..n {
            let fp_j = &video_fps[&fp_reps[j].id];
            if match_videos(fp_i, fp_j, sensitivity).is_some() {
                ds.union(i, j);
            }
        }
    }

    let mut components: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..n {
        components.entry(ds.find(i)).or_default().push(i);
    }

    let mut groups = Vec::new();
    let mut handled_rep_ids = HashSet::new();

    for comp in components.into_values() {
        if comp.len() == 1 {
            let rep = fp_reps[comp[0]];
            let members = &rep_members[&rep.id];
            if members.len() >= 2 {
                handled_rep_ids.insert(rep.id);
                groups.push(finalize_video_group(
                    members.clone(),
                    exact_hashes,
                    video_fps,
                    true,
                    false,
                    1.0,
                    cache,
                ));
            }
            continue;
        }

        let clusters = split_by_anchor(
            &comp,
            |idx| {
                let f = fp_reps[idx];
                video_quality_score(f, &video_fps[&f.id])
            },
            |a_idx, b_idx| {
                match_videos(
                    &video_fps[&fp_reps[a_idx].id],
                    &video_fps[&fp_reps[b_idx].id],
                    sensitivity,
                )
            },
        );

        for cluster in clusters {
            let mut members = Vec::new();
            let mut any_near_only = false;
            let mut min_sim = 1.0f32;
            for (idx, outcome) in &cluster {
                let rep = fp_reps[*idx];
                handled_rep_ids.insert(rep.id);
                members.extend_from_slice(&rep_members[&rep.id]);
                if let Some(o) = outcome {
                    min_sim = min_sim.min(o.similarity);
                    if o.near_similar_only {
                        any_near_only = true;
                    }
                }
            }
            if members.len() >= 2 {
                let all_same_exact = members
                    .first()
                    .and_then(|f| exact_hashes.get(&f.id))
                    .map(|h0| members.iter().all(|m| exact_hashes.get(&m.id) == Some(h0)))
                    .unwrap_or(false);
                groups.push(finalize_video_group(
                    members,
                    exact_hashes,
                    video_fps,
                    all_same_exact,
                    any_near_only,
                    if all_same_exact { 1.0 } else { min_sim },
                    cache,
                ));
            }
        }
    }

    // Exact-hash-only video groups when FFmpeg is absent or probing fails
    for rep in unique_reps {
        if handled_rep_ids.contains(&rep.id) {
            continue;
        }
        let members = &rep_members[&rep.id];
        if members.len() >= 2 {
            groups.push(finalize_video_group(
                members.clone(),
                exact_hashes,
                video_fps,
                true,
                false,
                1.0,
                cache,
            ));
        }
    }

    groups
}

fn finalize_video_group(
    mut members: Vec<&DiscoveredFile>,
    exact_hashes: &HashMap<u64, [u8; 32]>,
    video_fps: &HashMap<u64, VideoFingerprint>,
    is_exact: bool,
    near_similar_only: bool,
    similarity: f32,
    cache: &CacheDb,
) -> DuplicateGroup {
    members.sort_by(|a, b| match (video_fps.get(&a.id), video_fps.get(&b.id)) {
        (Some(fa), Some(fb)) => compare_videos(b, fb, a, fa),
        _ => b.size.cmp(&a.size),
    });

    let winner = members[0];
    let runner = members[1];
    let (winner_reasons, has_quality_diff) =
        match (video_fps.get(&winner.id), video_fps.get(&runner.id)) {
            (Some(wf), Some(rf)) => describe_video_winner(winner, wf, runner, rf, is_exact),
            _ => (vec!["完全一致".to_string()], false),
        };

    let match_kind = if is_exact {
        MatchKind::Exact
    } else if near_similar_only {
        MatchKind::NearSimilar
    } else if has_quality_diff {
        MatchKind::QualityDiff
    } else {
        MatchKind::FormatDiff
    };

    let signature = compute_group_signature("video:", &members);
    let ignored = cache.is_group_ignored(&signature);
    let decision = if ignored {
        GroupDecision::KeepAllIgnored
    } else if match_kind == MatchKind::NearSimilar {
        GroupDecision::PendingDecision
    } else {
        GroupDecision::AutoClean
    };

    let auto_select = decision == GroupDecision::AutoClean;
    let reclaimable_bytes: u64 = members[1..].iter().map(|m| m.size).sum();

    let items: Vec<FileItem> = members
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let is_win = i == 0;
            let fp = video_fps.get(&f.id);
            let q_score = fp.map(|v| video_quality_score(f, v)).unwrap_or(0.0);
            let item_reasons = if is_win {
                winner_reasons.clone()
            } else if is_exact {
                vec!["与保留项完全一致".to_string()]
            } else if let (Some(wf), Some(cf)) = (video_fps.get(&winner.id), fp) {
                let mut rs = Vec::new();
                if (wf.width as f64 * wf.height as f64) > (cf.width as f64 * cf.height as f64) * 1.10 {
                    rs.push(format!("较低分辨率 ({}×{})", cf.width, cf.height));
                } else if wf.bitrate > (cf.bitrate as f64 * 1.25) as u64 {
                    rs.push(format!("较低码率 ({:.1} Mbps)", cf.bitrate as f64 / 1_000_000.0));
                } else if f.extension != winner.extension {
                    rs.push(format!("仅格式不同 ({})", f.extension.to_uppercase()));
                } else {
                    rs.push("重复副本".to_string());
                }
                rs
            } else {
                vec!["重复副本".to_string()]
            };

            FileItem {
                id: f.id,
                path: f.path.to_string_lossy().to_string(),
                relative_path: f.relative_path.clone(),
                folder_path: f.folder_path.clone(),
                file_name: f.file_name.clone(),
                extension: f.extension.clone(),
                size: f.size,
                modified_ms: f.modified_ms,
                category: FileCategory::Video,
                quality_score: q_score,
                recommended_keep: is_win,
                selected_for_delete: !is_win && auto_select,
                reasons: item_reasons,
                similarity_to_best: if is_win { 1.0 } else { similarity },
                media: fp.map(|v| MediaMetadata {
                    width: v.width,
                    height: v.height,
                    format: f.extension.to_uppercase(),
                    sharpness_score: 0.0,
                    detail_energy: 0.0,
                    has_camera_exif: v.creation_time.is_some(),
                    camera_model: None,
                    date_taken: v.creation_time.clone(),
                    duration_secs: Some(v.duration),
                    fps: Some(v.fps),
                    video_codec: Some(v.codec.clone()),
                    video_bitrate: Some(v.bitrate),
                    has_audio: Some(v.has_audio),
                    filmstrip_ready: v.thumb_path.is_some(),
                }),
                exact_hash: exact_hashes.get(&f.id).map(hex_full),
            }
        })
        .collect();

    DuplicateGroup {
        group_id: Uuid::new_v4().to_string(),
        signature,
        category: FileCategory::Video,
        match_kind,
        decision,
        similarity,
        reclaimable_bytes,
        summary_reason: winner_reasons.join(" · "),
        items,
    }
}

fn build_other_groups(
    other_files: &[&DiscoveredFile],
    exact_hashes: &HashMap<u64, [u8; 32]>,
    office_hashes: &HashMap<u64, [u8; 32]>,
    cache: &CacheDb,
) -> Vec<DuplicateGroup> {
    let mut groups = Vec::new();
    let mut grouped_ids = HashSet::new();

    // 1. Byte-exact duplicates
    let mut by_exact: HashMap<[u8; 32], Vec<&DiscoveredFile>> = HashMap::new();
    for &f in other_files {
        if let Some(h) = exact_hashes.get(&f.id) {
            by_exact.entry(*h).or_default().push(f);
        }
    }
    for members in by_exact.into_values() {
        if members.len() >= 2 {
            for m in &members {
                grouped_ids.insert(m.id);
            }
            groups.push(finalize_other_group(
                members,
                exact_hashes,
                MatchKind::Exact,
                "字节完全一致（待你决定是否清理）",
                cache,
            ));
        }
    }

    // 2. Office normalized content matches (merge with ungrouped OOXML files OR exact matches sharing content)
    let mut by_office: HashMap<[u8; 32], Vec<&DiscoveredFile>> = HashMap::new();
    for &f in other_files {
        if let Some(oh) = office_hashes.get(&f.id) {
            by_office.entry(*oh).or_default().push(f);
        }
    }
    for members in by_office.into_values() {
        if members.len() < 2 {
            continue;
        }
        // Skip if all members were already emitted as one identical byte-exact group
        let all_already_exact = members
            .first()
            .and_then(|f| exact_hashes.get(&f.id))
            .map(|h0| members.iter().all(|m| exact_hashes.get(&m.id) == Some(h0)))
            .unwrap_or(false);
        if all_already_exact {
            continue;
        }
        // Only emit ungrouped members or expand a fresh normalized group
        let ungrouped_members: Vec<&DiscoveredFile> = members
            .iter()
            .copied()
            .filter(|m| !grouped_ids.contains(&m.id))
            .collect();
        if ungrouped_members.len() >= 2 && ungrouped_members.len() == members.len() {
            groups.push(finalize_other_group(
                ungrouped_members,
                exact_hashes,
                MatchKind::OfficeContentMatch,
                "文档内容一致 · 仅保存时间/属性不同",
                cache,
            ));
        } else if !ungrouped_members.is_empty() && members.len() >= 2 {
            // One or more variants match an existing byte-exact group: replace the subset group(s) so files aren't listed twice
            let member_paths: HashSet<String> = members
                .iter()
                .map(|m| m.path.to_string_lossy().to_string())
                .collect();
            groups.retain(|g| !g.items.iter().any(|it| member_paths.contains(&it.path)));
            for m in &members {
                grouped_ids.insert(m.id);
            }
            groups.push(finalize_other_group(
                members,
                exact_hashes,
                MatchKind::OfficeContentMatch,
                "文档内容一致 · 仅保存时间/属性不同",
                cache,
            ));
        }
    }

    groups
}

fn finalize_other_group(
    mut members: Vec<&DiscoveredFile>,
    exact_hashes: &HashMap<u64, [u8; 32]>,
    match_kind: MatchKind,
    summary_reason: &str,
    cache: &CacheDb,
) -> DuplicateGroup {
    // Sort by modified time descending so newest is first (for convenience),
    // but do NOT auto-select anything for deletion!
    members.sort_by(|a, b| b.modified_ms.cmp(&a.modified_ms));

    let category = members[0].category;
    let signature = compute_group_signature("other:", &members);
    let ignored = cache.is_group_ignored(&signature);
    let decision = if ignored {
        GroupDecision::KeepAllIgnored
    } else {
        GroupDecision::PendingDecision
    };

    let reclaimable_bytes: u64 = members[1..].iter().map(|m| m.size).sum();

    let items: Vec<FileItem> = members
        .iter()
        .enumerate()
        .map(|(i, f)| FileItem {
            id: f.id,
            path: f.path.to_string_lossy().to_string(),
            relative_path: f.relative_path.clone(),
            folder_path: f.folder_path.clone(),
            file_name: f.file_name.clone(),
            extension: f.extension.clone(),
            size: f.size,
            modified_ms: f.modified_ms,
            category: f.category,
            quality_score: f.modified_ms as f64,
            recommended_keep: i == 0,
            selected_for_delete: false, // Safety first: user explicitly decides for documents/other files
            reasons: if match_kind == MatchKind::OfficeContentMatch {
                vec!["文档正文与媒体一致".to_string()]
            } else {
                vec!["字节完全一致".to_string()]
            },
            similarity_to_best: 1.0,
            media: None,
            exact_hash: exact_hashes.get(&f.id).map(hex_full),
        })
        .collect();

    DuplicateGroup {
        group_id: Uuid::new_v4().to_string(),
        signature,
        category,
        match_kind,
        decision,
        similarity: 1.0,
        reclaimable_bytes,
        summary_reason: summary_reason.to_string(),
        items,
    }
}
