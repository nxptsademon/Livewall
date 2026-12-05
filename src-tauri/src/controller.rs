//! Owns the desired wallpaper state and keeps the renderer in sync with it.
//!
//! Everything that can change what is on screen — user actions, monitor
//! changes, auto-pause conditions, settings, renderer restarts — funnels into
//! [`Controller::sync`], which rebuilds the scene and sends only what changed.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant};

use livewall_core::autopause::{self, PauseDecision, PauseReason, SystemConditions};
use livewall_core::database::Database;
use livewall_core::display::{AssignmentState, DisplayState};
use livewall_core::paths::AppPaths;
use livewall_core::settings::{HardwareInfo, PerformanceProfile, Settings};
use livewall_core::wallpapers::Library;
use livewall_core::WallpaperPatch;
use livewall_protocol::{
    AdapterInfo, Command, Event, LayoutMode, MonitorInfo, PerformanceConfig, PlayState,
    PlaybackAction, RenderSettings, Scene, SourceSpec, SourceStatus, Suspension, Target,
    PROTOCOL_VERSION,
};
use parking_lot::{Mutex, MutexGuard, RwLock};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::i18n;
use crate::platform::system::SystemWatcher;
use crate::renderer::{RendererEvent, RendererHandle, RendererStatus};

const DISPLAY_KEY: &str = "display";
const SAVE_DELAY: Duration = Duration::from_millis(400);

/// Everything the UI needs to draw the display page and status indicators.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplaySnapshot {
    pub layout: LayoutMode,
    pub shared: Option<AssignmentState>,
    /// Assignment shown on each monitor, keyed by monitor id.
    pub assignments: BTreeMap<String, AssignmentState>,
    pub monitors: Vec<MonitorInfo>,
    pub statuses: Vec<SourceStatus>,
    pub user_paused: bool,
    /// Paused by a power or game policy.
    pub system_paused: bool,
    pub suspended: Suspension,
    pub reasons: Vec<PauseReason>,
    pub renderer: RendererStatus,
    pub adapter: Option<AdapterInfo>,
    pub profile: PerformanceProfile,
    pub performance: PerformanceConfig,
    pub muted: bool,
}

struct Inner {
    display: DisplayState,
    monitors: Vec<MonitorInfo>,
    conditions: SystemConditions,
    decision: PauseDecision,
    statuses: Vec<SourceStatus>,
    renderer: RendererStatus,
    hardware: HardwareInfo,
    ready: bool,
    sent_scene: Option<Scene>,
    sent_suspension: Option<Suspension>,
    sent_performance: Option<PerformanceConfig>,
}

enum Persist {
    Display(DisplayState),
    Wallpaper(String, RenderSettings),
    Flush(Sender<()>),
}

pub struct Controller {
    app: AppHandle,
    library: Arc<Library>,
    settings: Arc<RwLock<Settings>>,
    inner: Mutex<Inner>,
    renderer: OnceLock<RendererHandle>,
    watcher: OnceLock<SystemWatcher>,
    games: Arc<RwLock<Vec<String>>>,
    saver: Sender<Persist>,
}

impl Controller {
    pub fn new(
        app: AppHandle,
        db: Arc<Database>,
        library: Arc<Library>,
        settings: Arc<RwLock<Settings>>,
        hardware: HardwareInfo,
    ) -> Arc<Self> {
        let (restore, games) = {
            let settings = settings.read();
            (
                settings.startup.restore_wallpaper,
                settings.auto_pause.game_executables.clone(),
            )
        };
        let mut display = if restore {
            db.get_value::<DisplayState>(DISPLAY_KEY)
                .ok()
                .flatten()
                .unwrap_or_default()
        } else {
            DisplayState::default()
        };
        // Drop references to wallpapers removed while LiveWall was closed.
        let thumbs = library.paths().thumbnails();
        let missing: Vec<String> = display
            .wallpaper_ids()
            .filter(|id| db.get_wallpaper(id, &thumbs).is_err())
            .map(str::to_string)
            .collect();
        for id in &missing {
            display.forget_wallpaper(id);
        }

        let (saver, rx) = channel();
        let saver_db = db.clone();
        let _ = std::thread::Builder::new()
            .name("state-saver".into())
            .spawn(move || run_saver(saver_db, rx));

        Arc::new(Self {
            app,
            library,
            settings,
            inner: Mutex::new(Inner {
                display,
                monitors: Vec::new(),
                conditions: SystemConditions::default(),
                decision: PauseDecision::default(),
                statuses: Vec::new(),
                renderer: RendererStatus::Starting,
                hardware,
                ready: false,
                sent_scene: None,
                sent_suspension: None,
                sent_performance: None,
            }),
            renderer: OnceLock::new(),
            watcher: OnceLock::new(),
            games: Arc::new(RwLock::new(games)),
            saver,
        })
    }

