use crate::scanner::photo::{decode_oriented_image, is_ffmpeg_only_photo_ext, read_exif_info};
use crate::scanner::video::discover_ffmpeg;
use crate::AppState;
use image::codecs::jpeg::JpegEncoder;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use tauri::http::{header, Request, Response, StatusCode};
use url::Url;

pub fn handle_clearkeep_request(state: &AppState, req: Request<Vec<u8>>) -> Response<Vec<u8>> {
    let uri = req.uri().to_string();
    let parsed = match Url::parse(&uri) {
        Ok(u) => u,
        Err(_) => return error_response(StatusCode::BAD_REQUEST, "invalid uri"),
    };

    let route = parsed.path();
    let id: u64 = match parsed
        .query_pairs()
        .find(|(k, _)| k == "id")
        .and_then(|(_, v)| v.parse::<u64>().ok())
    {
        Some(v) => v,
        None => return error_response(StatusCode::BAD_REQUEST, "missing id"),
    };

    match route {
        "/thumb" => serve_thumb(state, id),
        "/image" => serve_full_image(state, id),
        "/video" => serve_video_range(state, id, req.headers().get(header::RANGE).and_then(|v| v.to_str().ok())),
        _ => error_response(StatusCode::NOT_FOUND, "not found"),
    }
}

fn serve_thumb(state: &AppState, id: u64) -> Response<Vec<u8>> {
    let path = {
        let Ok(map) = state.thumb_map.read() else {
            return error_response(StatusCode::INTERNAL_SERVER_ERROR, "lock error");
        };
        match map.get(&id) {
            Some(p) => p.clone(),
            None => return error_response(StatusCode::NOT_FOUND, "thumb not found"),
        }
    };
    match std::fs::read(&path) {
        Ok(bytes) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "image/jpeg")
            .header(header::CACHE_CONTROL, "public, max-age=3600")
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .body(bytes)
            .unwrap_or_else(|_| error_response(StatusCode::INTERNAL_SERVER_ERROR, "response error")),
        Err(_) => error_response(StatusCode::NOT_FOUND, "thumb unreadable"),
    }
}

fn serve_full_image(state: &AppState, id: u64) -> Response<Vec<u8>> {
    let path: PathBuf = {
        let Ok(map) = state.path_map.read() else {
            return error_response(StatusCode::INTERNAL_SERVER_ERROR, "lock error");
        };
        match map.get(&id) {
            Some(p) => p.clone(),
            None => return error_response(StatusCode::NOT_FOUND, "file not found"),
        }
    };
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();

    let needs_transcode = is_ffmpeg_only_photo_ext(&ext)
        || matches!(ext.as_str(), "tif" | "tiff" | "bmp")
        || read_exif_info(&path).orientation > 1;

    if !needs_transcode {
        if let Ok(bytes) = std::fs::read(&path) {
            let mime = match ext.as_str() {
                "png" => "image/png",
                "webp" => "image/webp",
                "gif" => "image/gif",
                _ => "image/jpeg",
            };
            return Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, mime)
                .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                .body(bytes)
                .unwrap_or_else(|_| error_response(StatusCode::INTERNAL_SERVER_ERROR, "response error"));
        }
    }

    let custom_ff = state.ffmpeg_override.read().ok().and_then(|g| g.clone());
    let ff = discover_ffmpeg(custom_ff.as_deref());
    let ff_path = ff.ffmpeg_path.as_ref().map(PathBuf::from);
    let Ok((img, _)) = decode_oriented_image(&path, &ext, ff_path.as_deref()) else {
        return error_response(StatusCode::UNSUPPORTED_MEDIA_TYPE, "decode failed");
    };

    // Cap extreme raw sizes at 2560px for crisp responsive side-by-side compare
    let display = if img.width() > 2560 || img.height() > 2560 {
        img.resize(2560, 2560, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let mut out = Vec::new();
    let mut enc = JpegEncoder::new_with_quality(&mut out, 90);
    let rgb = display.to_rgb8();
    if enc.encode_image(&image::DynamicImage::ImageRgb8(rgb)).is_err() {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, "encode error");
    }
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "image/jpeg")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .body(out)
        .unwrap_or_else(|_| error_response(StatusCode::INTERNAL_SERVER_ERROR, "response error"))
}

