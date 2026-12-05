//! Integration with the Explorer desktop window hierarchy.
//!
//! Wallpaper windows must sit *below* the desktop icon view
//! (`SHELLDLL_DefView`) and above the system wallpaper. Two layouts exist:
//!
//! * **Classic (Windows 10 – Windows 11 23H2):** sending `0x052C` to
//!   `Progman` splits the desktop into a top-level `WorkerW` hosting the icons
//!   and a second `WorkerW` behind it. Wallpapers are parented to the latter.
//! * **Raised desktop (Windows 11 24H2+):** `SHELLDLL_DefView` and a `WorkerW`
//!   are both children of `Progman`. Wallpapers are parented to `Progman` and
//!   placed in z-order directly below `SHELLDLL_DefView`.
//!
//! Explorer rebuilds this hierarchy more often than one might expect
//! (virtual desktop switches with per-desktop wallpapers, wallpaper changes,
//! display changes, Explorer restarts). [`crate::attach`] decides how to
//! recover; this module only reads and changes the real windows.

use livewall_protocol::Rect;
use windows::core::{w, BOOL};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GetParent, GetSystemMetrics, GetWindow, GetWindowRect,
    GetWindowThreadProcessId, IsWindowVisible, SendMessageTimeoutW, SetParent, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, SystemParametersInfoW, GWL_STYLE, GW_CHILD, GW_HWNDNEXT, HWND_TOP,
    SMTO_ABORTIFHUNG, SMTO_NORMAL, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SPI_GETDESKWALLPAPER,
    SPI_SETDESKWALLPAPER, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_SHOWNA,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_VISIBLE,
};

pub use crate::attach::HostLayout;
use crate::attach::{HostView, WindowId};

/// Message understood by `Progman` that creates the wallpaper `WorkerW`.
const SPAWN_WORKERW: u32 = 0x052C;
/// Upper bound when walking a parent's children (Explorer has a handful).
const MAX_CHILDREN: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DesktopHost {
    progman: HWND,
    /// Window that owns the icon view (`Progman` or a top-level `WorkerW`).
    icon_host: HWND,
    defview: HWND,
    /// Window our surfaces are children of.
    parent: HWND,
    insert_after: Option<HWND>,
    pub layout: HostLayout,
}

impl DesktopHost {
    /// Finds (and if necessary asks Explorer to create) the window that
    /// wallpapers attach to. A single, non-blocking attempt: callers retry
    /// through [`crate::attach::Guard`] instead of sleeping.
    ///
    /// The lookup is read-only when the host exists and is visible, so the
    /// frequent checks after desktop events never disturb Explorer. Only a
    /// missing or hidden host makes us ask Explorer to (re)create it.
    pub fn locate() -> Option<Self> {
        let host = unsafe {
            match Self::find() {
                Some(host) if IsWindowVisible(host.parent).as_bool() => Some(host),
                _ => {
                    Self::spawn_worker();
                    Self::find()
                }
            }
        };
        match &host {
            Some(host) => {
                tracing::debug!(layout = ?host.layout, parent = ?host.parent, "desktop host located")
            }
            None => tracing::debug!("desktop host not found"),
        }
        host
    }

    /// Asks Explorer to split the desktop and create the wallpaper WorkerW.
    /// Both variants are sent: Windows 10 and early Windows 11 builds react
    /// to the first, others to the second. Repeating them is harmless.
    unsafe fn spawn_worker() {
        let Ok(progman) = FindWindowW(w!("Progman"), None) else {
            return;
        };
        for (wparam, lparam) in [(0xD, 0x1), (0, 0)] {
            let _ = SendMessageTimeoutW(
                progman,
                SPAWN_WORKERW,
                WPARAM(wparam),
                LPARAM(lparam),
                SMTO_NORMAL | SMTO_ABORTIFHUNG,
                500,
                None,
            );
        }
    }

