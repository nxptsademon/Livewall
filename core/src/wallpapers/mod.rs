//! Library operations: import, delete, duplicate, export and thumbnails.

pub mod package;
pub mod scan;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use livewall_protocol::{RenderSettings, WallpaperKind};

use crate::database::Database;
use crate::error::{Error, IoContext, Result};
use crate::models::{
    ImportFailure, ImportProgress, ImportReport, MediaInfo, NewWallpaper, WallpaperOrigin,
};
use crate::paths::AppPaths;
use crate::settings::Settings;
use crate::utils::{self, now_ms};
use crate::MediaInspector;
use scan::Candidate;

/// Image names used as previews for HTML wallpapers.
const PREVIEW_NAMES: &[&str] = &["preview", "thumbnail", "cover", "screenshot"];
const PREVIEW_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "webp", "gif", "bmp"];

pub struct Library {
    db: Arc<Database>,
    paths: AppPaths,
    inspector: Arc<dyn MediaInspector>,
}

impl Library {
    pub fn new(db: Arc<Database>, paths: AppPaths, inspector: Arc<dyn MediaInspector>) -> Self {
        Self {
            db,
            paths,
            inspector,
        }
    }

    pub fn db(&self) -> &Database {
        &self.db
    }

    pub fn paths(&self) -> &AppPaths {
        &self.paths
    }

    pub fn storage_dir(&self, settings: &Settings) -> PathBuf {
        settings
            .library
            .storage_dir
            .clone()
            .unwrap_or_else(|| self.paths.default_storage())
    }

    /// Imports files, folders and packages. Progress is reported after every
    /// item; setting `cancel` stops after the current one.
    pub fn import(
        &self,
        inputs: &[PathBuf],
        settings: &Settings,
        origin: WallpaperOrigin,
        cancel: &AtomicBool,
        mut progress: impl FnMut(&ImportProgress),
    ) -> ImportReport {
        let (candidates, failures) = scan::collect(inputs);
        let mut report = ImportReport {
            failures,
            ..Default::default()
        };
        let mut state = ImportProgress {
            total: candidates.len(),
            failed: report.failures.len(),
            ..Default::default()
        };
        progress(&state);
        for candidate in candidates {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            state.current = Some(candidate.display_path().to_string_lossy().into_owned());
            progress(&state);
            match self.import_one(&candidate, settings, origin) {
                Ok(Imported::New(id)) => {
                    state.imported += 1;
                    report.imported.push(id);
                }
                Ok(Imported::Duplicate(id)) => {
                    state.duplicates += 1;
                    report.duplicates.push(id);
                }
                Err(err) => {
                    tracing::warn!(path = %candidate.display_path().display(), "import failed: {err}");
                    state.failed += 1;
                    report.failures.push(ImportFailure {
                        path: candidate.display_path().to_string_lossy().into_owned(),
                        reason: err.to_string(),
                    });
                }
            }
            state.processed += 1;
        }
        state.current = None;
        progress(&state);
        report
    }

    fn import_one(
        &self,
        candidate: &Candidate,
        settings: &Settings,
        origin: WallpaperOrigin,
    ) -> Result<Imported> {
        let hash = match candidate {
            Candidate::Package { path } if path.is_dir() => utils::fingerprint_dir(path)?,
            Candidate::File { path, .. } | Candidate::Package { path } => utils::fingerprint(path)?,
            Candidate::WebFolder { dir } => utils::fingerprint_dir(dir)?,
        };
        if let Some(existing) = self.db.find_by_hash(&hash)? {
            return Ok(Imported::Duplicate(existing));
        }

        let id = uuid::Uuid::new_v4().to_string();
        let storage = self.storage_dir(settings);
        let target_dir = storage.join(&id);
        let copy =
            settings.library.copy_on_import || matches!(candidate, Candidate::Package { .. });
        let result = self.materialize(candidate, &target_dir, copy, settings, &hash, origin);
        match result {
            Ok(new) => {
                self.db.insert_wallpaper(&id, &new)?;
                if let Err(err) = self.generate_thumbnail(
                    &id,
                    new.kind,
                    &new.location,
                    settings.cache.thumbnail_width,
                ) {
                    tracing::warn!(%id, "thumbnail generation failed: {err}");
                }
                Ok(Imported::New(id))
            }
            Err(err) => {
                if copy {
                    let _ = std::fs::remove_dir_all(&target_dir);
                }
                Err(err)
            }
        }
    }

