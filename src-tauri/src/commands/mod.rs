//! Tauri commands invoked by the frontend. Anything that touches the disk
//! or the database runs on the blocking pool so the UI thread never waits.

pub mod collections;
pub mod display;
pub mod library;
pub mod settings;
pub mod system;

use tauri::{AppHandle, Manager};

use crate::error::{CommandError, CommandResult};
use crate::state::AppState;

/// Runs `job` on the blocking thread pool with access to the app state.
pub async fn blocking<T, F>(app: AppHandle, job: F) -> CommandResult<T>
where
    T: Send + 'static,
    F: FnOnce(&AppHandle, &AppState) -> CommandResult<T> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        job(&app, &state)
    })
    .await
    .map_err(|e| CommandError(e.to_string()))?
}
