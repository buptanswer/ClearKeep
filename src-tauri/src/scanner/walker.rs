use crate::models::FileCategory;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::UNIX_EPOCH;
use walkdir::{DirEntry, WalkDir};

#[derive(Debug, Clone)]
pub struct DiscoveredFile {
    pub id: u64,
    pub path: PathBuf,
    pub path_key: String,
    pub root_path: PathBuf,
    pub relative_path: String,
    pub folder_path: String,
    pub file_name: String,
    pub extension: String,
    pub size: u64,
    pub mtime_ns: i64,
    pub modified_ms: i64,
    pub category: FileCategory,
}

pub fn normalize_path_key(path: &Path) -> String {
    let s = path.to_string_lossy().replace('/', "\\");
    let stripped = s.strip_prefix(r"\\?\").unwrap_or(&s);
    stripped.to_lowercase()
}

pub fn classify_extension(ext: &str) -> FileCategory {
    match ext {
        "jpg" | "jpeg" | "png" | "webp" | "bmp" | "tif" | "tiff" | "gif" | "heic" | "heif"
        | "avif" => FileCategory::Photo,
        "mp4" | "mov" | "mkv" | "avi" | "wmv" | "webm" | "m4v" | "flv" | "ts" | "mts" | "3gp" => {
            FileCategory::Video
        }
        "docx" | "pptx" | "xlsx" | "doc" | "ppt" | "xls" | "pdf" | "txt" | "md" | "rtf" | "csv"
        | "epub" | "odt" | "odp" | "ods" => FileCategory::Document,
        "zip" | "7z" | "rar" | "tar" | "gz" | "bz2" | "xz" | "zst" => FileCategory::Archive,
        _ => FileCategory::Other,
    }
}

pub fn is_ooxml_ext(ext: &str) -> bool {
    matches!(ext, "docx" | "pptx" | "xlsx")
}

pub fn walk_roots(
    roots: &[String],
    include_subfolders: bool,
    scan_photos: bool,
    scan_videos: bool,
    scan_other_files: bool,
    min_file_size_bytes: u64,
    excluded_dirs: &[String],
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(usize, &Path),
) -> (Vec<DiscoveredFile>, usize) {
    let excluded_lower: HashSet<String> = excluded_dirs
        .iter()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    let mut seen_keys = HashSet::<String>::new();
    let mut files = Vec::new();
    let mut skipped = 0usize;
    let mut next_id = 1u64;

    for raw_root in roots {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let root_path = PathBuf::from(raw_root);
        if !root_path.exists() || !root_path.is_dir() {
            skipped += 1;
            continue;
        }

        let canonical_root = std::fs::canonicalize(&root_path).unwrap_or_else(|_| root_path.clone());
        let display_root = strip_verbatim_prefix(&canonical_root);
        let multi_root = roots.len() > 1;
        let root_name = display_root
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| display_root.to_string_lossy().to_string());

        let mut walker = WalkDir::new(&display_root).follow_links(false);
        if !include_subfolders {
            walker = walker.max_depth(1);
        }

        let iter = walker.into_iter().filter_entry(|e| !should_skip_dir(e, &excluded_lower));

        for entry_res in iter {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let entry = match entry_res {
                Ok(e) => e,
                Err(_) => {
                    skipped += 1;
                    continue;
                }
            };
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path().to_path_buf();
            let path_key = normalize_path_key(&path);
            if !seen_keys.insert(path_key.clone()) {
                continue;
            }

            let meta = match entry.metadata() {
                Ok(m) => m,
                Err(_) => {
                    skipped += 1;
                    continue;
                }
            };
            let size = meta.len();
            if size < min_file_size_bytes {
                continue;
            }

            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            let category = classify_extension(&ext);

            match category {
                FileCategory::Photo if !scan_photos => continue,
                FileCategory::Video if !scan_videos => continue,
                FileCategory::Document | FileCategory::Archive | FileCategory::Other
                    if !scan_other_files =>
                {
                    continue
                }
                _ => {}
            }

            let modified_dur = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok());
            let mtime_ns = modified_dur.map(|d| d.as_nanos() as i64).unwrap_or(0);
            let modified_ms = modified_dur.map(|d| d.as_millis() as i64).unwrap_or(0);

            let file_name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let rel_inner = path
                .strip_prefix(&display_root)
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|_| file_name.clone());
            let relative_path = if multi_root {
                format!("{}\\{}", root_name, rel_inner)
            } else {
                rel_inner
            };
            let folder_path = path
                .parent()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default();

            let id = next_id;
            next_id += 1;
            files.push(DiscoveredFile {
                id,
                path,
                path_key,
                root_path: display_root.clone(),
                relative_path,
                folder_path,
                file_name,
                extension: ext,
                size,
                mtime_ns,
                modified_ms,
                category,
            });

            if files.len() % 50 == 0 {
                on_progress(files.len(), &files.last().unwrap().path);
            }
        }
    }

    if let Some(last) = files.last() {
        on_progress(files.len(), &last.path);
    }

    (files, skipped)
}

fn should_skip_dir(entry: &DirEntry, excluded_lower: &HashSet<String>) -> bool {
    if entry.depth() == 0 {
        return false;
    }
    if !entry.file_type().is_dir() {
        return false;
    }
    let name = entry.file_name().to_string_lossy().to_lowercase();
    excluded_lower.contains(&name)
}

pub fn strip_verbatim_prefix(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{}", rest))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        path.to_path_buf()
    }
}
