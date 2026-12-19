use crate::models::{CacheStats, CleanupBatchRecord, CleanupEntry, CleanupMode};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Debug, Clone)]
pub struct CachedHashes {
    pub partial_hash: Option<[u8; 32]>,
    pub full_hash: Option<[u8; 32]>,
    pub office_hash: Option<[u8; 32]>,
}

#[derive(Debug, Clone)]
pub struct CachedPhotoFp {
    pub width: u32,
    pub height: u32,
    pub phash: u64,
    pub dhash: u64,
    pub gray32: [u8; 1024],
    pub color16: [u8; 768],
    pub sharpness_native: f64,
    pub detail512: f64,
    pub has_camera_exif: bool,
    pub camera_model: Option<String>,
    pub date_taken: Option<String>,
    pub thumb_path: Option<String>,
}

#[derive(Debug, Clone)]
pub struct CachedVideoFp {
    pub width: u32,
    pub height: u32,
    pub duration: f64,
    pub fps: f64,
    pub codec: String,
    pub bitrate: u64,
    pub has_audio: bool,
    pub creation_time: Option<String>,
    pub frame_phashes: Vec<u64>,
    pub frame_dhashes: Vec<u64>,
    pub frame_colors: Vec<Vec<u8>>,
    pub thumb_path: Option<String>,
}

pub struct CacheDb {
    conn: Mutex<Connection>,
    pub db_path: PathBuf,
    pub thumbs_dir: PathBuf,
}

impl CacheDb {
    pub fn open_default() -> Result<Self, String> {
        let base = default_app_data_dir();
        fs::create_dir_all(&base).map_err(|e| format!("无法创建缓存目录: {e}"))?;
        let thumbs_dir = base.join("thumbs");
        fs::create_dir_all(&thumbs_dir).map_err(|e| format!("无法创建缩略图目录: {e}"))?;
        Self::open_at(base.join("clearkeep.db"), thumbs_dir)
    }

