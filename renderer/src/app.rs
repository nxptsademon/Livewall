//! Renderer state machine and the event-driven main loop.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use livewall_protocol::{
    Command, Event, MonitorInfo, PerformanceConfig, PlayState, PlaybackAction, RenderSettings,
    Scene, SourcePhase, SourceStatus, Suspension, Target, WallpaperKind, PROTOCOL_VERSION,
};
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment;
use windows::Win32::Foundation::{HANDLE, HWND, WAIT_FAILED};
use windows::Win32::Graphics::Dxgi::{DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET};
use windows::Win32::Media::MediaFoundation::{
    MFShutdown, MFStartup, MFSTARTUP_FULL, MF_API_VERSION, MF_SDK_VERSION,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::{
    CreateWaitableTimerExW, SetWaitableTimer, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, INFINITE,
    TIMER_ALL_ACCESS,
};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, DispatchMessageW, MsgWaitForMultipleObjectsEx, PeekMessageW, TranslateMessage,
    MSG, MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT, WM_QUIT,
};

use crate::attach::{self, Guard, Outcome, Repair, SlotView, Snapshot, Trigger};
use crate::desktop::{self, DesktopHost};
use crate::desktop_watch::DesktopWatch;
use crate::events::{pop_local, LocalEvent, Signal, SignalReceiver, SignalSender};
use crate::gpu::{Gpu, RenderTexture, TextureRef};
use crate::scene::{self, SlotPlan};
use crate::sources::gif::GifSource;
use crate::sources::image::ImageSource;
use crate::sources::shader::ShaderSource;
use crate::sources::video::VideoSource;
use crate::sources::web::{self, WebSource};
use crate::sources::{FailedSource, GpuSource, LoadState, SourceContext};
use crate::surface::{self, Surface};
use crate::util::describe;
use crate::{ipc, monitors, Options};

/// Display changes arrive in bursts; wait for them to settle.
const DISPLAY_SETTLE: Duration = Duration::from_millis(400);
/// Longest time an old wallpaper stays on screen waiting for its successor.
const HANDOFF_TIMEOUT: Duration = Duration::from_secs(4);

pub fn run(options: Options) -> Result<(), String> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|e| format!("COM initialisation failed: {}", describe(&e)))?;
        MFStartup((MF_SDK_VERSION << 16) | MF_API_VERSION, MFSTARTUP_FULL)
            .map_err(|e| format!("Media Foundation is unavailable: {}", describe(&e)))?;
    }

    let control = surface::create_control_window()
        .map_err(|e| format!("cannot create control window: {e}"))?;
    let (tx, rx) = mpsc::channel();
    let sender = SignalSender::new(tx, control);
    ipc::spawn_reader(sender.clone());

    let result = App::new(options, sender).and_then(|mut app| {
        let result = app.run_loop(&rx);
        app.shutdown();
        result
    });

    unsafe {
        let _ = DestroyWindow(control);
        let _ = MFShutdown();
        CoUninitialize();
    }
    result
}

enum Content {
    Gpu(Box<dyn GpuSource>),
    Web(WebSource),
}

struct Slot {
    id: u64,
    monitor_ids: Vec<String>,
    rects: Vec<livewall_protocol::Rect>,
    assignment: livewall_protocol::Assignment,
    content: Content,
    surfaces: Vec<Surface>,
    blur: Option<RenderTexture>,
    blur_valid: bool,
    revealed: bool,
    created: Instant,
    surface_error: Option<String>,
}

impl Slot {
    fn load_state(&self) -> LoadState {
        if let Some(error) = &self.surface_error {
            return LoadState::Failed(error.clone());
        }
        match &self.content {
            Content::Gpu(source) => source.load_state(),
            Content::Web(source) => source.load_state(),
        }
    }

    /// Content is ready to be shown (or has failed and shows the background).
    fn presentable(&self) -> bool {
        match &self.content {
            Content::Gpu(source) => {
                source.texture().is_some() || matches!(source.load_state(), LoadState::Failed(_))
            }
            Content::Web(source) => !matches!(source.load_state(), LoadState::Loading),
        }
    }

    fn mark_dirty(&mut self) {
        self.blur_valid = false;
        for surface in &mut self.surfaces {
            surface.dirty = true;
        }
    }
}