    fn materialize(
        &self,
        candidate: &Candidate,
        target_dir: &Path,
        copy: bool,
        settings: &Settings,
        hash: &str,
        origin: WallpaperOrigin,
    ) -> Result<NewWallpaper> {
        let mut defaults = RenderSettings {
            fit: settings.playback.fit,
            ..Default::default()
        };
        defaults.playback.muted = settings.playback.muted;
        defaults.playback.volume = settings.playback.volume;

        let (kind, location, source_root, mut new) = match candidate {
            Candidate::File { path, kind } => {
                let location = if copy {
                    std::fs::create_dir_all(target_dir)
                        .context(|| format!("cannot create {}", target_dir.display()))?;
                    let name = utils::sanitize_file_name(
                        &path.file_name().unwrap_or_default().to_string_lossy(),
                    );
                    let target = target_dir.join(name);
                    std::fs::copy(path, &target)
                        .context(|| format!("cannot copy {}", path.display()))?;
                    target
                } else {
                    path.clone()
                };
                let title = utils::title_from_file_name(
                    &path.file_name().unwrap_or_default().to_string_lossy(),
                );
                (*kind, location, path.clone(), blank(title, defaults))
            }
            Candidate::WebFolder { dir } => {
                let location = if copy {
                    utils::copy_dir(dir, target_dir)?;
                    target_dir.join("index.html")
                } else {
                    dir.join("index.html")
                };
                let title = dir
                    .file_name()
                    .map(|n| utils::title_from_file_name(&n.to_string_lossy()))
                    .unwrap_or_default();
                (
                    WallpaperKind::Web,
                    location,
                    dir.clone(),
                    blank(title, defaults),
                )
            }
            Candidate::Package { path } => {
                let (manifest, location) = package::extract(path, target_dir)?;
                let mut new = blank(manifest.title.clone(), manifest.settings.sanitized());
                new.category = manifest.category;
                new.description = manifest.description;
                new.author = manifest.author;
                new.tags = manifest.tags;
                new.origin = WallpaperOrigin::Package;
                (manifest.kind, PathBuf::from(location), path.clone(), new)
            }
        };

        let media = if kind == WallpaperKind::Url {
            MediaInfo::default()
        } else {
            self.inspector.probe(&location, kind).unwrap_or_else(|err| {
                tracing::warn!(path = %location.display(), "metadata probe failed: {err}");
                MediaInfo::default()
            })
        };
        if let Some(title) = media
            .title
            .as_ref()
            .map(|t| t.trim())
            .filter(|t| !t.is_empty())
        {
            if new.origin != WallpaperOrigin::Package {
                new.title = title.chars().take(120).collect();
            }
        }
        let size_root = if kind == WallpaperKind::Web {
            location.parent().unwrap_or(&location)
        } else {
            &location
        };
        new.file_size = utils::path_size(size_root);
        new.file_created_at = std::fs::metadata(&source_root)
            .and_then(|m| m.created().or_else(|_| m.modified()))
            .ok()
            .and_then(utils::system_time_ms);
        new.kind = kind;
        new.location = location.to_string_lossy().into_owned();
        new.managed = copy;
        new.content_hash = Some(hash.to_string());
        new.media = media;
        if new.origin != WallpaperOrigin::Package {
            new.origin = origin;
        }
        Ok(new)
    }

    /// Adds a website wallpaper.
    pub fn add_url(&self, url: &str, title: Option<&str>, settings: &Settings) -> Result<String> {
        let url = url.trim();
        let scheme_ok = ["https://", "http://", "file:///"]
            .iter()
            .any(|s| url.to_ascii_lowercase().starts_with(s));
        if !scheme_ok || url.len() < 10 || url.contains(char::is_whitespace) {
            return Err(Error::Invalid(
                "enter a full http:// or https:// address".into(),
            ));
        }
        if let Some(existing) = self.db.find_by_location(url)? {
            return Ok(existing);
        }
        let host = url
            .split("://")
            .nth(1)
            .and_then(|rest| rest.split('/').next())
            .unwrap_or(url);
        let title = title
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .unwrap_or(host)
            .to_string();
        let mut defaults = RenderSettings::default();
        defaults.playback.muted = settings.playback.muted;
        defaults.playback.volume = settings.playback.volume;
        let mut new = blank(title, defaults);
        new.kind = WallpaperKind::Url;
        new.location = url.to_string();
        new.category = "Web".into();
        let id = uuid::Uuid::new_v4().to_string();
        self.db.insert_wallpaper(&id, &new)?;
        Ok(id)
    }

