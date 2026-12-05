use serde::{Deserialize, Serialize};

use crate::model::{
    AdapterInfo, MonitorInfo, PerformanceConfig, PlayState, RenderSettings, WallpaperKind,
};

/// Identifies what the renderer should load.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceSpec {
    pub kind: WallpaperKind,
    /// Absolute file path, or a URL for [`WallpaperKind::Url`].
    pub location: String,
}

/// A wallpaper bound to one monitor (or to all monitors for mirror/span).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Assignment {
    pub source: SourceSpec,
    pub settings: RenderSettings,
    pub state: PlayState,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorAssignment {
    pub monitor_id: String,
    #[serde(flatten)]
    pub assignment: Assignment,
}

/// The complete set of wallpapers the renderer should display.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "layout", rename_all = "snake_case")]
pub enum Scene {
    /// Independent wallpaper per monitor; monitors not listed are left empty.
    PerMonitor { items: Vec<MonitorAssignment> },
    /// A single source decoded once and presented on every monitor.
    Mirror { item: Assignment },
    /// A single source spanning the bounding box of all monitors.
    Span { item: Assignment },
}

impl Scene {
    pub fn empty() -> Self {
        Self::PerMonitor { items: Vec::new() }
    }
}

/// Which displayed wallpaper(s) a command applies to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "scope", content = "monitorId", rename_all = "snake_case")]
pub enum Target {
    All,
    Monitor(String),
}

impl Target {
    pub fn matches(&self, monitor_id: &str) -> bool {
        match self {
            Target::All => true,
            Target::Monitor(id) => id == monitor_id,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackAction {
    Play,
    Pause,
    Stop,
    Restart,
}

/// Monitors whose wallpaper is hidden or must not consume resources
/// (fullscreen app, battery saver, remote session...).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Suspension {
    pub all: bool,
    pub monitors: Vec<String>,
}

impl Suspension {
    pub fn covers(&self, monitor_id: &str) -> bool {
        self.all || self.monitors.iter().any(|m| m == monitor_id)
    }
}

/// Backend → renderer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Command {
    Configure {
        performance: PerformanceConfig,
    },
    SetScene {
        scene: Scene,
    },
    /// Live update of presentation settings without reloading the source.
    UpdateSettings {
        target: Target,
        settings: RenderSettings,
    },
    Playback {
        target: Target,
        action: PlaybackAction,
    },
    Suspend {
        suspension: Suspension,
    },
    /// Re-enumerate monitors and re-attach to the desktop.
    Refresh,
    Shutdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourcePhase {
    Loading,
    Playing,
    Paused,
    Suspended,
    Stopped,
    Static,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceStatus {
    pub monitor_ids: Vec<String>,
    pub location: String,
    pub phase: SourcePhase,
    pub message: Option<String>,
    pub width: u32,
    pub height: u32,
}

/// Renderer → backend.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Ready {
        protocol: u32,
        adapter: AdapterInfo,
    },
    Monitors {
        monitors: Vec<MonitorInfo>,
    },
    Status {
        sources: Vec<SourceStatus>,
    },
    /// The desktop window hierarchy was rebuilt (Explorer restart) and the
    /// renderer re-attached successfully.
    DesktopReattached,
    Error {
        message: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{decode_line, encode_line};

    #[test]
    fn command_roundtrip() {
        let cmd = Command::SetScene {
            scene: Scene::PerMonitor {
                items: vec![MonitorAssignment {
                    monitor_id: "MON1".into(),
                    assignment: Assignment {
                        source: SourceSpec {
                            kind: WallpaperKind::Video,
                            location: r"C:\wall.mp4".into(),
                        },
                        settings: RenderSettings::default(),
                        state: PlayState::Playing,
                    },
                }],
            },
        };
        let line = encode_line(&cmd).unwrap();
        assert!(line.ends_with('\n'));
        let back: Command = decode_line(&line).unwrap();
        assert_eq!(back, cmd);
    }

    #[test]
    fn target_serialization() {
        let json = serde_json::to_string(&Target::Monitor("A".into())).unwrap();
        assert_eq!(json, r#"{"scope":"monitor","monitorId":"A"}"#);
        let json = serde_json::to_string(&Target::All).unwrap();
        assert_eq!(json, r#"{"scope":"all"}"#);
    }
}
