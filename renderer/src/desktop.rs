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

use livewall_protocol::Rect;
use windows::core::{w, BOOL};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GetParent, IsWindow, SendMessageTimeoutW, SetParent,
    SetWindowLongPtrW, SetWindowPos, SystemParametersInfoW, GWL_STYLE, HWND_TOP, SMTO_NORMAL,
    SPI_GETDESKWALLPAPER, SPI_SETDESKWALLPAPER, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_VISIBLE,
};

/// Message understood by `Progman` that creates the wallpaper `WorkerW`.
const SPAWN_WORKERW: u32 = 0x052C;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostLayout {
    Classic,
    Raised,
}

#[derive(Debug, Clone, Copy)]
pub struct DesktopHost {
    parent: HWND,
    insert_after: Option<HWND>,
    pub layout: HostLayout,
}

impl DesktopHost {
    /// Finds (and if necessary creates) the window that wallpapers attach to.
    pub fn locate() -> Result<Self, String> {
        for attempt in 0..10 {
            if let Some(host) = unsafe { Self::try_locate() } {
                tracing::info!(layout = ?host.layout, attempt, "desktop host located");
                return Ok(host);
            }
            std::thread::sleep(std::time::Duration::from_millis(100 + attempt * 50));
        }
        Err("the Explorer desktop window could not be found".into())
    }

    unsafe fn try_locate() -> Option<Self> {
        let progman = FindWindowW(w!("Progman"), None).ok()?;
        let _ = SendMessageTimeoutW(
            progman,
            SPAWN_WORKERW,
            WPARAM(0xD),
            LPARAM(0x1),
            SMTO_NORMAL,
            1000,
            None,
        );
        let _ = SendMessageTimeoutW(
            progman,
            SPAWN_WORKERW,
            WPARAM(0),
            LPARAM(0),
            SMTO_NORMAL,
            1000,
            None,
        );

        // Windows 11 24H2+: icon view and WorkerW are children of Progman.
        let defview_in_progman =
            FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), None).ok();
        if let Some(defview) = defview_in_progman {
            let raised = FindWindowExW(Some(progman), None, w!("WorkerW"), None).is_ok();
            return Some(Self {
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
        let worker = FindWindowExW(None, Some(icon_host), w!("WorkerW"), None).ok()?;
        Some(Self {
            parent: worker,
            insert_after: None,
            layout: HostLayout::Classic,
        })
    }

    pub fn is_alive(&self) -> bool {
        unsafe {
            IsWindow(Some(self.parent)).as_bool()
                && self
                    .insert_after
                    .is_none_or(|defview| IsWindow(Some(defview)).as_bool())
        }
    }

    /// Re-parents `hwnd` into the desktop and positions it over `screen_rect`
    /// (physical pixels, virtual-screen coordinates).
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
