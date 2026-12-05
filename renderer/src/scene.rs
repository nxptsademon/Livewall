//! Translates a [`Scene`] into concrete slots: one source plus the screen
//! rectangles it is presented on.

use livewall_protocol::{Assignment, MonitorInfo, Rect, Scene};

#[derive(Debug, Clone, PartialEq)]
pub struct SlotPlan {
    pub monitor_ids: Vec<String>,
    /// One surface per rectangle (physical pixels, virtual-screen coordinates).
    pub rects: Vec<Rect>,
    pub assignment: Assignment,
}

pub fn plan(scene: &Scene, monitors: &[MonitorInfo]) -> Vec<SlotPlan> {
    match scene {
        Scene::PerMonitor { items } => items
            .iter()
            .filter_map(|item| {
                let monitor = monitors.iter().find(|m| m.id == item.monitor_id)?;
                Some(SlotPlan {
                    monitor_ids: vec![monitor.id.clone()],
                    rects: vec![monitor.rect],
                    assignment: item.assignment.clone(),
                })
            })
            .collect(),
        Scene::Mirror { item } if !monitors.is_empty() => vec![SlotPlan {
            monitor_ids: monitors.iter().map(|m| m.id.clone()).collect(),
            rects: monitors.iter().map(|m| m.rect).collect(),
            assignment: item.clone(),
        }],
        Scene::Span { item } if !monitors.is_empty() => {
            let bounds = monitors
                .iter()
                .skip(1)
                .fold(monitors[0].rect, |acc, m| acc.union(&m.rect));
            vec![SlotPlan {
                monitor_ids: monitors.iter().map(|m| m.id.clone()).collect(),
                rects: vec![bounds],
                assignment: item.clone(),
            }]
        }
        _ => Vec::new(),
    }
}

/// Mutable access to the assignments of a scene matching `target`.
pub fn assignments_mut<'a>(
    scene: &'a mut Scene,
    target: &livewall_protocol::Target,
) -> Vec<&'a mut Assignment> {
    match scene {
        Scene::PerMonitor { items } => items
            .iter_mut()
            .filter(|item| target.matches(&item.monitor_id))
            .map(|item| &mut item.assignment)
            .collect(),
        // A shared wallpaper is controlled from any of its monitors.
        Scene::Mirror { item } | Scene::Span { item } => vec![item],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use livewall_protocol::{
        MonitorAssignment, PlayState, RenderSettings, SourceSpec, Target, WallpaperKind,
    };

    fn monitor(id: &str, x: i32) -> MonitorInfo {
        MonitorInfo {
            id: id.into(),
            name: id.into(),
            device_name: id.into(),
            rect: Rect {
                x,
                y: 0,
                width: 1920,
                height: 1080,
            },
            work_area: Rect {
                x,
                y: 0,
                width: 1920,
                height: 1040,
            },
            primary: x == 0,
            refresh_rate: 60,
            scale_factor: 1.0,
        }
    }

    fn assignment(path: &str) -> Assignment {
        Assignment {
            source: SourceSpec {
                kind: WallpaperKind::Image,
                location: path.into(),
            },
            settings: RenderSettings::default(),
            state: PlayState::Playing,
        }
    }

    #[test]
    fn per_monitor_skips_missing_monitors() {
        let scene = Scene::PerMonitor {
            items: vec![
                MonitorAssignment {
                    monitor_id: "A".into(),
                    assignment: assignment("a.png"),
                },
                MonitorAssignment {
                    monitor_id: "Z".into(),
                    assignment: assignment("z.png"),
                },
            ],
        };
        let plans = plan(&scene, &[monitor("A", 0), monitor("B", 1920)]);
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].monitor_ids, vec!["A".to_string()]);
    }

    #[test]
    fn span_covers_union() {
        let plans = plan(
            &Scene::Span {
                item: assignment("s.png"),
            },
            &[monitor("A", 0), monitor("B", 1920)],
        );
        assert_eq!(
            plans[0].rects,
            vec![Rect {
                x: 0,
                y: 0,
                width: 3840,
                height: 1080
            }]
        );
        assert_eq!(plans[0].monitor_ids.len(), 2);
    }

    #[test]
    fn mirror_has_surface_per_monitor() {
        let plans = plan(
            &Scene::Mirror {
                item: assignment("m.png"),
            },
            &[monitor("A", 0), monitor("B", 1920)],
        );
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].rects.len(), 2);
    }

    #[test]
    fn target_selects_assignments() {
        let mut scene = Scene::PerMonitor {
            items: vec![
                MonitorAssignment {
                    monitor_id: "A".into(),
                    assignment: assignment("a.png"),
                },
                MonitorAssignment {
                    monitor_id: "B".into(),
                    assignment: assignment("b.png"),
                },
            ],
        };
        assert_eq!(
            assignments_mut(&mut scene, &Target::Monitor("B".into())).len(),
            1
        );
        assert_eq!(assignments_mut(&mut scene, &Target::All).len(), 2);
    }
}
