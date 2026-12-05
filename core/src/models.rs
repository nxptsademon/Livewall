use livewall_protocol::{RenderSettings, WallpaperKind};
use serde::{Deserialize, Serialize};

/// Where a wallpaper came from. Future sources (Steam Workshop, a
/// marketplace, cloud sync) get their own variant and `source_ref`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WallpaperOrigin {
    Local,
    Builtin,
    Package,
}

impl WallpaperOrigin {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Builtin => "builtin",
            Self::Package => "package",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "builtin" => Self::Builtin,
            "package" => Self::Package,
            _ => Self::Local,
        }
    }
}

/// Technical metadata extracted from a media file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaInfo {
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f32>,
    pub duration_ms: Option<u64>,
    pub codec: Option<String>,
    /// Title found inside the content (e.g. an HTML `<title>`).
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Wallpaper {
    pub id: String,
    pub title: String,
    pub kind: WallpaperKind,
    /// Absolute path of the entry file, or a URL.
    pub location: String,
    /// The file lives in LiveWall's storage folder and is owned by it.
    pub managed: bool,
    pub content_hash: Option<String>,
    pub file_size: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f32>,
    pub duration_ms: Option<u64>,
    pub codec: Option<String>,
    pub file_created_at: Option<i64>,
    pub imported_at: i64,
    pub last_used_at: Option<i64>,
    pub use_count: u32,
    pub favorite: bool,
    pub category: String,
    pub description: String,
    pub author: String,
    pub tags: Vec<String>,
    pub collections: Vec<String>,
    pub settings: RenderSettings,
    /// Absolute path of the thumbnail, when one exists.
    pub thumbnail: Option<String>,
    pub origin: WallpaperOrigin,
    pub origin_ref: Option<String>,
}

/// Fields for creating a library entry.
#[derive(Debug, Clone)]
pub struct NewWallpaper {
    pub title: String,
    pub kind: WallpaperKind,
    pub location: String,
    pub managed: bool,
    pub content_hash: Option<String>,
    pub file_size: u64,
    pub media: MediaInfo,
    pub file_created_at: Option<i64>,
    pub category: String,
    pub description: String,
    pub author: String,
    pub tags: Vec<String>,
    pub settings: RenderSettings,
    pub origin: WallpaperOrigin,
    pub origin_ref: Option<String>,
}

/// Partial update of user-editable fields.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WallpaperPatch {
    pub title: Option<String>,
    pub favorite: Option<bool>,
    pub category: Option<String>,
    pub description: Option<String>,
    pub author: Option<String>,
    pub tags: Option<Vec<String>>,
    pub settings: Option<RenderSettings>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Collection {
    pub id: String,
    pub name: String,
    pub created_at: i64,
    pub wallpaper_ids: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportProgress {
    pub total: usize,
    pub processed: usize,
    pub imported: usize,
    pub duplicates: usize,
    pub failed: usize,
    pub current: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportFailure {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub imported: Vec<String>,
    pub duplicates: Vec<String>,
    pub failures: Vec<ImportFailure>,
}
