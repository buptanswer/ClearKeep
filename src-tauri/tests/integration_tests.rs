use clearkeep_lib::cache::CacheDb;
use clearkeep_lib::cleaner::{execute_cleanup, restore_cleanup_batch};
use clearkeep_lib::models::{
    CleanupMode, CleanupRequest, CleanupTarget, FileCategory, GroupDecision, MatchKind, ScanConfig,
    Sensitivity,
};
use clearkeep_lib::scanner::run_scan;
use clearkeep_lib::scanner::video::discover_ffmpeg;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::imageops::FilterType;
use image::{ColorType, DynamicImage, ImageEncoder, Rgb, RgbImage};
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use tempfile::TempDir;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

fn make_temp_cache(tmp: &TempDir) -> CacheDb {
    CacheDb::open_at(tmp.path().join("test.db"), tmp.path().join("thumbs")).unwrap()
}

/// Generates a rich multi-frequency asymmetric synthetic RGB scene (so orientation & pHash are distinct).
fn generate_scene(w: u32, h: u32, variant: u32) -> RgbImage {
    let mut img = RgbImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let fx = x as f64 / w as f64;
            let fy = y as f64 / h as f64;
            let (r, g, b) = if variant == 0 {
                // Asymmetric landscape with strong sun disc, diagonal mountain ridge, and checkered texture
                let sun = ((fx - 0.22).powi(2) + (fy - 0.25).powi(2)).sqrt();
                let ridge = 0.52 + 0.16 * (fx * 5.2).sin() - 0.18 * fx;
                let tex = ((x as f64 * 0.17).sin() * (y as f64 * 0.19).cos() * 22.0) as f64;
                if sun < 0.11 {
                    (250.0, 215.0 + tex * 0.3, 60.0)
                } else if fy < ridge {
                    (40.0 + fx * 110.0, 125.0 + fy * 95.0, 215.0 + tex * 0.4)
                } else {
                    let stripe = if ((fx * 9.0).floor() as i32 + (fy * 6.0).floor() as i32) % 2 == 0 {
                        25.0
                    } else {
                        -20.0
                    };
                    (50.0 + fy * 90.0 + tex, 130.0 + stripe + tex * 0.8, 65.0 + fx * 40.0)
                }
            } else {
                // Completely different vertical geometric bars scene
                let band = ((fx * 7.0) as i32) % 3;
                let wave = (fy * 14.0 + fx * 3.0).cos() * 60.0;
                match band {
                    0 => (220.0, 35.0 + fy * 60.0, 40.0 + wave.abs()),
                    1 => (25.0 + wave.abs(), 45.0, 210.0 - fy * 80.0),
                    _ => (240.0 - fy * 140.0, 200.0 - fx * 60.0, 20.0),
                }
            };
            img.put_pixel(
                x,
                y,
                Rgb([
                    r.clamp(0.0, 255.0) as u8,
                    g.clamp(0.0, 255.0) as u8,
                    b.clamp(0.0, 255.0) as u8,
                ]),
            );
        }
    }
    img
}

fn save_jpeg(img: &RgbImage, path: &Path, quality: u8) {
    let mut f = File::create(path).unwrap();
    let mut enc = JpegEncoder::new_with_quality(&mut f, quality);
    enc.encode_image(&DynamicImage::ImageRgb8(img.clone())).unwrap();
}

