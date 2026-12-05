use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;

use super::blocking;
use crate::error::{CommandError, CommandResult};

/// Opens one of LiveWall's folders in Explorer.
#[tauri::command]
pub async fn open_folder(app: AppHandle, kind: String) -> CommandResult<()> {
    blocking(app, move |app, state| {
        let path = match kind.as_str() {
            "logs" => state.paths.logs(),
            "data" => state.paths.config_dir.clone(),
            "storage" => state.library.storage_dir(&state.settings.read()),
            other => return Err(CommandError(format!("unknown folder: {other}"))),
        };
        std::fs::create_dir_all(&path).map_err(|e| CommandError(e.to_string()))?;
        app.opener()
            .open_path(path.to_string_lossy(), None::<&str>)
            .map_err(|e| CommandError(e.to_string()))
    })
    .await
}

#[tauri::command]
pub fn exit_app(app: AppHandle) {
    app.exit(0);
}
