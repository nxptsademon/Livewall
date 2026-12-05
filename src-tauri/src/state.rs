use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use livewall_core::database::Database;
use livewall_core::paths::AppPaths;
use livewall_core::settings::Settings;
use livewall_core::wallpapers::Library;
use parking_lot::RwLock;

use crate::controller::Controller;

/// Shared application state, managed by Tauri.
pub struct AppState {
    pub paths: AppPaths,
    pub db: Arc<Database>,
    pub library: Arc<Library>,
    pub settings: Arc<RwLock<Settings>>,
    pub controller: Arc<Controller>,
    /// Set to stop a running import or background maintenance job.
    pub import_cancel: Arc<AtomicBool>,
    /// Serializes imports so progress events stay meaningful.
    pub import_lock: Arc<parking_lot::Mutex<()>>,
}