/// Inserts a minimal valid APP1 EXIF segment containing Make, Model, and Orientation into a JPEG file.
fn inject_minimal_exif(jpeg_bytes: &[u8], orientation: u16) -> Vec<u8> {
    assert!(jpeg_bytes.len() > 2 && jpeg_bytes[0] == 0xFF && jpeg_bytes[1] == 0xD8);
    // Little-endian TIFF header + IFD0 with 3 tags: Make(0x010F), Model(0x0110), Orientation(0x0112)
    let mut tiff = Vec::new();
    tiff.extend_from_slice(b"II"); // little-endian
    tiff.extend_from_slice(&42u16.to_le_bytes());
    tiff.extend_from_slice(&8u32.to_le_bytes()); // IFD0 offset

    let make = b"Canon\0";
    let model = b"EOS R6\0";
    let num_entries: u16 = 3;
    let ifd_start = 8u32;
    let data_start = ifd_start + 2 + (num_entries as u32) * 12 + 4;
    let make_off = data_start;
    let model_off = make_off + make.len() as u32;

    tiff.extend_from_slice(&num_entries.to_le_bytes());
    // Entry 1: Make (ASCII=2)
    tiff.extend_from_slice(&0x010Fu16.to_le_bytes());
    tiff.extend_from_slice(&2u16.to_le_bytes());
    tiff.extend_from_slice(&(make.len() as u32).to_le_bytes());
    tiff.extend_from_slice(&make_off.to_le_bytes());
    // Entry 2: Model (ASCII=2)
    tiff.extend_from_slice(&0x0110u16.to_le_bytes());
    tiff.extend_from_slice(&2u16.to_le_bytes());
    tiff.extend_from_slice(&(model.len() as u32).to_le_bytes());
    tiff.extend_from_slice(&model_off.to_le_bytes());
    // Entry 3: Orientation (SHORT=3)
    tiff.extend_from_slice(&0x0112u16.to_le_bytes());
    tiff.extend_from_slice(&3u16.to_le_bytes());
    tiff.extend_from_slice(&1u32.to_le_bytes());
    tiff.extend_from_slice(&orientation.to_le_bytes());
    tiff.extend_from_slice(&0u16.to_le_bytes());
    // Next IFD = 0
    tiff.extend_from_slice(&0u32.to_le_bytes());
    tiff.extend_from_slice(make);
    tiff.extend_from_slice(model);

    let mut payload = Vec::with_capacity(6 + tiff.len());
    payload.extend_from_slice(b"Exif\0\0");
    payload.extend_from_slice(&tiff);
    let seg_len = (payload.len() + 2) as u16;

    let mut out = Vec::with_capacity(jpeg_bytes.len() + payload.len() + 4);
    out.extend_from_slice(&[0xFF, 0xD8, 0xFF, 0xE1]);
    out.extend_from_slice(&seg_len.to_be_bytes());
    out.extend_from_slice(&payload);
    out.extend_from_slice(&jpeg_bytes[2..]);
    out
}

fn write_fake_docx(path: &Path, doc_xml: &str, core_xml: &str) {
    let f = File::create(path).unwrap();
    let mut zip = ZipWriter::new(f);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("word/document.xml", opts).unwrap();
    zip.write_all(doc_xml.as_bytes()).unwrap();
    zip.start_file("docProps/core.xml", opts).unwrap();
    zip.write_all(core_xml.as_bytes()).unwrap();
    // Pad with pseudo-random bytes so deflated DOCX exceeds min_file_size_bytes
    let mut pad = vec![0u8; 4096];
    let mut seed: u32 = 0x12345678;
    for b in &mut pad {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        *b = (seed >> 24) as u8;
    }
    zip.start_file("word/media/pad.bin", opts).unwrap();
    zip.write_all(&pad).unwrap();
    zip.finish().unwrap();
}

