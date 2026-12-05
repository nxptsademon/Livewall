//! Finds importable wallpapers in dropped files and folders.

use std::path::{Path, PathBuf};

use livewall_protocol::WallpaperKind;

use super::package::{EXTENSION as PACKAGE_EXTENSION, MANIFEST as PACKAGE_MANIFEST};
use crate::models::ImportFailure;

const MAX_DEPTH: usize = 6;
const MAX_CANDIDATES: usize = 5000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Candidate {
    /// A single media/shader/HTML file.
    File { path: PathBuf, kind: WallpaperKind },
    /// A folder whose `index.html` is the wallpaper entry point.
    WebFolder { dir: PathBuf },
    /// A `.livewall` package, or an unpacked package folder.
    Package { path: PathBuf },
}

impl Candidate {
    pub fn display_path(&self) -> &Path {
        match self {
            Candidate::File { path, .. } | Candidate::Package { path } => path,
            Candidate::WebFolder { dir } => dir,
        }
    }
}

pub fn collect(inputs: &[PathBuf]) -> (Vec<Candidate>, Vec<ImportFailure>) {
    let mut candidates = Vec::new();
    let mut failures = Vec::new();
    for input in inputs {
        if input.is_dir() {
            scan_dir(input, &mut candidates);
        } else if input.is_file() {
            match classify_file(input) {
                Some(candidate) => candidates.push(candidate),
                None => failures.push(ImportFailure {
                    path: input.to_string_lossy().into_owned(),
                    reason: "unsupported file type".into(),
                }),
            }
        } else {
            failures.push(ImportFailure {
                path: input.to_string_lossy().into_owned(),
                reason: "file not found".into(),
            });
        }
        if candidates.len() >= MAX_CANDIDATES {
            candidates.truncate(MAX_CANDIDATES);
            break;
        }
    }
    candidates.dedup();
    (candidates, failures)
}

fn classify_file(path: &Path) -> Option<Candidate> {
    let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
    if ext == PACKAGE_EXTENSION {
        return Some(Candidate::Package {
            path: path.to_path_buf(),
        });
    }
    let kind = WallpaperKind::from_extension(&ext)?;
    if kind == WallpaperKind::Web && is_index(path) {
        if let Some(dir) = path.parent().filter(|dir| has_assets(dir)) {
            return Some(Candidate::WebFolder {
                dir: dir.to_path_buf(),
            });
        }
    }
    Some(Candidate::File {
        path: path.to_path_buf(),
        kind,
    })
}

fn is_index(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("index.html"))
}

/// True when the folder holds more than just the HTML file.
fn has_assets(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .map(|entries| entries.filter_map(|e| e.ok()).take(2).count() > 1)
        .unwrap_or(false)
}

fn scan_dir(root: &Path, out: &mut Vec<Candidate>) {
    if root.join(PACKAGE_MANIFEST).is_file() {
        out.push(Candidate::Package {
            path: root.to_path_buf(),
        });
        return;
    }
    if root.join("index.html").is_file() {
        out.push(Candidate::WebFolder {
            dir: root.to_path_buf(),
        });
        return;
    }
    let mut walker = walkdir::WalkDir::new(root)
        .max_depth(MAX_DEPTH)
        .follow_links(false)
        .into_iter();
    while let Some(entry) = walker.next() {
        let Ok(entry) = entry else { continue };
        let name = entry.file_name().to_string_lossy();
        if entry.depth() > 0 && name.starts_with('.') {
            if entry.file_type().is_dir() {
                walker.skip_current_dir();
            }
            continue;
        }
        if entry.file_type().is_dir() {
            if entry.depth() > 0 && entry.path().join(PACKAGE_MANIFEST).is_file() {
                out.push(Candidate::Package {
                    path: entry.path().to_path_buf(),
                });
                walker.skip_current_dir();
            } else if entry.depth() > 0 && entry.path().join("index.html").is_file() {
                out.push(Candidate::WebFolder {
                    dir: entry.path().to_path_buf(),
                });
                walker.skip_current_dir();
            }
            continue;
        }
        if !entry.file_type().is_file() {
            continue;
        }
        // Loose HTML files inside scanned folders are usually documentation.
        match classify_file(entry.path()) {
            Some(Candidate::File {
                kind: WallpaperKind::Web,
                ..
            })
            | None => {}
            Some(candidate) => out.push(candidate),
        }
        if out.len() >= MAX_CANDIDATES {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_folders() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("a.mp4"), b"x").unwrap();
        std::fs::write(root.join("b.txt"), b"x").unwrap();
        std::fs::write(root.join("readme.html"), b"x").unwrap();
        std::fs::create_dir_all(root.join("site/js")).unwrap();
        std::fs::write(root.join("site/index.html"), b"x").unwrap();
        std::fs::write(root.join("site/js/app.js"), b"x").unwrap();
        std::fs::write(root.join("site/clip.mp4"), b"x").unwrap();
        std::fs::create_dir_all(root.join(".hidden")).unwrap();
        std::fs::write(root.join(".hidden/c.gif"), b"x").unwrap();
        std::fs::create_dir_all(root.join("nested")).unwrap();
        std::fs::write(root.join("nested/d.GIF"), b"x").unwrap();

        let (mut candidates, failures) = collect(&[root.to_path_buf()]);
        candidates.sort_by(|a, b| a.display_path().cmp(b.display_path()));
        assert!(failures.is_empty());
        assert_eq!(
            candidates,
            vec![
                Candidate::File {
                    path: root.join("a.mp4"),
                    kind: WallpaperKind::Video
                },
                Candidate::File {
                    path: root.join("nested/d.GIF"),
                    kind: WallpaperKind::Gif
                },
                Candidate::WebFolder {
                    dir: root.join("site")
                },
            ]
        );
    }

    #[test]
    fn classifies_files() {
        let dir = tempfile::tempdir().unwrap();
        let html = dir.path().join("clock.html");
        std::fs::write(&html, b"x").unwrap();
        let unknown = dir.path().join("x.exe");
        std::fs::write(&unknown, b"x").unwrap();
        let (candidates, failures) =
            collect(&[html.clone(), unknown, dir.path().join("missing.mp4")]);
        assert_eq!(
            candidates,
            vec![Candidate::File {
                path: html,
                kind: WallpaperKind::Web
            }]
        );
        assert_eq!(failures.len(), 2);
    }
}