fn serve_video_range(state: &AppState, id: u64, range_header: Option<&str>) -> Response<Vec<u8>> {
    let path: PathBuf = {
        let Ok(map) = state.path_map.read() else {
            return error_response(StatusCode::INTERNAL_SERVER_ERROR, "lock error");
        };
        match map.get(&id) {
            Some(p) => p.clone(),
            None => return error_response(StatusCode::NOT_FOUND, "video not found"),
        }
    };

    let mut file = match File::open(&path) {
        Ok(f) => f,
        Err(_) => return error_response(StatusCode::NOT_FOUND, "video unreadable"),
    };
    let total_len = match file.metadata() {
        Ok(m) => m.len(),
        Err(_) => return error_response(StatusCode::INTERNAL_SERVER_ERROR, "metadata error"),
    };

    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let mime = match ext.as_str() {
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo",
        _ => "video/mp4",
    };

    const MAX_CHUNK: u64 = 4 * 1024 * 1024; // 4 MB range chunks keep WebView2 memory light

    if let Some(range) = range_header {
        if let Some((start, end_opt)) = parse_byte_range(range, total_len) {
            if start >= total_len {
                return Response::builder()
                    .status(StatusCode::RANGE_NOT_SATISFIABLE)
                    .header(header::CONTENT_RANGE, format!("bytes */{total_len}"))
                    .body(Vec::new())
                    .unwrap();
            }
            let end = end_opt
                .unwrap_or_else(|| (start + MAX_CHUNK - 1).min(total_len.saturating_sub(1)))
                .min(start + MAX_CHUNK - 1)
                .min(total_len.saturating_sub(1));
            let len = (end - start + 1) as usize;
            let mut buf = vec![0u8; len];
            if file.seek(SeekFrom::Start(start)).is_err() || file.read_exact(&mut buf).is_err() {
                return error_response(StatusCode::INTERNAL_SERVER_ERROR, "read error");
            }
            return Response::builder()
                .status(StatusCode::PARTIAL_CONTENT)
                .header(header::CONTENT_TYPE, mime)
                .header(header::ACCEPT_RANGES, "bytes")
                .header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{total_len}"))
                .header(header::CONTENT_LENGTH, len.to_string())
                .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                .body(buf)
                .unwrap_or_else(|_| error_response(StatusCode::INTERNAL_SERVER_ERROR, "response error"));
        }
    }

    // No range header: serve first chunk with Accept-Ranges so player negotiates seeking cleanly
    let end = (total_len.saturating_sub(1)).min(MAX_CHUNK - 1);
    let len = if total_len == 0 {
        0
    } else {
        (end + 1) as usize
    };
    let mut buf = vec![0u8; len];
    if len > 0 && file.read_exact(&mut buf).is_err() {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, "read error");
    }
    let status = if (len as u64) < total_len {
        StatusCode::PARTIAL_CONTENT
    } else {
        StatusCode::OK
    };
    let mut builder = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, len.to_string())
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*");
    if status == StatusCode::PARTIAL_CONTENT {
        builder = builder.header(header::CONTENT_RANGE, format!("bytes 0-{end}/{total_len}"));
    }
    builder
        .body(buf)
        .unwrap_or_else(|_| error_response(StatusCode::INTERNAL_SERVER_ERROR, "response error"))
}

fn parse_byte_range(header_val: &str, total: u64) -> Option<(u64, Option<u64>)> {
    let rest = header_val.trim().strip_prefix("bytes=")?;
    let (s, e) = rest.split_once('-')?;
    if s.is_empty() {
        let suffix = e.trim().parse::<u64>().ok()?;
        let start = total.saturating_sub(suffix);
        Some((start, Some(total.saturating_sub(1))))
    } else {
        let start = s.trim().parse::<u64>().ok()?;
        let end = if e.trim().is_empty() {
            None
        } else {
            Some(e.trim().parse::<u64>().ok()?)
        };
        Some((start, end))
    }
}

fn error_response(status: StatusCode, msg: &str) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .body(msg.as_bytes().to_vec())
        .unwrap()
}
