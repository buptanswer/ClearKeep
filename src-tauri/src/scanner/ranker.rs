use crate::scanner::photo::PhotoFingerprint;
use crate::scanner::video::VideoFingerprint;
use crate::scanner::walker::DiscoveredFile;
use std::cmp::Ordering;

/// Penalizes obvious messenger-exported or Windows duplicate filenames.
pub fn filename_cleanliness_penalty(name: &str) -> i32 {
    let lower = name.to_lowercase();
    let mut penalty = 0i32;

    if lower.starts_with("mmexport")
        || lower.starts_with("wx_camera")
        || lower.contains("micromsg")
        || lower.contains("wechat")
        || lower.contains("qq_pic")
        || lower.contains("compressed")
        || lower.contains("thumb")
        || lower.contains("preview")
    {
        penalty += 30;
    }
    if lower.contains(" - copy") || lower.contains(" - 副本") || lower.contains("副本") {
        penalty += 20;
    }
    // Trailing (1), (2), _1, etc.
    if has_copy_suffix(&lower) {
        penalty += 15;
    }
    penalty
}

fn has_copy_suffix(lower: &str) -> bool {
    let stem = lower
        .rsplit_once('.')
        .map(|(s, _)| s)
        .unwrap_or(lower)
        .trim();
    if let Some(pos) = stem.rfind('(') {
        if stem.ends_with(')') && pos + 1 < stem.len() - 1 {
            let inside = &stem[pos + 1..stem.len() - 1];
            if inside.chars().all(|c| c.is_ascii_digit()) {
                return true;
            }
        }
    }
    false
}

fn photo_codec_efficiency(ext: &str) -> f64 {
    match ext {
        "avif" | "heic" | "heif" => 1.60,
        "webp" => 1.35,
        "png" | "bmp" | "tif" | "tiff" => 1.0,
        "jpg" | "jpeg" => 1.0,
        _ => 1.0,
    }
}

fn video_codec_efficiency(codec: &str) -> f64 {
    let c = codec.to_lowercase();
    if c.contains("av1") {
        1.50
    } else if c.contains("hevc") || c.contains("h265") || c.contains("265") || c.contains("vp9") {
        1.35
    } else if c.contains("h264") || c.contains("avc") || c.contains("264") {
        1.0
    } else {
        0.75
    }
}

fn format_stability_rank(ext: &str) -> i32 {
    match ext {
        "png" | "heic" | "heif" | "jpg" | "jpeg" | "tif" | "tiff" => 3,
        "webp" | "avif" => 2,
        _ => 1,
    }
}

pub fn photo_quality_score(file: &DiscoveredFile, fp: &PhotoFingerprint) -> f64 {
    let pixels = (fp.width as f64) * (fp.height as f64);
    let bpp = (file.size as f64 * 8.0) / pixels.max(1.0);
    let eff_bpp = (bpp * photo_codec_efficiency(&file.extension)).clamp(0.05, 8.0);
    let exif_bonus = if fp.has_camera_exif { 1.08 } else { 1.0 };
    let clean_bonus = 1.0 - (filename_cleanliness_penalty(&file.file_name) as f64 * 0.001);
    pixels.sqrt() * 10.0 * exif_bonus * clean_bonus + fp.detail512 * 8.0 + eff_bpp * 20.0
}

