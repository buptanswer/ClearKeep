use crate::cache::CacheDb;
use crate::scanner::walker::DiscoveredFile;
use rayon::prelude::*;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const PARTIAL_CHUNK: u64 = 16 * 1024;

pub fn find_exact_hashes(
    files: &[DiscoveredFile],
    cache: &CacheDb,
    cancel: &AtomicBool,
    on_progress: &(dyn Fn(usize, usize, &str) + Sync),
) -> HashMap<u64, [u8; 32]> {
    let mut by_size: HashMap<u64, Vec<&DiscoveredFile>> = HashMap::new();
    for f in files {
        by_size.entry(f.size).or_default().push(f);
    }

    let size_candidates: Vec<&DiscoveredFile> = by_size
        .into_values()
        .filter(|v| v.len() >= 2)
        .flatten()
        .collect();

    if size_candidates.is_empty() {
        return HashMap::new();
    }

    let total = size_candidates.len();
    let done = AtomicUsize::new(0);

    // Stage 1: Partial BLAKE3 (first 16KB + middle 16KB + last 16KB)
    let partial_pairs: Vec<(u64, u64, [u8; 32], &DiscoveredFile)> = size_candidates
        .par_iter()
        .filter_map(|f| {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let cached = cache.get_hashes(&f.path_key, f.size, f.mtime_ns);
            let hash = if let Some(h) = cached.as_ref().and_then(|c| c.partial_hash) {
                h
            } else {
                let h = compute_partial_hash(&f.path, f.size).ok()?;
                cache.upsert_hashes(&f.path_key, f.size, f.mtime_ns, Some(&h), None, None);
                h
            };
            let cur = done.fetch_add(1, Ordering::Relaxed) + 1;
            if cur % 25 == 0 || cur == total {
                on_progress(cur, total * 2, &f.file_name);
            }
            Some((f.id, f.size, hash, *f))
        })
        .collect();

    let mut by_partial: HashMap<(u64, [u8; 32]), Vec<&DiscoveredFile>> = HashMap::new();
    for (_, size, hash, f) in partial_pairs {
        by_partial.entry((size, hash)).or_default().push(f);
    }

    let full_candidates: Vec<&DiscoveredFile> = by_partial
        .into_values()
        .filter(|v| v.len() >= 2)
        .flatten()
        .collect();

    if full_candidates.is_empty() {
        return HashMap::new();
    }

    let full_total = full_candidates.len();
    let full_done = AtomicUsize::new(0);

    // Stage 2: Full streaming BLAKE3
    let full_pairs: Vec<(u64, [u8; 32])> = full_candidates
        .par_iter()
        .filter_map(|f| {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let cached = cache.get_hashes(&f.path_key, f.size, f.mtime_ns);
            let hash = if let Some(h) = cached.as_ref().and_then(|c| c.full_hash) {
                h
            } else {
                let h = compute_full_hash(&f.path).ok()?;
                cache.upsert_hashes(&f.path_key, f.size, f.mtime_ns, None, Some(&h), None);
                h
            };
            let cur = full_done.fetch_add(1, Ordering::Relaxed) + 1;
            if cur % 10 == 0 || cur == full_total {
                on_progress(total + cur, total + full_total, &f.file_name);
            }
            Some((f.id, hash))
        })
        .collect();

    full_pairs.into_iter().collect()
}

pub fn compute_partial_hash(path: &Path, size: u64) -> std::io::Result<[u8; 32]> {
    let mut file = File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    hasher.update(&size.to_le_bytes());

    if size <= PARTIAL_CHUNK * 3 {
        let mut buf = Vec::with_capacity(size as usize);
        file.read_to_end(&mut buf)?;
        hasher.update(&buf);
    } else {
        let mut buf = vec![0u8; PARTIAL_CHUNK as usize];
        let n1 = file.read(&mut buf)?;
        hasher.update(&buf[..n1]);

        let mid = (size / 2).saturating_sub(PARTIAL_CHUNK / 2);
        file.seek(SeekFrom::Start(mid))?;
        let n2 = file.read(&mut buf)?;
        hasher.update(&buf[..n2]);

        let end = size.saturating_sub(PARTIAL_CHUNK);
        file.seek(SeekFrom::Start(end))?;
        let n3 = file.read(&mut buf)?;
        hasher.update(&buf[..n3]);
    }
    Ok(*hasher.finalize().as_bytes())
}

pub fn compute_full_hash(path: &Path) -> std::io::Result<[u8; 32]> {
    let mut file = File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(*hasher.finalize().as_bytes())
}

pub fn hex_short(hash: &[u8; 32]) -> String {
    let mut s = String::with_capacity(16);
    for b in &hash[..8] {
        use std::fmt::Write;
        let _ = write!(&mut s, "{:02x}", b);
    }
    s
}

pub fn hex_full(hash: &[u8; 32]) -> String {
    blake3::Hash::from_bytes(*hash).to_hex().to_string()
}
