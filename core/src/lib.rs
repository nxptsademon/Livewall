//! Platform-independent LiveWall backend.
//!
//! Everything that does not need Windows APIs lives here so it can be unit
//! tested anywhere: the SQLite library, settings and performance profiles,
//! the display (monitor assignment) model, the auto-pause policy, import
//! scanning, `.livewall` packages and cache maintenance. Platform specific
//! work (media probing, thumbnails) is injected through [`MediaInspector`].

pub mod autopause;
pub mod cache;
pub mod database;
pub mod display;
pub mod error;
pub mod models;
pub mod paths;
pub mod settings;
pub mod utils;
pub mod wallpapers;

pub use error::{Error, Result};
pub use models::*;

use std::path::Path;

use livewall_protocol::WallpaperKind;

/// Reads metadata and renders thumbnails for media files. Implemented with
/// Media Foundation and WIC by the Windows application.
pub trait MediaInspector: Send + Sync {
    fn probe(&self, path: &Path, kind: WallpaperKind) -> Result<MediaInfo>;

    /// Writes a JPEG thumbnail no wider than `max_width` to `output`.
    fn thumbnail(
        &self,
        path: &Path,
        kind: WallpaperKind,
        output: &Path,
        max_width: u32,
    ) -> Result<()>;
}
