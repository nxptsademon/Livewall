//! `.livewall` packages: a zip archive with a `livewall.json` manifest and
//! the wallpaper content. Designed as the exchange format for sharing,
//! backups and future marketplace / workshop downloads.

use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use livewall_protocol::{RenderSettings, WallpaperKind};
use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::error::{Error, IoContext, Result};
use crate::models::Wallpaper;
use crate::utils::now_ms;

pub const EXTENSION: &str = "livewall";
pub const MANIFEST: &str = "livewall.json";
pub const FORMAT: u32 = 1;
/// Upper bound for extracted content, guarding against zip bombs.
const MAX_EXTRACTED: u64 = 8 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub format: u32,
    pub title: String,
    pub kind: WallpaperKind,
    /// Entry file relative to the package root, or the URL for web links.
    pub entry: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub settings: RenderSettings,
    #[serde(default)]
    pub created_at: i64,
}

/// Files that make up a wallpaper: the entry file, or the whole folder for
/// HTML wallpapers with assets.
pub fn content_root(wallpaper: &Wallpaper) -> Option<(PathBuf, PathBuf)> {
    if wallpaper.kind == WallpaperKind::Url {
        return None;
    }
    let entry = PathBuf::from(&wallpaper.location);
    let parent = entry.parent()?.to_path_buf();
    let is_index = entry
        .file_name()
        .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("index.html"));
    if wallpaper.kind == WallpaperKind::Web && (is_index || wallpaper.managed) {
        Some((parent, entry))
    } else {
        Some((entry.clone(), entry))
    }
}

pub fn export(wallpaper: &Wallpaper, destination: &Path) -> Result<()> {
    let mut manifest = Manifest {
        format: FORMAT,
        title: wallpaper.title.clone(),
        kind: wallpaper.kind,
        entry: wallpaper.location.clone(),
        category: wallpaper.category.clone(),
        description: wallpaper.description.clone(),
        author: wallpaper.author.clone(),
        tags: wallpaper.tags.clone(),
        settings: wallpaper.settings,
        created_at: now_ms(),
    };
    let tmp = destination.with_extension("livewall.tmp");
    let file = File::create(&tmp).context(|| format!("cannot create {}", tmp.display()))?;
    let mut zip = ZipWriter::new(BufWriter::new(file));
    let stored = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Stored)
        .large_file(true);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    if let Some((root, entry)) = content_root(wallpaper) {
        if root.is_dir() {
            manifest.entry = relative_name(&root, &entry)?;
            for item in walkdir::WalkDir::new(&root)
                .follow_links(false)
                .into_iter()
                .filter_map(|e| e.ok())
            {
                if !item.file_type().is_file() {
                    continue;
                }
                let name = relative_name(&root, item.path())?;
                add_file(
                    &mut zip,
                    &name,
                    item.path(),
                    options_for(item.path(), stored, deflated),
                )?;
            }
        } else {
            let name = entry
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .ok_or_else(|| Error::Package("the wallpaper has no file name".into()))?;
            manifest.entry = format!("content/{name}");
            add_file(
                &mut zip,
                &manifest.entry,
                &entry,
                options_for(&entry, stored, deflated),
            )?;
        }
    }

    zip.start_file(MANIFEST, deflated)?;
    zip.write_all(serde_json::to_string_pretty(&manifest)?.as_bytes())
        .context(|| "cannot write manifest".to_string())?;
    zip.finish()?
        .flush()
        .context(|| format!("cannot write {}", tmp.display()))?;
    std::fs::rename(&tmp, destination)
        .context(|| format!("cannot write {}", destination.display()))?;
    Ok(())
}

/// Already-compressed media is stored, text assets are deflated.
fn options_for(
    path: &Path,
    stored: SimpleFileOptions,
    deflated: SimpleFileOptions,
) -> SimpleFileOptions {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "mp4" | "webm" | "mov" | "mkv" | "m4v" | "avi" | "wmv" | "gif" | "png" | "jpg" | "jpeg"
        | "webp" | "mp3" | "ogg" | "woff" | "woff2" => stored,
        _ => deflated,
    }
}