    /// Starts the renderer process and the system watcher.
    pub fn start(self: &Arc<Self>, paths: &AppPaths) {
        let gpu = self.settings.read().performance.gpu_preference;
        let weak: Weak<Self> = Arc::downgrade(self);
        let renderer = RendererHandle::start(
            paths,
            gpu,
            Arc::new(move |event| {
                if let Some(controller) = weak.upgrade() {
                    controller.on_renderer(event);
                }
            }),
        );
        let _ = self.renderer.set(renderer);

        let weak: Weak<Self> = Arc::downgrade(self);
        let watcher = SystemWatcher::start(self.games.clone(), move |conditions| {
            if let Some(controller) = weak.upgrade() {
                controller.on_conditions(conditions);
            }
        });
        let _ = self.watcher.set(watcher);
    }

    fn send(&self, command: Command) {
        if let Some(renderer) = self.renderer.get() {
            renderer.send(command);
        }
    }

    // ---------------------------------------------------------------- events

    fn on_renderer(&self, event: RendererEvent) {
        let mut inner = self.inner.lock();
        match event {
            RendererEvent::Status(status) => {
                if !matches!(status, RendererStatus::Running) {
                    inner.ready = false;
                    inner.statuses.clear();
                }
                if let RendererStatus::Failed(message) = &status {
                    if inner.renderer != status {
                        self.notify_error(message);
                    }
                }
                inner.renderer = status;
            }
            RendererEvent::Protocol(Event::Ready { protocol, adapter }) => {
                if protocol != PROTOCOL_VERSION {
                    tracing::warn!(protocol, "renderer protocol mismatch");
                }
                tracing::info!(adapter = %adapter.name, "renderer ready");
                inner.hardware.adapter = Some(adapter);
                inner.ready = true;
                inner.sent_scene = None;
                inner.sent_suspension = None;
                inner.sent_performance = None;
                // Monitors follow immediately; wait for them before sending
                // a per-monitor scene.
                return self.emit_state(&inner);
            }
            RendererEvent::Protocol(Event::Monitors { monitors }) => {
                inner.monitors = monitors;
                self.recompute(&mut inner);
            }
            RendererEvent::Protocol(Event::Status { sources }) => inner.statuses = sources,
            RendererEvent::Protocol(Event::DesktopReattached) => {
                tracing::info!("wallpaper re-attached to the desktop");
                return;
            }
            RendererEvent::Protocol(Event::Error { message }) => {
                tracing::warn!("renderer: {message}");
                let _ = self.app.emit("renderer-error", &message);
                return;
            }
        }
        self.sync(&mut inner, false);
    }

    fn on_conditions(&self, conditions: SystemConditions) {
        let mut inner = self.inner.lock();
        inner.hardware.has_battery = conditions.has_battery;
        inner.conditions = conditions;
        let before = inner.decision.reasons.clone();
        self.recompute(&mut inner);
        self.notify_pause_change(&before, &inner.decision.reasons);
        self.sync(&mut inner, false);
    }

    fn recompute(&self, inner: &mut Inner) {
        let settings = self.settings.read();
        inner.decision =
            autopause::decide(&settings.auto_pause, &inner.conditions, &inner.monitors);
    }

    // ---------------------------------------------------------------- sync

