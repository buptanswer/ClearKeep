use std::fs::File;
use std::io::Read;
use std::path::Path;
use zip::ZipArchive;

/// Computes a deterministic normalized BLAKE3 hash of an OOXML archive
/// (.docx / .pptx / .xlsx), excluding volatile save timestamps & app metadata
/// (`docProps/core.xml` and `docProps/app.xml`).
/// Returns `None` for encrypted, corrupt, or non-ZIP files.
pub fn compute_office_content_hash(path: &Path) -> Option<[u8; 32]> {
    let file = File::open(path).ok()?;
    let mut archive = ZipArchive::new(file).ok()?;

    let mut names: Vec<String> = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        let entry = archive.by_index(i).ok()?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().replace('\\', "/");
        let lower = name.to_lowercase();
        if lower == "docprops/core.xml" || lower == "docprops/app.xml" {
            continue;
        }
        names.push(entry.name().to_string());
    }

    if names.is_empty() {
        return None;
    }
    names.sort_by_key(|a| a.replace('\\', "/").to_lowercase());

    let mut hasher = blake3::Hasher::new();
    let mut buf = [0u8; 64 * 1024];

    for name in &names {
        let mut entry = archive.by_name(name).ok()?;
        let normalized_name = name.replace('\\', "/");
        hasher.update(&(normalized_name.len() as u64).to_le_bytes());
        hasher.update(normalized_name.as_bytes());
        hasher.update(&entry.size().to_le_bytes());
        loop {
            let n = entry.read(&mut buf).ok()?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
    }

    Some(*hasher.finalize().as_bytes())
}