    unsafe fn find() -> Option<Self> {
        let progman = FindWindowW(w!("Progman"), None).ok()?;

        // Windows 11 24H2+: icon view and WorkerW are children of Progman.
        if let Ok(defview) = FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), None) {
            let raised = FindWindowExW(Some(progman), None, w!("WorkerW"), None).is_ok();
            return Some(Self {
                progman,
                icon_host: progman,
                defview,
                parent: progman,
                insert_after: Some(defview),
                layout: if raised {
                    HostLayout::Raised
                } else {
                    HostLayout::Classic
                },
            });
        }

        // Classic layout: find the top-level window that owns the icon view;
        // the wallpaper WorkerW is the next WorkerW in z-order.
        let mut icon_host: Option<HWND> = None;
        let _ = EnumWindows(
            Some(find_icon_host),
            LPARAM(&mut icon_host as *mut Option<HWND> as isize),
        );
        let icon_host = icon_host?;
        let defview = FindWindowExW(Some(icon_host), None, w!("SHELLDLL_DefView"), None).ok()?;
        let worker = FindWindowExW(None, Some(icon_host), w!("WorkerW"), None).ok()?;
        // Explorer owns several helper WorkerW windows; only the one that
        // spans the whole virtual screen is the wallpaper host.
        if !spans_virtual_screen(worker) {
            return None;
        }
        Some(Self {
            progman,
            icon_host,
            defview,
            parent: worker,
            insert_after: None,
            layout: HostLayout::Classic,
        })
    }

    pub fn parent_id(&self) -> WindowId {
        self.parent.0 as WindowId
    }

    /// Explorer windows whose changes can affect our attachment.
    pub fn watched_windows(&self) -> [WindowId; 4] {
        [
            self.progman.0 as WindowId,
            self.icon_host.0 as WindowId,
            self.defview.0 as WindowId,
            self.parent.0 as WindowId,
        ]
    }

    pub fn explorer_pid(&self) -> u32 {
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(self.progman, Some(&mut pid)) };
        pid
    }

    pub fn view(&self) -> HostView {
        HostView {
            parent: self.parent_id(),
            anchor: self.insert_after.map(|hwnd| hwnd.0 as WindowId),
            visible: unsafe { IsWindowVisible(self.parent) }.as_bool(),
        }
    }

    /// Children of the host, topmost first, with their visibility.
    pub fn children(&self) -> Vec<(WindowId, bool)> {
        let mut children = Vec::new();
        unsafe {
            let mut next = GetWindow(self.parent, GW_CHILD).ok();
            while let Some(hwnd) = next {
                children.push((hwnd.0 as WindowId, IsWindowVisible(hwnd).as_bool()));
                if children.len() >= MAX_CHILDREN {
                    break;
                }
                next = GetWindow(hwnd, GW_HWNDNEXT).ok();
            }
        }
        children
    }

    /// Shows the wallpaper host after Explorer hid it.
    pub fn show(&self) {
        unsafe {
            let _ = ShowWindow(self.parent, SW_SHOWNA);
        }
    }

    /// Puts `hwnd` back directly below the icon view (or on top of the
    /// host's children) without moving, resizing or repainting it.
    pub fn restack(&self, hwnd: HWND) -> Result<(), String> {
        unsafe {
            SetWindowPos(
                hwnd,
                Some(self.insert_after.unwrap_or(HWND_TOP)),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )
            .map_err(|e| format!("SetWindowPos failed: {e}"))
        }
    }

    /// Re-parents `hwnd` into the desktop and positions it over `screen_rect`
    /// (physical pixels, virtual-screen coordinates). The window keeps its
    /// swap chain and content, so moving it to a new host does not flicker.
    pub fn attach(&self, hwnd: HWND, screen_rect: Rect, visible: bool) -> Result<(), String> {
        unsafe {
            let mut style = WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN;
            if visible {
                style |= WS_VISIBLE;
            }
            let style = style.0 as isize;
            SetWindowLongPtrW(hwnd, GWL_STYLE, style);
            if GetParent(hwnd).ok() != Some(self.parent) {
                SetParent(hwnd, Some(self.parent)).map_err(|e| format!("SetParent failed: {e}"))?;
            }
            self.place(hwnd, screen_rect, visible)
        }
    }

    pub fn position(&self, hwnd: HWND, screen_rect: Rect) -> Result<(), String> {
        self.place(hwnd, screen_rect, true)
    }

    fn place(&self, hwnd: HWND, screen_rect: Rect, show: bool) -> Result<(), String> {
        unsafe {
            let mut origin = POINT {
                x: screen_rect.x,
                y: screen_rect.y,
            };
            let _ = ScreenToClient(self.parent, &mut origin);
            let insert_after = self.insert_after.unwrap_or(HWND_TOP);
            SetWindowPos(
                hwnd,
                Some(insert_after),
                origin.x,
                origin.y,
                screen_rect.width,
                screen_rect.height,
                if show {
                    SWP_NOACTIVATE | SWP_SHOWWINDOW
                } else {
                    SWP_NOACTIVATE
                },
            )
            .map_err(|e| format!("SetWindowPos failed: {e}"))
        }
    }
}

/// The wallpaper WorkerW covers every monitor; helper WorkerW windows don't.
unsafe fn spans_virtual_screen(hwnd: HWND) -> bool {
    let mut rect = RECT::default();
    if GetWindowRect(hwnd, &mut rect).is_err() {
        return false;
    }
    let width = GetSystemMetrics(SM_CXVIRTUALSCREEN);
    let height = GetSystemMetrics(SM_CYVIRTUALSCREEN);
    // Explorer resizes the WorkerW slightly after a display change; accept
    // anything that covers at least most of the virtual screen.
    rect.right - rect.left >= width * 3 / 4 && rect.bottom - rect.top >= height * 3 / 4
}

unsafe extern "system" fn find_icon_host(hwnd: HWND, data: LPARAM) -> BOOL {
    if FindWindowExW(Some(hwnd), None, w!("SHELLDLL_DefView"), None).is_ok() {
        *(data.0 as *mut Option<HWND>) = Some(hwnd);
        return BOOL::from(false);
    }
    BOOL::from(true)
}

/// Asks Explorer to repaint the regular desktop wallpaper. Used after our
/// windows are removed so no stale frame stays visible.
pub fn repaint_system_wallpaper() {
    unsafe {
        let mut buffer = [0u16; 1024];
        if SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buffer.len() as u32,
            Some(buffer.as_mut_ptr().cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
        {
            let _ = SystemParametersInfoW(
                SPI_SETDESKWALLPAPER,
                0,
                Some(buffer.as_mut_ptr().cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            );
        }
    }
}
