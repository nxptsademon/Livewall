use std::path::PathBuf;

use livewall_core::paths::AppPaths;

/// File next to the executable that switches LiveWall to portable mode.
pub const PORTABLE_MARKER: &str = "portable.flag";

/// Resolves data locations: `%APPDATA%\LiveWall` and `%LOCALAPPDATA%\LiveWall`,
/// or `.\data` next to the executable for the portable build.
pub fn resolve() -> AppPaths {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from));
    if let Some(dir) = exe_dir
        .as_ref()
        .filter(|dir| dir.join(PORTABLE_MARKER).exists())
    {
        return AppPaths::portable(dir);
    }
    let fallback = exe_dir.unwrap_or_else(|| PathBuf::from("."));
    let roaming = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| fallback.clone());
    let local = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or(fallback);
    AppPaths::new(roaming.join("LiveWall"), local.join("LiveWall"), false)
}
