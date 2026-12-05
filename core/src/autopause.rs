//! Decides when wallpapers should pause based on system conditions.
//!
//! Two kinds of pause exist:
//! * **Occlusion** — the desktop is not visible on a monitor (fullscreen or
//!   maximised window, locked session, display off). The renderer may hide
//!   and fully suspend content there ([`Suspension`]).
//! * **Policy** — the desktop is visible but animation should stop to save
//!   power or bandwidth (battery, battery saver, remote desktop, games). The
//!   current frame stays on screen (`pause_all`).

use livewall_protocol::{MonitorInfo, Rect, Suspension};
use serde::{Deserialize, Serialize};

use crate::settings::AutoPauseSettings;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemConditions {
    pub has_battery: bool,
    pub on_battery: bool,
    pub battery_saver: bool,
    pub battery_percent: Option<u8>,
    pub remote_session: bool,
    pub session_locked: bool,
    pub display_off: bool,
    /// Monitor rectangles fully covered by a fullscreen window.
    pub fullscreen: Vec<Rect>,
    /// Monitor rectangles whose work area is covered by a maximised window.
    pub maximized: Vec<Rect>,
    /// A game is running in the foreground.
    pub game_running: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PauseReason {
    UserPaused,
    Fullscreen,
    Maximized,
    Game,
    OnBattery,
    BatterySaver,
    LowBattery,
    RemoteDesktop,
    SessionLocked,
    DisplayOff,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PauseDecision {
    pub suspension: Suspension,
    pub pause_all: bool,
    pub reasons: Vec<PauseReason>,
}

pub fn decide(
    settings: &AutoPauseSettings,
    conditions: &SystemConditions,
    monitors: &[MonitorInfo],
) -> PauseDecision {
    let mut decision = PauseDecision::default();
    let add = |decision: &mut PauseDecision, reason| {
        if !decision.reasons.contains(&reason) {
            decision.reasons.push(reason);
        }
    };

    if conditions.session_locked {
        decision.suspension.all = true;
        add(&mut decision, PauseReason::SessionLocked);
    }
    if conditions.display_off {
        decision.suspension.all = true;
        add(&mut decision, PauseReason::DisplayOff);
    }

    let occlude = |rects: &[Rect], reason, decision: &mut PauseDecision| {
        let mut any = false;
        for monitor in monitors
            .iter()
            .filter(|m| rects.iter().any(|r| covers(r, &m.rect)))
        {
            any = true;
            if !decision.suspension.monitors.contains(&monitor.id) {
                decision.suspension.monitors.push(monitor.id.clone());
            }
        }
        if any {
            add(decision, reason);
        }
    };
    if settings.fullscreen {
        occlude(
            &conditions.fullscreen,
            PauseReason::Fullscreen,
            &mut decision,
        );
    }
    if settings.maximized {
        occlude(&conditions.maximized, PauseReason::Maximized, &mut decision);
    }
    if settings.games && conditions.game_running {
        // Free the GPU completely while a game runs.
        decision.pause_all = true;
        add(&mut decision, PauseReason::Game);
    }
    if settings.on_battery && conditions.on_battery {
        decision.pause_all = true;
        add(&mut decision, PauseReason::OnBattery);
    }
    if settings.battery_saver && conditions.battery_saver {
        decision.pause_all = true;
        add(&mut decision, PauseReason::BatterySaver);
    }
    if settings.low_battery
        && conditions.on_battery
        && conditions
            .battery_percent
            .is_some_and(|p| p <= settings.low_battery_threshold)
    {
        decision.pause_all = true;
        add(&mut decision, PauseReason::LowBattery);
    }
    if settings.remote_desktop && conditions.remote_session {
        decision.pause_all = true;
        add(&mut decision, PauseReason::RemoteDesktop);
    }
    decision.suspension.monitors.sort();
    decision
}

/// A window rectangle covers a monitor (allowing a few pixels of slack for
/// borderless windows that overhang the edges).
fn covers(window: &Rect, monitor: &Rect) -> bool {
    const SLACK: i32 = 2;
    window.x <= monitor.x + SLACK
        && window.y <= monitor.y + SLACK
        && window.right() >= monitor.right() - SLACK
        && window.bottom() >= monitor.bottom() - SLACK
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(id: &str, x: i32) -> MonitorInfo {
        let rect = Rect {
            x,
            y: 0,
            width: 1920,
            height: 1080,
        };
        MonitorInfo {
            id: id.into(),
            name: id.into(),
            device_name: id.into(),
            rect,
            work_area: rect,
            primary: x == 0,
            refresh_rate: 60,
            scale_factor: 1.0,
        }
    }

    #[test]
    fn fullscreen_suspends_only_its_monitor() {
        let monitors = [monitor("A", 0), monitor("B", 1920)];
        let conditions = SystemConditions {
            fullscreen: vec![Rect {
                x: 1919,
                y: -1,
                width: 1922,
                height: 1082,
            }],
            ..Default::default()
        };
        let decision = decide(&AutoPauseSettings::default(), &conditions, &monitors);
        assert_eq!(decision.suspension.monitors, vec!["B".to_string()]);
        assert!(!decision.suspension.all && !decision.pause_all);
        assert_eq!(decision.reasons, vec![PauseReason::Fullscreen]);
    }

    #[test]
    fn power_policies() {
        let monitors = [monitor("A", 0)];
        let mut settings = AutoPauseSettings::default();
        let low = SystemConditions {
            on_battery: true,
            battery_percent: Some(10),
            ..Default::default()
        };
        let decision = decide(&settings, &low, &monitors);
        assert!(decision.pause_all);
        assert_eq!(decision.reasons, vec![PauseReason::LowBattery]);

        settings.low_battery = false;
        assert!(!decide(&settings, &low, &monitors).pause_all);
        settings.on_battery = true;
        assert_eq!(
            decide(&settings, &low, &monitors).reasons,
            vec![PauseReason::OnBattery]
        );
    }

    #[test]
    fn locked_session_suspends_everything() {
        let decision = decide(
            &AutoPauseSettings::default(),
            &SystemConditions {
                session_locked: true,
                ..Default::default()
            },
            &[monitor("A", 0)],
        );
        assert!(decision.suspension.all);
        assert!(decision.suspension.covers("A"));
    }

    #[test]
    fn disabled_rules_are_ignored() {
        let settings = AutoPauseSettings {
            fullscreen: false,
            games: false,
            ..Default::default()
        };
        let conditions = SystemConditions {
            fullscreen: vec![Rect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            }],
            game_running: true,
            ..Default::default()
        };
        assert_eq!(
            decide(&settings, &conditions, &[monitor("A", 0)]),
            PauseDecision::default()
        );
    }
}
