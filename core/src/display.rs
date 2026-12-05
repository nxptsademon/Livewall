//! Desired wallpaper state per monitor, and its translation into a renderer
//! [`Scene`].

use std::collections::BTreeMap;

use livewall_protocol::{
    Assignment, LayoutMode, MonitorAssignment, MonitorInfo, PlayState, RenderSettings, Scene,
    SourceSpec,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssignmentState {
    pub wallpaper_id: String,
    pub settings: RenderSettings,
    pub state: PlayState,
}

impl AssignmentState {
    pub fn new(wallpaper_id: impl Into<String>, settings: RenderSettings) -> Self {
        Self {
            wallpaper_id: wallpaper_id.into(),
            settings,
            state: PlayState::Playing,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DisplayState {
    pub layout: LayoutMode,
    /// Wallpaper for mirror/span layouts and the fallback for monitors
    /// without their own assignment.
    pub shared: Option<AssignmentState>,
    /// Per-monitor assignments keyed by monitor id.
    pub monitors: BTreeMap<String, AssignmentState>,
    /// Global pause requested by the user (tray, hotkey, UI).
    pub user_paused: bool,
}

impl DisplayState {
    /// Sets a wallpaper on one monitor, or on every monitor when `monitor`
    /// is `None`.
    pub fn apply(&mut self, monitor: Option<&str>, wallpaper_id: &str, settings: RenderSettings) {
        let assignment = AssignmentState::new(wallpaper_id, settings);
        match (monitor, self.layout) {
            (Some(monitor), LayoutMode::PerMonitor) => {
                self.monitors.insert(monitor.to_string(), assignment);
            }
            (None, LayoutMode::PerMonitor) => {
                self.monitors.clear();
                self.shared = Some(assignment);
            }
            (_, LayoutMode::Mirror | LayoutMode::Span) => self.shared = Some(assignment),
        }
    }

    /// Removes the wallpaper from one monitor or from all of them.
    pub fn clear(&mut self, monitor: Option<&str>) {
        match monitor {
            Some(monitor) if self.layout == LayoutMode::PerMonitor => {
                if self.monitors.remove(monitor).is_none() && self.shared.is_some() {
                    // The monitor showed the shared wallpaper: give every
                    // other monitor its own copy, then drop the shared one.
                    self.shared = None;
                }
            }
            _ => {
                self.monitors.clear();
                self.shared = None;
            }
        }
    }

    /// Assignment shown on `monitor_id` in the current layout.
    pub fn effective(&self, monitor_id: &str) -> Option<&AssignmentState> {
        match self.layout {
            LayoutMode::PerMonitor => self.monitors.get(monitor_id).or(self.shared.as_ref()),
            LayoutMode::Mirror | LayoutMode::Span => self.shared.as_ref(),
        }
    }

    /// Mutable assignments addressed by `monitor` (`None` = all). In the
    /// per-monitor layout a monitor that shows the shared wallpaper gets its
    /// own copy first, so its playback becomes independent.
    pub fn targets_mut(&mut self, monitor: Option<&str>) -> Vec<&mut AssignmentState> {
        match (monitor, self.layout) {
            (Some(monitor), LayoutMode::PerMonitor) => {
                if !self.monitors.contains_key(monitor) {
                    let Some(shared) = self.shared.clone() else {
                        return Vec::new();
                    };
                    self.monitors.insert(monitor.to_string(), shared);
                }
                self.monitors.get_mut(monitor).into_iter().collect()
            }
            (None, LayoutMode::PerMonitor) => self
                .shared
                .iter_mut()
                .chain(self.monitors.values_mut())
                .collect(),
            (_, LayoutMode::Mirror | LayoutMode::Span) => self.shared.iter_mut().collect(),
        }
    }

    pub fn set_layout(&mut self, layout: LayoutMode, monitors: &[MonitorInfo]) {
        if self.layout == layout {
            return;
        }
        if self.shared.is_none() {
            // Keep showing something: promote the primary monitor's wallpaper.
            let primary = monitors.iter().find(|m| m.primary).or(monitors.first());
            self.shared = primary
                .and_then(|m| self.monitors.get(&m.id))
                .or_else(|| self.monitors.values().next())
                .cloned();
        }
        self.layout = layout;
    }

    /// Removes every reference to a deleted wallpaper.
    pub fn forget_wallpaper(&mut self, wallpaper_id: &str) {
        if self
            .shared
            .as_ref()
            .is_some_and(|s| s.wallpaper_id == wallpaper_id)
        {
            self.shared = None;
        }
        self.monitors.retain(|_, a| a.wallpaper_id != wallpaper_id);
    }

    pub fn wallpaper_ids(&self) -> impl Iterator<Item = &str> {
        self.shared
            .iter()
            .chain(self.monitors.values())
            .map(|a| a.wallpaper_id.as_str())
    }

    /// Builds the renderer scene. `resolve` maps a wallpaper id to its
    /// source (or `None` if it no longer exists); `pause_all` overrides
    /// playing wallpapers with a paused state (power policies, user pause).
    pub fn build_scene(
        &self,
        monitors: &[MonitorInfo],
        resolve: impl Fn(&str) -> Option<SourceSpec>,
        pause_all: bool,
    ) -> Scene {
        let to_assignment = |state: &AssignmentState| {
            let source = resolve(&state.wallpaper_id)?;
            let paused = (pause_all || self.user_paused) && state.state == PlayState::Playing;
            Some(Assignment {
                source,
                settings: state.settings.sanitized(),
                state: if paused {
                    PlayState::Paused
                } else {
                    state.state
                },
            })
        };
        match self.layout {
            LayoutMode::PerMonitor => Scene::PerMonitor {
                items: monitors
                    .iter()
                    .filter_map(|monitor| {
                        let assignment = to_assignment(self.effective(&monitor.id)?)?;
                        Some(MonitorAssignment {
                            monitor_id: monitor.id.clone(),
                            assignment,
                        })
                    })
                    .collect(),
            },
            LayoutMode::Mirror => match self.shared.as_ref().and_then(to_assignment) {
                Some(item) => Scene::Mirror { item },
                None => Scene::empty(),
            },
            LayoutMode::Span => match self.shared.as_ref().and_then(to_assignment) {
                Some(item) => Scene::Span { item },
                None => Scene::empty(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use livewall_protocol::{Rect, WallpaperKind};

    fn monitor(id: &str, primary: bool) -> MonitorInfo {
        MonitorInfo {
            id: id.into(),
            name: id.into(),
            device_name: id.into(),
            rect: Rect::default(),
            work_area: Rect::default(),
            primary,
            refresh_rate: 60,
            scale_factor: 1.0,
        }
    }

    fn resolve(id: &str) -> Option<SourceSpec> {
        (id != "missing").then(|| SourceSpec {
            kind: WallpaperKind::Video,
            location: format!("{id}.mp4"),
        })
    }

    #[test]
    fn per_monitor_falls_back_to_shared() {
        let monitors = [monitor("A", true), monitor("B", false)];
        let mut state = DisplayState::default();
        state.apply(None, "all", RenderSettings::default());
        state.apply(Some("B"), "b", RenderSettings::default());
        let Scene::PerMonitor { items } = state.build_scene(&monitors, resolve, false) else {
            panic!()
        };
        assert_eq!(items[0].assignment.source.location, "all.mp4");
        assert_eq!(items[1].assignment.source.location, "b.mp4");

        state.apply(None, "again", RenderSettings::default());
        assert!(state.monitors.is_empty());
    }

    #[test]
    fn independent_playback_materialises_shared() {
        let monitors = [monitor("A", true), monitor("B", false)];
        let mut state = DisplayState::default();
        state.apply(None, "w", RenderSettings::default());
        for target in state.targets_mut(Some("B")) {
            target.state = PlayState::Paused;
        }
        let Scene::PerMonitor { items } = state.build_scene(&monitors, resolve, false) else {
            panic!()
        };
        assert_eq!(items[0].assignment.state, PlayState::Playing);
        assert_eq!(items[1].assignment.state, PlayState::Paused);
    }

    #[test]
    fn pause_overrides_and_missing_wallpapers_are_skipped() {
        let monitors = [monitor("A", true)];
        let mut state = DisplayState::default();
        state.apply(Some("A"), "missing", RenderSettings::default());
        assert_eq!(
            state.build_scene(&monitors, resolve, false),
            Scene::PerMonitor { items: vec![] }
        );

        state.apply(Some("A"), "w", RenderSettings::default());
        state.user_paused = true;
        let Scene::PerMonitor { items } = state.build_scene(&monitors, resolve, false) else {
            panic!()
        };
        assert_eq!(items[0].assignment.state, PlayState::Paused);
    }

    #[test]
    fn layout_switch_promotes_primary() {
        let monitors = [monitor("A", false), monitor("B", true)];
        let mut state = DisplayState::default();
        state.apply(Some("A"), "a", RenderSettings::default());
        state.apply(Some("B"), "b", RenderSettings::default());
        state.set_layout(LayoutMode::Span, &monitors);
        let Scene::Span { item } = state.build_scene(&monitors, resolve, false) else {
            panic!()
        };
        assert_eq!(item.source.location, "b.mp4");
        state.forget_wallpaper("b");
        assert_eq!(state.build_scene(&monitors, resolve, false), Scene::empty());
    }
}