pub fn compare_photos(
    fa: &DiscoveredFile,
    a: &PhotoFingerprint,
    fb: &DiscoveredFile,
    b: &PhotoFingerprint,
) -> Ordering {
    let px_a = a.width as f64 * a.height as f64;
    let px_b = b.width as f64 * b.height as f64;
    let ratio = px_a / px_b.max(1.0);

    // 1. Resolution check (>12% pixel difference wins unless blurry fake upscale)
    if ratio > 1.12 {
        let a_is_blurry_upscale = a.sharpness_native < 8.0 && a.detail512 < b.detail512 * 0.85;
        if !a_is_blurry_upscale {
            return Ordering::Greater;
        }
    } else if ratio < 1.0 / 1.12 {
        let b_is_blurry_upscale = b.sharpness_native < 8.0 && b.detail512 < a.detail512 * 0.85;
        if !b_is_blurry_upscale {
            return Ordering::Less;
        }
    }

    // 2. Comparable resolution: camera EXIF provenance vs stripped re-encoded PNG bloat
    let a_lossless = matches!(fa.extension.as_str(), "png" | "bmp" | "tif" | "tiff");
    let b_lossless = matches!(fb.extension.as_str(), "png" | "bmp" | "tif" | "tiff");
    if a.has_camera_exif && !b.has_camera_exif && b_lossless && !a_lossless {
        return Ordering::Greater;
    }
    if b.has_camera_exif && !a.has_camera_exif && a_lossless && !b_lossless {
        return Ordering::Less;
    }

    // Compare detail energy & codec-adjusted bitrate density
    let detail_diff = a.detail512 - b.detail512;
    let max_detail = a.detail512.max(b.detail512).max(1.0);
    if detail_diff.abs() / max_detail > 0.08 {
        return if detail_diff > 0.0 {
            Ordering::Greater
        } else {
            Ordering::Less
        };
    }

    // For genuine non-camera screenshots, prefer lossless PNG
    if !a.has_camera_exif && !b.has_camera_exif && a_lossless != b_lossless {
        return if a_lossless {
            Ordering::Greater
        } else {
            Ordering::Less
        };
    }

    let bpp_a = ((fa.size as f64 * 8.0) / px_a.max(1.0)) * photo_codec_efficiency(&fa.extension);
    let bpp_b = ((fb.size as f64 * 8.0) / px_b.max(1.0)) * photo_codec_efficiency(&fb.extension);
    if (bpp_a / bpp_b.max(0.01) - 1.0).abs() > 0.25 && !a_lossless && !b_lossless {
        return if bpp_a > bpp_b {
            Ordering::Greater
        } else {
            Ordering::Less
        };
    }

    // 3. Tie-breakers for format/metadata/exact duplicates
    if a.has_camera_exif != b.has_camera_exif {
        return a.has_camera_exif.cmp(&b.has_camera_exif);
    }
    if a.date_taken.is_some() != b.date_taken.is_some() {
        return a.date_taken.is_some().cmp(&b.date_taken.is_some());
    }
    let pen_a = filename_cleanliness_penalty(&fa.file_name);
    let pen_b = filename_cleanliness_penalty(&fb.file_name);
    if pen_a != pen_b {
        return pen_b.cmp(&pen_a); // lower penalty wins
    }
    let stab_a = format_stability_rank(&fa.extension);
    let stab_b = format_stability_rank(&fb.extension);
    if stab_a != stab_b {
        return stab_a.cmp(&stab_b);
    }
    if fa.modified_ms != fb.modified_ms && fa.modified_ms > 0 && fb.modified_ms > 0 {
        return fb.modified_ms.cmp(&fa.modified_ms); // earlier original wins
    }
    fb.relative_path.len().cmp(&fa.relative_path.len())
}

pub fn describe_photo_winner(
    winner_file: &DiscoveredFile,
    winner_fp: &PhotoFingerprint,
    runner_file: &DiscoveredFile,
    runner_fp: &PhotoFingerprint,
    is_exact: bool,
) -> (Vec<String>, bool) {
    if is_exact {
        let mut r = vec!["完全一致".to_string()];
        if filename_cleanliness_penalty(&winner_file.file_name)
            < filename_cleanliness_penalty(&runner_file.file_name)
        {
            r.push("原文件名更规范".to_string());
        } else {
            r.push("保留此副本".to_string());
        }
        return (r, false);
    }

    let mut reasons = Vec::new();
    let mut has_quality_diff = false;

    let px_w = winner_fp.width as f64 * winner_fp.height as f64;
    let px_r = runner_fp.width as f64 * runner_fp.height as f64;
    if px_w > px_r * 1.12 {
        reasons.push(format!("更高分辨率 ({}×{})", winner_fp.width, winner_fp.height));
        has_quality_diff = true;
    }

    let max_detail = winner_fp.detail512.max(runner_fp.detail512).max(1.0);
    if winner_fp.detail512 > runner_fp.detail512 + 0.08 * max_detail {
        reasons.push("画质更清晰".to_string());
        has_quality_diff = true;
    }

    let bpp_w =
        ((winner_file.size as f64 * 8.0) / px_w.max(1.0)) * photo_codec_efficiency(&winner_file.extension);
    let bpp_r =
        ((runner_file.size as f64 * 8.0) / px_r.max(1.0)) * photo_codec_efficiency(&runner_file.extension);
    if !has_quality_diff && bpp_w > bpp_r * 1.35 && winner_file.size > runner_file.size {
        reasons.push("压缩损耗更低".to_string());
        has_quality_diff = true;
    }

    if winner_fp.has_camera_exif && !runner_fp.has_camera_exif {
        reasons.push("含原始拍摄 EXIF".to_string());
    }
    if filename_cleanliness_penalty(&winner_file.file_name)
        < filename_cleanliness_penalty(&runner_file.file_name)
    {
        reasons.push("非导出原文件名".to_string());
    }
    if reasons.is_empty() {
        if winner_file.extension != runner_file.extension {
            reasons.push(format!("推荐保留 {} 格式", winner_file.extension.to_uppercase()));
        } else {
            reasons.push("综合评分更高".to_string());
        }
    }
    (reasons, has_quality_diff)
}