#[test]
fn photo_wechat_compression_and_negative_scene() {
    let tmp = TempDir::new().unwrap();
    let media_dir = tmp.path().join("photos");
    fs::create_dir_all(&media_dir).unwrap();

    // 1. Original high-res JPEG with EXIF
    let orig = generate_scene(1600, 1200, 0);
    let raw_orig_path = tmp.path().join("raw_orig.jpg");
    save_jpeg(&orig, &raw_orig_path, 95);
    let orig_bytes = fs::read(&raw_orig_path).unwrap();
    let orig_with_exif = inject_minimal_exif(&orig_bytes, 1);
    let orig_path = media_dir.join("DSC_0001.jpg");
    fs::write(&orig_path, &orig_with_exif).unwrap();

    // 2. Simulated WeChat compressed + downscaled copy (no EXIF)
    let small = image::imageops::resize(&orig, 640, 480, FilterType::Triangle);
    let wx_path = media_dir.join("mmexport1712345.jpg");
    save_jpeg(&small, &wx_path, 45);

    // 3. Completely different scene (must NOT group!)
    let other = generate_scene(1600, 1200, 1);
    let other_path = media_dir.join("DSC_9999.jpg");
    save_jpeg(&other, &other_path, 90);

    let cache = make_temp_cache(&tmp);
    let cfg = ScanConfig {
        roots: vec![media_dir.to_string_lossy().to_string()],
        scan_photos: true,
        scan_videos: false,
        scan_other_files: false,
        sensitivity: Sensitivity::Balanced,
        min_file_size_bytes: 1024,
        ..Default::default()
    };

    let output = run_scan(&cfg, &cache, &AtomicBool::new(false), |_| {}).unwrap();
    let photo_groups: Vec<_> = output
        .result
        .groups
        .iter()
        .filter(|g| g.category == FileCategory::Photo)
        .collect();

    assert_eq!(photo_groups.len(), 1, "Expected exactly 1 photo duplicate group");
    let g = photo_groups[0];
    assert_eq!(g.match_kind, MatchKind::QualityDiff);
    assert_eq!(g.items.len(), 2);

    let winner = g.items.iter().find(|i| i.recommended_keep).unwrap();
    let loser = g.items.iter().find(|i| !i.recommended_keep).unwrap();
    assert_eq!(winner.file_name, "DSC_0001.jpg");
    assert_eq!(loser.file_name, "mmexport1712345.jpg");
    assert!(loser.selected_for_delete);
}

#[test]
fn photo_format_conversion_and_exif_orientation() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("orient");
    fs::create_dir_all(&dir).unwrap();

    // Canonical portrait display (900x1200)
    let display = generate_scene(900, 1200, 0);
    // Stored sideways (1200x900) rotated 270deg so Orientation=6 (rotate 90 CW) recovers `display`
    let stored_sideways = image::imageops::rotate270(&display);
    let tmp_jpg = tmp.path().join("side.jpg");
    save_jpeg(&stored_sideways, &tmp_jpg, 92);
    let side_bytes = fs::read(&tmp_jpg).unwrap();
    let exif_jpg = inject_minimal_exif(&side_bytes, 6);
    fs::write(dir.join("IMG_EXIF6.jpg"), exif_jpg).unwrap();

    // Baked-orientation PNG
    let png_file = File::create(dir.join("converted.png")).unwrap();
    PngEncoder::new(png_file)
        .write_image(display.as_raw(), display.width(), display.height(), ColorType::Rgb8.into())
        .unwrap();

    // Baked-orientation WebP
    display.save(dir.join("converted.webp")).unwrap();

    let cache = make_temp_cache(&tmp);
    let cfg = ScanConfig {
        roots: vec![dir.to_string_lossy().to_string()],
        scan_photos: true,
        scan_videos: false,
        scan_other_files: false,
        sensitivity: Sensitivity::Balanced,
        min_file_size_bytes: 1024,
        ..Default::default()
    };
    let output = run_scan(&cfg, &cache, &AtomicBool::new(false), |_| {}).unwrap();
    assert_eq!(output.result.groups.len(), 1, "All 3 oriented/format copies must cluster together");
    assert_eq!(output.result.groups[0].items.len(), 3);
}

#[test]
fn photo_same_resolution_quality_diff() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("same_res");
    fs::create_dir_all(&dir).unwrap();

    let scene = generate_scene(1200, 900, 0);
    save_jpeg(&scene, &dir.join("high_q95.jpg"), 95);
    save_jpeg(&scene, &dir.join("low_q25.jpg"), 25);

    let cache = make_temp_cache(&tmp);
    let cfg = ScanConfig {
        roots: vec![dir.to_string_lossy().to_string()],
        scan_photos: true,
        scan_videos: false,
        scan_other_files: false,
        sensitivity: Sensitivity::Balanced,
        min_file_size_bytes: 1024,
        ..Default::default()
    };
    let output = run_scan(&cfg, &cache, &AtomicBool::new(false), |_| {}).unwrap();
    assert_eq!(output.result.groups.len(), 1);
    let g = &output.result.groups[0];
    let winner = g.items.iter().find(|i| i.recommended_keep).unwrap();
    assert_eq!(winner.file_name, "high_q95.jpg");
}

