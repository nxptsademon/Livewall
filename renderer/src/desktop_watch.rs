//! Event sources that tell the renderer its place in the desktop may have
//! changed. Nothing here polls; both threads sleep in the kernel until
//! Windows reports something.
//!
//! * **WinEvent hooks** on Explorer's process report when the desktop
//!   windows we depend on (`Progman`, the icon view, the wallpaper
//!   `WorkerW`) are created, destroyed, shown, hidden, re-stacked, cloaked
//!   or uncloaked. Events for unrelated windows are discarded in the
//!   callback with a few integer comparisons.
//! * **Registry change notifications** on Explorer's `VirtualDesktops`
//!   keys fire on every virtual desktop switch. Windows 11 keeps the current
//!   desktop under `Explorer\VirtualDesktops`, Windows 10 under
//!   `Explorer\SessionInfo\<session>\VirtualDesktops`; both are watched,
//!   and keys that do not exist yet (no second desktop was ever created)
//!   are picked up as soon as Explorer creates them.
//!
//! * **Foreground changes** to the desktop itself (clicking the desktop,
//!   leaving Task View, Win+D) and Explorer's full-screen shell overlays
//!   (Task View, Alt+Tab, the desktop switcher) opening or closing. Explorer
//!   rearranges the desktop windows behind those overlays without any event
//!   of its own.
//!
//! Every relevant event becomes a [`Signal::Desktop`] for the UI thread,
//! where [`crate::attach::Guard`] coalesces them into a single check.

use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc;

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::RECT;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_SUCCESS, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONULL,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_NOTIFY,
    REG_NOTIFY_CHANGE_LAST_SET, REG_NOTIFY_CHANGE_NAME,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentProcessId, GetCurrentThreadId, WaitForMultipleObjects, INFINITE,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetAncestor, GetClassNameW, GetDesktopWindow, GetMessageW, GetWindowRect,
    PeekMessageW, PostThreadMessageW, TranslateMessage, CHILDID_SELF, EVENT_OBJECT_CLOAKED,
    EVENT_OBJECT_CREATE, EVENT_OBJECT_DESTROY, EVENT_OBJECT_REORDER, EVENT_OBJECT_SHOW,
    EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND, GA_PARENT, MSG, OBJID_WINDOW, PM_NOREMOVE,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP, WM_USER,
};

use crate::attach::{Trigger, WindowId};
use crate::desktop::DesktopHost;
use crate::events::{Signal, SignalSender};

/// Posted to the hook thread with Explorer's process id in `wParam`.
const WM_APP_WATCH: u32 = WM_APP + 20;

const EXPLORER_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer";

/// Explorer windows the hook callback reports changes for
/// (see [`DesktopHost::watched_windows`]).
static WATCHED: [AtomicIsize; 4] = [
    AtomicIsize::new(0),
    AtomicIsize::new(0),
    AtomicIsize::new(0),
    AtomicIsize::new(0),
];

thread_local! {
    static HOOK_SENDER: RefCell<Option<SignalSender>> = const { RefCell::new(None) };
}

pub struct DesktopWatch {
    hook_thread: u32,
}

impl DesktopWatch {
    pub fn start(sender: SignalSender) -> Self {
        let (ready_tx, ready_rx) = mpsc::channel();
        let hook_sender = sender.clone();
        let spawned = std::thread::Builder::new()
            .name("desktop-hooks".into())
            .spawn(move || hook_thread(hook_sender, ready_tx));
        let hook_thread = match spawned {
            Ok(_) => ready_rx.recv().unwrap_or(0),
            Err(err) => {
                tracing::warn!("cannot start desktop hook thread: {err}");
                0
            }
        };
        if let Err(err) = std::thread::Builder::new()
            .name("virtual-desktops".into())
            .spawn(move || registry_thread(sender))
        {
            tracing::warn!("cannot watch virtual desktop switches: {err}");
        }
        Self { hook_thread }
    }

    /// Follows `host`: updates the windows of interest and, if Explorer was
    /// restarted, re-installs the hooks for its new process.
    pub fn follow(&self, host: Option<&DesktopHost>) {
        let (windows, pid) = host
            .map(|host| (host.watched_windows(), host.explorer_pid()))
            .unwrap_or(([0; 4], 0));
        for (slot, value) in WATCHED.iter().zip(windows) {
            slot.store(value, Ordering::Release);
        }
        if self.hook_thread != 0 {
            unsafe {
                let _ = PostThreadMessageW(
                    self.hook_thread,
                    WM_APP_WATCH,
                    WPARAM(pid as usize),
                    LPARAM(0),
                );
            }
        }
    }
}

