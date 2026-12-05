//! Event plumbing for the single UI thread.
//!
//! * [`Signal`]s arrive from other threads (stdin, Media Foundation, decoder
//!   workers) through a channel; the sender posts a wake-up message so the
//!   message loop never has to poll.
//! * [`LocalEvent`]s are produced on the UI thread itself by window procedures
//!   and WebView2 callbacks. They are queued and handled after dispatch so that
//!   no callback ever re-enters the application state.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender};

use livewall_protocol::Command;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Controller, ICoreWebView2Environment,
};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use crate::attach::Trigger;
use crate::sources::SourcePayload;

/// Posted to the control window to wake the message loop.
pub const WM_APP_WAKE: u32 = WM_APP + 1;

pub enum Signal {
    Command(Command),
    HostDisconnected,
    /// The desktop window hierarchy may have changed (from the desktop
    /// watcher threads).
    Desktop(Trigger),
    /// Asynchronous result for the source with the given id.
    Source {
        id: u64,
        payload: SourcePayload,
    },
}

#[derive(Clone)]
pub struct SignalSender {
    tx: Sender<Signal>,
    wake_hwnd: isize,
}

impl SignalSender {
    pub fn new(tx: Sender<Signal>, wake_hwnd: HWND) -> Self {
        Self {
            tx,
            wake_hwnd: wake_hwnd.0 as isize,
        }
    }

    pub fn send(&self, signal: Signal) {
        if self.tx.send(signal).is_ok() {
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(self.wake_hwnd as *mut _)),
                    WM_APP_WAKE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }
}

pub type SignalReceiver = Receiver<Signal>;

pub enum LocalEvent {
    DisplayChanged,
    ExplorerRestarted,
    /// The system wallpaper changed. Windows 11 does this on every virtual
    /// desktop switch when desktops have their own backgrounds.
    WallpaperChanged,
    SurfaceDestroyed(isize),
    SurfaceExposed(isize),
    WebEnvironment(Result<ICoreWebView2Environment, String>),
    WebController {
        instance: u64,
        result: Result<ICoreWebView2Controller, String>,
    },
    WebNavigated {
        instance: u64,
        success: bool,
    },
    WebProcessFailed {
        instance: u64,
    },
}

thread_local! {
    static QUEUE: RefCell<VecDeque<LocalEvent>> = const { RefCell::new(VecDeque::new()) };
}

pub fn push_local(event: LocalEvent) {
    QUEUE.with(|queue| queue.borrow_mut().push_back(event));
}

pub fn pop_local() -> Option<LocalEvent> {
    QUEUE.with(|queue| queue.borrow_mut().pop_front())
}
