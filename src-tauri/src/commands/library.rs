use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use livewall_core::{ImportReport, Wallpaper, WallpaperOrigin, WallpaperPatch};
use livewall_protocol::WallpaperKind;
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_opener::OpenerExt;

use super::blocking;
use crate::error::{CommandError, CommandResult};
use crate::state::AppState;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Facets {
    tags: Vec<String>,
    categories: Vec<String>,
    count: u32,
}

/// Lets the UI load previews of wallpapers that live outside LiveWall's
/// own folders.
pub fn allow_preview(app: &AppHandle, wallpaper: &Wallpaper) {
    if wallpaper.kind == WallpaperKind::Url {
        return;
    }
    let scope = tauri::Manager::asset_protocol_scope(app);
    let path = Path::new(&wallpaper.location);
    let result = if wallpaper.kind == WallpaperKind::Web {
        match path.parent() {
            Some(dir) => scope.allow_directory(dir, true),
            None => Ok(()),
        }
    } else {
        scope.allow_file(path)
    };
    if let Err(err) = result {
        tracing::debug!("asset scope: {err}");
    }
}

pub fn library_changed(app: &AppHandle) {
    let _ = app.emit("library-changed", ());
    crate::tray::rebuild(app);
}

#[tauri::command]
pub async fn list_wallpapers(app: AppHandle) -> CommandResult<Vec<Wallpaper>> {
    blocking(app, |app, state| {
        let list = state.db.list_wallpapers(&state.paths.thumbnails())?;
        for wallpaper in list.iter().filter(|w| !w.managed) {
            allow_preview(app, wallpaper);
        }
        Ok(list)
    })
    .await
}

#[tauri::command]
pub async fn get_wallpaper(app: AppHandle, id: String) -> CommandResult<Wallpaper> {
    blocking(app, move |_, state| {
        Ok(state.db.get_wallpaper(&id, &state.paths.thumbnails())?)
    })
    .await
}

#[tauri::command]
pub async fn library_facets(app: AppHandle) -> CommandResult<Facets> {
    blocking(app, |_, state| {
        Ok(Facets {
            tags: state.db.all_tags()?,
            categories: state.db.all_categories()?,
            count: state.db.wallpaper_count()?,
        })
    })
    .await
}

/// Imports files, folders and `.livewall` packages, emitting
/// `import-progress` after every item.
#[tauri::command]
pub async fn import_paths(app: AppHandle, paths: Vec<String>) -> CommandResult<ImportReport> {
    blocking(app, move |app, state| {
        let _guard = state.import_lock.lock();
        state.import_cancel.store(false, Ordering::Relaxed);
        let settings = state.settings.read().clone();
        let inputs: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
        let report = state.library.import(
            &inputs,
            &settings,
            WallpaperOrigin::Local,
            &state.import_cancel,
            |progress| {
                let _ = app.emit("import-progress", progress);
            },
        );
        if !report.imported.is_empty() {
            library_changed(app);
        }
        if settings.notifications.enabled
            && settings.notifications.imports
            && report.imported.len() + report.failures.len() > 1
        {
            let strings = crate::i18n::strings(&settings.appearance.language);
            crate::notify(
                app,
                strings.import_title,
                &strings.import_summary(report.imported.len(), report.failures.len()),
            );
        }
        Ok(report)
    })
    .await
}

#[tauri::command]
pub fn cancel_import(state: State<'_, AppState>) {
    state.import_cancel.store(true, Ordering::Relaxed);
}

#[tauri::command]
pub async fn add_url(app: AppHandle, url: String, title: Option<String>) -> CommandResult<String> {
    let parsed = url.trim().to_string();
    if !(parsed.starts_with("https://") || parsed.starts_with("http://")) {
        return Err(CommandError(
            "Enter an address that starts with https:// or http://".into(),
        ));
    }
    blocking(app, move |app, state| {
        let settings = state.settings.read().clone();
        let id = state.library.add_url(
            &parsed,
            title.as_deref().filter(|t| !t.trim().is_empty()),
            &settings,
        )?;
        library_changed(app);
        Ok(id)
    })
    .await
}

#[tauri::command]
pub async fn update_wallpaper(
    app: AppHandle,
    id: String,
    patch: WallpaperPatch,
) -> CommandResult<Wallpaper> {
    blocking(app, move |app, state| {
        state.db.update_wallpaper(&id, &patch)?;
        let wallpaper = state.db.get_wallpaper(&id, &state.paths.thumbnails())?;
        library_changed(app);
        Ok(wallpaper)
    })
    .await
}

#[tauri::command]
pub async fn delete_wallpapers(app: AppHandle, ids: Vec<String>) -> CommandResult<()> {
    blocking(app, move |app, state| {
        state.controller.forget(&ids);
        let settings = state.settings.read().clone();
        let mut errors = Vec::new();
        for id in &ids {
            if let Err(err) = state.library.delete(id, &settings) {
                errors.push(err.to_string());
            }
        }
        library_changed(app);
        match errors.first() {
            Some(first) => Err(CommandError(first.clone())),
            None => Ok(()),
        }
    })
    .await
}

#[tauri::command]
pub async fn duplicate_wallpaper(app: AppHandle, id: String) -> CommandResult<String> {
    blocking(app, move |app, state| {
        let new_id = state.library.duplicate(&id)?;
        library_changed(app);
        Ok(new_id)
    })
    .await
}

#[tauri::command]
pub async fn export_wallpaper(
    app: AppHandle,
    id: String,
    destination: String,
) -> CommandResult<()> {
    blocking(app, move |_, state| {
        Ok(state.library.export(&id, Path::new(&destination))?)
    })
    .await
}

#[tauri::command]
pub async fn regenerate_thumbnail(app: AppHandle, id: String) -> CommandResult<Wallpaper> {
    blocking(app, move |app, state| {
        let wallpaper = state.db.get_wallpaper(&id, &state.paths.thumbnails())?;
        let width = state.settings.read().cache.thumbnail_width;
        state
            .library
            .generate_thumbnail(&id, wallpaper.kind, &wallpaper.location, width)?;
        let _ = state.library.refresh_metadata(&id);
        let wallpaper = state.db.get_wallpaper(&id, &state.paths.thumbnails())?;
        let _ = app.emit("library-changed", ());
        Ok(wallpaper)
    })
    .await
}

#[tauri::command]
pub async fn reveal_wallpaper(app: AppHandle, id: String) -> CommandResult<()> {
    blocking(app, move |app, state| {
        let wallpaper = state.db.get_wallpaper(&id, &state.paths.thumbnails())?;
        if wallpaper.kind == WallpaperKind::Url {
            return app
                .opener()
                .open_url(&wallpaper.location, None::<&str>)
                .map_err(|e| CommandError(e.to_string()));
        }
        app.opener()
            .reveal_item_in_dir(&wallpaper.location)
            .map_err(|e| CommandError(e.to_string()))
    })
    .await
}