    /// Sends the renderer whatever differs from what it last received and
    /// publishes the new state to the UI.
    fn sync(&self, inner: &mut MutexGuard<'_, Inner>, persist: bool) {
        if persist {
            let _ = self.saver.send(Persist::Display(inner.display.clone()));
        }
        if inner.ready && !inner.monitors.is_empty() {
            let (_, performance) = self.performance(inner);
            if inner.sent_performance != Some(performance) {
                self.send(Command::Configure { performance });
                inner.sent_performance = Some(performance);
            }
            let suspension = inner.decision.suspension.clone();
            if inner.sent_suspension.as_ref() != Some(&suspension) {
                self.send(Command::Suspend {
                    suspension: suspension.clone(),
                });
                inner.sent_suspension = Some(suspension);
            }
            let scene = inner.display.build_scene(
                &inner.monitors,
                |id| self.resolve(id),
                inner.decision.pause_all,
            );
            if inner.sent_scene.as_ref() != Some(&scene) {
                self.send(Command::SetScene {
                    scene: scene.clone(),
                });
                inner.sent_scene = Some(scene);
            }
        }
        self.emit_state(inner);
    }

    fn resolve(&self, id: &str) -> Option<SourceSpec> {
        let thumbs = self.library.paths().thumbnails();
        let wallpaper = self.library.db().get_wallpaper(id, &thumbs).ok()?;
        Some(SourceSpec {
            kind: wallpaper.kind,
            location: wallpaper.location,
        })
    }

    fn performance(&self, inner: &Inner) -> (PerformanceProfile, PerformanceConfig) {
        self.settings.read().performance.resolve(&inner.hardware)
    }

    fn emit_state(&self, inner: &Inner) {
        let snapshot = self.build_snapshot(inner);
        crate::tray::update_state(&self.app, snapshot.user_paused, snapshot.muted);
        let _ = self.app.emit("display-state", &snapshot);
    }

    fn build_snapshot(&self, inner: &Inner) -> DisplaySnapshot {
        let (profile, performance) = self.performance(inner);
        let assignments: BTreeMap<String, AssignmentState> = inner
            .monitors
            .iter()
            .filter_map(|m| {
                inner
                    .display
                    .effective(&m.id)
                    .map(|a| (m.id.clone(), a.clone()))
            })
            .collect();
        let muted = assignments
            .values()
            .chain(inner.display.shared.iter())
            .all(|a| a.settings.playback.muted);
        DisplaySnapshot {
            layout: inner.display.layout,
            shared: inner.display.shared.clone(),
            assignments,
            monitors: inner.monitors.clone(),
            statuses: inner.statuses.clone(),
            user_paused: inner.display.user_paused,
            system_paused: inner.decision.pause_all,
            suspended: inner.decision.suspension.clone(),
            reasons: inner.decision.reasons.clone(),
            renderer: inner.renderer.clone(),
            adapter: inner.hardware.adapter.clone(),
            profile,
            performance,
            muted,
        }
    }

    pub fn snapshot(&self) -> DisplaySnapshot {
        self.build_snapshot(&self.inner.lock())
    }

    pub fn hardware(&self) -> HardwareInfo {
        self.inner.lock().hardware.clone()
    }

    // ---------------------------------------------------------------- actions

    /// Shows a wallpaper on one monitor, or on all of them.
    pub fn apply(&self, wallpaper_id: &str, monitor: Option<&str>) -> Result<(), String> {
        let thumbs = self.library.paths().thumbnails();
        let wallpaper = self
            .library
            .db()
            .get_wallpaper(wallpaper_id, &thumbs)
            .map_err(|e| e.to_string())?;
        self.library.touch(wallpaper_id);
        let mut inner = self.inner.lock();
        inner
            .display
            .apply(monitor, wallpaper_id, wallpaper.settings);
        self.sync(&mut inner, true);
        drop(inner);
        crate::tray::rebuild(&self.app);
        Ok(())
    }

    pub fn clear(&self, monitor: Option<&str>) {
        let mut inner = self.inner.lock();
        let shows_shared = monitor.is_some_and(|m| !inner.display.monitors.contains_key(m));
        if let (Some(monitor), LayoutMode::PerMonitor, true) =
            (monitor, inner.display.layout, shows_shared)
        {
            // The monitor showed the shared wallpaper: give the others their
            // own copies so they keep showing it.
            let others: Vec<String> = inner
                .monitors
                .iter()
                .map(|m| m.id.clone())
                .filter(|id| id != monitor)
                .collect();
            for id in &others {
                inner.display.targets_mut(Some(id));
            }
        }
        inner.display.clear(monitor);
        self.sync(&mut inner, true);
    }