#[test]
fn documents_exact_and_ooxml_normalized() {
    let tmp = TempDir::new().unwrap();
    let dir_a = tmp.path().join("docs").join("课程A");
    let dir_b = tmp.path().join("docs").join("备份");
    fs::create_dir_all(&dir_a).unwrap();
    fs::create_dir_all(&dir_b).unwrap();

    // Exact duplicate PDF/binary payload
    let pdf_data = b"%PDF-1.4\n".iter().copied().chain(std::iter::repeat(b'X').take(10_000)).collect::<Vec<u8>>();
    fs::write(dir_a.join("lecture.pdf"), &pdf_data).unwrap();
    fs::write(dir_b.join("lecture_copy.pdf"), &pdf_data).unwrap();

    // Two DOCX with identical body XML, different docProps/core.xml save dates
    let body_v1 = "<w:document><w:body><w:p><w:r><w:t>Hello ClearKeep</w:t></w:r></w:p></w:body></w:document>";
    let body_v2 = "<w:document><w:body><w:p><w:r><w:t>Hello ClearKeep Modified</w:t></w:r></w:p></w:body></w:document>";
    write_fake_docx(&dir_a.join("report.docx"), body_v1, "<core>2026-01-01</core>");
    write_fake_docx(&dir_b.join("report_resaved.docx"), body_v1, "<core>2026-12-18</core>");
    // Edited DOCX must NOT match!
    write_fake_docx(&dir_b.join("report_edited.docx"), body_v2, "<core>2026-12-18</core>");

    let cache = make_temp_cache(&tmp);
    let cfg = ScanConfig {
        roots: vec![tmp.path().join("docs").to_string_lossy().to_string()],
        scan_photos: false,
        scan_videos: false,
        scan_other_files: true,
        enable_office_content_match: true,
        min_file_size_bytes: 1024,
        ..Default::default()
    };

    let output = run_scan(&cfg, &cache, &AtomicBool::new(false), |_| {}).unwrap();
    assert_eq!(output.result.groups.len(), 2, "Expected 1 exact PDF group + 1 OOXML content group");

    for g in &output.result.groups {
        assert_eq!(g.decision, GroupDecision::PendingDecision);
        assert!(g.items.iter().all(|i| !i.selected_for_delete), "Other files must NEVER be auto-checked");
    }

    let office_g = output
        .result
        .groups
        .iter()
        .find(|g| g.match_kind == MatchKind::OfficeContentMatch)
        .expect("Expected OfficeContentMatch group");
    assert_eq!(office_g.items.len(), 2);
    assert!(office_g.items.iter().all(|i| i.file_name != "report_edited.docx"));

    let exact_g = output
        .result
        .groups
        .iter()
        .find(|g| g.match_kind == MatchKind::Exact)
        .expect("Expected Exact PDF group");
    assert_eq!(exact_g.items.len(), 2);
}

