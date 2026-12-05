//! LiveWall desktop application: library, settings, tray and the
//! supervisor of the wallpaper renderer process.

#[cfg(not(windows))]
compile_error!("LiveWall supports Windows 10 and Windows 11 only.");

mod commands;
mod controller;
mod error;
mod i18n;
mod logging;
mod paths;
#[path = "windows/mod.rs"]
mod platform;
mod renderer;
mod state;
mod thumbnails;
mod tray;

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use livewall_core::cache;
use livewall_core::database::Database;
use livewall_core::settings::{HardwareInfo, Settings, Theme};
use livewall_core::wallpapers::Library;
use parking_lot::{Mutex, RwLock};
use tauri::utils::config::WindowEffectsConfig;
use tauri::window::Effect;
use tauri::{AppHandle, Emitter, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_notification::NotificationExt;

use crate::controller::Controller;
use crate::platform::media::WindowsInspector;
use crate::state::AppState;

const MAIN_WINDOW: &str = "main";

pub fn run() {
    let silent = std::env::args().any(|arg| arg == "--silent");
    let paths = paths::resolve();
    if let Err(err) = paths.ensure() {
        fatal(&format!(
            "LiveWall cannot create its data folders.\n\n{err}"
        ));
        return;
    }
    let _log_guard = logging::init(&paths.logs());
    install_panic_hook();
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        portable = paths.portable,
        "starting"
    );

    let settings = Settings::load(&paths.settings());
    let db = match Database::open(&paths.database()) {
        Ok(db) => Arc::new(db),
        Err(err) => {
            tracing::error!("cannot open the library database: {err}");
            fatal(&format!(
                "LiveWall cannot open its library database.\n\n{err}"
            ));
            return;
        }
    };
    let library = Arc::new(Library::new(
        db.clone(),
        paths.clone(),
        Arc::new(WindowsInspector),
    ));
    let start_hidden = silent || settings.startup.start_minimized;
    platform::autostart::sync(settings.startup.launch_with_windows);
    let settings = Arc::new(RwLock::new(settings));
    let hardware = HardwareInfo {
        adapter: None,
        has_battery: platform::system::has_battery(),
        cpu_threads: std::thread::available_parallelism().map_or(4, |n| n.get()),
    };

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window(app)
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            commands::library::list_wallpapers,
            commands::library::get_wallpaper,
            commands::library::library_facets,
            commands::library::import_paths,
            commands::library::cancel_import,
            commands::library::add_url,
            commands::library::update_wallpaper,
            commands::library::delete_wallpapers,
            commands::library::duplicate_wallpaper,
            commands::library::export_wallpaper,
            commands::library::regenerate_thumbnail,
            commands::library::reveal_wallpaper,
            commands::collections::list_collections,
            commands::collections::create_collection,
            commands::collections::rename_collection,
            commands::collections::delete_collection,
            commands::collections::add_to_collection,
            commands::collections::remove_from_collection,
            commands::display::get_display_state,
            commands::display::apply_wallpaper,
            commands::display::clear_wallpaper,
            commands::display::set_layout,
            commands::display::playback,
            commands::display::update_render_settings,
            commands::display::set_paused,
            commands::display::toggle_mute,
            commands::display::next_wallpaper,
            commands::display::restart_renderer,
            commands::settings::get_settings,
            commands::settings::save_settings,
            commands::settings::get_system_info,
            commands::settings::get_cache_usage,
            commands::settings::clear_cache,
            commands::system::open_folder,
            commands::system::exit_app,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let controller = Controller::new(
                handle.clone(),
                db.clone(),
                library.clone(),
                settings.clone(),
                hardware,
            );
            app.manage(AppState {
                paths: paths.clone(),
                db,
                library: library.clone(),
                settings: settings.clone(),
                controller: controller.clone(),
                import_cancel: Arc::new(AtomicBool::new(false)),
                import_lock: Arc::new(Mutex::new(())),
            });

            let scope = app.asset_protocol_scope();
            let storage = library.storage_dir(&settings.read());
            let _ = std::fs::create_dir_all(&storage);
            for dir in [paths.thumbnails(), paths.default_storage(), storage] {
                if let Err(err) = scope.allow_directory(&dir, true) {
                    tracing::warn!("asset scope: {err}");
                }
            }

            controller.start(&paths);
            tray::create(&handle)?;
            if !start_hidden {
                create_main_window(&handle)?;
            }
            spawn_maintenance(handle, true);
            Ok(())
        });

    let app = match builder.build(tauri::generate_context!()) {
        Ok(app) => app,
        Err(err) => {
            tracing::error!("cannot start: {err}");
            fatal(&format!("LiveWall cannot start.\n\n{err}"));
            return;
        }
    };
    app.run(|app, event| match event {
        // Closing the window keeps LiveWall in the tray. The window (and
        // its WebView) is destroyed, so the tray-only state uses no UI memory.
        RunEvent::ExitRequested {
            code: None, api, ..
        } => {
            let keep = app
                .try_state::<AppState>()
                .is_some_and(|state| state.settings.read().startup.minimize_to_tray);
            if keep {
                api.prevent_exit();
            }
        }
        RunEvent::Exit => {
            if let Some(state) = app.try_state::<AppState>() {
                state
                    .import_cancel
                    .store(true, std::sync::atomic::Ordering::Relaxed);
                state.controller.shutdown();
            }
            tracing::info!("exited");
        }
        _ => {}
    });
}

