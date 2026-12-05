use serde::{Deserialize, Serialize};

/// The kind of content a wallpaper renders. New kinds (e.g. application or
/// Unity wallpapers) are added here and get a matching renderer source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WallpaperKind {
    Video,
    Gif,
    Image,
    /// Local HTML document (rendered by WebView2 with a virtual host mapping).
    Web,
    /// Remote or local website loaded by URL.
    Url,
    /// HLSL pixel shader (`mainImage`) rendered on the GPU.
    Shader,
}

pub const VIDEO_EXTENSIONS: &[&str] = &["mp4", "webm", "avi", "mov", "mkv", "m4v", "wmv"];
pub const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp"];
pub const GIF_EXTENSIONS: &[&str] = &["gif"];
pub const WEB_EXTENSIONS: &[&str] = &["html", "htm"];
pub const SHADER_EXTENSIONS: &[&str] = &["hlsl"];

impl WallpaperKind {
    pub fn from_extension(ext: &str) -> Option<Self> {
        let ext = ext.trim_start_matches('.').to_ascii_lowercase();
        let ext = ext.as_str();
        if VIDEO_EXTENSIONS.contains(&ext) {
            Some(Self::Video)
        } else if GIF_EXTENSIONS.contains(&ext) {
            Some(Self::Gif)
        } else if IMAGE_EXTENSIONS.contains(&ext) {
            Some(Self::Image)
        } else if WEB_EXTENSIONS.contains(&ext) {
            Some(Self::Web)
        } else if SHADER_EXTENSIONS.contains(&ext) {
            Some(Self::Shader)
        } else {
            None
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Video => "video",
            Self::Gif => "gif",
            Self::Image => "image",
            Self::Web => "web",
            Self::Url => "url",
            Self::Shader => "shader",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "video" => Self::Video,
            "gif" => Self::Gif,
            "image" => Self::Image,
            "web" => Self::Web,
            "url" => Self::Url,
            "shader" => Self::Shader,
            _ => return None,
        })
    }

    /// Whether the content changes over time (and therefore can be paused).
    pub fn is_animated(self) -> bool {
        !matches!(self, Self::Image)
    }

    /// Whether the content carries an audio track that can be controlled.
    pub fn has_audio(self) -> bool {
        matches!(self, Self::Video | Self::Web | Self::Url)
    }
}

/// How the source is mapped onto the monitor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FitMode {
    /// Scale to cover the whole surface, cropping overflow (CSS `cover`).
    #[default]
    Fill,
    /// Scale to fit inside the surface, letterboxing (CSS `contain`).
    Fit,
    /// Scale non-uniformly to the surface size.
    Stretch,
    /// Native pixel size, centred.
    Center,
}

/// Normalised crop rectangle in source space (0..1).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Crop {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Default for Crop {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        }
    }
}

impl Crop {
    /// Clamps the rectangle to the unit square with a sensible minimum size.
    pub fn sanitized(self) -> Self {
        let x = self.x.clamp(0.0, 0.95);
        let y = self.y.clamp(0.0, 0.95);
        let width = self.width.clamp(0.05, 1.0 - x);
        let height = self.height.clamp(0.05, 1.0 - y);
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn is_full(&self) -> bool {
        *self == Self::default()
    }
}

/// GPU colour adjustments applied in the composite shader.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Adjustments {
    /// -1..1, 0 = unchanged.
    pub brightness: f32,
    /// 0..2, 1 = unchanged.
    pub contrast: f32,
    /// 0..2, 1 = unchanged.
    pub saturation: f32,
    /// Gaussian blur radius in source pixels, 0..32.
    pub blur: f32,
    /// 0..1, blends the wallpaper towards the background colour.
    pub opacity: f32,
}

impl Default for Adjustments {
    fn default() -> Self {
        Self {
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            blur: 0.0,
            opacity: 1.0,
        }
    }
}