    pub fn set_layout(&self, layout: LayoutMode) {
        let mut inner = self.inner.lock();
        let monitors = inner.monitors.clone();
        inner.display.set_layout(layout, &monitors);
        self.sync(&mut inner, true);
    }

    pub fn playback(&self, action: PlaybackAction, monitor: Option<&str>) {
        let mut inner = self.inner.lock();
        let state = match action {
            PlaybackAction::Play | PlaybackAction::Restart => PlayState::Playing,
            PlaybackAction::Pause => PlayState::Paused,
            PlaybackAction::Stop => PlayState::Stopped,
        };
        for assignment in inner.display.targets_mut(monitor) {
            assignment.state = state;
        }
        if action == PlaybackAction::Play {
            inner.display.user_paused = false;
        }
        self.sync(&mut inner, true);
        if action == PlaybackAction::Restart && inner.ready {
            let target = monitor.map_or(Target::All, |m| Target::Monitor(m.to_string()));
            self.send(Command::Playback { target, action });
        }
    }

    /// Changes the render settings of one monitor (or all) and remembers
    /// them as the wallpaper's defaults.
    pub fn update_settings(&self, monitor: Option<&str>, settings: RenderSettings) {
        let settings = settings.sanitized();
        let mut inner = self.inner.lock();
        let mut changed = BTreeSet::new();
        for assignment in inner.display.targets_mut(monitor) {
            assignment.settings = settings;
            changed.insert(assignment.wallpaper_id.clone());
        }
        for id in changed {
            let _ = self.saver.send(Persist::Wallpaper(id, settings));
        }
        self.sync(&mut inner, true);
    }

    pub fn set_user_paused(&self, paused: bool) {
        let mut inner = self.inner.lock();
        if inner.display.user_paused != paused {
            inner.display.user_paused = paused;
            self.sync(&mut inner, true);
        }
    }

    pub fn toggle_pause(&self) {
        let paused = self.inner.lock().display.user_paused;
        self.set_user_paused(!paused);
    }

    pub fn toggle_mute(&self) {
        let mut inner = self.inner.lock();
        let mute = inner
            .display
            .targets_mut(None)
            .iter()
            .any(|a| !a.settings.playback.muted);
        let mut changed = BTreeMap::new();
        for assignment in inner.display.targets_mut(None) {
            assignment.settings.playback.muted = mute;
            changed.insert(assignment.wallpaper_id.clone(), assignment.settings);
        }
        for (id, settings) in changed {
            let _ = self.saver.send(Persist::Wallpaper(id, settings));
        }
        self.sync(&mut inner, true);
    }

    /// Advances every monitor to the next wallpaper in the library.
    pub fn next_wallpaper(&self) -> Result<(), String> {
        let thumbs = self.library.paths().thumbnails();
        let mut list = self
            .library
            .db()
            .list_wallpapers(&thumbs)
            .map_err(|e| e.to_string())?;
        if list.is_empty() {
            return Ok(());
        }
        list.sort_by_cached_key(|w| w.title.to_lowercase());
        let current = {
            let inner = self.inner.lock();
            let primary = inner
                .monitors
                .iter()
                .find(|m| m.primary)
                .or(inner.monitors.first());
            primary
                .and_then(|m| inner.display.effective(&m.id))
                .or(inner.display.shared.as_ref())
                .map(|a| a.wallpaper_id.clone())
        };
        let index = current
            .and_then(|id| list.iter().position(|w| w.id == id))
            .map_or(0, |i| (i + 1) % list.len());
        self.apply(&list[index].id, None)
    }

    /// Removes deleted wallpapers from the screen.
    pub fn forget(&self, ids: &[String]) {
        let mut inner = self.inner.lock();
        for id in ids {
            inner.display.forget_wallpaper(id);
        }
        self.sync(&mut inner, true);
    }