/// Shows (creating if needed) and focuses the main window.
pub(crate) fn show_main_window(app: &AppHandle) {
    match app.get_webview_window(MAIN_WINDOW) {
        Some(window) => {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
        }
        None => {
            if let Err(err) = create_main_window(app) {
                tracing::error!("cannot open the main window: {err}");
            }
        }
    }
}

fn create_main_window(app: &AppHandle) -> tauri::Result<()> {
    let theme = match app
        .try_state::<AppState>()
        .map(|s| s.settings.read().appearance.theme)
    {
        Some(Theme::Dark) => Some(tauri::Theme::Dark),
        Some(Theme::Light) => Some(tauri::Theme::Light),
        _ => None,
    };
    let mica = platform::version::is_windows_11();
    let mut builder =
        WebviewWindowBuilder::new(app, MAIN_WINDOW, WebviewUrl::App("index.html".into()))
            .title("LiveWall")
            .inner_size(1200.0, 780.0)
            .min_inner_size(880.0, 600.0)
            .center()
            .decorations(false)
            .shadow(true)
            .visible(false)
            .theme(theme);
    if mica {
        // Windows 11: the Mica backdrop shows through the transparent page.
        builder = builder.transparent(true).effects(WindowEffectsConfig {
            effects: vec![Effect::Mica],
            ..Default::default()
        });
    }
    let window = builder.build()?;
    // The page shows the window after its first paint. If it fails to load,
    // show it anyway so the app never seems to hang.
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(4));
        if !window.is_visible().unwrap_or(true) {
            let _ = window.show();
        }
    });
    Ok(())
}

/// Background housekeeping: bundled wallpapers, missing thumbnails and the
/// cache size limit.
pub(crate) fn spawn_maintenance(app: AppHandle, startup: bool) {
    let spawned = std::thread::Builder::new()
        .name("maintenance".into())
        .spawn(move || {
            let Some(state) = app.try_state::<AppState>() else {
                return;
            };
            let settings = state.settings.read().clone();
            let mut changed = false;
            if startup {
                if let Ok(dir) = app.path().resource_dir() {
                    match state
                        .library
                        .install_builtin(&dir.join("wallpapers"), &settings)
                    {
                        Ok(count) => changed |= count > 0,
                        Err(err) => tracing::warn!("bundled wallpapers: {err}"),
                    }
                }
            }
            let limit = u64::from(settings.cache.max_size_mb) * 1024 * 1024;
            match cache::enforce(&state.db, &state.paths, limit) {
                Ok(freed) if freed > 0 => tracing::info!(freed, "cache trimmed"),
                Ok(_) => {}
                Err(err) => tracing::warn!("cache cleanup: {err}"),
            }
            if startup {
                match state
                    .library
                    .restore_thumbnails(settings.cache.thumbnail_width, &state.import_cancel)
                {
                    Ok(count) => changed |= count > 0,
                    Err(err) => tracing::warn!("thumbnails: {err}"),
                }
            }
            if changed {
                let _ = app.emit("library-changed", ());
                tray::rebuild(&app);
            }
        });
    if let Err(err) = spawned {
        tracing::warn!("cannot start maintenance: {err}");
    }
}

pub(crate) fn notify(app: &AppHandle, title: &str, body: &str) {
    if let Err(err) = app.notification().builder().title(title).body(body).show() {
        tracing::debug!("notification failed: {err}");
    }
}

fn install_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!("panic: {info}");
        default(info);
    }));
}

fn fatal(message: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
    let text = platform::Wide::new(message);
    let caption = platform::Wide::new("LiveWall");
    unsafe {
        MessageBoxW(None, text.pcwstr(), caption.pcwstr(), MB_OK | MB_ICONERROR);
    }
}
