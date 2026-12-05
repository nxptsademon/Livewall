//! User settings persisted as JSON (`settings.json`). Every field has a
//! default, so files written by older versions keep loading.

mod profiles;

pub use profiles::{detect_profile, HardwareInfo, PerformanceProfile};

use std::path::{Path, PathBuf};

use livewall_protocol::{FitMode, GpuPreference, PerformanceConfig};
use serde::{Deserialize, Serialize};

use crate::error::{IoContext, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    System,
    Dark,
    Light,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Appearance {
    pub theme: Theme,
    /// Accent colour as `#rrggbb`.
    pub accent: String,
    /// BCP-47 language tag; `system` follows Windows.
    pub language: String,
    pub reduce_motion: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            accent: "#3b82f6".into(),
            language: "system".into(),
            reduce_motion: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Startup {
    pub launch_with_windows: bool,
    /// Start in the tray without opening the main window.
    pub start_minimized: bool,
    pub restore_wallpaper: bool,
    /// Closing the window keeps LiveWall running in the tray.
    pub minimize_to_tray: bool,
}

impl Default for Startup {
    fn default() -> Self {
        Self {
            launch_with_windows: false,
            start_minimized: false,
            restore_wallpaper: true,
            minimize_to_tray: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PerformanceSettings {
    pub profile: PerformanceProfile,
    /// Used when `profile` is `Custom`.
    pub custom: PerformanceConfig,
    pub gpu_preference: GpuPreference,
}

impl Default for PerformanceSettings {
    fn default() -> Self {
        Self {
            profile: PerformanceProfile::Auto,
            custom: PerformanceConfig::default(),
            gpu_preference: GpuPreference::Auto,
        }
    }
}

impl PerformanceSettings {
    /// Renderer configuration for the selected profile.
    pub fn resolve(&self, hardware: &HardwareInfo) -> (PerformanceProfile, PerformanceConfig) {
        let profile = match self.profile {
            PerformanceProfile::Auto => detect_profile(hardware),
            other => other,
        };
        let mut config = match profile {
            PerformanceProfile::Custom => self.custom.sanitized(),
            other => other.preset(),
        };
        config.gpu_preference = self.gpu_preference;
        (profile, config)
    }
}

/// Defaults applied to newly imported wallpapers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PlaybackDefaults {
    pub fit: FitMode,
    pub muted: bool,
    pub volume: f32,
}

impl Default for PlaybackDefaults {
    fn default() -> Self {
        Self {
            fit: FitMode::Fill,
            muted: true,
            volume: 0.5,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AutoPauseSettings {
    /// A fullscreen application covers the monitor.
    pub fullscreen: bool,
    /// A maximised window covers the monitor's work area.
    pub maximized: bool,
    /// A game (exclusive fullscreen Direct3D, or a listed executable) runs.
    pub games: bool,
    /// Running on battery (laptop unplugged).
    pub on_battery: bool,
    pub battery_saver: bool,
    pub low_battery: bool,
    pub low_battery_threshold: u8,
    pub remote_desktop: bool,
    /// Executable names (e.g. `eldenring.exe`) treated as games.
    pub game_executables: Vec<String>,
}

impl Default for AutoPauseSettings {
    fn default() -> Self {
        Self {
            fullscreen: true,
            maximized: true,
            games: true,
            on_battery: false,
            battery_saver: true,
            low_battery: true,
            low_battery_threshold: 20,
            remote_desktop: true,
            game_executables: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct NotificationSettings {
    pub enabled: bool,
    pub auto_pause: bool,
    pub errors: bool,
    pub imports: bool,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            auto_pause: false,
            errors: true,
            imports: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LibrarySettings {
    /// Folder for imported wallpapers; `None` uses the default location.
    pub storage_dir: Option<PathBuf>,
    /// Copy imported files into the storage folder (otherwise reference
    /// them where they are).
    pub copy_on_import: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CacheSettings {
    pub max_size_mb: u32,
    pub thumbnail_width: u32,
}

impl Default for CacheSettings {
    fn default() -> Self {
        Self {
            max_size_mb: 512,
            thumbnail_width: 480,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub appearance: Appearance,
    pub startup: Startup,
    pub performance: PerformanceSettings,
    pub playback: PlaybackDefaults,
    pub auto_pause: AutoPauseSettings,
    pub notifications: NotificationSettings,
    pub library: LibrarySettings,
    pub cache: CacheSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            appearance: Appearance::default(),
            startup: Startup::default(),
            performance: PerformanceSettings::default(),
            playback: PlaybackDefaults::default(),
            auto_pause: AutoPauseSettings::default(),
            notifications: NotificationSettings::default(),
            library: LibrarySettings {
                storage_dir: None,
                copy_on_import: true,
            },
            cache: CacheSettings::default(),
        }
    }
}

impl Settings {
    /// Loads settings, falling back to defaults if the file is missing or
    /// unreadable (a broken file is kept as `settings.json.bak`).
    pub fn load(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(raw) => match serde_json::from_str::<Settings>(&raw) {
                Ok(settings) => settings.sanitized(),
                Err(err) => {
                    tracing::warn!("settings file is invalid ({err}); using defaults");
                    let _ = std::fs::copy(path, path.with_extension("json.bak"));
                    Self::default()
                }
            },
            Err(_) => Self::default(),
        }
    }

    /// Atomically writes the settings file.
    pub fn save(&self, path: &Path) -> Result<()> {
        let raw = serde_json::to_string_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, raw).context(|| format!("cannot write {}", tmp.display()))?;
        std::fs::rename(&tmp, path).context(|| format!("cannot replace {}", path.display()))?;
        Ok(())
    }

    pub fn sanitized(mut self) -> Self {
        self.performance.custom = self.performance.custom.sanitized();
        self.playback.volume = self.playback.volume.clamp(0.0, 1.0);
        self.auto_pause.low_battery_threshold = self.auto_pause.low_battery_threshold.clamp(5, 80);
        self.auto_pause.game_executables = self
            .auto_pause
            .game_executables
            .iter()
            .map(|e| e.trim().to_ascii_lowercase())
            .filter(|e| !e.is_empty())
            .collect();
        self.cache.max_size_mb = self.cache.max_size_mb.clamp(64, 16384);
        self.cache.thumbnail_width = self.cache.thumbnail_width.clamp(240, 960);
        if !is_hex_color(&self.appearance.accent) {
            self.appearance.accent = Appearance::default().accent;
        }
        self
    }
}

fn is_hex_color(value: &str) -> bool {
    value.len() == 7 && value.starts_with('#') && value[1..].chars().all(|c| c.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_partial_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut settings = Settings::default();
        settings.appearance.theme = Theme::Dark;
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);

        std::fs::write(
            &path,
            r#"{"appearance":{"accent":"nope"},"cache":{"maxSizeMb":1}}"#,
        )
        .unwrap();
        let loaded = Settings::load(&path);
        assert_eq!(loaded.appearance.accent, "#3b82f6");
        assert_eq!(loaded.cache.max_size_mb, 64);
        assert!(loaded.startup.minimize_to_tray);
    }

    #[test]
    fn invalid_file_falls_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        assert!(path.with_extension("json.bak").exists());
    }
}
