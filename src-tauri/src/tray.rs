//! System tray icon and menu.
//!
//! Menu objects live on the main thread. Other threads only post closures
//! to it (`run_on_main_thread` does not wait), so a thread holding
//! application locks can never deadlock against the UI thread.

use std::sync::Arc;

use parking_lot::Mutex;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

use crate::state::AppState;

const TRAY_ID: &str = "livewall";
const RECENT_PREFIX: &str = "recent:";
const RECENT_COUNT: usize = 8;

#[derive(Default)]
pub struct TrayItems {
    pause: Option<CheckMenuItem<Wry>>,
    mute: Option<CheckMenuItem<Wry>>,
    /// Last state shown, to skip redundant updates.
    shown: Option<(bool, bool)>,
}

pub type TrayState = Arc<Mutex<TrayItems>>;

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    app.manage::<TrayState>(Arc::default());
    let menu = Menu::new(app)?;
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("LiveWall")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| on_menu(app, event.id().as_ref()))
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                crate::show_main_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    rebuild(app);
    Ok(())
}

/// Rebuilds the menu (language or recent wallpapers changed).
pub fn rebuild(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let Some(state) = app.try_state::<AppState>() else {
            return;
        };
        let language = state.settings.read().appearance.language.clone();
        let thumbs = state.paths.thumbnails();
        let mut recent: Vec<(String, String)> = state
            .db
            .list_wallpapers(&thumbs)
            .map(|mut list| {
                list.retain(|w| w.last_used_at.is_some());
                list.sort_by_key(|w| std::cmp::Reverse(w.last_used_at));
                list.into_iter().map(|w| (w.id, w.title)).collect()
            })
            .unwrap_or_default();
        recent.truncate(RECENT_COUNT);
        let snapshot = state.controller.snapshot();
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            if let Err(err) = build_menu(
                &handle,
                &language,
                &recent,
                snapshot.user_paused,
                snapshot.muted,
            ) {
                tracing::warn!("cannot build tray menu: {err}");
            }
        });
    });
}

fn build_menu(
    app: &AppHandle,
    language: &str,
    recent: &[(String, String)],
    paused: bool,
    muted: bool,
) -> tauri::Result<()> {
    let strings = crate::i18n::strings(language);
    let open = MenuItem::with_id(app, "open", strings.open, true, None::<&str>)?;
    let pause = CheckMenuItem::with_id(app, "pause", strings.pause, true, paused, None::<&str>)?;
    let mute = CheckMenuItem::with_id(app, "mute", strings.mute, true, muted, None::<&str>)?;
    let next = MenuItem::with_id(app, "next", strings.next, true, None::<&str>)?;
    let recent_menu = Submenu::with_id(app, "recent", strings.recent, true)?;
    if recent.is_empty() {
        recent_menu.append(&MenuItem::with_id(
            app,
            "recent-empty",
            strings.empty,
            false,
            None::<&str>,
        )?)?;
    }
    for (id, title) in recent {
        let label = if title.chars().count() > 48 {
            format!("{}…", title.chars().take(47).collect::<String>())
        } else {
            title.clone()
        };
        recent_menu.append(&MenuItem::with_id(
            app,
            format!("{RECENT_PREFIX}{id}"),
            label,
            true,
            None::<&str>,
        )?)?;
    }
    let exit = MenuItem::with_id(app, "exit", strings.exit, true, None::<&str>)?;
    let separator = || PredefinedMenuItem::separator(app);
    let menu = Menu::with_items(
        app,
        &[
            &open,
            &separator()?,
            &pause,
            &mute,
            &next,
            &recent_menu,
            &separator()?,
            &exit,
        ],
    )?;
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        tray.set_menu(Some(menu))?;
    }
    if let Some(items) = app.try_state::<TrayState>() {
        let mut items = items.lock();
        items.pause = Some(pause);
        items.mute = Some(mute);
        items.shown = Some((paused, muted));
    }
    Ok(())
}

/// Reflects the pause and mute state in the menu's check marks.
pub fn update_state(app: &AppHandle, paused: bool, muted: bool) {
    let Some(items) = app.try_state::<TrayState>() else {
        return;
    };
    let items = items.inner().clone();
    if items.lock().shown == Some((paused, muted)) {
        return;
    }
    let _ = app.run_on_main_thread(move || {
        let mut items = items.lock();
        if let Some(pause) = &items.pause {
            let _ = pause.set_checked(paused);
        }
        if let Some(mute) = &items.mute {
            let _ = mute.set_checked(muted);
        }
        items.shown = Some((paused, muted));
    });
}

fn on_menu(app: &AppHandle, id: &str) {
    match id {
        "open" => crate::show_main_window(app),
        "exit" => app.exit(0),
        _ => {
            let app = app.clone();
            let id = id.to_string();
            tauri::async_runtime::spawn_blocking(move || {
                let Some(state) = app.try_state::<AppState>() else {
                    return;
                };
                let controller = &state.controller;
                let result = match id.as_str() {
                    "pause" => {
                        controller.toggle_pause();
                        Ok(())
                    }
                    "mute" => {
                        controller.toggle_mute();
                        Ok(())
                    }
                    "next" => controller.next_wallpaper(),
                    other => match other.strip_prefix(RECENT_PREFIX) {
                        Some(wallpaper) => controller.apply(wallpaper, None),
                        None => Ok(()),
                    },
                };
                if let Err(err) = result {
                    tracing::warn!("tray action failed: {err}");
                }
                // Check items toggle themselves on click; re-sync them.
                let snapshot = controller.snapshot();
                if let Some(items) = app.try_state::<TrayState>() {
                    items.lock().shown = None;
                }
                update_state(&app, snapshot.user_paused, snapshot.muted);
            });
        }
    }
}