fn add_file<W: Write + std::io::Seek>(
    zip: &mut ZipWriter<W>,
    name: &str,
    path: &Path,
    options: SimpleFileOptions,
) -> Result<()> {
    zip.start_file(name, options)?;
    let mut input =
        BufReader::new(File::open(path).context(|| format!("cannot read {}", path.display()))?);
    std::io::copy(&mut input, zip).context(|| format!("cannot pack {}", path.display()))?;
    Ok(())
}

fn relative_name(root: &Path, path: &Path) -> Result<String> {
    let relative = path
        .strip_prefix(root)
        .map_err(|_| Error::Package(format!("{} is outside the package", path.display())))?;
    Ok(relative
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/"))
}

/// Reads only the manifest. `package` is a `.livewall` archive or an
/// unpacked package folder containing `livewall.json`.
pub fn read_manifest(package: &Path) -> Result<Manifest> {
    let raw = if package.is_dir() {
        std::fs::read_to_string(package.join(MANIFEST))
            .context(|| format!("cannot read {}", package.join(MANIFEST).display()))?
    } else {
        let file =
            File::open(package).context(|| format!("cannot open {}", package.display()))?;
        let mut archive = ZipArchive::new(BufReader::new(file))?;
        let mut raw = String::new();
        archive
            .by_name(MANIFEST)
            .map_err(|_| Error::Package("the package has no livewall.json manifest".into()))?
            .read_to_string(&mut raw)
            .context(|| "cannot read manifest".to_string())?;
        raw
    };
    let manifest: Manifest = serde_json::from_str(&raw)?;
    if manifest.format > FORMAT {
        return Err(Error::Package(
            "the package was made by a newer LiveWall version".into(),
        ));
    }
    Ok(manifest)
}

/// Extracts a package into `destination` and returns its manifest together
/// with the absolute entry location.
pub fn extract(package: &Path, destination: &Path) -> Result<(Manifest, String)> {
    let manifest = read_manifest(package)?;
    if package.is_dir() {
        crate::utils::copy_dir(package, destination)?;
        let _ = std::fs::remove_file(destination.join(MANIFEST));
        let location = entry_location(&manifest, destination)?;
        return Ok((manifest, location));
    }
    let file = File::open(package).context(|| format!("cannot open {}", package.display()))?;
    let mut archive = ZipArchive::new(BufReader::new(file))?;
    std::fs::create_dir_all(destination)
        .context(|| format!("cannot create {}", destination.display()))?;
    let mut total = 0u64;
    for index in 0..archive.len() {
        let mut item = archive.by_index(index)?;
        let Some(relative) = item.enclosed_name() else {
            return Err(Error::Package(format!(
                "unsafe path in package: {}",
                item.name().unwrap_or_default()
            )));
        };
        if relative == Path::new(MANIFEST) {
            continue;
        }
        let target = destination.join(relative);
        if item.is_dir() {
            std::fs::create_dir_all(&target)
                .context(|| format!("cannot create {}", target.display()))?;
            continue;
        }
        total += item.size();
        if total > MAX_EXTRACTED {
            return Err(Error::Package("the package is too large".into()));
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .context(|| format!("cannot create {}", parent.display()))?;
        }
        let mut output = BufWriter::new(
            File::create(&target).context(|| format!("cannot create {}", target.display()))?,
        );
        std::io::copy(&mut item, &mut output)
            .context(|| format!("cannot extract {}", target.display()))?;
    }

    let location = entry_location(&manifest, destination)?;
    Ok((manifest, location))
}

/// Absolute location of the manifest's entry inside `root` (or the URL).
fn entry_location(manifest: &Manifest, root: &Path) -> Result<String> {
    Ok(if manifest.kind == WallpaperKind::Url {
        manifest.entry.clone()
    } else {
        let entry = Path::new(&manifest.entry);
        if entry.is_absolute()
            || entry
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(Error::Package("invalid entry in manifest".into()));
        }
        let path = root.join(entry);
        if !path.is_file() {
            return Err(Error::Package(format!(
                "the entry file {} is missing",
                manifest.entry
            )));
        }
        path.to_string_lossy().into_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::WallpaperOrigin;

    fn wallpaper(location: &Path, kind: WallpaperKind) -> Wallpaper {
        Wallpaper {
            id: "id".into(),
            title: "Rain".into(),
            kind,
            location: location.to_string_lossy().into_owned(),
            managed: true,
            content_hash: None,
            file_size: 0,
            width: None,
            height: None,
            fps: None,
            duration_ms: None,
            codec: None,
            file_created_at: None,
            imported_at: 0,
            last_used_at: None,
            use_count: 0,
            favorite: false,
            category: "Weather".into(),
            description: String::new(),
            author: "me".into(),
            tags: vec!["rain".into()],
            collections: vec![],
            settings: RenderSettings::default(),
            thumbnail: None,
            origin: WallpaperOrigin::Local,
            origin_ref: None,
        }
    }

    #[test]
    fn single_file_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let media = dir.path().join("rain.mp4");
        std::fs::write(&media, b"video-bytes").unwrap();
        let package = dir.path().join("rain.livewall");
        export(&wallpaper(&media, WallpaperKind::Video), &package).unwrap();

        let out = dir.path().join("out");
        let (manifest, location) = extract(&package, &out).unwrap();
        assert_eq!(manifest.title, "Rain");
        assert_eq!(manifest.tags, vec!["rain".to_string()]);
        assert_eq!(std::fs::read(location).unwrap(), b"video-bytes");
    }

    #[test]
    fn web_folder_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let site = dir.path().join("site");
        std::fs::create_dir_all(site.join("js")).unwrap();
        std::fs::write(site.join("index.html"), b"<html>").unwrap();
        std::fs::write(site.join("js/app.js"), b"console.log(1)").unwrap();
        let package = dir.path().join("site.livewall");
        export(
            &wallpaper(&site.join("index.html"), WallpaperKind::Web),
            &package,
        )
        .unwrap();

        let out = dir.path().join("out");
        let (manifest, location) = extract(&package, &out).unwrap();
        assert_eq!(manifest.entry, "index.html");
        assert!(location.ends_with("index.html"));
        assert_eq!(
            std::fs::read(out.join("js/app.js")).unwrap(),
            b"console.log(1)"
        );
    }

    #[test]
    fn rejects_packages_without_manifest() {
        let dir = tempfile::tempdir().unwrap();
        let package = dir.path().join("bad.livewall");
        let mut zip = ZipWriter::new(File::create(&package).unwrap());
        zip.start_file("x.txt", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"x").unwrap();
        zip.finish().unwrap();
        assert!(matches!(read_manifest(&package), Err(Error::Package(_))));
    }

    #[test]
    fn unpacked_folder_package() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("aurora");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(source.join("aurora.hlsl"), b"float4 x;").unwrap();
        std::fs::write(source.join("preview.jpg"), b"jpg").unwrap();
        std::fs::write(
            source.join(MANIFEST),
            r#"{"format":1,"title":"Aurora","kind":"shader","entry":"aurora.hlsl"}"#,
        )
        .unwrap();
        let out = dir.path().join("out");
        let (manifest, location) = extract(&source, &out).unwrap();
        assert_eq!(manifest.title, "Aurora");
        assert_eq!(manifest.kind, WallpaperKind::Shader);
        assert!(location.ends_with("aurora.hlsl"));
        assert!(out.join("preview.jpg").is_file());
        assert!(!out.join(MANIFEST).exists());
    }
}