enum WebEnvironment {
    Idle,
    Creating,
    Ready(ICoreWebView2Environment),
    Failed(String),
}

struct App {
    options: Options,
    sender: SignalSender,
    gpu: Gpu,
    host: Option<DesktopHost>,
    monitors: Vec<MonitorInfo>,
    performance: PerformanceConfig,
    scene: Scene,
    suspension: Suspension,
    slots: Vec<Slot>,
    retiring: Vec<(Slot, Instant)>,
    next_id: u64,
    web_env: WebEnvironment,
    display_refresh_at: Option<Instant>,
    /// Schedules desktop attachment checks.
    guard: Guard,
    watch: DesktopWatch,
    last_status: Vec<SourceStatus>,
    exit: bool,
}

impl App {
    fn new(options: Options, sender: SignalSender) -> Result<Self, String> {
        let gpu = Gpu::new(options.gpu_preference)
            .map_err(|e| format!("Direct3D 11 is unavailable: {}", describe(&e)))?;
        let host = DesktopHost::locate();
        if host.is_none() {
            tracing::warn!("the Explorer desktop window was not found; will retry");
        }
        let watch = DesktopWatch::start(sender.clone());
        watch.follow(host.as_ref());
        let monitors = monitors::enumerate();
        ipc::send_event(&Event::Ready {
            protocol: PROTOCOL_VERSION,
            adapter: gpu.adapter.clone(),
        });
        ipc::send_event(&Event::Monitors {
            monitors: monitors.clone(),
        });
        let mut app = Self {
            options,
            sender,
            gpu,
            host,
            monitors,
            performance: PerformanceConfig::default(),
            scene: Scene::empty(),
            suspension: Suspension::default(),
            slots: Vec::new(),
            retiring: Vec::new(),
            next_id: 0,
            web_env: WebEnvironment::Idle,
            display_refresh_at: None,
            guard: Guard::default(),
            watch,
            last_status: Vec::new(),
            exit: false,
        };
        if app.host.is_none() {
            app.guard.request(Instant::now(), Trigger::Requested);
        }
        Ok(app)
    }

