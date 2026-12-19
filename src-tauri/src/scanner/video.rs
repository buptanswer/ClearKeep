use crate::cache::{CacheDb, CachedVideoFp};
use crate::models::FfmpegStatus;
use crate::scanner::photo::{compute_dhash, compute_phash_from_gray32};
use crate::scanner::walker::DiscoveredFile;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, GrayImage, RgbImage};
use serde::Deserialize;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const FRAME_W: u32 = 160;
const FRAME_H: u32 = 120;
const FRAME_BYTES: usize = (FRAME_W * FRAME_H * 3) as usize;

#[derive(Debug, Clone)]
pub struct VideoFingerprint {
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

impl From<CachedVideoFp> for VideoFingerprint {
    fn from(c: CachedVideoFp) -> Self {
        Self {
            width: c.width,
            height: c.height,
            duration: c.duration,
            fps: c.fps,
            codec: c.codec,
            bitrate: c.bitrate,
            has_audio: c.has_audio,
            creation_time: c.creation_time,
            frame_phashes: c.frame_phashes,
            frame_dhashes: c.frame_dhashes,
            frame_colors: c.frame_colors,
            thumb_path: c.thumb_path,
        }
    }
}

impl VideoFingerprint {
    pub fn to_cached(&self) -> CachedVideoFp {
        CachedVideoFp {
            width: self.width,
            height: self.height,
            duration: self.duration,
            fps: self.fps,
            codec: self.codec.clone(),
            bitrate: self.bitrate,
            has_audio: self.has_audio,
            creation_time: self.creation_time.clone(),
            frame_phashes: self.frame_phashes.clone(),
            frame_dhashes: self.frame_dhashes.clone(),
            frame_colors: self.frame_colors.clone(),
            thumb_path: self.thumb_path.clone(),
        }
    }
}

pub fn discover_ffmpeg(custom_path: Option<&str>) -> FfmpegStatus {
    let mut candidates: Vec<PathBuf> = Vec::new();

    if let Some(custom) = custom_path.map(str::trim).filter(|s| !s.is_empty()) {
        let p = PathBuf::from(custom);
        if p.is_dir() {
            candidates.push(p);
        } else if let Some(parent) = p.parent() {
            candidates.push(parent.to_path_buf());
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.to_path_buf());
            candidates.push(dir.join("ffmpeg"));
        }
    }

    // Check PATH directly
    if let (Some(ff), Some(fp)) = (find_in_path("ffmpeg.exe"), find_in_path("ffprobe.exe")) {
        let version = probe_version(&ff);
        return FfmpegStatus {
            available: true,
            ffmpeg_path: Some(ff.to_string_lossy().to_string()),
            ffprobe_path: Some(fp.to_string_lossy().to_string()),
            version,
        };
    }

    // Common Windows install locations (e.g., C:\ffmpeg*\bin)
    if let Ok(rd) = fs::read_dir(r"C:\") {
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if name.starts_with("ffmpeg") {
                candidates.push(entry.path().join("bin"));
                candidates.push(entry.path());
            }
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let winget_pkgs = PathBuf::from(local).join(r"Microsoft\WinGet\Packages");
        if let Ok(rd) = fs::read_dir(winget_pkgs) {
            for entry in rd.flatten() {
                if entry.file_name().to_string_lossy().to_lowercase().contains("ffmpeg") {
                    candidates.push(entry.path());
                    if let Ok(sub) = fs::read_dir(entry.path()) {
                        for s in sub.flatten() {
                            candidates.push(s.path().join("bin"));
                        }
                    }
                }
            }
        }
    }

    for dir in candidates {
        let ff = dir.join("ffmpeg.exe");
        let fp = dir.join("ffprobe.exe");
        if ff.is_file() && fp.is_file() {
            let version = probe_version(&ff);
            return FfmpegStatus {
                available: true,
                ffmpeg_path: Some(ff.to_string_lossy().to_string()),
                ffprobe_path: Some(fp.to_string_lossy().to_string()),
                version,
            };
        }
    }

    FfmpegStatus::default()
}

