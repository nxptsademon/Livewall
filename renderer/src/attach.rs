//! Keeping wallpaper windows attached to the Explorer desktop.
//!
//! Explorer does not keep its desktop window hierarchy stable. Switching
//! virtual desktops (Windows 11 shows a per-desktop wallpaper with a slide
//! transition), changing the system wallpaper, reconnecting monitors or
//! restarting Explorer can hide the wallpaper host, put another window in
//! front of ours, replace the host with a new window, or destroy our
//! windows together with their parent.
//!
//! This module is the platform-independent half of the recovery:
//!
//! * [`plan`] compares a [`Snapshot`] of the real window state with what it
//!   should be and returns the smallest set of [`Repair`]s. Windows that are
//!   still alive are re-parented or re-stacked rather than recreated, so
//!   their swap chains, video playback and web pages carry on without a
//!   visible interruption.
//! * [`Guard`] decides *when* to check. Checks run only in response to
//!   events, are coalesced, follow up once Explorer's transition animation
//!   has settled, and back off if Explorer keeps undoing our repairs or the
//!   desktop is missing. Nothing polls.

use std::collections::HashSet;
use std::time::{Duration, Instant};

/// Raw window handle value (`HWND` as an integer).
pub type WindowId = isize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostLayout {
    /// Windows 10 – Windows 11 23H2: a top-level `WorkerW` behind the icons.
    Classic,
    /// Windows 11 24H2+: children of `Progman`, below `SHELLDLL_DefView`.
    Raised,
}