    /// Deletes a library entry. Files are removed only when LiveWall owns
    /// them and no other entry (duplicate) still uses them.
    pub fn delete(&self, id: &str, settings: &Settings) -> Result<()> {
        let wallpaper = self.db.get_wallpaper(id, &self.paths.thumbnails())?;
        self.db.delete_wallpaper(id)?;
        if let Some(thumbnail) = &wallpaper.thumbnail {
            let _ = std::fs::remove_file(thumbnail);
        }
        if wallpaper.managed && self.db.location_references(&wallpaper.location)? == 0 {
            let roots = [self.storage_dir(settings), self.paths.default_storage()];
            if let Some(owned) = owned_dir(Path::new(&wallpaper.location), &roots) {
                std::fs::remove_dir_all(&owned)
                    .context(|| format!("cannot delete {}", owned.display()))?;
            }
        }
        Ok(())
    }

    /// Creates a second entry for the same content (e.g. with different
    /// settings). The file itself is shared.
    pub fn duplicate(&self, id: &str) -> Result<String> {
        let original = self.db.get_wallpaper(id, &self.paths.thumbnails())?;
        let new_id = uuid::Uuid::new_v4().to_string();
        let new = NewWallpaper {
            title: format!("{} (copy)", original.title),
            kind: original.kind,
            location: original.location.clone(),
            managed: original.managed,
            content_hash: None,
            file_size: original.file_size,
            media: MediaInfo {
                width: original.width,
                height: original.height,
                fps: original.fps,
                duration_ms: original.duration_ms,
                codec: original.codec.clone(),
                title: None,
            },
            file_created_at: original.file_created_at,
            category: original.category.clone(),
            description: original.description.clone(),
            author: original.author.clone(),
            tags: original.tags.clone(),
            settings: original.settings,
            origin: original.origin,
            origin_ref: original.origin_ref.clone(),
        };
        self.db.insert_wallpaper(&new_id, &new)?;
        if let Some(thumbnail) = &original.thumbnail {
            let name = format!("{new_id}.jpg");
            if std::fs::copy(thumbnail, self.paths.thumbnails().join(&name)).is_ok() {
                self.db.set_thumbnail(&new_id, Some(&name))?;
            }
        }
        Ok(new_id)
    }

    pub fn export(&self, id: &str, destination: &Path) -> Result<()> {
        let wallpaper = self.db.get_wallpaper(id, &self.paths.thumbnails())?;
        package::export(&wallpaper, destination)
    }

    /// Renders (or re-renders) the thumbnail of one wallpaper.
    pub fn generate_thumbnail(
        &self,
        id: &str,
        kind: WallpaperKind,
        location: &str,
        width: u32,
    ) -> Result<()> {
        let (source, source_kind) = match kind {
            WallpaperKind::Url => return Ok(()),
            // Web and shader wallpapers can ship a preview image next to
            // their entry file (preview.jpg, thumbnail.png, ...).
            WallpaperKind::Web | WallpaperKind::Shader => match find_preview(Path::new(location)) {
                Some(preview) => (preview, WallpaperKind::Image),
                None => return Ok(()),
            },
            other => (PathBuf::from(location), other),
        };
        let name = format!("{id}.jpg");
        let output = self.paths.thumbnails().join(&name);
        self.inspector
            .thumbnail(&source, source_kind, &output, width)?;
        self.db.set_thumbnail(id, Some(&name))?;
        Ok(())
    }

