use livewall_protocol::{LayoutMode, PlaybackAction, RenderSettings};
use tauri::{AppHandle, State};

use super::blocking;
use crate::controller::DisplaySnapshot;
use crate::error::{CommandError, CommandResult};
use crate::state::AppState;

#[tauri::command]
pub fn get_display_state(state: State<'_, AppState>) -> DisplaySnapshot {
    state.controller.snapshot()
}

#[tauri::command]
pub async fn apply_wallpaper(
    app: AppHandle,
    id: String,
    monitor_id: Option<String>,
) -> CommandResult<()> {
    blocking(app, move |_, state| {
        state
            .controller
            .apply(&id, monitor_id.as_deref())
            .map_err(CommandError)
    })
    .await
}

#[tauri::command]
pub async fn clear_wallpaper(app: AppHandle, monitor_id: Option<String>) -> CommandResult<()> {
    blocking(app, move |_, state| {
        state.controller.clear(monitor_id.as_deref());
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn set_layout(app: AppHandle, layout: LayoutMode) -> CommandResult<()> {
    blocking(app, move |_, state| {
        state.controller.set_layout(layout);
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn playback(
    app: AppHandle,
    action: PlaybackAction,
    monitor_id: Option<String>,
) -> CommandResult<()> {
    blocking(app, move |_, state| {
        state.controller.playback(action, monitor_id.as_deref());
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn update_render_settings(
    app: AppHandle,
    monitor_id: Option<String>,
    settings: RenderSettings,
) -> CommandResult<()> {
    blocking(app, move |_, state| {
        state
            .controller
            .update_settings(monitor_id.as_deref(), settings);
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn set_paused(app: AppHandle, paused: bool) -> CommandResult<()> {
    blocking(app, move |_, state| {
        state.controller.set_user_paused(paused);
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn toggle_mute(app: AppHandle) -> CommandResult<()> {
    blocking(app, |_, state| {
        state.controller.toggle_mute();
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn next_wallpaper(app: AppHandle) -> CommandResult<()> {
    blocking(app, |_, state| {
        state.controller.next_wallpaper().map_err(CommandError)
    })
    .await
}

#[tauri::command]
pub async fn restart_renderer(app: AppHandle) -> CommandResult<()> {
    blocking(app, |_, state| {
        state.controller.restart_renderer(None);
        Ok(())
    })
    .await
}