impl Adjustments {
    pub fn sanitized(self) -> Self {
        Self {
            brightness: finite_or(self.brightness, 0.0).clamp(-1.0, 1.0),
            contrast: finite_or(self.contrast, 1.0).clamp(0.0, 2.0),
            saturation: finite_or(self.saturation, 1.0).clamp(0.0, 2.0),
            blur: finite_or(self.blur, 0.0).clamp(0.0, 32.0),
            opacity: finite_or(self.opacity, 1.0).clamp(0.0, 1.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaybackSettings {
    pub looping: bool,
    pub muted: bool,
    /// 0..1
    pub volume: f32,
    /// 0.25..4
    pub speed: f32,
}

impl Default for PlaybackSettings {
    fn default() -> Self {
        Self {
            looping: true,
            muted: true,
            volume: 0.5,
            speed: 1.0,
        }
    }
}

impl PlaybackSettings {
    pub fn sanitized(self) -> Self {
        Self {
            looping: self.looping,
            muted: self.muted,
            volume: finite_or(self.volume, 0.5).clamp(0.0, 1.0),
            speed: finite_or(self.speed, 1.0).clamp(0.25, 4.0),
        }
    }
}

/// Everything that controls how a wallpaper is presented. Stored per
/// wallpaper (defaults) and per monitor assignment (overrides).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RenderSettings {
    pub fit: FitMode,
    pub crop: Crop,
    pub adjustments: Adjustments,
    pub playback: PlaybackSettings,
    /// Colour shown in letterbox areas and blended by opacity (sRGB).
    pub background: [u8; 3],
}

impl RenderSettings {
    pub fn sanitized(self) -> Self {
        Self {
            fit: self.fit,
            crop: self.crop.sanitized(),
            adjustments: self.adjustments.sanitized(),
            playback: self.playback.sanitized(),
            background: self.background,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayState {
    #[default]
    Playing,
    Paused,
    /// Paused and rewound to the start.
    Stopped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayoutMode {
    /// Every monitor shows its own wallpaper.
    #[default]
    PerMonitor,
    /// One wallpaper decoded once and shown on every monitor.
    Mirror,
    /// One wallpaper stretched across the bounding box of all monitors.
    Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GpuPreference {
    #[default]
    Auto,
    HighPerformance,
    PowerSaving,
}

/// Renderer tuning derived from the selected performance profile.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PerformanceConfig {
    /// Upper bound for presented frames per second (0 = monitor refresh rate).
    pub fps_limit: u32,
    /// Resolution scale for procedurally rendered content (shaders), 0.25..1.
    pub render_scale: f32,
    /// Budget for caching decoded animation frames on the GPU.
    pub vram_budget_mb: u32,
    /// Synchronise presentation with the display refresh.
    pub vsync: bool,
    pub gpu_preference: GpuPreference,
}

impl Default for PerformanceConfig {
    fn default() -> Self {
        Self {
            fps_limit: 60,
            render_scale: 0.75,
            vram_budget_mb: 256,
            vsync: true,
            gpu_preference: GpuPreference::Auto,
        }
    }
}

impl PerformanceConfig {
    pub fn sanitized(self) -> Self {
        Self {
            fps_limit: if self.fps_limit == 0 {
                0
            } else {
                self.fps_limit.clamp(5, 360)
            },
            render_scale: finite_or(self.render_scale, 0.75).clamp(0.25, 1.0),
            vram_budget_mb: self.vram_budget_mb.clamp(32, 8192),
            vsync: self.vsync,
            gpu_preference: self.gpu_preference,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub fn right(&self) -> i32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.height
    }

    pub fn union(&self, other: &Rect) -> Rect {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Rect {
            x,
            y,
            width: self.right().max(other.right()) - x,
            height: self.bottom().max(other.bottom()) - y,
        }
    }

    /// True when `self` covers `other` completely.
    pub fn contains_rect(&self, other: &Rect) -> bool {
        self.x <= other.x
            && self.y <= other.y
            && self.right() >= other.right()
            && self.bottom() >= other.bottom()
    }

    pub fn intersects(&self, other: &Rect) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorInfo {
    /// Stable identifier (monitor device interface path).
    pub id: String,
    /// Human readable name reported by the monitor (EDID).
    pub name: String,
    /// GDI device name such as `\\.\DISPLAY1`.
    pub device_name: String,
    /// Monitor bounds in physical pixels, virtual-screen coordinates.
    pub rect: Rect,
    pub work_area: Rect,
    pub primary: bool,
    pub refresh_rate: u32,
    pub scale_factor: f32,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdapterInfo {
    pub name: String,
    pub vendor_id: u32,
    pub device_id: u32,
    pub dedicated_video_memory_mb: u64,
    pub shared_system_memory_mb: u64,
    pub software: bool,
}

fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value
    } else {
        fallback
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_from_extension() {
        assert_eq!(
            WallpaperKind::from_extension("MP4"),
            Some(WallpaperKind::Video)
        );
        assert_eq!(
            WallpaperKind::from_extension(".gif"),
            Some(WallpaperKind::Gif)
        );
        assert_eq!(
            WallpaperKind::from_extension("jpeg"),
            Some(WallpaperKind::Image)
        );
        assert_eq!(
            WallpaperKind::from_extension("html"),
            Some(WallpaperKind::Web)
        );
        assert_eq!(WallpaperKind::from_extension("exe"), None);
    }

    #[test]
    fn sanitizing_clamps_values() {
        let settings = RenderSettings {
            adjustments: Adjustments {
                brightness: 4.0,
                opacity: f32::NAN,
                ..Default::default()
            },
            crop: Crop {
                x: 0.9,
                y: -1.0,
                width: 1.0,
                height: 2.0,
            },
            ..Default::default()
        }
        .sanitized();
        assert_eq!(settings.adjustments.brightness, 1.0);
        assert_eq!(settings.adjustments.opacity, 1.0);
        assert!((settings.crop.x + settings.crop.width) <= 1.0 + f32::EPSILON);
        assert_eq!(settings.crop.y, 0.0);
    }

    #[test]
    fn rect_math() {
        let a = Rect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let b = Rect {
            x: 1920,
            y: -200,
            width: 1280,
            height: 1024,
        };
        let u = a.union(&b);
        assert_eq!(
            u,
            Rect {
                x: 0,
                y: -200,
                width: 3200,
                height: 1280
            }
        );
        assert!(u.contains_rect(&a));
        assert!(!a.intersects(&b));
    }
}