// ------------------------------------------------------------------ hooks

fn hook_thread(sender: SignalSender, ready: mpsc::Sender<u32>) {
    HOOK_SENDER.with(|slot| *slot.borrow_mut() = Some(sender));
    let mut msg = MSG::default();
    unsafe {
        // Create the message queue before anyone posts to it.
        let _ = PeekMessageW(&mut msg, None, WM_USER, WM_USER, PM_NOREMOVE);
        let _ = ready.send(GetCurrentThreadId());
    }
    let mut hooks: Vec<HWINEVENTHOOK> = Vec::new();
    let mut hooked_pid = 0u32;
    unsafe {
        // Returning to the desktop (clicking it, closing Task View, Win+D)
        // makes a desktop window the foreground. Foreground changes are
        // rare enough to watch system-wide.
        let foreground = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(on_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        if foreground.is_invalid() {
            tracing::warn!("cannot watch foreground changes");
        }
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.hwnd.is_invalid() && msg.message == WM_APP_WATCH {
                let pid = msg.wParam.0 as u32;
                if pid != hooked_pid {
                    for hook in hooks.drain(..) {
                        let _ = UnhookWinEvent(hook);
                    }
                    hooked_pid = pid;
                    if pid != 0 {
                        hooks = install_hooks(pid);
                        tracing::debug!(pid, hooks = hooks.len(), "watching Explorer windows");
                    }
                }
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        for hook in hooks {
            let _ = UnhookWinEvent(hook);
        }
    }
}

unsafe fn install_hooks(pid: u32) -> Vec<HWINEVENTHOOK> {
    // CREATE, DESTROY, SHOW, HIDE and REORDER are one contiguous range.
    [
        (EVENT_OBJECT_CREATE, EVENT_OBJECT_REORDER),
        (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
    ]
    .into_iter()
    .map(|(min, max)| {
        SetWinEventHook(
            min,
            max,
            None,
            Some(on_event),
            pid,
            0,
            WINEVENT_OUTOFCONTEXT,
        )
    })
    .filter(|hook| !hook.is_invalid())
    .collect()
}

fn is_watched(hwnd: HWND) -> bool {
    let id = hwnd.0 as WindowId;
    id != 0 && WATCHED.iter().any(|w| w.load(Ordering::Acquire) == id)
}

/// A new or newly shown desktop-level `WorkerW`/`Progman`: Explorer may be
/// building a new wallpaper host. Explorer also uses `WorkerW` for unrelated
/// helper windows, so only top-level ones and children of `Progman` count.
unsafe fn is_desktop_window(hwnd: HWND) -> bool {
    let mut class = [0u16; 32];
    let len = GetClassNameW(hwnd, &mut class).max(0) as usize;
    let class = &class[..len];
    let is = |name: &str| class.iter().copied().eq(name.encode_utf16());
    if !(is("WorkerW") || is("Progman") || is("SHELLDLL_DefView")) {
        return false;
    }
    let parent = GetAncestor(hwnd, GA_PARENT);
    parent == GetDesktopWindow() || is_watched(parent)
}

unsafe extern "system" fn on_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if hwnd.is_invalid() {
        return;
    }
    let trigger = if event == EVENT_SYSTEM_FOREGROUND {
        // System-wide: only the desktop itself becoming active matters.
        (is_watched(hwnd) || is_desktop_window(hwnd)).then_some(Trigger::ShellTransition)
    } else if event == EVENT_OBJECT_REORDER {
        // Reported for the parent whose children changed order.
        is_watched(hwnd).then_some(Trigger::HostChanged)
    } else if id_object != OBJID_WINDOW.0 || id_child != CHILDID_SELF as i32 {
        None
    } else if is_watched(hwnd)
        || ((event == EVENT_OBJECT_CREATE || event == EVENT_OBJECT_SHOW) && is_desktop_window(hwnd))
    {
        Some(Trigger::HostChanged)
    } else if event != EVENT_OBJECT_CREATE
        && event != EVENT_OBJECT_DESTROY
        && is_shell_overlay(hwnd)
    {
        // Task View, Alt+Tab or the desktop switcher opening or closing.
        Some(Trigger::ShellTransition)
    } else {
        None
    };
    if let Some(trigger) = trigger {
        HOOK_SENDER.with(|sender| {
            if let Some(sender) = sender.borrow().as_ref() {
                sender.send(Signal::Desktop(trigger));
            }
        });
    }
}

/// A top-level Explorer window covering a whole monitor: the full-screen
/// shell overlays (Task View, Alt+Tab, the virtual desktop switcher). Only
/// called for Explorer's own show/hide/cloak events.
unsafe fn is_shell_overlay(hwnd: HWND) -> bool {
    if GetAncestor(hwnd, GA_PARENT) != GetDesktopWindow() {
        return false;
    }
    let mut rect = RECT::default();
    if GetWindowRect(hwnd, &mut rect).is_err() {
        return false;
    }
    let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if monitor.is_invalid() || !GetMonitorInfoW(monitor, &mut info).as_bool() {
        return false;
    }
    let area = info.rcMonitor;
    rect.left <= area.left
        && rect.top <= area.top
        && rect.right >= area.right
        && rect.bottom >= area.bottom
}

// --------------------------------------------------------------- registry

struct KeyWatch {
    /// Key whose values change on a virtual desktop switch.
    target: String,
    /// Existing ancestor watched for new subkeys while `target` is missing.
    fallback: String,
    key: Option<HKEY>,
    on_target: bool,
    event: HANDLE,
}

impl KeyWatch {
    fn new(target: String, fallback: String) -> Option<Self> {
        let event = unsafe { CreateEventW(None, false, false, PCWSTR::null()) }.ok()?;
        let mut watch = Self {
            target,
            fallback,
            key: None,
            on_target: false,
            event,
        };
        watch.open();
        Some(watch)
    }

    fn open(&mut self) {
        self.close();
        if let Some(key) = open_key(&self.target) {
            self.key = Some(key);
            self.on_target = true;
        } else if let Some(key) = open_key(&self.fallback) {
            self.key = Some(key);
            self.on_target = false;
        }
    }

    fn close(&mut self) {
        if let Some(key) = self.key.take() {
            unsafe {
                let _ = RegCloseKey(key);
            }
        }
    }

    /// Requests a single asynchronous notification. Must be re-armed after
    /// every signal, from this (long-lived) thread.
    fn arm(&mut self) -> bool {
        if self.request() {
            return true;
        }
        // The key was deleted (e.g. Explorer reset its state): reopen.
        self.open();
        self.request()
    }

    fn request(&self) -> bool {
        let Some(key) = self.key else { return false };
        let filter = if self.on_target {
            REG_NOTIFY_CHANGE_LAST_SET
        } else {
            REG_NOTIFY_CHANGE_NAME
        };
        unsafe {
            RegNotifyChangeKeyValue(key, false, filter, Some(self.event), true) == ERROR_SUCCESS
        }
    }

    /// Handles a signal. Returns `true` for a virtual desktop switch.
    fn fired(&mut self) -> bool {
        if self.on_target {
            true
        } else {
            // A subkey appeared under the fallback; maybe it is ours.
            self.open();
            false
        }
    }
}

impl Drop for KeyWatch {
    fn drop(&mut self) {
        self.close();
        unsafe {
            let _ = CloseHandle(self.event);
        }
    }
}

fn open_key(path: &str) -> Option<HKEY> {
    let path = HSTRING::from(path);
    let mut key = HKEY::default();
    let result = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &path, None, KEY_NOTIFY, &mut key) };
    (result == ERROR_SUCCESS).then_some(key)
}

fn registry_thread(sender: SignalSender) {
    let mut session = 0u32;
    let has_session = unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) }.is_ok();
    let mut watches: Vec<KeyWatch> = Vec::new();
    // Windows 11.
    watches.extend(KeyWatch::new(
        format!(r"{EXPLORER_KEY}\VirtualDesktops"),
        EXPLORER_KEY.to_string(),
    ));
    // Windows 10.
    if has_session {
        let session_key = format!(r"{EXPLORER_KEY}\SessionInfo\{session}");
        watches.extend(KeyWatch::new(
            format!(r"{session_key}\VirtualDesktops"),
            session_key,
        ));
    }

    loop {
        watches.retain_mut(KeyWatch::arm);
        if watches.is_empty() {
            tracing::warn!("virtual desktop switches cannot be watched");
            return;
        }
        let events: Vec<HANDLE> = watches.iter().map(|w| w.event).collect();
        let result = unsafe { WaitForMultipleObjects(&events, false, INFINITE) };
        let index = result.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
        let Some(watch) = watches.get_mut(index) else {
            tracing::warn!("waiting for virtual desktop switches failed");
            return;
        };
        if watch.fired() {
            sender.send(Signal::Desktop(Trigger::VirtualDesktopSwitched));
        }
    }
}