    fn run_loop(&mut self, signals: &SignalReceiver) -> Result<(), String> {
        let timer = unsafe {
            CreateWaitableTimerExW(
                None,
                None,
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS.0,
            )
            .or_else(|_| CreateWaitableTimerExW(None, None, 0, TIMER_ALL_ACCESS.0))
            .map_err(|e| format!("cannot create frame timer: {e}"))?
        };
        let mut msg = MSG::default();
        while !self.exit {
            unsafe {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        self.exit = true;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            while let Some(event) = pop_local() {
                self.on_local(event);
            }
            while let Ok(signal) = signals.try_recv() {
                self.on_signal(signal);
            }
            let now = Instant::now();
            self.on_timers(now);
            self.tick(now);
            self.publish_status();
            if self.exit {
                break;
            }
            self.wait(timer);
        }
        Ok(())
    }

    fn wait(&self, timer: HANDLE) {
        let deadline = self.next_deadline();
        unsafe {
            let handles: Vec<HANDLE> = match deadline {
                Some(deadline) => {
                    let wait = deadline
                        .saturating_duration_since(Instant::now())
                        .max(Duration::from_micros(500));
                    // Negative due time = relative, in 100 ns units.
                    let due = -((wait.as_nanos() / 100) as i64).max(1);
                    if SetWaitableTimer(timer, &due, 0, None, None, false).is_ok() {
                        vec![timer]
                    } else {
                        Vec::new()
                    }
                }
                None => Vec::new(),
            };
            let timeout = if deadline.is_some() && handles.is_empty() {
                1
            } else {
                INFINITE
            };
            let result = MsgWaitForMultipleObjectsEx(
                Some(&handles),
                timeout,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
            if result == WAIT_FAILED {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    fn next_deadline(&self) -> Option<Instant> {
        let sources = self.slots.iter().filter_map(|slot| match &slot.content {
            Content::Gpu(source) => source.next_deadline(),
            Content::Web(_) => None,
        });
        let handoff = self.retiring.iter().map(|(_, deadline)| *deadline);
        let reveal = self
            .slots
            .iter()
            .filter(|s| !s.revealed)
            .map(|s| s.created + HANDOFF_TIMEOUT);
        sources
            .chain(handoff)
            .chain(reveal)
            .chain(self.display_refresh_at)
            .chain(self.guard.deadline())
            .min()
    }

    fn context(&self) -> SourceContext {
        let max_refresh = self
            .monitors
            .iter()
            .map(|m| m.refresh_rate)
            .max()
            .unwrap_or(60)
            .max(1);
        let fps = match self.performance.fps_limit {
            0 => max_refresh,
            limit => limit.min(max_refresh),
        };
        let longest_edge = self
            .monitors
            .iter()
            .map(|m| m.rect.width.max(m.rect.height) as u32)
            .max()
            .unwrap_or(1920);
        SourceContext {
            frame_interval: Duration::from_secs_f64(1.0 / fps.max(1) as f64),
            max_texture_dim: (longest_edge * 2).clamp(2048, 16384),
            vram_budget_bytes: self.performance.vram_budget_mb as u64 * 1024 * 1024,
            render_scale: self.performance.render_scale,
        }
    }

    // ---------------------------------------------------------------- input

    fn on_signal(&mut self, signal: Signal) {
        match signal {
            Signal::Command(command) => self.on_command(command),
            Signal::HostDisconnected => {
                tracing::info!("host disconnected");
                self.exit = true;
            }
            Signal::Desktop(trigger) => {
                tracing::debug!(?trigger, "desktop change reported");
                self.guard.request(Instant::now(), trigger);
            }
            Signal::Source { id, payload } => {
                let Some(slot) = self
                    .slots
                    .iter_mut()
                    .chain(self.retiring.iter_mut().map(|(s, _)| s))
                    .find(|s| s.id == id)
                else {
                    return;
                };
                if let Content::Gpu(source) = &mut slot.content {
                    if source.handle(&self.gpu, payload) {
                        slot.mark_dirty();
                    }
                }
                // A source that just finished loading may need to start playing.
                self.sync_activity();
            }
        }
    }

    fn on_command(&mut self, command: Command) {
        tracing::debug!(?command, "command");
        match command {
            Command::Configure { performance } => {
                self.performance = performance.sanitized();
                let context = self.context();
                for slot in &mut self.slots {
                    if let Content::Gpu(source) = &mut slot.content {
                        source.set_context(&context);
                    }
                }
                self.update_output_sizes();
            }
            Command::SetScene { scene } => {
                self.scene = scene;
                self.apply_scene();
            }
            Command::UpdateSettings { target, settings } => {
                let settings = settings.sanitized();
                for assignment in scene::assignments_mut(&mut self.scene, &target) {
                    assignment.settings = settings;
                }
                for slot in self.slots.iter_mut().filter(|s| slot_matches(s, &target)) {
                    apply_settings(slot, settings);
                }
            }
            Command::Playback { target, action } => self.playback(&target, action),
            Command::Suspend { suspension } => {
                self.suspension = suspension;
                self.sync_activity();
            }
            Command::Refresh => {
                self.display_refresh_at = Some(Instant::now());
                self.guard.request(Instant::now(), Trigger::Requested);
            }
            Command::Shutdown => self.exit = true,
        }
    }

    fn playback(&mut self, target: &Target, action: PlaybackAction) {
        let state = match action {
            PlaybackAction::Play | PlaybackAction::Restart => PlayState::Playing,
            PlaybackAction::Pause => PlayState::Paused,
            PlaybackAction::Stop => PlayState::Stopped,
        };
        for assignment in scene::assignments_mut(&mut self.scene, target) {
            assignment.state = state;
        }
        let rewind = matches!(action, PlaybackAction::Stop | PlaybackAction::Restart);
        for slot in self.slots.iter_mut().filter(|s| slot_matches(s, target)) {
            let was_stopped = slot.assignment.state == PlayState::Stopped;
            slot.assignment.state = state;
            if rewind || (was_stopped && action == PlaybackAction::Play) {
                match &mut slot.content {
                    Content::Gpu(source) => {
                        if source.rewind(&self.gpu) {
                            slot.mark_dirty();
                        }
                    }
                    Content::Web(source) => {
                        if action == PlaybackAction::Restart {
                            source.reload();
                        }
                    }
                }
            }
        }
        self.sync_activity();
    }

    fn on_local(&mut self, event: LocalEvent) {
        match event {
            LocalEvent::DisplayChanged => {
                self.display_refresh_at = Some(Instant::now() + DISPLAY_SETTLE);
            }
            LocalEvent::ExplorerRestarted => {
                tracing::info!("Explorer restarted; re-attaching");
                self.guard
                    .request(Instant::now(), Trigger::ExplorerRestarted);
            }
            LocalEvent::WallpaperChanged => {
                self.guard
                    .request(Instant::now(), Trigger::WallpaperChanged);
            }
            LocalEvent::SurfaceDestroyed(hwnd) => {
                let mut ours = false;
                let slots = self
                    .slots
                    .iter_mut()
                    .chain(self.retiring.iter_mut().map(|(slot, _)| slot));
                for surface in slots.flat_map(|slot| slot.surfaces.iter_mut()) {
                    if surface.raw_hwnd() == hwnd {
                        surface.mark_destroyed();
                        ours = true;
                    }
                }
                if ours {
                    tracing::warn!("a wallpaper window was destroyed by Explorer");
                    self.guard.request(Instant::now(), Trigger::SurfaceLost);
                }
            }
            LocalEvent::SurfaceExposed(hwnd) => {
                for slot in &mut self.slots {
                    if let Some(surface) = slot.surfaces.iter_mut().find(|w| w.raw_hwnd() == hwnd) {
                        surface.dirty = true;
                    }
                }
            }
            LocalEvent::WebEnvironment(result) => match result {
                Ok(environment) => {
                    for slot in &mut self.slots {
                        if let Content::Web(source) = &mut slot.content {
                            source.request_controllers(&environment);
                        }
                    }
                    self.web_env = WebEnvironment::Ready(environment);
                }
                Err(message) => {
                    tracing::error!("WebView2 environment failed: {message}");
                    for slot in &mut self.slots {
                        if let Content::Web(source) = &mut slot.content {
                            source.fail(format!("WebView2 is unavailable: {message}"));
                        }
                    }
                    self.web_env = WebEnvironment::Failed(message);
                }
            },
            LocalEvent::WebController { instance, result } => {
                if let Some(source) = self.web_source_for(instance) {
                    source.on_controller(instance, result);
                }
            }
            LocalEvent::WebNavigated { instance, success } => {
                if let Some(source) = self.web_source_for(instance) {
                    source.on_navigated(instance, success);
                }
            }
            LocalEvent::WebProcessFailed { instance } => {
                if let Some(index) = self.slots.iter().position(|slot| match &slot.content {
                    Content::Web(source) => source.owns(instance),
                    Content::Gpu(_) => false,
                }) {
                    tracing::warn!("web wallpaper process failed; recreating");
                    self.rebuild_surfaces(index);
                }
            }
        }
    }

    fn web_source_for(&mut self, instance: u64) -> Option<&mut WebSource> {
        self.slots
            .iter_mut()
            .find_map(|slot| match &mut slot.content {
                Content::Web(source) if source.owns(instance) => Some(source),
                _ => None,
            })
    }

    fn on_timers(&mut self, now: Instant) {
        if self.display_refresh_at.is_some_and(|at| now >= at) {
            self.display_refresh_at = None;
            self.refresh_monitors();
            // Explorer may rebuild the wallpaper host for the new layout.
            self.guard.request(now, Trigger::DisplayChanged);
        }
        if self.guard.take_due(now) {
            self.verify_desktop(now);
        }
        // Old wallpapers that waited too long for their successor.
        self.retiring.retain(|(_, deadline)| now < *deadline);
        let mut reveal = Vec::new();
        for (index, slot) in self.slots.iter().enumerate() {
            if !slot.revealed && (slot.presentable() || now >= slot.created + HANDOFF_TIMEOUT) {
                reveal.push(index);
            }
        }
        for index in reveal {
            self.reveal(index);
        }
    }

    // ---------------------------------------------------------------- scene

    fn apply_scene(&mut self) {
        let plans = scene::plan(&self.scene, &self.monitors);
        let mut old = std::mem::take(&mut self.slots);
        let mut slots = Vec::with_capacity(plans.len());
        for plan in plans {
            let reuse = old
                .iter()
                .position(|s| {
                    s.assignment.source == plan.assignment.source
                        && s.monitor_ids == plan.monitor_ids
                })
                .or_else(|| {
                    old.iter()
                        .position(|s| s.assignment.source == plan.assignment.source)
                });
            let slot = match reuse {
                Some(index) => {
                    let mut slot = old.remove(index);
                    self.update_slot(&mut slot, plan);
                    slot
                }
                None => self.create_slot(plan),
            };
            slots.push(slot);
        }
        let had_content = !old.is_empty() || !self.slots.is_empty();
        // Keep replaced wallpapers visible until their successors are ready.
        let deadline = Instant::now() + HANDOFF_TIMEOUT;
        for mut slot in old {
            if let Content::Gpu(source) = &mut slot.content {
                source.set_active(false);
            }
            let covered = slots.iter().any(|s: &Slot| {
                !s.revealed && s.monitor_ids.iter().any(|m| slot.monitor_ids.contains(m))
            });
            if covered {
                self.retiring.push((slot, deadline));
            }
        }
        self.slots = slots;
        if self.slots.is_empty() && self.retiring.is_empty() && had_content {
            desktop::repaint_system_wallpaper();
        }
        self.update_output_sizes();
        self.sync_activity();
    }

    fn create_slot(&mut self, plan: SlotPlan) -> Slot {
        self.next_id += 1;
        let id = self.next_id;
        let context = self.context();
        let spec = plan.assignment.source.clone();
        let settings = plan.assignment.settings.sanitized();
        let path = std::path::PathBuf::from(&spec.location);
        let content = match spec.kind {
            WallpaperKind::Image => Content::Gpu(Box::new(ImageSource::new(
                id,
                path,
                &context,
                self.sender.clone(),
            ))),
            WallpaperKind::Gif => Content::Gpu(Box::new(GifSource::new(
                id,
                path,
                &context,
                self.sender.clone(),
            ))),
            WallpaperKind::Shader => Content::Gpu(Box::new(ShaderSource::new(
                id,
                path,
                &context,
                self.sender.clone(),
            ))),
            WallpaperKind::Video => match VideoSource::new(
                id,
                &spec.location,
                &self.gpu,
                &context,
                &settings.playback,
                self.sender.clone(),
            ) {
                Ok(source) => Content::Gpu(Box::new(source)),
                Err(message) => Content::Gpu(Box::new(FailedSource(message))),
            },
            WallpaperKind::Web | WallpaperKind::Url => {
                Content::Web(WebSource::new(spec.clone(), settings))
            }
        };
        let mut slot = Slot {
            id,
            monitor_ids: plan.monitor_ids,
            rects: plan.rects,
            assignment: livewall_protocol::Assignment {
                settings,
                ..plan.assignment
            },
            content,
            surfaces: Vec::new(),
            blur: None,
            blur_valid: false,
            revealed: false,
            created: Instant::now(),
            surface_error: None,
        };
        if let Content::Gpu(source) = &mut slot.content {
            source.apply_playback(&settings.playback);
        }
        self.build_surfaces(&mut slot, false);
        slot
    }

    fn update_slot(&mut self, slot: &mut Slot, plan: SlotPlan) {
        if slot.rects != plan.rects {
            slot.rects = plan.rects.clone();
            let same_count = slot.surfaces.len() == plan.rects.len();
            let moved = same_count
                && self.host.is_some_and(|host| {
                    slot.surfaces
                        .iter_mut()
                        .zip(&plan.rects)
                        .all(|(surface, rect)| surface.set_rect(&host, *rect).is_ok())
                });
            if moved {
                if let Content::Web(source) = &mut slot.content {
                    source.resize(&slot.surfaces.iter().map(Surface::size).collect::<Vec<_>>());
                }
                slot.mark_dirty();
            } else {
                self.build_surfaces(slot, true);
            }
        }
        slot.monitor_ids = plan.monitor_ids;
        let settings = plan.assignment.settings.sanitized();
        if settings != slot.assignment.settings {
            apply_settings(slot, settings);
        }
        if plan.assignment.state != slot.assignment.state {
            let stop = plan.assignment.state == PlayState::Stopped;
            slot.assignment.state = plan.assignment.state;
            if stop {
                if let Content::Gpu(source) = &mut slot.content {
                    if source.rewind(&self.gpu) {
                        slot.mark_dirty();
                    }
                }
            }
        }
    }

    /// (Re)creates the windows of a slot. GPU sources keep running; web
    /// sources get fresh controllers.
    fn build_surfaces(&mut self, slot: &mut Slot, visible: bool) {
        slot.surfaces.clear();
        slot.surface_error = None;
        let Some(host) = self.host else { return };
        let needs_swapchain = matches!(slot.content, Content::Gpu(_));
        for rect in &slot.rects {
            match Surface::create(&host, *rect, needs_swapchain.then_some(&self.gpu), visible) {
                Ok(surface) => slot.surfaces.push(surface),
                Err(message) => {
                    tracing::error!("{message}");
                    slot.surface_error = Some(message);
                }
            }
        }
        slot.revealed = visible;
        slot.mark_dirty();
        if let Content::Web(source) = &mut slot.content {
            let hosts: Vec<(HWND, (u32, u32))> =
                slot.surfaces.iter().map(|s| (s.hwnd, s.size())).collect();
            source.set_hosts(&hosts, &mut self.next_id);
            match &self.web_env {
                WebEnvironment::Ready(environment) => source.request_controllers(environment),
                WebEnvironment::Failed(message) => {
                    source.fail(format!("WebView2 is unavailable: {message}"))
                }
                WebEnvironment::Creating => {}
                WebEnvironment::Idle => {
                    self.web_env =
                        match web::create_environment(self.options.webview_data_dir.as_deref()) {
                            Ok(()) => WebEnvironment::Creating,
                            Err(message) => {
                                source.fail(message.clone());
                                WebEnvironment::Failed(message)
                            }
                        }
                }
            }
        }
    }

    fn rebuild_surfaces(&mut self, index: usize) {
        let mut slot = self.slots.remove(index);
        self.build_surfaces(&mut slot, true);
        self.slots.insert(index, slot);
        self.sync_activity();
    }

    fn reveal(&mut self, index: usize) {
        let slot = &mut self.slots[index];
        slot.revealed = true;
        // Present while hidden first so the window never shows stale content.
        if let Err(err) = render_slot(&self.gpu, slot, self.performance.vsync) {
            tracing::warn!("render before reveal failed: {}", describe(&err));
        }
        for surface in &mut slot.surfaces {
            surface.show();
        }
        let monitors = slot.monitor_ids.clone();
        self.retiring
            .retain(|(old, _)| !old.monitor_ids.iter().any(|m| monitors.contains(m)));
    }

    fn update_output_sizes(&mut self) {
        for slot in &mut self.slots {
            if let Content::Gpu(source) = &mut slot.content {
                let width = slot
                    .rects
                    .iter()
                    .map(|r| r.width.max(1) as u32)
                    .max()
                    .unwrap_or(1);
                let height = slot
                    .rects
                    .iter()
                    .map(|r| r.height.max(1) as u32)
                    .max()
                    .unwrap_or(1);
                source.set_output_size(width, height);
            }
        }
    }

    /// Starts or stops sources according to play state and suspension.
    fn sync_activity(&mut self) {
        for slot in &mut self.slots {
            let suspended = !slot.monitor_ids.is_empty()
                && slot.monitor_ids.iter().all(|m| self.suspension.covers(m));
            let playing = slot.assignment.state == PlayState::Playing;
            match &mut slot.content {
                Content::Gpu(source) => source.set_active(playing && !suspended),
                Content::Web(source) => {
                    source.set_playing(playing);
                    source.set_suspended(suspended);
                }
            }
        }
    }

    fn refresh_monitors(&mut self) {
        let monitors = monitors::enumerate();
        if monitors == self.monitors {
            return;
        }
        tracing::info!(count = monitors.len(), "monitor configuration changed");
        self.monitors = monitors;
        ipc::send_event(&Event::Monitors {
            monitors: self.monitors.clone(),
        });
        let context = self.context();
        for slot in &mut self.slots {
            if let Content::Gpu(source) = &mut slot.content {
                source.set_context(&context);
            }
        }
        self.apply_scene();
    }

    /// Checks that every wallpaper window is attached to the current
    /// desktop host, visible and correctly stacked, and repairs only what is
    /// wrong. Live windows are moved rather than recreated, so video keeps
    /// playing and nothing flickers.
    fn verify_desktop(&mut self, now: Instant) {
        let Some(host) = DesktopHost::locate() else {
            if self.guard.finish(now, Outcome::HostMissing) {
                ipc::send_event(&Event::Error {
                    message:
                        "cannot attach to the desktop: the Explorer desktop window was not found"
                            .into(),
                });
            }
            return;
        };
        let snapshot = Snapshot {
            current: self.host.map(|h| h.parent_id()),
            host: host.view(),
            slots: self
                .slots
                .iter()
                .map(|slot| SlotView {
                    expected: slot.rects.len(),
                    revealed: slot.revealed,
                    surfaces: slot.surfaces.iter().map(Surface::view).collect(),
                })
                .collect(),
            siblings: host.children(),
        };
        let repairs = attach::plan(&snapshot);
        if repairs.is_empty() {
            self.guard.finish(now, Outcome::Consistent);
            return;
        }
        tracing::info!(?repairs, layout = ?host.layout, "repairing desktop attachment");

        let rehost = repairs.contains(&Repair::Rehost);
        if rehost {
            self.host = Some(host);
            self.watch.follow(Some(&host));
            // Old wallpapers kept for a hand-off may sit in the old host.
            self.retiring.clear();
            // Explorer restarts and display changes come together.
            self.display_refresh_at = Some(now);
        }
        for repair in &repairs {
            match *repair {
                Repair::Rehost => {}
                Repair::ShowHost => host.show(),
                Repair::RebuildSlot(index) => {
                    let mut slot = self.slots.remove(index);
                    // Created hidden; revealed with its first frame by
                    // `on_timers`, so there is no empty window.
                    self.build_surfaces(&mut slot, false);
                    self.slots.insert(index, slot);
                }
                Repair::Reparent { slot, surface } => {
                    let slot = &mut self.slots[slot];
                    let window = &slot.surfaces[surface];
                    if let Err(err) = host.attach(window.hwnd, slot.rects[surface], slot.revealed) {
                        tracing::warn!("cannot move wallpaper window: {err}");
                    }
                }
                Repair::Show { slot, surface } => self.slots[slot].surfaces[surface].show(),
                Repair::Restack => {
                    let windows = self
                        .slots
                        .iter()
                        .flat_map(|slot| slot.surfaces.iter())
                        .filter(|surface| surface.is_alive());
                    for surface in windows {
                        if let Err(err) = host.restack(surface.hwnd) {
                            tracing::warn!("cannot restack wallpaper window: {err}");
                        }
                    }
                }
            }
        }
        // Present a fresh frame into moved windows, even while paused.
        for slot in &mut self.slots {
            slot.mark_dirty();
        }
        self.sync_activity();
        if rehost {
            ipc::send_event(&Event::DesktopReattached);
        }
        self.guard.finish(now, Outcome::Repaired);
    }

    // ---------------------------------------------------------------- frame

    fn tick(&mut self, now: Instant) {
        for slot in &mut self.slots {
            if let Content::Gpu(source) = &mut slot.content {
                if source.next_deadline().is_some_and(|d| now >= d)
                    && source.advance(&self.gpu, now)
                {
                    slot.mark_dirty();
                }
            }
        }
        let vsync = self.performance.vsync;
        let mut device_lost = false;
        for slot in self.slots.iter_mut().filter(|s| s.revealed) {
            if let Err(err) = render_slot(&self.gpu, slot, vsync) {
                if err.code() == DXGI_ERROR_DEVICE_REMOVED || err.code() == DXGI_ERROR_DEVICE_RESET
                {
                    device_lost = true;
                    break;
                }
                tracing::warn!("present failed: {}", describe(&err));
            }
        }
        if device_lost || self.gpu.check_device().is_err() {
            self.recover_device();
        }
    }

    fn recover_device(&mut self) {
        tracing::error!("GPU device lost; rebuilding the renderer");
        ipc::send_event(&Event::Error {
            message: "The graphics device was reset; wallpapers were reloaded.".into(),
        });
        self.slots.clear();
        self.retiring.clear();
        match Gpu::new(self.options.gpu_preference) {
            Ok(gpu) => {
                self.gpu = gpu;
                self.apply_scene();
            }
            Err(err) => {
                ipc::send_event(&Event::Error {
                    message: format!("cannot recreate the GPU device: {}", describe(&err)),
                });
                self.exit = true;
            }
        }
    }

    fn publish_status(&mut self) {
        let status: Vec<SourceStatus> = self
            .slots
            .iter()
            .map(|slot| {
                let suspended = slot.monitor_ids.iter().all(|m| self.suspension.covers(m));
                let (phase, message) = match slot.load_state() {
                    LoadState::Loading => (SourcePhase::Loading, None),
                    LoadState::Failed(message) => (SourcePhase::Error, Some(message)),
                    LoadState::Ready => {
                        let animated = match &slot.content {
                            Content::Gpu(source) => source.is_animated(),
                            Content::Web(_) => true,
                        };
                        let phase = if !animated {
                            SourcePhase::Static
                        } else if slot.assignment.state == PlayState::Stopped {
                            SourcePhase::Stopped
                        } else if slot.assignment.state == PlayState::Paused {
                            SourcePhase::Paused
                        } else if suspended {
                            SourcePhase::Suspended
                        } else {
                            SourcePhase::Playing
                        };
                        (phase, None)
                    }
                };
                let (width, height) = match &slot.content {
                    Content::Gpu(source) => source.natural_size(),
                    Content::Web(_) => slot
                        .rects
                        .first()
                        .map(|r| (r.width as u32, r.height as u32))
                        .unwrap_or((0, 0)),
                };
                SourceStatus {
                    monitor_ids: slot.monitor_ids.clone(),
                    location: slot.assignment.source.location.clone(),
                    phase,
                    message,
                    width,
                    height,
                }
            })
            .collect();
        if status != self.last_status {
            ipc::send_event(&Event::Status {
                sources: status.clone(),
            });
            self.last_status = status;
        }
    }

    fn shutdown(&mut self) {
        let had_content = !self.slots.is_empty();
        self.slots.clear();
        self.retiring.clear();
        if had_content {
            desktop::repaint_system_wallpaper();
        }
    }
}

fn slot_matches(slot: &Slot, target: &Target) -> bool {
    match target {
        Target::All => true,
        Target::Monitor(id) => slot.monitor_ids.iter().any(|m| m == id),
    }
}

fn apply_settings(slot: &mut Slot, settings: RenderSettings) {
    slot.assignment.settings = settings;
    match &mut slot.content {
        Content::Gpu(source) => source.apply_playback(&settings.playback),
        Content::Web(source) => source.apply_settings(settings),
    }
    if settings.adjustments.blur <= 0.0 {
        slot.blur = None;
    }
    slot.mark_dirty();
}

/// Draws dirty surfaces of a slot and presents them.
fn render_slot(gpu: &Gpu, slot: &mut Slot, vsync: bool) -> windows::core::Result<()> {
    let Content::Gpu(source) = &slot.content else {
        return Ok(());
    };
    if !slot.surfaces.iter().any(|s| s.dirty && s.has_swapchain()) {
        return Ok(());
    }
    let settings = slot.assignment.settings;
    let texture = source.texture();

    let texture = match texture {
        Some(texture) if settings.adjustments.blur > 0.0 => {
            let reuse = slot
                .blur
                .as_ref()
                .is_some_and(|b| b.width == texture.width && b.height == texture.height);
            if !reuse {
                slot.blur = Some(gpu.create_render_texture(texture.width, texture.height)?);
                slot.blur_valid = false;
            }
            let blur = slot.blur.as_ref().expect("blur target exists");
            if !slot.blur_valid {
                gpu.blur_horizontal(&texture, blur, settings.adjustments.blur);
                slot.blur_valid = true;
            }
            Some(TextureRef {
                srv: blur.srv.clone(),
                width: blur.width,
                height: blur.height,
            })
        }
        other => other,
    };

    for surface in slot.surfaces.iter_mut().filter(|s| s.dirty) {
        let Some((target, size)) = surface.target(gpu)? else {
            continue;
        };
        match &texture {
            Some(texture) => gpu.composite(texture, &target, size, &settings),
            None => gpu.clear(&target, settings.background),
        }
        surface.present(vsync)?;
    }
    Ok(())
}