    pub fn open_at(db_path: PathBuf, thumbs_dir: PathBuf) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("无法创建缓存目录: {e}"))?;
        }
        fs::create_dir_all(&thumbs_dir).map_err(|e| format!("无法创建缩略图目录: {e}"))?;
        let conn = Connection::open(&db_path).map_err(|e| format!("打开缓存数据库失败: {e}"))?;
        let _ = conn.pragma_update(None, "journal_mode", "WAL");
        let _ = conn.pragma_update(None, "synchronous", "NORMAL");
        let db = Self {
            conn: Mutex::new(conn),
            db_path,
            thumbs_dir,
        };
        db.init_schema()?;
        Ok(db)
    }

    fn init_schema(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS file_hashes (
                path_key TEXT PRIMARY KEY,
                size INTEGER NOT NULL,
                mtime_ns INTEGER NOT NULL,
                partial_hash BLOB,
                full_hash BLOB,
                office_hash BLOB
            );
            CREATE TABLE IF NOT EXISTS photo_fp (
                path_key TEXT PRIMARY KEY,
                size INTEGER NOT NULL,
                mtime_ns INTEGER NOT NULL,
                width INTEGER NOT NULL,
                height INTEGER NOT NULL,
                phash INTEGER NOT NULL,
                dhash INTEGER NOT NULL,
                gray32 BLOB NOT NULL,
                color16 BLOB NOT NULL,
                sharpness_native REAL NOT NULL,
                detail512 REAL NOT NULL,
                has_camera_exif INTEGER NOT NULL,
                camera_model TEXT,
                date_taken TEXT,
                thumb_path TEXT
            );
            CREATE TABLE IF NOT EXISTS video_fp (
                path_key TEXT PRIMARY KEY,
                size INTEGER NOT NULL,
                mtime_ns INTEGER NOT NULL,
                width INTEGER NOT NULL,
                height INTEGER NOT NULL,
                duration REAL NOT NULL,
                fps REAL NOT NULL,
                codec TEXT NOT NULL,
                bitrate INTEGER NOT NULL,
                has_audio INTEGER NOT NULL,
                creation_time TEXT,
                frame_phashes BLOB NOT NULL,
                frame_dhashes BLOB NOT NULL,
                frame_colors BLOB NOT NULL,
                thumb_path TEXT
            );
            CREATE TABLE IF NOT EXISTS ignored_groups (
                signature TEXT PRIMARY KEY,
                created_at TEXT NOT NULL,
                label TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS cleanup_history (
                batch_id TEXT PRIMARY KEY,
                created_at TEXT NOT NULL,
                mode TEXT NOT NULL,
                quarantine_dir TEXT,
                item_count INTEGER NOT NULL,
                failed_count INTEGER NOT NULL,
                freed_bytes INTEGER NOT NULL,
                restored INTEGER NOT NULL,
                entries_json TEXT NOT NULL
            );
            ",
        )
        .map_err(|e| format!("初始化数据库结构失败: {e}"))?;
        Ok(())
    }

    pub fn get_hashes(&self, path_key: &str, size: u64, mtime_ns: i64) -> Option<CachedHashes> {
        let conn = self.conn.lock().ok()?;
        let row = conn
            .query_row(
                "SELECT partial_hash, full_hash, office_hash FROM file_hashes WHERE path_key = ?1 AND size = ?2 AND mtime_ns = ?3",
                params![path_key, size as i64, mtime_ns],
                |r| {
                    let p: Option<Vec<u8>> = r.get(0)?;
                    let f: Option<Vec<u8>> = r.get(1)?;
                    let o: Option<Vec<u8>> = r.get(2)?;
                    Ok(CachedHashes {
                        partial_hash: p.and_then(vec_to_32),
                        full_hash: f.and_then(vec_to_32),
                        office_hash: o.and_then(vec_to_32),
                    })
                },
            )
            .optional()
            .ok()??;
        Some(row)
    }

    pub fn upsert_hashes(
        &self,
        path_key: &str,
        size: u64,
        mtime_ns: i64,
        partial_hash: Option<&[u8; 32]>,
        full_hash: Option<&[u8; 32]>,
        office_hash: Option<&[u8; 32]>,
    ) {
        let Ok(conn) = self.conn.lock() else { return };
        let existing = conn
            .query_row(
                "SELECT partial_hash, full_hash, office_hash FROM file_hashes WHERE path_key = ?1 AND size = ?2 AND mtime_ns = ?3",
                params![path_key, size as i64, mtime_ns],
                |r| Ok((r.get::<_, Option<Vec<u8>>>(0)?, r.get::<_, Option<Vec<u8>>>(1)?, r.get::<_, Option<Vec<u8>>>(2)?)),
            )
            .optional()
            .ok()
            .flatten();

        let (old_p, old_f, old_o) = existing.unwrap_or((None, None, None));
        let p = partial_hash.map(|v| v.to_vec()).or(old_p);
        let f = full_hash.map(|v| v.to_vec()).or(old_f);
        let o = office_hash.map(|v| v.to_vec()).or(old_o);

        let _ = conn.execute(
            "INSERT INTO file_hashes (path_key, size, mtime_ns, partial_hash, full_hash, office_hash)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(path_key) DO UPDATE SET
               size = excluded.size,
               mtime_ns = excluded.mtime_ns,
               partial_hash = excluded.partial_hash,
               full_hash = excluded.full_hash,
               office_hash = excluded.office_hash",
            params![path_key, size as i64, mtime_ns, p, f, o],
        );
    }

    pub fn get_photo_fp(&self, path_key: &str, size: u64, mtime_ns: i64) -> Option<CachedPhotoFp> {
        let conn = self.conn.lock().ok()?;
        let fp = conn
            .query_row(
                "SELECT width, height, phash, dhash, gray32, color16, sharpness_native, detail512, has_camera_exif, camera_model, date_taken, thumb_path
                 FROM photo_fp WHERE path_key = ?1 AND size = ?2 AND mtime_ns = ?3",
                params![path_key, size as i64, mtime_ns],
                |r| {
                    let g: Vec<u8> = r.get(4)?;
                    let c: Vec<u8> = r.get(5)?;
                    if g.len() != 1024 || c.len() != 768 {
                        return Ok(None);
                    }
                    let mut gray32 = [0u8; 1024];
                    gray32.copy_from_slice(&g);
                    let mut color16 = [0u8; 768];
                    color16.copy_from_slice(&c);
                    Ok(Some(CachedPhotoFp {
                        width: r.get::<_, i64>(0)? as u32,
                        height: r.get::<_, i64>(1)? as u32,
                        phash: r.get::<_, i64>(2)? as u64,
                        dhash: r.get::<_, i64>(3)? as u64,
                        gray32,
                        color16,
                        sharpness_native: r.get(6)?,
                        detail512: r.get(7)?,
                        has_camera_exif: r.get::<_, i64>(8)? != 0,
                        camera_model: r.get(9)?,
                        date_taken: r.get(10)?,
                        thumb_path: r.get(11)?,
                    }))
                },
            )
            .optional()
            .ok()??;
        // Verify thumbnail still exists if recorded
        let fp = fp?;
        if let Some(ref tp) = fp.thumb_path {
            if !Path::new(tp).exists() {
                return None;
            }
        }
        Some(fp)
    }

    pub fn upsert_photo_fp(&self, path_key: &str, size: u64, mtime_ns: i64, fp: &CachedPhotoFp) {
        let Ok(conn) = self.conn.lock() else { return };
        let _ = conn.execute(
            "INSERT INTO photo_fp (path_key, size, mtime_ns, width, height, phash, dhash, gray32, color16, sharpness_native, detail512, has_camera_exif, camera_model, date_taken, thumb_path)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
             ON CONFLICT(path_key) DO UPDATE SET
               size = excluded.size, mtime_ns = excluded.mtime_ns,
               width = excluded.width, height = excluded.height,
               phash = excluded.phash, dhash = excluded.dhash,
               gray32 = excluded.gray32, color16 = excluded.color16,
               sharpness_native = excluded.sharpness_native, detail512 = excluded.detail512,
               has_camera_exif = excluded.has_camera_exif, camera_model = excluded.camera_model,
               date_taken = excluded.date_taken, thumb_path = excluded.thumb_path",
            params![
                path_key,
                size as i64,
                mtime_ns,
                fp.width as i64,
                fp.height as i64,
                fp.phash as i64,
                fp.dhash as i64,
                fp.gray32.as_slice(),
                fp.color16.as_slice(),
                fp.sharpness_native,
                fp.detail512,
                if fp.has_camera_exif { 1i64 } else { 0i64 },
                fp.camera_model,
                fp.date_taken,
                fp.thumb_path,
            ],
        );
    }

    pub fn get_video_fp(&self, path_key: &str, size: u64, mtime_ns: i64) -> Option<CachedVideoFp> {
        let conn = self.conn.lock().ok()?;
        let fp = conn
            .query_row(
                "SELECT width, height, duration, fps, codec, bitrate, has_audio, creation_time, frame_phashes, frame_dhashes, frame_colors, thumb_path
                 FROM video_fp WHERE path_key = ?1 AND size = ?2 AND mtime_ns = ?3",
                params![path_key, size as i64, mtime_ns],
                |r| {
                    let ph_bytes: Vec<u8> = r.get(8)?;
                    let dh_bytes: Vec<u8> = r.get(9)?;
                    let col_bytes: Vec<u8> = r.get(10)?;
                    let frame_phashes = bytes_to_u64s(&ph_bytes);
                    let frame_dhashes = bytes_to_u64s(&dh_bytes);
                    let frame_colors = bytes_to_color_frames(&col_bytes);
                    if frame_phashes.is_empty()
                        || frame_phashes.len() != frame_dhashes.len()
                        || frame_phashes.len() != frame_colors.len()
                    {
                        return Ok(None);
                    }
                    Ok(Some(CachedVideoFp {
                        width: r.get::<_, i64>(0)? as u32,
                        height: r.get::<_, i64>(1)? as u32,
                        duration: r.get(2)?,
                        fps: r.get(3)?,
                        codec: r.get(4)?,
                        bitrate: r.get::<_, i64>(5)? as u64,
                        has_audio: r.get::<_, i64>(6)? != 0,
                        creation_time: r.get(7)?,
                        frame_phashes,
                        frame_dhashes,
                        frame_colors,
                        thumb_path: r.get(11)?,
                    }))
                },
            )
            .optional()
            .ok()??;
        let fp = fp?;
        if let Some(ref tp) = fp.thumb_path {
            if !Path::new(tp).exists() {
                return None;
            }
        }
        Some(fp)
    }

    pub fn upsert_video_fp(&self, path_key: &str, size: u64, mtime_ns: i64, fp: &CachedVideoFp) {
        let Ok(conn) = self.conn.lock() else { return };
        let ph_bytes = u64s_to_bytes(&fp.frame_phashes);
        let dh_bytes = u64s_to_bytes(&fp.frame_dhashes);
        let col_bytes = color_frames_to_bytes(&fp.frame_colors);
        let _ = conn.execute(
            "INSERT INTO video_fp (path_key, size, mtime_ns, width, height, duration, fps, codec, bitrate, has_audio, creation_time, frame_phashes, frame_dhashes, frame_colors, thumb_path)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
             ON CONFLICT(path_key) DO UPDATE SET
               size = excluded.size, mtime_ns = excluded.mtime_ns,
               width = excluded.width, height = excluded.height,
               duration = excluded.duration, fps = excluded.fps,
               codec = excluded.codec, bitrate = excluded.bitrate,
               has_audio = excluded.has_audio, creation_time = excluded.creation_time,
               frame_phashes = excluded.frame_phashes, frame_dhashes = excluded.frame_dhashes,
               frame_colors = excluded.frame_colors, thumb_path = excluded.thumb_path",
            params![
                path_key,
                size as i64,
                mtime_ns,
                fp.width as i64,
                fp.height as i64,
                fp.duration,
                fp.fps,
                fp.codec,
                fp.bitrate as i64,
                if fp.has_audio { 1i64 } else { 0i64 },
                fp.creation_time,
                ph_bytes,
                dh_bytes,
                col_bytes,
                fp.thumb_path,
            ],
        );
    }

    pub fn is_group_ignored(&self, signature: &str) -> bool {
        let Ok(conn) = self.conn.lock() else {
            return false;
        };
        conn.query_row(
            "SELECT 1 FROM ignored_groups WHERE signature = ?1",
            params![signature],
            |_| Ok(()),
        )
        .optional()
        .ok()
        .flatten()
        .is_some()
    }

    pub fn set_group_ignored(&self, signature: &str, label: &str, ignored: bool) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        if ignored {
            conn.execute(
                "INSERT INTO ignored_groups (signature, created_at, label) VALUES (?1, ?2, ?3)
                 ON CONFLICT(signature) DO UPDATE SET created_at = excluded.created_at, label = excluded.label",
                params![signature, Utc::now().to_rfc3339(), label],
            )
            .map_err(|e| e.to_string())?;
        } else {
            conn.execute("DELETE FROM ignored_groups WHERE signature = ?1", params![signature])
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn clear_ignored_groups(&self) -> Result<usize, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM ignored_groups", [])
            .map_err(|e| e.to_string())
    }

    pub fn save_cleanup_batch(&self, batch: &CleanupBatchRecord) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mode_str = match batch.mode {
            CleanupMode::RecycleBin => "recycleBin",
            CleanupMode::Quarantine => "quarantine",
        };
        let entries_json = serde_json::to_string(&batch.entries).map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO cleanup_history (batch_id, created_at, mode, quarantine_dir, item_count, failed_count, freed_bytes, restored, entries_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                batch.batch_id,
                batch.created_at,
                mode_str,
                batch.quarantine_dir,
                batch.item_count as i64,
                batch.failed_count as i64,
                batch.freed_bytes as i64,
                if batch.restored { 1i64 } else { 0i64 },
                entries_json
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_cleanup_batch(&self, batch_id: &str) -> Result<Option<CleanupBatchRecord>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT batch_id, created_at, mode, quarantine_dir, item_count, failed_count, freed_bytes, restored, entries_json
             FROM cleanup_history WHERE batch_id = ?1",
            params![batch_id],
            row_to_batch,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn list_cleanup_history(&self) -> Result<Vec<CleanupBatchRecord>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT batch_id, created_at, mode, quarantine_dir, item_count, failed_count, freed_bytes, restored, entries_json
                 FROM cleanup_history ORDER BY created_at DESC LIMIT 100",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], row_to_batch)
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn mark_batch_restored(&self, batch_id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE cleanup_history SET restored = 1 WHERE batch_id = ?1",
            params![batch_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn stats(&self) -> Result<CacheStats, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let hash_entries: i64 = conn
            .query_row("SELECT COUNT(*) FROM file_hashes", [], |r| r.get(0))
            .unwrap_or(0);
        let photo_entries: i64 = conn
            .query_row("SELECT COUNT(*) FROM photo_fp", [], |r| r.get(0))
            .unwrap_or(0);
        let video_entries: i64 = conn
            .query_row("SELECT COUNT(*) FROM video_fp", [], |r| r.get(0))
            .unwrap_or(0);
        let ignored_group_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM ignored_groups", [], |r| r.get(0))
            .unwrap_or(0);
        let db_size_bytes = fs::metadata(&self.db_path).map(|m| m.len()).unwrap_or(0);
        let (thumb_count, thumb_size_bytes) = dir_stats(&self.thumbs_dir);
        Ok(CacheStats {
            db_path: self.db_path.to_string_lossy().to_string(),
            db_size_bytes,
            thumb_count,
            thumb_size_bytes,
            hash_entries: hash_entries as usize,
            photo_entries: photo_entries as usize,
            video_entries: video_entries as usize,
            ignored_group_count: ignored_group_count as usize,
        })
    }

    pub fn clear_fingerprint_cache(&self) -> Result<(), String> {
        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.execute_batch(
                "DELETE FROM file_hashes; DELETE FROM photo_fp; DELETE FROM video_fp; VACUUM;",
            )
            .map_err(|e| e.to_string())?;
        }
        if self.thumbs_dir.exists() {
            if let Ok(rd) = fs::read_dir(&self.thumbs_dir) {
                for entry in rd.flatten() {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        Ok(())
    }

    pub fn thumb_path_for_key(&self, key: &str) -> PathBuf {
        let hash = blake3::hash(key.as_bytes());
        self.thumbs_dir.join(format!("{}.jpg", hash.to_hex()))
    }
}

pub fn default_app_data_dir() -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        PathBuf::from(local).join("ClearKeep")
    } else if let Some(home) = std::env::var_os("USERPROFILE") {
        PathBuf::from(home).join(".clearkeep")
    } else {
        PathBuf::from(".clearkeep")
    }
}

fn row_to_batch(r: &rusqlite::Row<'_>) -> rusqlite::Result<CleanupBatchRecord> {
    let mode_str: String = r.get(2)?;
    let mode = if mode_str == "quarantine" {
        CleanupMode::Quarantine
    } else {
        CleanupMode::RecycleBin
    };
    let entries_json: String = r.get(8)?;
    let entries: Vec<CleanupEntry> = serde_json::from_str(&entries_json).unwrap_or_default();
    Ok(CleanupBatchRecord {
        batch_id: r.get(0)?,
        created_at: r.get(1)?,
        mode,
        quarantine_dir: r.get(3)?,
        item_count: r.get::<_, i64>(4)? as usize,
        failed_count: r.get::<_, i64>(5)? as usize,
        freed_bytes: r.get::<_, i64>(6)? as u64,
        restored: r.get::<_, i64>(7)? != 0,
        entries,
    })
}

fn vec_to_32(v: Vec<u8>) -> Option<[u8; 32]> {
    if v.len() == 32 {
        let mut arr = [0u8; 32];
        arr.copy_from_slice(&v);
        Some(arr)
    } else {
        None
    }
}

fn u64s_to_bytes(vals: &[u64]) -> Vec<u8> {
    let mut out = Vec::with_capacity(vals.len() * 8);
    for &v in vals {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

fn bytes_to_u64s(bytes: &[u8]) -> Vec<u64> {
    if bytes.len() % 8 != 0 {
        return Vec::new();
    }
    bytes
        .chunks_exact(8)
        .map(|c| u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]))
        .collect()
}

fn color_frames_to_bytes(frames: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::with_capacity(frames.len() * 768);
    for f in frames {
        out.extend_from_slice(f);
    }
    out
}

fn bytes_to_color_frames(bytes: &[u8]) -> Vec<Vec<u8>> {
    if bytes.len() % 768 != 0 {
        return Vec::new();
    }
    bytes.chunks_exact(768).map(|c| c.to_vec()).collect()
}

fn dir_stats(dir: &Path) -> (usize, u64) {
    let mut count = 0usize;
    let mut bytes = 0u64;
    if let Ok(rd) = fs::read_dir(dir) {
        for entry in rd.flatten() {
            if let Ok(meta) = entry.metadata() {
                if meta.is_file() {
                    count += 1;
                    bytes += meta.len();
                }
            }
        }
    }
    (count, bytes)
}
