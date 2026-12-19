pub mod cache;
pub mod cleaner;
pub mod models;
pub mod protocol;
pub mod scanner;

use crate::cache::CacheDb;
use crate::models::{
    CacheStats, CleanupBatchRecord, CleanupRequest, FfmpegStatus, RestoreResult, ScanConfig,
    ScanResult,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use tauri::{AppHandle, Emitter, Manager, State};

pub struct AppState {
    pub cache: Arc<CacheDb>,
    pub cancel_flag: Arc<AtomicBool>,
    pub path_map: RwLock<HashMap<u64, PathBuf>>,
    pub thumb_map: RwLock<HashMap<u64, PathBuf>>,
    pub ffmpeg_override: RwLock<Option<String>>,
    pub last_scan: RwLock<Option<ScanResult>>,
}

#[tauri::command]
fn get_ffmpeg_status(custom_path: Option<String>) -> FfmpegStatus {
    scanner::video::discover_ffmpeg(custom_path.as_deref())
}

#[tauri::command]
fn get_default_quarantine_dir() -> String {
    cleaner::default_quarantine_dir().to_string_lossy().to_string()
}

#[tauri::command]
async fn start_scan(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    config: ScanConfig,
) -> Result<ScanResult, String> {
    if config.roots.is_empty() {
        return Err("请至少添加一个待扫描文件夹".to_string());
    }
    state.cancel_flag.store(false, Ordering::SeqCst);
    if let Ok(mut ov) = state.ffmpeg_override.write() {
        *ov = config.ffmpeg_path.clone();
    }

    let cache = Arc::clone(&state.cache);
    let cancel = Arc::clone(&state.cancel_flag);
    let app_clone = app.clone();

    let output = tauri::async_runtime::spawn_blocking(move || {
        scanner::run_scan(&config, &cache, &cancel, |ev| {
            let _ = app_clone.emit("scan-progress", ev);
        })
    })
    .await
    .map_err(|e| format!("扫描线程异常: {e}"))??;

    if let Ok(mut pm) = state.path_map.write() {
        *pm = output.path_map;
    }
    if let Ok(mut tm) = state.thumb_map.write() {
        *tm = output.thumb_map;
    }
    if let Ok(mut ls) = state.last_scan.write() {
        *ls = Some(output.result.clone());
    }
    Ok(output.result)
}

#[tauri::command]
fn cancel_scan(state: State<'_, Arc<AppState>>) {
    state.cancel_flag.store(true, Ordering::SeqCst);
}

#[tauri::command]
async fn execute_cleanup(
    state: State<'_, Arc<AppState>>,
    request: CleanupRequest,
) -> Result<CleanupBatchRecord, String> {
    let cache = Arc::clone(&state.cache);
    tauri::async_runtime::spawn_blocking(move || cleaner::execute_cleanup(&request, &cache))
        .await
        .map_err(|e| format!("清理线程异常: {e}"))?
}

#[tauri::command]
async fn restore_cleanup_batch(
    state: State<'_, Arc<AppState>>,
    batch_id: String,
) -> Result<RestoreResult, String> {
    let cache = Arc::clone(&state.cache);
    tauri::async_runtime::spawn_blocking(move || cleaner::restore_cleanup_batch(&batch_id, &cache))
        .await
        .map_err(|e| format!("还原线程异常: {e}"))?
}

#[tauri::command]
fn list_cleanup_history(state: State<'_, Arc<AppState>>) -> Result<Vec<CleanupBatchRecord>, String> {
    state.cache.list_cleanup_history()
}

#[tauri::command]
fn set_group_ignored(
    state: State<'_, Arc<AppState>>,
    signature: String,
    label: String,
    ignored: bool,
) -> Result<(), String> {
    state.cache.set_group_ignored(&signature, &label, ignored)
}

#[tauri::command]
fn clear_ignored_groups(state: State<'_, Arc<AppState>>) -> Result<usize, String> {
    state.cache.clear_ignored_groups()
}

#[tauri::command]
fn get_cache_stats(state: State<'_, Arc<AppState>>) -> Result<CacheStats, String> {
    state.cache.stats()
}

#[tauri::command]
fn clear_cache(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.cache.clear_fingerprint_cache()
}

#[tauri::command]
fn reveal_in_explorer(path: String) -> Result<(), String> {
    cleaner::reveal_in_explorer(&path)
}

#[tauri::command]
fn export_report(
    state: State<'_, Arc<AppState>>,
    format: String,
    save_path: String,
) -> Result<(), String> {
    let result = state
        .last_scan
        .read()
        .map_err(|e| e.to_string())?
        .clone()
        .ok_or_else(|| "当前没有可导出的扫描结果".to_string())?;
    cleaner::export_report(&result, &format, &save_path)
}

pub fn run() {
    let cache = Arc::new(CacheDb::open_default().expect("初始化本地缓存失败"));
    let app_state = Arc::new(AppState {
        cache,
        cancel_flag: Arc::new(AtomicBool::new(false)),
        path_map: RwLock::new(HashMap::new()),
        thumb_map: RwLock::new(HashMap::new()),
        ffmpeg_override: RwLock::new(None),
        last_scan: RwLock::new(None),
    });

    let protocol_state = Arc::clone(&app_state);

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(app_state)
        .register_uri_scheme_protocol("clearkeep", move |_ctx, req| {
            protocol::handle_clearkeep_request(&protocol_state, req)
        })
        .setup(|app| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_ffmpeg_status,
            get_default_quarantine_dir,
            start_scan,
            cancel_scan,
            execute_cleanup,
            restore_cleanup_batch,
            list_cleanup_history,
            set_group_ignored,
            clear_ignored_groups,
            get_cache_stats,
            clear_cache,
            reveal_in_explorer,
            export_report,
        ])
        .run(tauri::generate_context!())
        .expect("启动 ClearKeep 失败");
}
