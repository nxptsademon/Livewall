use std::sync::atomic::AtomicBool;

use livewall_core::cache::{self, CacheUsage};
use livewall_core::settings::{detect_profile, HardwareInfo, PerformanceProfile, Settings};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use super::blocking;
use crate::error::{CommandError, CommandResult};
use crate::platform::{autostart, version};
use crate::state::AppState;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemInfo {
    version: &'static str,
    portable: bool,
    windows_build: u32,
    windows11: bool,
    data_dir: String,
    local_dir: String,
    logs_dir: String,
    storage_dir: String,
    hardware: HardwareInfo,
    recommended_profile: PerformanceProfile,
    system_language: String,
    autostart: bool,
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Settings {
    state.settings.read().clone()
}

#[tauri::command]
pub async fn save_settings(app: AppHandle, settings: Settings) -> CommandResult<Settings> {
    blocking(app, move |app, state| {
        let new = settings.sanitized();
        new.save(&state.paths.settings())?;
        let old = std::mem::replace(&mut *state.settings.write(), new.clone());

        let mut warning = None;
        if old.startup.launch_with_windows != new.startup.launch_with_windows {
            if let Err(err) = autostart::set_enabled(new.startup.launch_with_windows) {
                warning = Some(err);
            }
        }
        if old.library.storage_dir != new.library.storage_dir {
            let dir = state.library.storage_dir(&new);
            if let Err(err) = std::fs::create_dir_all(&dir) {
                warning = Some(format!("The storage folder cannot be created: {err}"));
            }
            let _ = tauri::Manager::asset_protocol_scope(app).allow_directory(&dir, true);
        }
        state.controller.settings_changed(&old, &new);
        if old.appearance.language != new.appearance.language {
            crate::tray::rebuild(app);
        }
        if old.cache.max_size_mb > new.cache.max_size_mb {
            crate::spawn_maintenance(app.clone(), false);
        }
        let _ = app.emit("settings-changed", &new);
        match warning {
            Some(message) => Err(CommandError(message)),
            None => Ok(new),
        }
    })
    .await
}

#[tauri::command]
pub async fn get_system_info(app: AppHandle) -> CommandResult<SystemInfo> {
    blocking(app, |_, state| {
        let hardware = state.controller.hardware();
        let settings = state.settings.read().clone();
        Ok(SystemInfo {
            version: env!("CARGO_PKG_VERSION"),
            portable: state.paths.portable,
            windows_build: version::build_number(),
            windows11: version::is_windows_11(),
            data_dir: state.paths.config_dir.to_string_lossy().into_owned(),
            local_dir: state.paths.local_dir.to_string_lossy().into_owned(),
            logs_dir: state.paths.logs().to_string_lossy().into_owned(),
            storage_dir: state
                .library
                .storage_dir(&settings)
                .to_string_lossy()
                .into_owned(),
            recommended_profile: detect_profile(&hardware),
            hardware,
            system_language: crate::i18n::system_language(),
            autostart: autostart::is_enabled(),
        })
    })
    .await
}

#[tauri::command]
pub async fn get_cache_usage(app: AppHandle) -> CommandResult<CacheUsage> {
    blocking(app, |_, state| Ok(cache::usage(&state.paths))).await
}

/// Clears one cache. Thumbnails are rebuilt afterwards in the background.
#[tauri::command]
pub async fn clear_cache(app: AppHandle, kind: String) -> CommandResult<u64> {
    blocking(app, move |app, state| {
        let freed = match kind.as_str() {
            "thumbnails" => {
                let freed = cache::clear_thumbnails(&state.db, &state.paths)?;
                let _ = app.emit("library-changed", ());
                let width = state.settings.read().cache.thumbnail_width;
                let app = app.clone();
                std::thread::spawn(move || {
                    let state = tauri::Manager::state::<AppState>(&app);
                    if let Ok(count) = state
                        .library
                        .restore_thumbnails(width, &AtomicBool::new(false))
                    {
                        if count > 0 {
                            let _ = app.emit("library-changed", ());
                        }
                    }
                });
                freed
            }
            "webview" => cache::clear_webview(&state.paths),
            "logs" => cache::clear_logs(&state.paths),
            other => return Err(CommandError(format!("unknown cache: {other}"))),
        };
        Ok(freed)
    })
    .await
}
