//! Event-driven monitoring of everything that should pause wallpapers:
//! fullscreen/maximised windows, games, power source, battery saver,
//! battery level, display state, session lock and remote desktop.
//!
//! Nothing is polled. A hidden window receives power and session
//! notifications; WinEvent hooks report foreground, minimise and move/size
//! changes (location changes are hooked only for the foreground thread) and
//! cloaking. Bursts of events are coalesced with a 150 ms timer before the
//! window layout is evaluated.
//!
//! Cloaking matters for virtual desktops: switching desktops does not hide
//! or minimise the windows of the previous desktop, it *cloaks* them, and
//! the foreground change is reported before that happens. Without
//! re-evaluating on `EVENT_OBJECT_CLOAKED`/`UNCLOAKED`, a maximised window
//! left behind on the previous desktop would keep the wallpaper suspended on
//! the new one.
//!
//! Shell overlays (Task View, Alt+Tab, the desktop switcher) are full-screen
//! Explorer windows that stay around after they close; they never count as
//! covering the desktop. While a window does cover a monitor, its thread is
//! hooked for hide/destroy so the wallpaper resumes the moment it goes away.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Arc;

use livewall_core::autopause::SystemConditions;
use livewall_protocol::Rect;
use parking_lot::RwLock;
use windows::core::{w, BOOL, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONULL,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{
    GetSystemPowerStatus, RegisterPowerSettingNotification, POWERBROADCAST_SETTING,
    SYSTEM_POWER_STATUS,
};
use windows::Win32::System::RemoteDesktop::WTSRegisterSessionNotification;
use windows::Win32::System::SystemServices::{
    GUID_ACDC_POWER_SOURCE, GUID_BATTERY_PERCENTAGE_REMAINING, GUID_CONSOLE_DISPLAY_STATE,
    GUID_POWER_SAVING_STATUS,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::from_wide;

const TIMER_EVALUATE: usize = 1;
const DEBOUNCE_MS: u32 = 150;
const WM_APP_REFRESH: u32 = WM_APP + 10;

const WTS_REMOTE_CONNECT: usize = 3;
const WTS_REMOTE_DISCONNECT: usize = 4;
const WTS_SESSION_LOCK: usize = 7;
const WTS_SESSION_UNLOCK: usize = 8;

const IGNORED_CLASSES: &[&str] = &[
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "LiveWallSurface",
    "LiveWallControl",
    "LiveWallWatcher",
];

/// Windows of `explorer.exe` that are real applications (File Explorer).
/// Every other Explorer window is shell UI: Task View, Alt+Tab, the virtual
/// desktop switcher, search and notification overlays. Those are often
/// full-screen and may stay visible (but empty) after closing.
const EXPLORER_APP_CLASSES: &[&str] = &["CabinetWClass", "ExploreWClass"];

type Callback = Box<dyn Fn(SystemConditions) + Send>;

struct State {
    hwnd: HWND,
    conditions: SystemConditions,
    games: Arc<RwLock<Vec<String>>>,
    callback: Callback,
    location_hook: Option<HWINEVENTHOOK>,
    hooked_thread: u32,
    /// Hide/destroy hooks on the threads of windows that currently cover a
    /// monitor, keyed by thread id.
    coverage_hooks: HashMap<u32, HWINEVENTHOOK>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

pub struct SystemWatcher {
    hwnd: Arc<AtomicIsize>,
}

impl SystemWatcher {
    /// Starts the watcher thread. `callback` runs on that thread whenever
    /// the conditions change (and once initially).
    pub fn start(
        games: Arc<RwLock<Vec<String>>>,
        callback: impl Fn(SystemConditions) + Send + 'static,
    ) -> Self {
        let hwnd = Arc::new(AtomicIsize::new(0));
        let shared = hwnd.clone();
        let callback: Callback = Box::new(callback);
        let spawned = std::thread::Builder::new()
            .name("system-watcher".into())
            .spawn(move || unsafe {
                if let Err(err) = run(shared, games, callback) {
                    tracing::error!("system watcher stopped: {err}");
                }
            });
        if let Err(err) = spawned {
            tracing::error!("cannot start system watcher: {err}");
        }
        Self { hwnd }
    }

    /// Re-evaluates conditions (e.g. after the game list changed).
    pub fn refresh(&self) {
        let hwnd = self.hwnd.load(Ordering::Acquire);
        if hwnd != 0 {
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd as *mut _)),
                    WM_APP_REFRESH,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }
}

unsafe fn run(
    shared: Arc<AtomicIsize>,
    games: Arc<RwLock<Vec<String>>>,
    callback: Callback,
) -> Result<(), String> {
    let instance = GetModuleHandleW(None).map_err(|e| e.to_string())?;
    let class = WNDCLASSW {
        lpfnWndProc: Some(window_proc),
        hInstance: instance.into(),
        lpszClassName: w!("LiveWallWatcher"),
        ..Default::default()
    };
    RegisterClassW(&class);
    let hwnd = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        w!("LiveWallWatcher"),
        w!("LiveWall System Watcher"),
        WS_POPUP,
        0,
        0,
        0,
        0,
        None,
        None,
        Some(instance.into()),
        None,
    )
    .map_err(|e| format!("cannot create watcher window: {e}"))?;

    for guid in [
        &GUID_ACDC_POWER_SOURCE,
        &GUID_POWER_SAVING_STATUS,
        &GUID_BATTERY_PERCENTAGE_REMAINING,
        &GUID_CONSOLE_DISPLAY_STATE,
    ] {
        if let Err(err) =
            RegisterPowerSettingNotification(HANDLE(hwnd.0), guid, DEVICE_NOTIFY_WINDOW_HANDLE)
        {
            tracing::warn!("power notification unavailable: {err}");
        }
    }
    if let Err(err) = WTSRegisterSessionNotification(hwnd, 0) {
        tracing::warn!("session notifications unavailable: {err}");
    }
    for (min, max) in [
        (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
        (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND),
        (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
        // Secure desktop (UAC, lock screen); not virtual desktops.
        (EVENT_SYSTEM_DESKTOPSWITCH, EVENT_SYSTEM_DESKTOPSWITCH),
        // Virtual desktop switches cloak/uncloak the windows involved.
        (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
    ] {
        SetWinEventHook(
            min,
            max,
            None,
            Some(win_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
    }

    let mut conditions = SystemConditions::default();
    read_power_status(&mut conditions);
    conditions.remote_session = GetSystemMetrics(SM_REMOTESESSION) != 0;
    STATE.with(|state| {
        *state.borrow_mut() = Some(State {
            hwnd,
            conditions,
            games,
            callback,
            location_hook: None,
            hooked_thread: 0,
            coverage_hooks: HashMap::new(),
        });
    });
    shared.store(hwnd.0 as isize, Ordering::Release);
    evaluate_windows();
    notify();

    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    Ok(())
}

fn schedule() {
    STATE.with(|state| {
        if let Some(state) = state.borrow().as_ref() {
            unsafe {
                SetTimer(Some(state.hwnd), TIMER_EVALUATE, DEBOUNCE_MS, None);
            }
        }
    });
}

/// Invokes the callback if the conditions changed since the last call.
fn notify() {
    STATE.with(|state| {
        if let Some(state) = state.borrow().as_ref() {
            (state.callback)(state.conditions.clone());
        }
    });
}

fn update(change: impl FnOnce(&mut SystemConditions)) {
    let changed = STATE.with(|state| {
        let mut state = state.borrow_mut();
        let Some(state) = state.as_mut() else {
            return false;
        };
        let before = state.conditions.clone();
        change(&mut state.conditions);
        before != state.conditions
    });
    if changed {
        notify();
    }
}

unsafe extern "system" fn win_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    _hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    let window_event = matches!(
        event,
        EVENT_OBJECT_LOCATIONCHANGE
            | EVENT_OBJECT_CLOAKED
            | EVENT_OBJECT_UNCLOAKED
            | EVENT_OBJECT_DESTROY
            | EVENT_OBJECT_SHOW
            | EVENT_OBJECT_HIDE
    );
    if window_event && (id_object != OBJID_WINDOW.0 || id_child != CHILDID_SELF as i32) {
        return;
    }
    schedule();
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TIMER if wparam.0 == TIMER_EVALUATE => {
            let _ = KillTimer(Some(hwnd), TIMER_EVALUATE);
            evaluate_windows();
            LRESULT(0)
        }
        WM_APP_REFRESH | WM_DISPLAYCHANGE => {
            schedule();
            LRESULT(0)
        }
        WM_POWERBROADCAST => {
            if wparam.0 as u32 == PBT_POWERSETTINGCHANGE && lparam.0 != 0 {
                let setting = &*(lparam.0 as *const POWERBROADCAST_SETTING);
                let value = if setting.DataLength >= 4 {
                    std::ptr::read_unaligned(setting.Data.as_ptr() as *const u32)
                } else {
                    0
                };
                let guid = setting.PowerSetting;
                update(|c| {
                    if guid == GUID_ACDC_POWER_SOURCE {
                        c.on_battery = value != 0;
                    } else if guid == GUID_POWER_SAVING_STATUS {
                        c.battery_saver = value != 0;
                    } else if guid == GUID_BATTERY_PERCENTAGE_REMAINING {
                        c.battery_percent = Some(value.min(100) as u8);
                    } else if guid == GUID_CONSOLE_DISPLAY_STATE {
                        c.display_off = value == 0;
                    }
                });
            } else if wparam.0 as u32 == PBT_APMPOWERSTATUSCHANGE {
                update(read_power_status);
            }
            LRESULT(1)
        }
        WM_WTSSESSION_CHANGE => {
            let remote = GetSystemMetrics(SM_REMOTESESSION) != 0;
            update(|c| {
                match wparam.0 {
                    WTS_SESSION_LOCK => c.session_locked = true,
                    WTS_SESSION_UNLOCK => c.session_locked = false,
                    WTS_REMOTE_CONNECT | WTS_REMOTE_DISCONNECT => {}
                    _ => {}
                }
                c.remote_session = remote;
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn read_power_status(conditions: &mut SystemConditions) {
    let mut status = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut status) }.is_ok() {
        conditions.has_battery = status.BatteryFlag != 128 && status.BatteryFlag != 255;
        conditions.on_battery = status.ACLineStatus == 0;
        conditions.battery_saver = status.SystemStatusFlag == 1;
        conditions.battery_percent =
            (status.BatteryLifePercent <= 100).then_some(status.BatteryLifePercent);
    }
}

/// Returns `true` if the machine has a battery (laptop or tablet).
pub fn has_battery() -> bool {
    let mut conditions = SystemConditions::default();
    read_power_status(&mut conditions);
    conditions.has_battery
}

struct Coverage {
    fullscreen: Vec<Rect>,
    maximized: Vec<Rect>,
    /// (process id, thread id) of every covering window.
    threads: Vec<(u32, u32)>,
    /// "class (process)" of every covering window, for the log.
    culprits: Vec<String>,
}

fn evaluate_windows() {
    let mut coverage = Coverage {
        fullscreen: Vec::new(),
        maximized: Vec::new(),
        threads: Vec::new(),
        culprits: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(
            Some(inspect_window),
            LPARAM(&mut coverage as *mut Coverage as isize),
        );
    }
    let foreground = unsafe { GetForegroundWindow() };
    rehook_foreground(foreground);
    hook_coverage(&coverage.threads);
    let changed = STATE.with(|state| {
        state.borrow().as_ref().is_some_and(|s| {
            s.conditions.fullscreen != coverage.fullscreen
                || s.conditions.maximized != coverage.maximized
        })
    });
    if changed {
        if coverage.culprits.is_empty() {
            tracing::info!("desktop is no longer covered");
        } else {
            tracing::info!(windows = ?coverage.culprits, "desktop covered");
        }
    }
    let games = STATE
        .with(|state| state.borrow().as_ref().map(|s| s.games.read().clone()))
        .unwrap_or_default();
    let exclusive =
        unsafe { SHQueryUserNotificationState() }.is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN);
    let listed = !games.is_empty()
        && !foreground.is_invalid()
        && process_name(foreground).is_some_and(|name| games.iter().any(|g| g == &name));
    update(|c| {
        c.fullscreen = coverage.fullscreen;
        c.maximized = coverage.maximized;
        c.game_running = exclusive || listed;
    });
}

/// Watches the foreground thread for move/resize (e.g. F11 fullscreen).
fn rehook_foreground(foreground: HWND) {
    let mut pid = 0u32;
    let thread = if foreground.is_invalid() {
        0
    } else {
        unsafe { GetWindowThreadProcessId(foreground, Some(&mut pid)) }
    };
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        let Some(state) = state.as_mut() else { return };
        if state.hooked_thread == thread {
            return;
        }
        unsafe {
            if let Some(hook) = state.location_hook.take() {
                let _ = UnhookWinEvent(hook);
            }
            if thread != 0 && pid != std::process::id() {
                let hook = SetWinEventHook(
                    EVENT_OBJECT_LOCATIONCHANGE,
                    EVENT_OBJECT_LOCATIONCHANGE,
                    None,
                    Some(win_event),
                    pid,
                    thread,
                    WINEVENT_OUTOFCONTEXT,
                );
                state.location_hook = (!hook.is_invalid()).then_some(hook);
            }
        }
        state.hooked_thread = thread;
    });
}

/// Hooks hide/destroy on the threads of the windows that currently cover a
/// monitor, and drops hooks for threads that no longer do. Scoped to those
/// threads, so other windows' events never reach us.
fn hook_coverage(threads: &[(u32, u32)]) {
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        let Some(state) = state.as_mut() else { return };
        state.coverage_hooks.retain(|thread, hook| {
            let keep = threads.iter().any(|(_, t)| t == thread);
            if !keep {
                unsafe {
                    let _ = UnhookWinEvent(*hook);
                }
            }
            keep
        });
        for &(pid, thread) in threads {
            if state.coverage_hooks.contains_key(&thread) || pid == std::process::id() {
                continue;
            }
            // DESTROY, SHOW and HIDE are one contiguous range.
            let hook = unsafe {
                SetWinEventHook(
                    EVENT_OBJECT_DESTROY,
                    EVENT_OBJECT_HIDE,
                    None,
                    Some(win_event),
                    pid,
                    thread,
                    WINEVENT_OUTOFCONTEXT,
                )
            };
            if !hook.is_invalid() {
                state.coverage_hooks.insert(thread, hook);
            }
        }
    });
}

unsafe extern "system" fn inspect_window(hwnd: HWND, data: LPARAM) -> BOOL {
    let coverage = &mut *(data.0 as *mut Coverage);
    if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() || is_cloaked(hwnd) {
        return BOOL::from(true);
    }
    let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    let tool = ex_style & WS_EX_TOOLWINDOW.0 != 0 && ex_style & WS_EX_APPWINDOW.0 == 0;
    if tool || ex_style & WS_EX_TRANSPARENT.0 != 0 || ex_style & WS_EX_NOACTIVATE.0 != 0 {
        return BOOL::from(true);
    }
    let mut class = [0u16; 64];
    let len = GetClassNameW(hwnd, &mut class);
    let class_name = String::from_utf16_lossy(&class[..len.max(0) as usize]);
    if IGNORED_CLASSES.contains(&class_name.as_str()) {
        return BOOL::from(true);
    }

    let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
    if monitor.is_invalid() {
        return BOOL::from(true);
    }
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !GetMonitorInfoW(monitor, &mut info).as_bool() {
        return BOOL::from(true);
    }
    let bounds = window_bounds(hwnd);
    let monitor_rect = to_rect(&info.rcMonitor);
    let fullscreen = covers(&bounds, &info.rcMonitor);
    let maximized = !fullscreen && (IsZoomed(hwnd).as_bool() || covers(&bounds, &info.rcWork));
    if !fullscreen && !maximized {
        return BOOL::from(true);
    }
    // Only covering windows get this far, so the process lookup is rare.
    let process = process_name(hwnd).unwrap_or_default();
    if process == "explorer.exe" && !EXPLORER_APP_CLASSES.contains(&class_name.as_str()) {
        return BOOL::from(true);
    }
    let list = if fullscreen {
        &mut coverage.fullscreen
    } else {
        &mut coverage.maximized
    };
    if !list.contains(&monitor_rect) {
        list.push(monitor_rect);
    }
    let mut pid = 0u32;
    let thread = GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if thread != 0 && !coverage.threads.contains(&(pid, thread)) {
        coverage.threads.push((pid, thread));
    }
    coverage.culprits.push(format!("{class_name} ({process})"));
    BOOL::from(true)
}

fn covers(window: &RECT, area: &RECT) -> bool {
    const SLACK: i32 = 2;
    window.left <= area.left + SLACK
        && window.top <= area.top + SLACK
        && window.right >= area.right - SLACK
        && window.bottom >= area.bottom - SLACK
}

fn to_rect(rect: &RECT) -> Rect {
    Rect {
        x: rect.left,
        y: rect.top,
        width: rect.right - rect.left,
        height: rect.bottom - rect.top,
    }
}

unsafe fn window_bounds(hwnd: HWND) -> RECT {
    let mut rect = RECT::default();
    let extended = DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS,
        (&mut rect as *mut RECT).cast(),
        std::mem::size_of::<RECT>() as u32,
    );
    if extended.is_err() {
        let _ = GetWindowRect(hwnd, &mut rect);
    }
    rect
}

unsafe fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4).is_ok()
        && cloaked != 0
}

/// Lower-case executable name of the process owning `hwnd`.
fn process_name(hwnd: HWND) -> Option<String> {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 1024];
        let mut size = buffer.len() as u32;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut size,
        );
        let _ = CloseHandle(process);
        result.ok()?;
        let path = from_wide(&buffer[..size as usize]);
        std::path::Path::new(&path)
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
    }
}