    /// Applies changed settings: performance, auto-pause rules, GPU.
    pub fn settings_changed(&self, old: &Settings, new: &Settings) {
        if old.auto_pause.game_executables != new.auto_pause.game_executables {
            *self.games.write() = new.auto_pause.game_executables.clone();
            if let Some(watcher) = self.watcher.get() {
                watcher.refresh();
            }
        }
        if old.performance.gpu_preference != new.performance.gpu_preference {
            self.restart_renderer(Some(new.performance.gpu_preference));
        }
        let mut inner = self.inner.lock();
        self.recompute(&mut inner);
        self.sync(&mut inner, false);
    }

    pub fn restart_renderer(&self, gpu: Option<livewall_protocol::GpuPreference>) {
        {
            let mut inner = self.inner.lock();
            inner.ready = false;
        }
        if let Some(renderer) = self.renderer.get() {
            renderer.restart(gpu);
        }
    }

    /// Stops the renderer (restoring the system wallpaper) and flushes state.
    pub fn shutdown(&self) {
        if let Some(renderer) = self.renderer.get() {
            renderer.stop();
        }
        let (tx, rx) = channel();
        if self.saver.send(Persist::Flush(tx)).is_ok() {
            let _ = rx.recv_timeout(Duration::from_secs(2));
        }
    }

    // ---------------------------------------------------------------- notifications

    fn notify_pause_change(&self, before: &[PauseReason], after: &[PauseReason]) {
        let settings = self.settings.read();
        if !settings.notifications.enabled || !settings.notifications.auto_pause {
            return;
        }
        let policy = |r: &&PauseReason| {
            matches!(
                r,
                PauseReason::Game
                    | PauseReason::OnBattery
                    | PauseReason::BatterySaver
                    | PauseReason::LowBattery
                    | PauseReason::RemoteDesktop
            )
        };
        let strings = i18n::strings(&settings.appearance.language);
        let started: Vec<&PauseReason> = after
            .iter()
            .filter(policy)
            .filter(|r| !before.contains(r))
            .collect();
        let was = before.iter().any(|r| policy(&r));
        let is = after.iter().any(|r| policy(&r));
        if let Some(reason) = started.first() {
            crate::notify(&self.app, strings.paused_title, strings.reason(**reason));
        } else if was && !is {
            crate::notify(&self.app, strings.resumed_title, strings.resumed_body);
        }
    }

    fn notify_error(&self, message: &str) {
        let settings = self.settings.read();
        if settings.notifications.enabled && settings.notifications.errors {
            let strings = i18n::strings(&settings.appearance.language);
            crate::notify(&self.app, strings.error_title, message);
        }
    }
}

/// Writes state changes in the background, coalescing bursts (e.g. a
/// slider being dragged) into one write.
fn run_saver(db: Arc<Database>, rx: Receiver<Persist>) {
    while let Ok(first) = rx.recv() {
        let mut display = None;
        let mut wallpapers: BTreeMap<String, RenderSettings> = BTreeMap::new();
        let mut flushes = Vec::new();
        let mut take = |item: Persist| match item {
            Persist::Display(state) => display = Some(state),
            Persist::Wallpaper(id, settings) => {
                wallpapers.insert(id, settings);
            }
            Persist::Flush(done) => flushes.push(done),
        };
        take(first);
        let deadline = Instant::now() + SAVE_DELAY * 5;
        let mut quiet_until = Instant::now() + SAVE_DELAY;
        loop {
            let now = Instant::now();
            let wait = quiet_until.min(deadline).saturating_duration_since(now);
            if wait.is_zero() {
                break;
            }
            match rx.recv_timeout(wait) {
                Ok(Persist::Flush(done)) => {
                    take(Persist::Flush(done));
                    break;
                }
                Ok(item) => {
                    take(item);
                    quiet_until = Instant::now() + SAVE_DELAY;
                }
                Err(_) => break,
            }
        }
        if let Some(state) = display {
            if let Err(err) = db.set_value(DISPLAY_KEY, &state) {
                tracing::warn!("cannot save display state: {err}");
            }
        }
        for (id, settings) in wallpapers {
            let patch = WallpaperPatch {
                settings: Some(settings),
                ..Default::default()
            };
            if let Err(err) = db.update_wallpaper(&id, &patch) {
                tracing::debug!(%id, "cannot save wallpaper settings: {err}");
            }
        }
        for done in flushes {
            let _ = done.send(());
        }
    }
}
