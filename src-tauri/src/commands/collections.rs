use livewall_core::Collection;
use tauri::{AppHandle, Emitter};

use super::blocking;
use crate::error::{CommandError, CommandResult};

fn changed(app: &AppHandle) {
    let _ = app.emit("library-changed", ());
}

fn valid_name(name: &str) -> CommandResult<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(CommandError("The name cannot be empty.".into()));
    }
    Ok(name.chars().take(80).collect())
}

#[tauri::command]
pub async fn list_collections(app: AppHandle) -> CommandResult<Vec<Collection>> {
    blocking(app, |_, state| Ok(state.db.list_collections()?)).await
}

#[tauri::command]
pub async fn create_collection(app: AppHandle, name: String) -> CommandResult<Collection> {
    let name = valid_name(&name)?;
    blocking(app, move |app, state| {
        let collection = state.db.create_collection(&name)?;
        changed(app);
        Ok(collection)
    })
    .await
}

#[tauri::command]
pub async fn rename_collection(app: AppHandle, id: String, name: String) -> CommandResult<()> {
    let name = valid_name(&name)?;
    blocking(app, move |app, state| {
        state.db.rename_collection(&id, &name)?;
        changed(app);
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn delete_collection(app: AppHandle, id: String) -> CommandResult<()> {
    blocking(app, move |app, state| {
        state.db.delete_collection(&id)?;
        changed(app);
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn add_to_collection(
    app: AppHandle,
    id: String,
    wallpaper_ids: Vec<String>,
) -> CommandResult<()> {
    blocking(app, move |app, state| {
        state.db.add_to_collection(&id, &wallpaper_ids)?;
        changed(app);
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn remove_from_collection(
    app: AppHandle,
    id: String,
    wallpaper_ids: Vec<String>,
) -> CommandResult<()> {
    blocking(app, move |app, state| {
        state.db.remove_from_collection(&id, &wallpaper_ids)?;
        changed(app);
        Ok(())
    })
    .await
}