#[test]
fn video_quality_container_trim_with_ffmpeg() {
    let ff = discover_ffmpeg(None);
    if !ff.available {
        eprintln!("Skipping FFmpeg video test (ffmpeg not found)");
        return;
    }
    let ffmpeg = ff.ffmpeg_path.unwrap();

    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("videos");
    fs::create_dir_all(&dir).unwrap();

    let orig_mov = dir.join("VID_2026_001.mov");
    let wx_mp4 = dir.join("wx_camera_compressed.mp4");
    let unrelated_mp4 = dir.join("other_scene.mp4");

    // Generate 5.0s 1280x720 high-bitrate MOV
    let s1 = Command::new(&ffmpeg)
        .args([
            "-y", "-v", "error",
            "-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30:duration=5",
            "-c:v", "libx264", "-preset", "ultrafast", "-b:v", "3500k", "-pix_fmt", "yuv420p",
        ])
        .arg(&orig_mov)
        .status()
        .unwrap();
    assert!(s1.success(), "Failed to generate orig MOV");

    // Derive WeChat-simulated 4.6s trimmed, downscaled 640x360 low-bitrate MP4
    let s2 = Command::new(&ffmpeg)
        .args(["-y", "-v", "error", "-ss", "0.2", "-t", "4.6", "-i"])
        .arg(&orig_mov)
        .args([
            "-vf", "scale=640:360",
            "-c:v", "libx264", "-preset", "ultrafast", "-b:v", "450k", "-pix_fmt", "yuv420p",
        ])
        .arg(&wx_mp4)
        .status()
        .unwrap();
    assert!(s2.success(), "Failed to generate compressed MP4");

    // Generate unrelated 5.0s smptebars video
    let s3 = Command::new(&ffmpeg)
        .args([
            "-y", "-v", "error",
            "-f", "lavfi", "-i", "smptebars=size=1280x720:rate=30:duration=5",
            "-c:v", "libx264", "-preset", "ultrafast", "-b:v", "1500k", "-pix_fmt", "yuv420p",
        ])
        .arg(&unrelated_mp4)
        .status()
        .unwrap();
    assert!(s3.success(), "Failed to generate unrelated MP4");

    let cache = make_temp_cache(&tmp);
    let cfg = ScanConfig {
        roots: vec![dir.to_string_lossy().to_string()],
        scan_photos: false,
        scan_videos: true,
        scan_other_files: false,
        sensitivity: Sensitivity::Balanced,
        min_file_size_bytes: 1024,
        ..Default::default()
    };

    let output = run_scan(&cfg, &cache, &AtomicBool::new(false), |_| {}).unwrap();
    assert_eq!(output.result.groups.len(), 1, "Expected 1 video duplicate group");
    let g = &output.result.groups[0];
    assert_eq!(g.match_kind, MatchKind::QualityDiff);
    assert_eq!(g.items.len(), 2);

    let winner = g.items.iter().find(|i| i.recommended_keep).unwrap();
    let loser = g.items.iter().find(|i| !i.recommended_keep).unwrap();
    assert_eq!(winner.file_name, "VID_2026_001.mov");
    assert_eq!(loser.file_name, "wx_camera_compressed.mp4");
    assert!(loser.selected_for_delete);
}

#[test]
fn quarantine_cleanup_and_one_click_restore() {
    let tmp = TempDir::new().unwrap();
    let src_dir = tmp.path().join("work");
    let q_dir = tmp.path().join("quarantine");
    fs::create_dir_all(&src_dir).unwrap();

    let payload = b"ClearKeep exact restore payload 1234567890".repeat(200);
    let orig_file = src_dir.join("dup.txt");
    fs::write(&orig_file, &payload).unwrap();

    let cache = make_temp_cache(&tmp);
    let req = CleanupRequest {
        mode: CleanupMode::Quarantine,
        quarantine_dir: Some(q_dir.to_string_lossy().to_string()),
        targets: vec![CleanupTarget {
            path: orig_file.to_string_lossy().to_string(),
            relative_path: "dup.txt".to_string(),
            size: payload.len() as u64,
            category: FileCategory::Document,
        }],
    };

    let batch = execute_cleanup(&req, &cache).unwrap();
    assert_eq!(batch.item_count, 1);
    assert_eq!(batch.failed_count, 0);
    assert!(!orig_file.exists(), "Original file must be moved out");

    let stored = Path::new(batch.entries[0].stored_path.as_ref().unwrap());
    assert!(stored.exists(), "Quarantined file must exist");

    let restore = restore_cleanup_batch(&batch.batch_id, &cache).unwrap();
    assert_eq!(restore.restored_count, 1);
    assert_eq!(restore.failed_count, 0);
    assert!(orig_file.exists(), "Original file must be restored");
    assert_eq!(fs::read(&orig_file).unwrap(), payload);
}