pub fn video_quality_score(file: &DiscoveredFile, fp: &VideoFingerprint) -> f64 {
    let pixels = (fp.width as f64) * (fp.height as f64);
    let eff_br = (fp.bitrate as f64) * video_codec_efficiency(&fp.codec);
    let fps_bonus = if fp.fps >= 50.0 { 1.06 } else { 1.0 };
    let audio_bonus = if fp.has_audio { 1.03 } else { 1.0 };
    let clean_bonus = 1.0 - (filename_cleanliness_penalty(&file.file_name) as f64 * 0.001);
    (pixels.sqrt() * 12.0 + eff_br / 100_000.0) * fps_bonus * audio_bonus * clean_bonus
}

pub fn compare_videos(
    fa: &DiscoveredFile,
    a: &VideoFingerprint,
    fb: &DiscoveredFile,
    b: &VideoFingerprint,
) -> Ordering {
    let px_a = a.width as f64 * a.height as f64;
    let px_b = b.width as f64 * b.height as f64;
    let ratio = px_a / px_b.max(1.0);
    if ratio > 1.10 {
        return Ordering::Greater;
    } else if ratio < 1.0 / 1.10 {
        return Ordering::Less;
    }

    let eff_a = a.bitrate as f64 * video_codec_efficiency(&a.codec);
    let eff_b = b.bitrate as f64 * video_codec_efficiency(&b.codec);
    if eff_a > 0.0 && eff_b > 0.0 {
        let br_ratio = eff_a / eff_b;
        if br_ratio > 1.25 {
            return Ordering::Greater;
        } else if br_ratio < 1.0 / 1.25 {
            return Ordering::Less;
        }
    }

    if (a.fps - b.fps).abs() >= 10.0 {
        return if a.fps > b.fps {
            Ordering::Greater
        } else {
            Ordering::Less
        };
    }

    if a.has_audio != b.has_audio {
        return a.has_audio.cmp(&b.has_audio);
    }
    if a.creation_time.is_some() != b.creation_time.is_some() {
        return a.creation_time.is_some().cmp(&b.creation_time.is_some());
    }
    let pen_a = filename_cleanliness_penalty(&fa.file_name);
    let pen_b = filename_cleanliness_penalty(&fb.file_name);
    if pen_a != pen_b {
        return pen_b.cmp(&pen_a);
    }
    if fa.modified_ms != fb.modified_ms && fa.modified_ms > 0 && fb.modified_ms > 0 {
        return fb.modified_ms.cmp(&fa.modified_ms);
    }
    fb.relative_path.len().cmp(&fa.relative_path.len())
}

pub fn describe_video_winner(
    winner_file: &DiscoveredFile,
    winner_fp: &VideoFingerprint,
    runner_file: &DiscoveredFile,
    runner_fp: &VideoFingerprint,
    is_exact: bool,
) -> (Vec<String>, bool) {
    if is_exact {
        let mut r = vec!["完全一致".to_string()];
        if filename_cleanliness_penalty(&winner_file.file_name)
            < filename_cleanliness_penalty(&runner_file.file_name)
        {
            r.push("原文件名更规范".to_string());
        } else {
            r.push("保留此副本".to_string());
        }
        return (r, false);
    }

    let mut reasons = Vec::new();
    let mut has_quality_diff = false;
    let px_w = winner_fp.width as f64 * winner_fp.height as f64;
    let px_r = runner_fp.width as f64 * runner_fp.height as f64;
    if px_w > px_r * 1.10 {
        reasons.push(format!("更高分辨率 ({}×{})", winner_fp.width, winner_fp.height));
        has_quality_diff = true;
    }

    let eff_w = winner_fp.bitrate as f64 * video_codec_efficiency(&winner_fp.codec);
    let eff_r = runner_fp.bitrate as f64 * video_codec_efficiency(&runner_fp.codec);
    if eff_w > eff_r * 1.25 && winner_fp.bitrate > 0 {
        reasons.push(format!(
            "更高有效码率 ({:.1} Mbps · {})",
            winner_fp.bitrate as f64 / 1_000_000.0,
            winner_fp.codec.to_uppercase()
        ));
        has_quality_diff = true;
    }

    if winner_fp.fps >= runner_fp.fps + 10.0 {
        reasons.push(format!("更高帧率 ({:.0} fps)", winner_fp.fps));
        has_quality_diff = true;
    }
    if winner_fp.has_audio && !runner_fp.has_audio {
        reasons.push("包含音轨".to_string());
    }
    if filename_cleanliness_penalty(&winner_file.file_name)
        < filename_cleanliness_penalty(&runner_file.file_name)
    {
        reasons.push("非导出原文件名".to_string());
    }
    if reasons.is_empty() {
        reasons.push(format!("推荐保留 {} 容器", winner_file.extension.to_uppercase()));
    }
    (reasons, has_quality_diff)
}