/// The located desktop host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostView {
    pub parent: WindowId,
    /// Sibling our windows must sit directly below (the icon view in the
    /// raised layout). `None` means "top of the parent's children".
    pub anchor: Option<WindowId>,
    pub visible: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurfaceView {
    pub id: WindowId,
    /// The window still exists and belongs to us.
    pub alive: bool,
    pub parent: WindowId,
    pub visible: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotView {
    /// Number of windows the slot should have (one per screen rectangle).
    pub expected: usize,
    /// The slot's windows are meant to be visible.
    pub revealed: bool,
    pub surfaces: Vec<SurfaceView>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// Parent our windows are currently attached to.
    pub current: Option<WindowId>,
    pub host: HostView,
    pub slots: Vec<SlotView>,
    /// Children of `host.parent`, topmost first, with their visibility.
    pub siblings: Vec<(WindowId, bool)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repair {
    /// Adopt the newly located host.
    Rehost,
    /// The host window is hidden (Explorer hides the wallpaper `WorkerW`
    /// after some wallpaper transitions); show it again.
    ShowHost,
    /// Windows of this slot are gone; create new ones.
    RebuildSlot(usize),
    /// Move a live window into the host (keeps swap chain and content).
    Reparent { slot: usize, surface: usize },
    /// A live window that should be visible is hidden.
    Show { slot: usize, surface: usize },
    /// Another window is stacked in front of ours, or ours are above the
    /// icons: put our windows back directly below the anchor.
    Restack,
}

/// Returns the repairs needed to bring `snapshot` to the desired state.
/// An empty result means everything is attached correctly; nothing is
/// touched in that case so a check never causes flicker.
pub fn plan(snapshot: &Snapshot) -> Vec<Repair> {
    let mut repairs = Vec::new();
    let host = &snapshot.host;
    if snapshot.current != Some(host.parent) {
        repairs.push(Repair::Rehost);
    }
    let has_content = snapshot.slots.iter().any(|slot| slot.expected > 0);
    if has_content && !host.visible {
        repairs.push(Repair::ShowHost);
    }

    let mut attached: HashSet<WindowId> = HashSet::new();
    for (index, slot) in snapshot.slots.iter().enumerate() {
        let broken = slot.surfaces.len() != slot.expected || slot.surfaces.iter().any(|s| !s.alive);
        if broken {
            repairs.push(Repair::RebuildSlot(index));
            continue;
        }
        for (surface_index, surface) in slot.surfaces.iter().enumerate() {
            if surface.parent != host.parent {
                repairs.push(Repair::Reparent {
                    slot: index,
                    surface: surface_index,
                });
                continue;
            }
            attached.insert(surface.id);
            if slot.revealed && !surface.visible {
                repairs.push(Repair::Show {
                    slot: index,
                    surface: surface_index,
                });
            }
        }
    }
    if !attached.is_empty() && !stacked_correctly(&snapshot.siblings, host.anchor, &attached) {
        repairs.push(Repair::Restack);
    }
    repairs
}

/// Our windows must all come after the anchor (or at the very top when
/// there is none) with no visible foreign window in front of any of them.
fn stacked_correctly(
    siblings: &[(WindowId, bool)],
    anchor: Option<WindowId>,
    ours: &HashSet<WindowId>,
) -> bool {
    let start = match anchor {
        Some(anchor) => match siblings.iter().position(|(id, _)| *id == anchor) {
            Some(position) => position + 1,
            None => return false,
        },
        None => 0,
    };
    let mut remaining = ours.len();
    for (id, visible) in &siblings[start..] {
        if remaining == 0 {
            break;
        }
        if ours.contains(id) {
            remaining -= 1;
        } else if *visible {
            return false;
        }
    }
    remaining == 0
}

/// Why an attachment check was requested.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    /// One of our windows was destroyed by someone else.
    SurfaceLost,
    /// Explorer created, destroyed, hid, showed, re-stacked or cloaked a
    /// desktop window.
    HostChanged,
    /// The current virtual desktop changed.
    VirtualDesktopSwitched,
    /// A shell overlay (Task View, Alt+Tab, desktop switcher) opened or
    /// closed, or the desktop became the foreground window. Explorer may
    /// still be animating, so a second check follows once it has settled.
    ShellTransition,
    /// The system wallpaper changed (per-desktop wallpapers on Windows 11).
    WallpaperChanged,
    /// The taskbar was recreated: Explorer restarted.
    ExplorerRestarted,
    /// Monitors, resolution or DPI changed.
    DisplayChanged,
    /// Explicit request (startup, `refresh` command).
    Requested,
}

impl Trigger {
    fn delay(self) -> Duration {
        match self {
            // Our windows are gone: every millisecond is visible.
            Trigger::SurfaceLost | Trigger::Requested => Duration::ZERO,
            // Explorer usually changes several windows in a row.
            Trigger::HostChanged
            | Trigger::VirtualDesktopSwitched
            | Trigger::ShellTransition
            | Trigger::WallpaperChanged
            | Trigger::DisplayChanged => COALESCE,
            // The new Explorer needs a moment to create the desktop.
            Trigger::ExplorerRestarted => EXPLORER_START,
        }
    }

    /// Requests that must not wait for a cooldown: the wallpaper is already
    /// missing, so there is no fight with Explorer to avoid.
    fn urgent(self) -> bool {
        matches!(
            self,
            Trigger::SurfaceLost | Trigger::ExplorerRestarted | Trigger::Requested
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing needed fixing.
    Consistent,
    /// Repairs were applied.
    Repaired,
    /// The desktop host could not be found.
    HostMissing,
}

/// Merges bursts of events into one check.
pub const COALESCE: Duration = Duration::from_millis(30);
/// Check again after a repair, once Explorer's transition has finished.
pub const FOLLOW_UP: Duration = Duration::from_millis(450);
/// Second check after a shell transition (Task View closes with a fade).
pub const SETTLE: Duration = Duration::from_millis(600);
/// Consecutive repairs before we assume Explorer is fighting us.
pub const MAX_CORRECTIONS: u32 = 4;
/// Pause between correction rounds when Explorer keeps undoing them.
pub const COOLDOWN: Duration = Duration::from_secs(3);
pub const EXPLORER_START: Duration = Duration::from_millis(200);
/// Host lookups while the desktop is missing (about two minutes in total).
pub const MAX_RETRIES: u32 = 30;

fn retry_delay(attempt: u32) -> Duration {
    let millis = 100u64 << attempt.saturating_sub(1).min(5);
    Duration::from_millis(millis.min(5_000))
}

/// Schedules attachment checks.
#[derive(Debug, Default)]
pub struct Guard {
    due: Option<Instant>,
    /// Extra check once a shell transition has finished animating.
    settle: Option<Instant>,
    corrections: u32,
    quiet_until: Option<Instant>,
    retries: u32,
}

impl Guard {
    pub fn request(&mut self, now: Instant, trigger: Trigger) {
        let mut at = now + trigger.delay();
        if !trigger.urgent() {
            if let Some(quiet) = self.quiet_until.filter(|quiet| *quiet > at) {
                at = quiet;
            }
        }
        self.due = Some(self.due.map_or(at, |due| due.min(at)));
        if trigger == Trigger::ShellTransition {
            // Later events push the settle check back: it runs once the
            // burst of transition events is over.
            self.settle = Some(at.max(now + SETTLE));
        }
    }

    pub fn deadline(&self) -> Option<Instant> {
        match (self.due, self.settle) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// Returns `true` (and clears what was due) when a check is due.
    pub fn take_due(&mut self, now: Instant) -> bool {
        let due = self.due.is_some_and(|due| now >= due);
        let settle = self.settle.is_some_and(|settle| now >= settle);
        if due {
            self.due = None;
        }
        if settle {
            self.settle = None;
        }
        due || settle
    }

    /// Records the result of a check. Returns `true` when the desktop has
    /// been missing for too long and the failure should be reported; the
    /// next trigger (e.g. Explorer starting again) restarts the search.
    pub fn finish(&mut self, now: Instant, outcome: Outcome) -> bool {
        match outcome {
            Outcome::Consistent => {
                self.corrections = 0;
                self.retries = 0;
                self.quiet_until = None;
                false
            }
            Outcome::Repaired => {
                self.retries = 0;
                self.corrections += 1;
                if self.corrections <= MAX_CORRECTIONS {
                    self.schedule(now + FOLLOW_UP);
                } else {
                    self.corrections = 0;
                    self.quiet_until = Some(now + COOLDOWN);
                    self.schedule(now + COOLDOWN);
                }
                false
            }
            Outcome::HostMissing => {
                self.retries += 1;
                if self.retries <= MAX_RETRIES {
                    self.schedule(now + retry_delay(self.retries));
                    false
                } else {
                    self.retries = 0;
                    true
                }
            }
        }
    }

    fn schedule(&mut self, at: Instant) {
        self.due = Some(self.due.map_or(at, |due| due.min(at)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROGMAN: WindowId = 0x100;
    const DEFVIEW: WindowId = 0x110;
    const WALLPAPER_WORKERW: WindowId = 0x120;
    const NEW_WORKERW: WindowId = 0x130;
    const A: WindowId = 0xA0;
    const B: WindowId = 0xB0;

    fn surface(id: WindowId, parent: WindowId) -> SurfaceView {
        SurfaceView {
            id,
            alive: true,
            parent,
            visible: true,
        }
    }

    fn slot(surfaces: Vec<SurfaceView>) -> SlotView {
        SlotView {
            expected: surfaces.len(),
            revealed: true,
            surfaces,
        }
    }

    /// Classic layout: two monitors' windows inside the wallpaper WorkerW.
    fn classic() -> Snapshot {
        Snapshot {
            current: Some(WALLPAPER_WORKERW),
            host: HostView {
                parent: WALLPAPER_WORKERW,
                anchor: None,
                visible: true,
            },
            slots: vec![slot(vec![
                surface(A, WALLPAPER_WORKERW),
                surface(B, WALLPAPER_WORKERW),
            ])],
            siblings: vec![(A, true), (B, true)],
        }
    }

    /// Windows 11 24H2 layout: icons, our windows, then Explorer's WorkerW.
    fn raised() -> Snapshot {
        Snapshot {
            current: Some(PROGMAN),
            host: HostView {
                parent: PROGMAN,
                anchor: Some(DEFVIEW),
                visible: true,
            },
            slots: vec![slot(vec![surface(A, PROGMAN)])],
            siblings: vec![(DEFVIEW, true), (A, true), (NEW_WORKERW, true)],
        }
    }

    #[test]
    fn consistent_state_needs_no_repairs() {
        assert!(plan(&classic()).is_empty());
        assert!(plan(&raised()).is_empty());
    }

    #[test]
    fn hidden_host_after_virtual_desktop_switch_is_shown_again() {
        let mut snapshot = classic();
        snapshot.host.visible = false;
        assert_eq!(plan(&snapshot), vec![Repair::ShowHost]);
    }

    #[test]
    fn hidden_host_is_left_alone_without_wallpapers() {
        let mut snapshot = classic();
        snapshot.host.visible = false;
        snapshot.slots.clear();
        snapshot.siblings.clear();
        assert!(plan(&snapshot).is_empty());
    }

    #[test]
    fn replaced_host_reparents_live_windows_without_recreating_them() {
        let mut snapshot = classic();
        snapshot.host.parent = NEW_WORKERW;
        snapshot.siblings = Vec::new();
        assert_eq!(
            plan(&snapshot),
            vec![
                Repair::Rehost,
                Repair::Reparent {
                    slot: 0,
                    surface: 0
                },
                Repair::Reparent {
                    slot: 0,
                    surface: 1
                },
            ]
        );
    }

    #[test]
    fn destroyed_windows_are_rebuilt_once_per_slot() {
        let mut snapshot = classic();
        snapshot.host.parent = NEW_WORKERW;
        for surface in &mut snapshot.slots[0].surfaces {
            surface.alive = false;
        }
        snapshot.siblings = Vec::new();
        assert_eq!(
            plan(&snapshot),
            vec![Repair::Rehost, Repair::RebuildSlot(0)]
        );
    }

    #[test]
    fn slot_without_windows_is_built_after_the_host_appears() {
        let mut snapshot = classic();
        snapshot.current = None;
        snapshot.slots = vec![SlotView {
            expected: 2,
            revealed: false,
            surfaces: Vec::new(),
        }];
        snapshot.siblings = Vec::new();
        assert_eq!(
            plan(&snapshot),
            vec![Repair::Rehost, Repair::RebuildSlot(0)]
        );
    }

    #[test]
    fn workerw_raised_above_our_windows_is_restacked() {
        let mut snapshot = raised();
        snapshot.siblings = vec![(DEFVIEW, true), (NEW_WORKERW, true), (A, true)];
        assert_eq!(plan(&snapshot), vec![Repair::Restack]);
    }

    #[test]
    fn hidden_sibling_in_front_is_harmless() {
        let mut snapshot = raised();
        snapshot.siblings = vec![(DEFVIEW, true), (NEW_WORKERW, false), (A, true)];
        assert!(plan(&snapshot).is_empty());
    }

    #[test]
    fn window_above_the_icons_is_restacked() {
        let mut snapshot = raised();
        snapshot.siblings = vec![(A, true), (DEFVIEW, true), (NEW_WORKERW, true)];
        assert_eq!(plan(&snapshot), vec![Repair::Restack]);
    }

    #[test]
    fn hidden_surface_of_revealed_slot_is_shown() {
        let mut snapshot = classic();
        snapshot.slots[0].surfaces[1].visible = false;
        snapshot.siblings[1].1 = false;
        assert_eq!(
            plan(&snapshot),
            vec![Repair::Show {
                slot: 0,
                surface: 1
            }]
        );
    }

    #[test]
    fn unrevealed_slot_stays_hidden() {
        let mut snapshot = classic();
        snapshot.slots[0].revealed = false;
        for surface in &mut snapshot.slots[0].surfaces {
            surface.visible = false;
        }
        snapshot.siblings = vec![(A, false), (B, false)];
        assert!(plan(&snapshot).is_empty());
    }

    #[test]
    fn bursts_of_events_coalesce_into_one_check() {
        let now = Instant::now();
        let mut guard = Guard::default();
        guard.request(now, Trigger::VirtualDesktopSwitched);
        guard.request(now + Duration::from_millis(5), Trigger::HostChanged);
        guard.request(now + Duration::from_millis(10), Trigger::WallpaperChanged);
        assert_eq!(guard.deadline(), Some(now + COALESCE));
        assert!(!guard.take_due(now + Duration::from_millis(29)));
        assert!(guard.take_due(now + COALESCE));
        assert_eq!(guard.deadline(), None);
    }

    #[test]
    fn leaving_task_view_is_checked_again_after_the_animation() {
        let now = Instant::now();
        let mut guard = Guard::default();
        // Task View hides, then the desktop becomes the foreground window.
        guard.request(now, Trigger::ShellTransition);
        guard.request(now + Duration::from_millis(100), Trigger::ShellTransition);
        assert!(guard.take_due(now + COALESCE));
        guard.finish(now + COALESCE, Outcome::Consistent);
        // The settle check is measured from the last event of the burst.
        let settle = now + Duration::from_millis(100) + SETTLE;
        assert_eq!(guard.deadline(), Some(settle));
        assert!(!guard.take_due(settle - Duration::from_millis(1)));
        assert!(guard.take_due(settle));
        assert_eq!(guard.deadline(), None);
    }

    #[test]
    fn lost_windows_are_checked_immediately() {
        let now = Instant::now();
        let mut guard = Guard::default();
        guard.request(now, Trigger::HostChanged);
        guard.request(now, Trigger::SurfaceLost);
        assert_eq!(guard.deadline(), Some(now));
    }

    #[test]
    fn repair_is_confirmed_by_a_follow_up_check() {
        let now = Instant::now();
        let mut guard = Guard::default();
        assert!(!guard.finish(now, Outcome::Repaired));
        assert_eq!(guard.deadline(), Some(now + FOLLOW_UP));
        assert!(guard.take_due(now + FOLLOW_UP));
        assert!(!guard.finish(now + FOLLOW_UP, Outcome::Consistent));
        assert_eq!(guard.deadline(), None);
    }

    #[test]
    fn fighting_explorer_backs_off() {
        let mut now = Instant::now();
        let mut guard = Guard::default();
        for _ in 0..MAX_CORRECTIONS {
            guard.finish(now, Outcome::Repaired);
            now += FOLLOW_UP;
            assert!(guard.take_due(now));
        }
        guard.finish(now, Outcome::Repaired);
        assert_eq!(guard.deadline(), Some(now + COOLDOWN));
        // Explorer's own events must not restart the fight early...
        guard.take_due(now + COOLDOWN);
        guard.request(now, Trigger::HostChanged);
        assert_eq!(guard.deadline(), Some(now + COOLDOWN));
        // ...but a lost window is still handled at once.
        guard.request(now, Trigger::SurfaceLost);
        assert_eq!(guard.deadline(), Some(now));
    }

    #[test]
    fn missing_desktop_is_retried_with_backoff_then_reported() {
        let mut now = Instant::now();
        let mut guard = Guard::default();
        let mut last_gap = Duration::ZERO;
        for _ in 0..MAX_RETRIES {
            assert!(!guard.finish(now, Outcome::HostMissing));
            let due = guard.deadline().expect("retry scheduled");
            let gap = due - now;
            assert!(gap >= last_gap && gap <= Duration::from_secs(5));
            last_gap = gap;
            assert!(guard.take_due(due));
            now = due;
        }
        assert!(guard.finish(now, Outcome::HostMissing));
        assert_eq!(guard.deadline(), None);
    }
}
