use crate::cache::{CacheDb, CachedPhotoFp};
use crate::scanner::walker::DiscoveredFile;
use exif::{In, Reader, Tag};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, GrayImage, ImageReader, RgbImage};
use std::f64::consts::PI;
use std::fs::{self, File};
use std::io::BufReader;
use std::path::Path;
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Default)]
pub struct ExifInfo {
    pub orientation: u32,
    pub has_camera_exif: bool,
    pub camera_model: Option<String>,
    pub date_taken: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PhotoFingerprint {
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

impl From<CachedPhotoFp> for PhotoFingerprint {
    fn from(c: CachedPhotoFp) -> Self {
        Self {
            width: c.width,
            height: c.height,
            phash: c.phash,
            dhash: c.dhash,
            gray32: c.gray32,
            color16: c.color16,
            sharpness_native: c.sharpness_native,
            detail512: c.detail512,
            has_camera_exif: c.has_camera_exif,
            camera_model: c.camera_model,
            date_taken: c.date_taken,
            thumb_path: c.thumb_path,
        }
    }
}

impl PhotoFingerprint {
    pub fn to_cached(&self) -> CachedPhotoFp {
        CachedPhotoFp {
            width: self.width,
            height: self.height,
            phash: self.phash,
            dhash: self.dhash,
            gray32: self.gray32,
            color16: self.color16,
            sharpness_native: self.sharpness_native,
            detail512: self.detail512,
            has_camera_exif: self.has_camera_exif,
            camera_model: self.camera_model.clone(),
            date_taken: self.date_taken.clone(),
            thumb_path: self.thumb_path.clone(),
        }
    }
}

pub fn is_ffmpeg_only_photo_ext(ext: &str) -> bool {
    matches!(ext, "heic" | "heif" | "avif")
}

pub fn read_exif_info(path: &Path) -> ExifInfo {
    let mut info = ExifInfo {
        orientation: 1,
        ..Default::default()
    };
    let Ok(file) = File::open(path) else {
        return info;
    };
    let mut reader = BufReader::new(file);
    let Ok(exif) = Reader::new().read_from_container(&mut reader) else {
        return info;
    };

    if let Some(field) = exif.get_field(Tag::Orientation, In::PRIMARY) {
        if let Some(val) = field.value.get_uint(0) {
            info.orientation = val;
        }
    }

    let make = exif
        .get_field(Tag::Make, In::PRIMARY)
        .map(|f| clean_exif_str(&f.display_value().to_string()))
        .filter(|s| !s.is_empty());
    let model = exif
        .get_field(Tag::Model, In::PRIMARY)
        .map(|f| clean_exif_str(&f.display_value().to_string()))
        .filter(|s| !s.is_empty());

    let date_taken = exif
        .get_field(Tag::DateTimeOriginal, In::PRIMARY)
        .or_else(|| exif.get_field(Tag::DateTime, In::PRIMARY))
        .map(|f| clean_exif_str(&f.display_value().to_string()))
        .filter(|s| !s.is_empty());

    let has_exposure = exif.get_field(Tag::ExposureTime, In::PRIMARY).is_some()
        || exif.get_field(Tag::FNumber, In::PRIMARY).is_some()
        || exif.get_field(Tag::FocalLength, In::PRIMARY).is_some()
        || exif
            .get_field(Tag::PhotographicSensitivity, In::PRIMARY)
            .is_some();
    let has_gps = exif.get_field(Tag::GPSLatitude, In::PRIMARY).is_some();

    info.has_camera_exif = make.is_some() || model.is_some() || has_exposure || has_gps;
    info.camera_model = match (make, model) {
        (Some(mk), Some(md)) => {
            if md.to_lowercase().starts_with(&mk.to_lowercase()) {
                Some(md)
            } else {
                Some(format!("{} {}", mk, md))
            }
        }
        (None, Some(md)) => Some(md),
        (Some(mk), None) => Some(mk),
        (None, None) => None,
    };
    info.date_taken = date_taken;
    info
}

fn clean_exif_str(s: &str) -> String {
    s.trim().trim_matches('"').trim().to_string()
}

pub fn apply_exif_orientation(img: DynamicImage, orientation: u32) -> DynamicImage {
    match orientation {
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        6 => img.rotate90(),
        7 => img.rotate270().fliph(),
        8 => img.rotate270(),
        _ => img,
    }
}

/// Loads an image in canonical display orientation.
/// `image` crate does NOT auto-rotate, so we apply EXIF orientation.
/// FFmpeg DOES auto-rotate by default, so we do NOT double-rotate FFmpeg output.
pub fn decode_oriented_image(path: &Path, ext: &str, ffmpeg_path: Option<&Path>) -> Result<(DynamicImage, ExifInfo), String> {
    let exif_info = read_exif_info(path);

    if !is_ffmpeg_only_photo_ext(ext) {
        if let Ok(reader) = ImageReader::open(path) {
            if let Ok(guessed) = reader.with_guessed_format() {
                if let Ok(img) = guessed.decode() {
                    let oriented = apply_exif_orientation(img, exif_info.orientation);
                    return Ok((oriented, exif_info));
                }
            }
        }
    }

    if let Some(ffmpeg) = ffmpeg_path {
        let img = decode_via_ffmpeg(ffmpeg, path)?;
        return Ok((img, exif_info));
    }

    Err(format!("无法解码图片格式: {}", path.display()))
}

fn decode_via_ffmpeg(ffmpeg: &Path, path: &Path) -> Result<DynamicImage, String> {
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-v", "error", "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-f", "image2pipe", "-vcodec", "png", "pipe:1"]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd
        .output()
        .map_err(|e| format!("调用 FFmpeg 解码图片失败: {e}"))?;
    if !output.status.success() || output.stdout.is_empty() {
        return Err(format!(
            "FFmpeg 解码失败: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    image::load_from_memory_with_format(&output.stdout, image::ImageFormat::Png)
        .map_err(|e| format!("解析 FFmpeg PNG 输出失败: {e}"))
}

pub fn compute_photo_fingerprint(
    file: &DiscoveredFile,
    cache: &CacheDb,
    ffmpeg_path: Option<&Path>,
) -> Option<PhotoFingerprint> {
    if let Some(cached) = cache.get_photo_fp(&file.path_key, file.size, file.mtime_ns) {
        return Some(cached.into());
    }

    let (img, exif_info) = decode_oriented_image(&file.path, &file.extension, ffmpeg_path).ok()?;
    let width = img.width();
    let height = img.height();
    if width == 0 || height == 0 {
        return None;
    }

    let gray_full = img.to_luma8();
    let sharpness_native = compute_laplacian_variance_crop(&gray_full);
    let detail512 = compute_detail_energy_512(&gray_full);

    let gray32_img = image::imageops::resize(&gray_full, 32, 32, FilterType::Triangle);
    let mut gray32 = [0u8; 1024];
    gray32.copy_from_slice(gray32_img.as_raw());

    let phash = compute_phash_from_gray32(&gray32);
    let dhash = compute_dhash(&gray_full);

    let rgb_full = img.to_rgb8();
    let color16_img = image::imageops::resize(&rgb_full, 16, 16, FilterType::Triangle);
    let mut color16 = [0u8; 768];
    color16.copy_from_slice(color16_img.as_raw());

    // Generate cached 320px thumbnail JPEG
    let thumb_key = format!("photo:{}:{}:{}", file.path_key, file.size, file.mtime_ns);
    let thumb_file = cache.thumb_path_for_key(&thumb_key);
    let thumb_path = if save_jpeg_thumbnail(&img, 320, 82, &thumb_file).is_ok() {
        Some(thumb_file.to_string_lossy().to_string())
    } else {
        None
    };

    let fp = PhotoFingerprint {
        width,
        height,
        phash,
        dhash,
        gray32,
        color16,
        sharpness_native,
        detail512,
        has_camera_exif: exif_info.has_camera_exif,
        camera_model: exif_info.camera_model,
        date_taken: exif_info.date_taken,
        thumb_path,
    };
    cache.upsert_photo_fp(&file.path_key, file.size, file.mtime_ns, &fp.to_cached());
    Some(fp)
}

pub fn save_jpeg_thumbnail(img: &DynamicImage, max_dim: u32, quality: u8, dest: &Path) -> Result<(), String> {
    let resized = if img.width() > max_dim || img.height() > max_dim {
        img.resize(max_dim, max_dim, FilterType::Triangle)
    } else {
        img.clone()
    };
    let rgb: RgbImage = resized.to_rgb8();
    if let Some(parent) = dest.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut out = File::create(dest).map_err(|e| e.to_string())?;
    let mut encoder = JpegEncoder::new_with_quality(&mut out, quality);
    encoder
        .encode_image(&DynamicImage::ImageRgb8(rgb))
        .map_err(|e| e.to_string())
}

/// 64-bit separable 2D DCT pHash computed from a 32x32 grayscale buffer.
/// Bit 0 (DC component) is always 0; bits 1..63 compare AC coefficients to median.
pub fn compute_phash_from_gray32(gray32: &[u8; 1024]) -> u64 {
    let mut rows = [[0.0f64; 8]; 32];
    for y in 0..32 {
        let row_base = y * 32;
        for u in 0..8 {
            let mut sum = 0.0;
            for x in 0..32 {
                let p = gray32[row_base + x] as f64;
                sum += p * dct_cos(x, u);
            }
            rows[y][u] = sum;
        }
    }

    let mut coeffs = [0.0f64; 64];
    for v in 0..8 {
        for u in 0..8 {
            let mut sum = 0.0;
            for y in 0..32 {
                sum += rows[y][u] * dct_cos(y, v);
            }
            coeffs[v * 8 + u] = sum;
        }
    }

    let mut ac: Vec<f64> = coeffs[1..].to_vec();
    ac.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median = ac[ac.len() / 2];

    let mut hash = 0u64;
    for i in 1..64 {
        if coeffs[i] > median {
            hash |= 1u64 << i;
        }
    }
    hash
}

fn dct_cos(n: usize, k: usize) -> f64 {
    // 32-point DCT basis cosine
    (((2 * n + 1) * k) as f64 * PI / 64.0).cos()
}

/// 64-bit horizontal difference hash (dHash) on a 9x8 grayscale resize.
pub fn compute_dhash(gray: &GrayImage) -> u64 {
    let small = image::imageops::resize(gray, 9, 8, FilterType::Triangle);
    let mut hash = 0u64;
    let mut bit = 0;
    for y in 0..8 {
        for x in 0..8 {
            if small.get_pixel(x, y)[0] > small.get_pixel(x + 1, y)[0] {
                hash |= 1u64 << bit;
            }
            bit += 1;
        }
    }
    hash
}

/// 16-block (4x4 grid of 8x8 blocks) SSIM on two 32x32 grayscale buffers.
pub fn compute_block_ssim(a: &[u8; 1024], b: &[u8; 1024]) -> f64 {
    const C1: f64 = 6.5025; // (0.01 * 255)^2
    const C2: f64 = 58.5225; // (0.03 * 255)^2
    let mut ssim_sum = 0.0;
    for by in 0..4 {
        for bx in 0..4 {
            let mut sum_a = 0.0;
            let mut sum_b = 0.0;
            for dy in 0..8 {
                let row = (by * 8 + dy) * 32 + bx * 8;
                for dx in 0..8 {
                    sum_a += a[row + dx] as f64;
                    sum_b += b[row + dx] as f64;
                }
            }
            let mu_a = sum_a / 64.0;
            let mu_b = sum_b / 64.0;
            let mut var_a = 0.0;
            let mut var_b = 0.0;
            let mut cov = 0.0;
            for dy in 0..8 {
                let row = (by * 8 + dy) * 32 + bx * 8;
                for dx in 0..8 {
                    let da = a[row + dx] as f64 - mu_a;
                    let db = b[row + dx] as f64 - mu_b;
                    var_a += da * da;
                    var_b += db * db;
                    cov += da * db;
                }
            }
            var_a /= 63.0;
            var_b /= 63.0;
            cov /= 63.0;
            let num = (2.0 * mu_a * mu_b + C1) * (2.0 * cov + C2);
            let den = (mu_a * mu_a + mu_b * mu_b + C1) * (var_a + var_b + C2);
            ssim_sum += num / den.max(1e-9);
        }
    }
    ssim_sum / 16.0
}

pub fn compute_color_mad(a: &[u8], b: &[u8]) -> f64 {
    let n = a.len().min(b.len());
    if n == 0 {
        return 255.0;
    }
    let mut sum = 0u64;
    for i in 0..n {
        sum += a[i].abs_diff(b[i]) as u64;
    }
    sum as f64 / n as f64
}

/// Variance of 3x3 Laplacian on up to a 1024x1024 center crop at native 1:1 spacing.
/// Low values on high-res images reveal blurry fake upscales.
pub fn compute_laplacian_variance_crop(gray: &GrayImage) -> f64 {
    let (w, h) = gray.dimensions();
    if w < 3 || h < 3 {
        return 0.0;
    }
    let cw = w.min(1024);
    let ch = h.min(1024);
    let x0 = (w - cw) / 2;
    let y0 = (h - ch) / 2;
    let raw = gray.as_raw();
    let stride = w as usize;

    let mut count = 0u64;
    let mut sum = 0.0f64;
    let mut sum_sq = 0.0f64;

    // Sample every pixel (or stride 2 for large crops to stay blazingly fast)
    let step = if cw * ch > 512 * 512 { 2 } else { 1 };
    let mut y = y0 + 1;
    while y < y0 + ch - 1 {
        let mut x = x0 + 1;
        while x < x0 + cw - 1 {
            let idx = y as usize * stride + x as usize;
            let c = raw[idx] as f64;
            let l = raw[idx - 1] as f64;
            let r = raw[idx + 1] as f64;
            let u = raw[idx - stride] as f64;
            let d = raw[idx + stride] as f64;
            let lap = l + r + u + d - 4.0 * c;
            sum += lap;
            sum_sq += lap * lap;
            count += 1;
            x += step;
        }
        y += step;
    }
    if count == 0 {
        return 0.0;
    }
    let mean = sum / count as f64;
    (sum_sq / count as f64 - mean * mean).max(0.0)
}

/// Mean Sobel gradient energy normalized onto a 512px max-edge luminance image.
/// Fairly compares sharpness/detail across different compression levels and minor size differences.
pub fn compute_detail_energy_512(gray: &GrayImage) -> f64 {
    let (w, h) = gray.dimensions();
    if w < 3 || h < 3 {
        return 0.0;
    }
    let resized = if w.max(h) > 512 {
        let scale = 512.0 / w.max(h) as f64;
        let nw = (w as f64 * scale).round().max(3.0) as u32;
        let nh = (h as f64 * scale).round().max(3.0) as u32;
        image::imageops::resize(gray, nw, nh, FilterType::Triangle)
    } else {
        gray.clone()
    };
    let (rw, rh) = resized.dimensions();
    let raw = resized.as_raw();
    let stride = rw as usize;
    let mut sum = 0.0f64;
    let mut count = 0u64;
    for y in 1..(rh - 1) as usize {
        for x in 1..(rw - 1) as usize {
            let p00 = raw[(y - 1) * stride + x - 1] as f64;
            let p01 = raw[(y - 1) * stride + x] as f64;
            let p02 = raw[(y - 1) * stride + x + 1] as f64;
            let p10 = raw[y * stride + x - 1] as f64;
            let p12 = raw[y * stride + x + 1] as f64;
            let p20 = raw[(y + 1) * stride + x - 1] as f64;
            let p21 = raw[(y + 1) * stride + x] as f64;
            let p22 = raw[(y + 1) * stride + x + 1] as f64;
            let gx = -p00 + p02 - 2.0 * p10 + 2.0 * p12 - p20 + p22;
            let gy = -p00 - 2.0 * p01 - p02 + p20 + 2.0 * p21 + p22;
            sum += (gx * gx + gy * gy).sqrt();
            count += 1;
        }
    }
    if count == 0 {
        0.0
    } else {
        sum / count as f64
    }
}