fn find_in_path(exe_name: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&paths) {
        let candidate = dir.join(exe_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn probe_version(ffmpeg: &Path) -> Option<String> {
    let mut cmd = Command::new(ffmpeg);
    cmd.arg("-version");
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd.output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines().next().map(|l| l.trim().to_string())
}

#[derive(Debug, Deserialize)]
struct FfprobeOutput {
    #[serde(default)]
    streams: Vec<FfprobeStream>,
    format: Option<FfprobeFormat>,
}

#[derive(Debug, Deserialize)]
struct FfprobeStream {
    codec_type: Option<String>,
    codec_name: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    r_frame_rate: Option<String>,
    avg_frame_rate: Option<String>,
    bit_rate: Option<String>,
    duration: Option<String>,
    #[serde(default)]
    tags: Option<std::collections::HashMap<String, String>>,
    #[serde(default)]
    side_data_list: Vec<FfprobeSideData>,
}

#[derive(Debug, Deserialize)]
struct FfprobeSideData {
    rotation: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct FfprobeFormat {
    duration: Option<String>,
    bit_rate: Option<String>,
    #[serde(default)]
    tags: Option<std::collections::HashMap<String, String>>,
}

struct ProbedVideoMeta {
    width: u32,
    height: u32,
    duration: f64,
    fps: f64,
    codec: String,
    bitrate: u64,
    has_audio: bool,
    creation_time: Option<String>,
}

fn probe_video(ffprobe: &Path, path: &Path, file_size: u64) -> Option<ProbedVideoMeta> {
    let mut cmd = Command::new(ffprobe);
    cmd.args(["-v", "quiet", "-print_format", "json", "-show_format", "-show_streams"])
        .arg(path);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let parsed: FfprobeOutput = serde_json::from_slice(&out.stdout).ok()?;

    let video_stream = parsed
        .streams
        .iter()
        .find(|s| s.codec_type.as_deref() == Some("video"))?;
    let has_audio = parsed
        .streams
        .iter()
        .any(|s| s.codec_type.as_deref() == Some("audio"));

    let mut width = video_stream.width.unwrap_or(0);
    let mut height = video_stream.height.unwrap_or(0);
    if width == 0 || height == 0 {
        return None;
    }

    // Apply display rotation tag / side_data so portrait phone videos match rotated exports
    let mut rotation_deg: i32 = 0;
    for sd in &video_stream.side_data_list {
        if let Some(r) = sd.rotation {
            rotation_deg = r.round() as i32;
            break;
        }
    }
    if rotation_deg == 0 {
        if let Some(tags) = &video_stream.tags {
            if let Some(rot) = tags.get("rotate") {
                rotation_deg = rot.trim().parse::<i32>().unwrap_or(0);
            }
        }
    }
    if rotation_deg.abs() % 180 == 90 {
        std::mem::swap(&mut width, &mut height);
    }

    let duration = parsed
        .format
        .as_ref()
        .and_then(|f| f.duration.as_deref())
        .or(video_stream.duration.as_deref())
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|d| d.is_finite() && *d > 0.0)
        .unwrap_or(0.0);

    let fps = video_stream
        .avg_frame_rate
        .as_deref()
        .and_then(parse_ratio)
        .filter(|f| *f > 0.1 && *f < 480.0)
        .or_else(|| {
            video_stream
                .r_frame_rate
                .as_deref()
                .and_then(parse_ratio)
                .filter(|f| *f > 0.1 && *f < 480.0)
        })
        .unwrap_or(0.0);

    let bitrate = video_stream
        .bit_rate
        .as_deref()
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|b| *b > 0)
        .or_else(|| {
            parsed
                .format
                .as_ref()
                .and_then(|f| f.bit_rate.as_deref())
                .and_then(|s| s.parse::<u64>().ok())
                .filter(|b| *b > 0)
        })
        .unwrap_or_else(|| {
            if duration > 0.1 {
                ((file_size as f64 * 8.0) / duration) as u64
            } else {
                0
            }
        });

    let codec = video_stream
        .codec_name
        .clone()
        .unwrap_or_else(|| "unknown".to_string());

    let creation_time = parsed
        .format
        .as_ref()
        .and_then(|f| f.tags.as_ref())
        .and_then(|t| t.get("creation_time"))
        .or_else(|| {
            video_stream
                .tags
                .as_ref()
                .and_then(|t| t.get("creation_time"))
        })
        .cloned();

    Some(ProbedVideoMeta {
        width,
        height,
        duration,
        fps,
        codec,
        bitrate,
        has_audio,
        creation_time,
    })
}

fn parse_ratio(s: &str) -> Option<f64> {
    if let Some((num, den)) = s.split_once('/') {
        let n = num.trim().parse::<f64>().ok()?;
        let d = den.trim().parse::<f64>().ok()?;
        if d > 0.0 {
            Some(n / d)
        } else {
            None
        }
    } else {
        s.trim().parse::<f64>().ok()
    }
}

pub fn compute_video_fingerprint(
    file: &DiscoveredFile,
    cache: &CacheDb,
    ffmpeg: &Path,
    ffprobe: &Path,
) -> Option<VideoFingerprint> {
    if let Some(cached) = cache.get_video_fp(&file.path_key, file.size, file.mtime_ns) {
        return Some(cached.into());
    }

    let meta = probe_video(ffprobe, &file.path, file.size)?;
    let ratios: &[f64] = if meta.duration < 1.2 {
        &[0.15, 0.50, 0.85]
    } else {
        &[0.12, 0.30, 0.50, 0.70, 0.88]
    };

    let mut frames_rgb: Vec<RgbImage> = Vec::with_capacity(ratios.len());
    for &r in ratios {
        let max_t = (meta.duration - 0.15).max(0.0);
        let t = (meta.duration * r).clamp(0.0, max_t);
        if let Some(frame) = extract_frame(ffmpeg, &file.path, t) {
            frames_rgb.push(frame);
        }
    }

    // Fallback single-pass extraction for quirky containers where input-seek misses keyframes
    if frames_rgb.len() < 3 && meta.duration > 0.2 {
        frames_rgb = extract_frames_single_pass(ffmpeg, &file.path, meta.duration, 5);
    }
    if frames_rgb.is_empty() {
        return None;
    }

    let mut frame_phashes = Vec::with_capacity(frames_rgb.len());
    let mut frame_dhashes = Vec::with_capacity(frames_rgb.len());
    let mut frame_colors = Vec::with_capacity(frames_rgb.len());

    for frame in &frames_rgb {
        let dyn_img = DynamicImage::ImageRgb8(frame.clone());
        let gray: GrayImage = dyn_img.to_luma8();
        let gray32_img = image::imageops::resize(&gray, 32, 32, FilterType::Triangle);
        let mut gray32 = [0u8; 1024];
        gray32.copy_from_slice(gray32_img.as_raw());
        frame_phashes.push(compute_phash_from_gray32(&gray32));
        frame_dhashes.push(compute_dhash(&gray));

        let color16_img = image::imageops::resize(frame, 16, 16, FilterType::Triangle);
        frame_colors.push(color16_img.into_raw());
    }

    // Stitch horizontal filmstrip JPEG (e.g., 800x120 for 5 frames)
    let thumb_key = format!("video:{}:{}:{}", file.path_key, file.size, file.mtime_ns);
    let thumb_file = cache.thumb_path_for_key(&thumb_key);
    let thumb_path = if save_filmstrip(&frames_rgb, &thumb_file).is_ok() {
        Some(thumb_file.to_string_lossy().to_string())
    } else {
        None
    };

    let fp = VideoFingerprint {
        width: meta.width,
        height: meta.height,
        duration: meta.duration,
        fps: meta.fps,
        codec: meta.codec,
        bitrate: meta.bitrate,
        has_audio: meta.has_audio,
        creation_time: meta.creation_time,
        frame_phashes,
        frame_dhashes,
        frame_colors,
        thumb_path,
    };
    cache.upsert_video_fp(&file.path_key, file.size, file.mtime_ns, &fp.to_cached());
    Some(fp)
}

fn extract_frame(ffmpeg: &Path, path: &Path, timestamp_secs: f64) -> Option<RgbImage> {
    let ts = format!("{:.3}", timestamp_secs);
    let vf = format!("scale={}:{}:flags=bilinear", FRAME_W, FRAME_H);
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-v", "error", "-ss", &ts, "-i"])
        .arg(path)
        .args([
            "-frames:v",
            "1",
            "-vf",
            &vf,
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "pipe:1",
        ]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let out = cmd.output().ok()?;
    if !out.status.success() || out.stdout.len() < FRAME_BYTES {
        return None;
    }
    RgbImage::from_raw(FRAME_W, FRAME_H, out.stdout[..FRAME_BYTES].to_vec())
}

fn extract_frames_single_pass(ffmpeg: &Path, path: &Path, duration: f64, target: usize) -> Vec<RgbImage> {
    let fps_val = (target as f64 / duration.max(0.5)).max(0.05);
    let vf = format!(
        "fps={:.4},scale={}:{}:flags=bilinear",
        fps_val, FRAME_W, FRAME_H
    );
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-v", "error", "-i"])
        .arg(path)
        .args([
            "-frames:v",
            &target.to_string(),
            "-vf",
            &vf,
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "pipe:1",
        ]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let Ok(out) = cmd.output() else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let mut frames = Vec::new();
    for chunk in out.stdout.chunks_exact(FRAME_BYTES) {
        if let Some(img) = RgbImage::from_raw(FRAME_W, FRAME_H, chunk.to_vec()) {
            frames.push(img);
        }
        if frames.len() >= target {
            break;
        }
    }
    frames
}

fn save_filmstrip(frames: &[RgbImage], dest: &Path) -> Result<(), String> {
    if frames.is_empty() {
        return Err("无视频帧".to_string());
    }
    let count = frames.len() as u32;
    let mut strip = RgbImage::new(FRAME_W * count, FRAME_H);
    for (i, frame) in frames.iter().enumerate() {
        image::imageops::overlay(&mut strip, frame, (i as u32 * FRAME_W) as i64, 0);
    }
    if let Some(parent) = dest.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut out = File::create(dest).map_err(|e| e.to_string())?;
    let mut encoder = JpegEncoder::new_with_quality(&mut out, 82);
    encoder
        .encode_image(&DynamicImage::ImageRgb8(strip))
        .map_err(|e| e.to_string())
}