    /// Recreates thumbnails that are missing (e.g. after cache cleanup).
    pub fn restore_thumbnails(&self, width: u32, cancel: &AtomicBool) -> Result<usize> {
        let mut restored = 0;
        for wallpaper in self.db.list_wallpapers(&self.paths.thumbnails())? {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            if wallpaper.thumbnail.is_some() || !Path::new(&wallpaper.location).exists() {
                continue;
            }
            match self.generate_thumbnail(&wallpaper.id, wallpaper.kind, &wallpaper.location, width)
            {
                Ok(()) => restored += 1,
                Err(err) => tracing::debug!(id = %wallpaper.id, "thumbnail unavailable: {err}"),
            }
        }
        Ok(restored)
    }

    /// Re-reads metadata for entries that have none (e.g. imported while a
    /// codec extension was missing).
    pub fn refresh_metadata(&self, id: &str) -> Result<()> {
        let wallpaper = self.db.get_wallpaper(id, &self.paths.thumbnails())?;
        if wallpaper.kind == WallpaperKind::Url {
            return Ok(());
        }
        let media = self
            .inspector
            .probe(Path::new(&wallpaper.location), wallpaper.kind)?;
        self.db.set_media_info(id, &media)
    }

    /// Installs the bundled sample wallpapers once.
    pub fn install_builtin(&self, dir: &Path, settings: &Settings) -> Result<usize> {
        const KEY: &str = "builtin_installed";
        const VERSION: u32 = 1;
        if self.db.get_value::<u32>(KEY)?.unwrap_or(0) >= VERSION || !dir.is_dir() {
            return Ok(0);
        }
        let inputs: Vec<PathBuf> = std::fs::read_dir(dir)
            .context(|| format!("cannot read {}", dir.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .collect();
        let mut builtin_settings = settings.clone();
        builtin_settings.library.copy_on_import = true;
        let report = self.import(
            &inputs,
            &builtin_settings,
            WallpaperOrigin::Builtin,
            &AtomicBool::new(false),
            |_| {},
        );
        for id in &report.imported {
            let _ = self.db.update_wallpaper(
                id,
                &crate::models::WallpaperPatch {
                    category: Some("Built-in".into()),
                    ..Default::default()
                },
            );
        }
        self.db.set_value(KEY, &VERSION)?;
        Ok(report.imported.len())
    }

    /// Records that a wallpaper was applied (recently used ordering).
    pub fn touch(&self, id: &str) {
        if let Err(err) = self.db.mark_used(id) {
            tracing::warn!("cannot update usage: {err}");
        }
    }

    pub fn import_timestamp() -> i64 {
        now_ms()
    }
}

enum Imported {
    New(String),
    Duplicate(String),
}

fn blank(title: String, settings: RenderSettings) -> NewWallpaper {
    NewWallpaper {
        title,
        kind: WallpaperKind::Image,
        location: String::new(),
        managed: false,
        content_hash: None,
        file_size: 0,
        media: MediaInfo::default(),
        file_created_at: None,
        category: String::new(),
        description: String::new(),
        author: String::new(),
        tags: Vec::new(),
        settings,
        origin: WallpaperOrigin::Local,
        origin_ref: None,
    }
}

/// The `<storage>/<id>` folder that owns `location`, if it is one of ours.
fn owned_dir(location: &Path, roots: &[PathBuf]) -> Option<PathBuf> {
    roots.iter().find_map(|root| {
        let relative = location.strip_prefix(root).ok()?;
        let first = relative.components().next()?;
        let dir = root.join(first.as_os_str());
        (dir.is_dir() && dir != *root).then_some(dir)
    })
}

fn find_preview(entry: &Path) -> Option<PathBuf> {
    let dir = entry.parent()?;
    let entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    PREVIEW_NAMES.iter().find_map(|name| {
        entries
            .iter()
            .find(|path| {
                let stem = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_ascii_lowercase());
                let ext = path
                    .extension()
                    .map(|e| e.to_string_lossy().to_ascii_lowercase());
                stem.as_deref() == Some(*name)
                    && ext
                        .as_deref()
                        .is_some_and(|e| PREVIEW_EXTENSIONS.contains(&e))
            })
            .cloned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeInspector;

    impl MediaInspector for FakeInspector {
        fn probe(&self, path: &Path, kind: WallpaperKind) -> Result<MediaInfo> {
            Ok(MediaInfo {
                width: Some(1920),
                height: Some(1080),
                title: (kind == WallpaperKind::Web).then(|| "Clock".to_string()),
                codec: path.extension().map(|e| e.to_string_lossy().into_owned()),
                ..Default::default()
            })
        }

        fn thumbnail(
            &self,
            _path: &Path,
            _kind: WallpaperKind,
            output: &Path,
            _width: u32,
        ) -> Result<()> {
            std::fs::write(output, b"jpeg").map_err(|e| Error::io("thumb", e))
        }
    }

    fn library(root: &Path) -> (Library, Settings) {
        let paths = AppPaths::new(root.join("config"), root.join("local"), false);
        paths.ensure().unwrap();
        let db = Arc::new(Database::open(&paths.database()).unwrap());
        (
            Library::new(db, paths, Arc::new(FakeInspector)),
            Settings::default(),
        )
    }

    #[test]
    fn import_copy_dedupe_duplicate_delete() {
        let dir = tempfile::tempdir().unwrap();
        let (library, settings) = library(dir.path());
        let media = dir.path().join("ocean_waves.mp4");
        std::fs::write(&media, b"not really a video").unwrap();

        let cancel = AtomicBool::new(false);
        let mut events = 0;
        let report = library.import(
            std::slice::from_ref(&media),
            &settings,
            WallpaperOrigin::Local,
            &cancel,
            |_| events += 1,
        );
        assert_eq!(report.imported.len(), 1);
        assert!(events >= 2);
        let id = &report.imported[0];
        let wallpaper = library
            .db()
            .get_wallpaper(id, &library.paths().thumbnails())
            .unwrap();
        assert_eq!(wallpaper.title, "Ocean waves");
        assert!(wallpaper.managed);
        assert!(wallpaper.thumbnail.is_some());
        assert!(Path::new(&wallpaper.location).starts_with(library.paths().default_storage()));

        let again = library.import(&[media], &settings, WallpaperOrigin::Local, &cancel, |_| {});
        assert_eq!(again.duplicates, vec![id.clone()]);

        let copy = library.duplicate(id).unwrap();
        library.delete(id, &settings).unwrap();
        assert!(
            Path::new(&wallpaper.location).exists(),
            "shared file must survive"
        );
        library.delete(&copy, &settings).unwrap();
        assert!(!Path::new(&wallpaper.location).exists());
        assert_eq!(library.db().wallpaper_count().unwrap(), 0);
    }

    #[test]
    fn web_folder_and_url() {
        let dir = tempfile::tempdir().unwrap();
        let (library, settings) = library(dir.path());
        let site = dir.path().join("my-clock");
        std::fs::create_dir_all(&site).unwrap();
        std::fs::write(site.join("index.html"), b"<title>Clock</title>").unwrap();
        std::fs::write(site.join("preview.png"), b"png").unwrap();
        let report = library.import(
            &[site],
            &settings,
            WallpaperOrigin::Local,
            &AtomicBool::new(false),
            |_| {},
        );
        let wallpaper = library
            .db()
            .get_wallpaper(&report.imported[0], &library.paths().thumbnails())
            .unwrap();
        assert_eq!(wallpaper.kind, WallpaperKind::Web);
        assert_eq!(wallpaper.title, "Clock");
        assert!(wallpaper.thumbnail.is_some());

        assert!(library.add_url("not a url", None, &settings).is_err());
        let id = library
            .add_url("https://example.com/live", None, &settings)
            .unwrap();
        assert_eq!(
            library
                .add_url("https://example.com/live", None, &settings)
                .unwrap(),
            id
        );
        let url = library
            .db()
            .get_wallpaper(&id, &library.paths().thumbnails())
            .unwrap();
        assert_eq!(url.title, "example.com");
    }

    #[test]
    fn reference_mode_never_deletes_user_files() {
        let dir = tempfile::tempdir().unwrap();
        let (library, mut settings) = library(dir.path());
        settings.library.copy_on_import = false;
        let media = dir.path().join("keep.gif");
        std::fs::write(&media, b"gif").unwrap();
        let report = library.import(
            std::slice::from_ref(&media),
            &settings,
            WallpaperOrigin::Local,
            &AtomicBool::new(false),
            |_| {},
        );
        library.delete(&report.imported[0], &settings).unwrap();
        assert!(media.exists());
    }
}
