//! Cache accounting and cleanup (thumbnails, WebView2 profile, logs).

use std::collections::HashSet;
use std::path::Path;

use serde::Serialize;

use crate::database::Database;
use crate::error::Result;
use crate::paths::AppPaths;
use crate::utils::path_size;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheUsage {
    pub thumbnails: u64,
    pub webview: u64,
    pub logs: u64,
    pub total: u64,
}

pub fn usage(paths: &AppPaths) -> CacheUsage {
    let thumbnails = path_size(&paths.thumbnails());
    let webview = path_size(&paths.webview_data());
    let logs = path_size(&paths.logs());
    CacheUsage {
        thumbnails,
        webview,
        logs,
        total: thumbnails + webview + logs,
    }
}

/// Removes orphaned thumbnails and, if the cache is above `max_bytes`,
/// evicts thumbnails of the least recently used wallpapers until it is
/// below 80 % of the limit. Evicted thumbnails are regenerated on demand.
pub fn enforce(db: &Database, paths: &AppPaths, max_bytes: u64) -> Result<u64> {
    let dir = paths.thumbnails();
    let usage = db.thumbnail_usage()?;
    let referenced: HashSet<&str> = usage
        .iter()
        .filter_map(|(_, file, _)| file.as_deref())
        .collect();
    let mut freed = 0;

    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.filter_map(|e| e.ok()) {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !referenced.contains(name.as_str()) {
                freed += remove(&entry.path());
            }
        }
    }

    let budget = max_bytes;
    let mut total = path_size(&dir) + path_size(&paths.webview_data());
    if total > budget {
        let target = budget / 10 * 8;
        let mut by_age: Vec<_> = usage.iter().filter(|(_, file, _)| file.is_some()).collect();
        by_age.sort_by_key(|(_, _, last)| *last);
        for (id, file, _) in by_age {
            if total <= target {
                break;
            }
            let removed = remove(&dir.join(file.as_deref().unwrap_or_default()));
            db.set_thumbnail(id, None)?;
            total = total.saturating_sub(removed);
            freed += removed;
        }
    }
    Ok(freed)
}

pub fn clear_thumbnails(db: &Database, paths: &AppPaths) -> Result<u64> {
    let mut freed = 0;
    for (id, file, _) in db.thumbnail_usage()? {
        if let Some(file) = file {
            freed += remove(&paths.thumbnails().join(file));
            db.set_thumbnail(&id, None)?;
        }
    }
    Ok(freed)
}

/// Deletes the HTML wallpaper browser profile. Call while the renderer is
/// stopped; locked files are skipped.
pub fn clear_webview(paths: &AppPaths) -> u64 {
    let dir = paths.webview_data();
    let before = path_size(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    before.saturating_sub(path_size(&dir))
}

/// Deletes log files except the newest of each kind.
pub fn clear_logs(paths: &AppPaths) -> u64 {
    let Ok(entries) = std::fs::read_dir(paths.logs()) else {
        return 0;
    };
    let mut files: Vec<_> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| Some((e.path(), e.metadata().ok()?.modified().ok()?)))
        .collect();
    files.sort_by_key(|entry| std::cmp::Reverse(entry.1));
    let mut seen_prefixes = HashSet::new();
    let mut freed = 0;
    for (path, _) in files {
        let prefix = path
            .file_name()
            .map(|n| {
                n.to_string_lossy()
                    .split('.')
                    .next()
                    .unwrap_or_default()
                    .to_string()
            })
            .unwrap_or_default();
        if seen_prefixes.insert(prefix) {
            continue;
        }
        freed += remove(&path);
    }
    freed
}

fn remove(path: &Path) -> u64 {
    let size = path.metadata().map(|m| m.len()).unwrap_or(0);
    match std::fs::remove_file(path) {
        Ok(()) => size,
        Err(_) => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::wallpapers_test_sample;

    #[test]
    fn evicts_orphans_and_old_entries() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::new(dir.path().join("c"), dir.path().join("l"), false);
        paths.ensure().unwrap();
        let db = Database::open_in_memory().unwrap();
        for (id, size) in [("old", 600usize), ("new", 600)] {
            db.insert_wallpaper(id, &wallpapers_test_sample(id))
                .unwrap();
            std::fs::write(
                paths.thumbnails().join(format!("{id}.jpg")),
                vec![0u8; size],
            )
            .unwrap();
            db.set_thumbnail(id, Some(&format!("{id}.jpg"))).unwrap();
        }
        db.mark_used("new").unwrap();
        std::fs::write(paths.thumbnails().join("orphan.jpg"), vec![0u8; 100]).unwrap();

        let freed = enforce(&db, &paths, 1000).unwrap();
        assert_eq!(freed, 700);
        assert!(!paths.thumbnails().join("old.jpg").exists());
        assert!(paths.thumbnails().join("new.jpg").exists());
        assert_eq!(usage(&paths).thumbnails, 600);
    }
}
