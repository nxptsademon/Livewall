use std::path::{Path, PathBuf};

use crate::error::{IoContext, Result};

/// Every location LiveWall reads or writes.
#[derive(Debug, Clone)]
pub struct AppPaths {
    /// Roaming configuration: database and settings.
    pub config_dir: PathBuf,
    /// Machine-local data: caches and logs.
    pub local_dir: PathBuf,
    pub portable: bool,
}

impl AppPaths {
    pub fn new(config_dir: PathBuf, local_dir: PathBuf, portable: bool) -> Self {
        Self {
            config_dir,
            local_dir,
            portable,
        }
    }

    /// Layout used by the portable build: everything next to the executable.
    pub fn portable(base: &Path) -> Self {
        let data = base.join("data");
        Self {
            config_dir: data.clone(),
            local_dir: data,
            portable: true,
        }
    }

    pub fn database(&self) -> PathBuf {
        self.config_dir.join("library.db")
    }

    pub fn settings(&self) -> PathBuf {
        self.config_dir.join("settings.json")
    }

    pub fn cache_dir(&self) -> PathBuf {
        self.local_dir.join("cache")
    }

    pub fn thumbnails(&self) -> PathBuf {
        self.cache_dir().join("thumbnails")
    }

    /// WebView2 profile used by HTML wallpapers.
    pub fn webview_data(&self) -> PathBuf {
        self.cache_dir().join("webview")
    }

    pub fn logs(&self) -> PathBuf {
        self.local_dir.join("logs")
    }

    /// Default folder for imported wallpapers.
    pub fn default_storage(&self) -> PathBuf {
        self.local_dir.join("library")
    }

    pub fn ensure(&self) -> Result<()> {
        for dir in [
            self.config_dir.clone(),
            self.thumbnails(),
            self.logs(),
            self.default_storage(),
        ] {
            std::fs::create_dir_all(&dir).context(|| format!("cannot create {}", dir.display()))?;
        }
        Ok(())
    }
}
