use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum Sensitivity {
    Strict,
    #[default]
    Balanced,
    Relaxed,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum FileCategory {
    Photo,
    Video,
    Document,
    Archive,
    Other,
}

impl FileCategory {
    pub fn is_media(self) -> bool {
        matches!(self, Self::Photo | Self::Video)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum MatchKind {
    Exact,
    QualityDiff,
    FormatDiff,
    NearSimilar,
    OfficeContentMatch,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum GroupDecision {
    AutoClean,
    PendingDecision,
    KeepAllIgnored,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MediaMetadata {
    pub width: u32,
    pub height: u32,
    pub format: String,
    pub sharpness_score: f64,
    pub detail_energy: f64,
    pub has_camera_exif: bool,
    pub camera_model: Option<String>,
    pub date_taken: Option<String>,
    pub duration_secs: Option<f64>,
    pub fps: Option<f64>,
    pub video_codec: Option<String>,
    pub video_bitrate: Option<u64>,
    pub has_audio: Option<bool>,
    pub filmstrip_ready: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileItem {
    pub id: u64,
    pub path: String,
    pub relative_path: String,
    pub folder_path: String,
    pub file_name: String,
    pub extension: String,
    pub size: u64,
    pub modified_ms: i64,
    pub category: FileCategory,
    pub quality_score: f64,
    pub recommended_keep: bool,
    pub selected_for_delete: bool,
    pub reasons: Vec<String>,
    pub similarity_to_best: f32,
    pub media: Option<MediaMetadata>,
    pub exact_hash: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateGroup {
    pub group_id: String,
    pub signature: String,
    pub category: FileCategory,
    pub match_kind: MatchKind,
    pub decision: GroupDecision,
    pub similarity: f32,
    pub reclaimable_bytes: u64,
    pub summary_reason: String,
    pub items: Vec<FileItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanConfig {
    pub roots: Vec<String>,
    #[serde(default = "default_true")]
    pub include_subfolders: bool,
    #[serde(default = "default_true")]
    pub scan_photos: bool,
    #[serde(default = "default_true")]
    pub scan_videos: bool,
    #[serde(default = "default_true")]
    pub scan_other_files: bool,
    #[serde(default)]
    pub sensitivity: Sensitivity,
    #[serde(default = "default_true")]
    pub enable_office_content_match: bool,
    #[serde(default = "default_min_size")]
    pub min_file_size_bytes: u64,
    #[serde(default)]
    pub excluded_dirs: Vec<String>,
    #[serde(default)]
    pub ffmpeg_path: Option<String>,
}

fn default_true() -> bool {
    true
}

fn default_min_size() -> u64 {
    4096
}

impl Default for ScanConfig {
    fn default() -> Self {
        Self {
            roots: Vec::new(),
            include_subfolders: true,
            scan_photos: true,
            scan_videos: true,
            scan_other_files: true,
            sensitivity: Sensitivity::Balanced,
            enable_office_content_match: true,
            min_file_size_bytes: 4096,
            excluded_dirs: default_excluded_dirs(),
            ffmpeg_path: None,
        }
    }
}

pub fn default_excluded_dirs() -> Vec<String> {
    vec![
        ".git".to_string(),
        "node_modules".to_string(),
        "$RECYCLE.BIN".to_string(),
        "System Volume Information".to_string(),
        "_ClearKeep_Quarantine".to_string(),
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgressEvent {
    pub stage_index: u8,
    pub total_stages: u8,
    pub stage_label: String,
    pub current: usize,
    pub total: usize,
    pub current_file: String,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanSummary {
    pub total_files_scanned: usize,
    pub photo_count: usize,
    pub video_count: usize,
    pub other_count: usize,
    pub photo_groups: usize,
    pub video_groups: usize,
    pub other_groups: usize,
    pub ignored_groups: usize,
    pub skipped_files: usize,
    pub potential_reclaim_bytes: u64,
    pub auto_selected_reclaim_bytes: u64,
    pub duration_ms: u64,
    pub video_perceptual_enabled: bool,
    pub heic_fallback_enabled: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanResult {
    pub scan_id: String,
    pub roots: Vec<String>,
    pub groups: Vec<DuplicateGroup>,
    pub summary: ScanSummary,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CleanupMode {
    RecycleBin,
    Quarantine,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupTarget {
    pub path: String,
    pub relative_path: String,
    pub size: u64,
    pub category: FileCategory,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupRequest {
    pub mode: CleanupMode,
    pub quarantine_dir: Option<String>,
    pub targets: Vec<CleanupTarget>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupEntry {
    pub original_path: String,
    pub stored_path: Option<String>,
    pub size: u64,
    pub category: FileCategory,
    pub status: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupBatchRecord {
    pub batch_id: String,
    pub created_at: String,
    pub mode: CleanupMode,
    pub quarantine_dir: Option<String>,
    pub item_count: usize,
    pub failed_count: usize,
    pub freed_bytes: u64,
    pub restored: bool,
    pub entries: Vec<CleanupEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreResult {
    pub batch_id: String,
    pub restored_count: usize,
    pub skipped_count: usize,
    pub failed_count: usize,
    pub messages: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FfmpegStatus {
    pub available: bool,
    pub ffmpeg_path: Option<String>,
    pub ffprobe_path: Option<String>,
    pub version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheStats {
    pub db_path: String,
    pub db_size_bytes: u64,
    pub thumb_count: usize,
    pub thumb_size_bytes: u64,
    pub hash_entries: usize,
    pub photo_entries: usize,
    pub video_entries: usize,
    pub ignored_group_count: usize,
}
