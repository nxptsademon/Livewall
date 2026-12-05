use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use crate::error::{IoContext, Result};

/// Milliseconds since the Unix epoch.
pub fn now_ms() -> i64 {
    system_time_ms(SystemTime::now()).unwrap_or_default()
}

pub fn system_time_ms(time: SystemTime) -> Option<i64> {
    time.duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_millis() as i64)
}

const SAMPLE: u64 = 1024 * 1024;

/// Fast content fingerprint for duplicate detection: SHA-256 over the size
/// and the first and last MiB. Reading whole multi-GB videos is avoided.
pub fn fingerprint(path: &Path) -> Result<String> {
    let mut file = File::open(path).context(|| format!("cannot open {}", path.display()))?;
    let size = file
        .metadata()
        .context(|| format!("cannot stat {}", path.display()))?
        .len();
    let mut hasher = Sha256::new();
    hasher.update(size.to_le_bytes());
    let mut buffer = vec![0u8; SAMPLE.min(size) as usize];
    file.read_exact(&mut buffer)
        .context(|| format!("cannot read {}", path.display()))?;
    hasher.update(&buffer);
    if size > SAMPLE * 2 {
        file.seek(SeekFrom::End(-(SAMPLE as i64)))
            .context(|| format!("cannot read {}", path.display()))?;
        file.read_exact(&mut buffer)
            .context(|| format!("cannot read {}", path.display()))?;
        hasher.update(&buffer);
    }
    Ok(hex(&hasher.finalize()))
}

/// Fingerprint of a directory tree (relative names, sizes and file samples).
pub fn fingerprint_dir(dir: &Path) -> Result<String> {
    let mut entries: Vec<_> = walkdir::WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .collect();
    entries.sort_by(|a, b| a.path().cmp(b.path()));
    let mut hasher = Sha256::new();
    for entry in entries.iter().take(4096) {
        let relative = entry.path().strip_prefix(dir).unwrap_or(entry.path());
        hasher.update(relative.to_string_lossy().as_bytes());
        hasher.update(fingerprint(entry.path())?.as_bytes());
    }
    Ok(hex(&hasher.finalize()))
}

pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
}

/// Total size of a file or directory tree in bytes.
pub fn path_size(path: &Path) -> u64 {
    if path.is_file() {
        return path.metadata().map(|m| m.len()).unwrap_or(0);
    }
    walkdir::WalkDir::new(path)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

/// Recursively copies a directory.
pub fn copy_dir(from: &Path, to: &Path) -> Result<u64> {
    let mut copied = 0;
    for entry in walkdir::WalkDir::new(from).follow_links(false) {
        let entry = entry.map_err(|e| crate::Error::Invalid(e.to_string()))?;
        let relative = entry.path().strip_prefix(from).unwrap_or(entry.path());
        let target = to.join(relative);
        if entry.file_type().is_dir() {
            std::fs::create_dir_all(&target)
                .context(|| format!("cannot create {}", target.display()))?;
        } else if entry.file_type().is_file() {
            copied += std::fs::copy(entry.path(), &target)
                .context(|| format!("cannot copy {}", entry.path().display()))?;
        }
    }
    Ok(copied)
}

/// Makes a string safe to use as a file name.
pub fn sanitize_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches('.').trim();
    if trimmed.is_empty() {
        "wallpaper".into()
    } else {
        trimmed.chars().take(120).collect()
    }
}

/// Turns a file name into a readable title: `misty_forest-4k.mp4` → `Misty forest 4k`.
pub fn title_from_file_name(name: &str) -> String {
    // `.mp4` has no stem: Rust treats it as a hidden file named ".mp4".
    let stem = match name.strip_prefix('.') {
        Some(rest) if !rest.contains('.') => String::new(),
        _ => Path::new(name)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default(),
    };
    let spaced: String = stem
        .chars()
        .map(|c| if c == '_' || c == '-' { ' ' } else { c })
        .collect();
    let collapsed = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = collapsed.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => "Untitled".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles() {
        assert_eq!(
            title_from_file_name("misty_forest-4k.mp4"),
            "Misty forest 4k"
        );
        assert_eq!(title_from_file_name(".mp4"), "Untitled");
    }

    #[test]
    fn sanitizes() {
        assert_eq!(sanitize_file_name("a/b:c?.mp4"), "a_b_c_.mp4");
        assert_eq!(sanitize_file_name("  ..  "), "wallpaper");
    }

    #[test]
    fn fingerprints_differ() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.bin");
        let b = dir.path().join("b.bin");
        std::fs::write(&a, vec![1u8; 3 * 1024 * 1024]).unwrap();
        std::fs::write(&b, vec![2u8; 3 * 1024 * 1024]).unwrap();
        assert_ne!(fingerprint(&a).unwrap(), fingerprint(&b).unwrap());
        assert_eq!(fingerprint(&a).unwrap(), fingerprint(&a).unwrap());
    }
}
