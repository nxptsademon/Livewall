//! A wallpaper window attached to the desktop, optionally backed by a
//! flip-model DXGI swap chain.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;

use livewall_protocol::Rect;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct3D11::{ID3D11RenderTargetView, ID3D11Texture2D};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGISwapChain1, DXGI_MWA_NO_ALT_ENTER, DXGI_MWA_NO_WINDOW_CHANGES, DXGI_PRESENT,
    DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG,
    DXGI_SWAP_EFFECT_FLIP_DISCARD, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, HBRUSH, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetParent, GetWindowLongPtrW,
    GetWindowThreadProcessId, IsWindow, IsWindowVisible, RegisterClassExW, RegisterWindowMessageW,
    SetWindowLongPtrW, ShowWindow, CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, HCURSOR, HICON,
    MA_NOACTIVATE, SPI_SETDESKWALLPAPER, SPI_SETWORKAREA, SW_SHOWNA, WM_DESTROY, WM_DISPLAYCHANGE,
    WM_DPICHANGED, WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_PAINT, WM_SETTINGCHANGE, WNDCLASSEXW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};

use windows::Win32::System::Threading::GetCurrentThreadId;

use crate::attach::{SurfaceView, WindowId};
use crate::desktop::DesktopHost;
use crate::events::{push_local, LocalEvent};
use crate::gpu::Gpu;

const SURFACE_CLASS: PCWSTR = w!("LiveWallSurface");
const CONTROL_CLASS: PCWSTR = w!("LiveWallControl");
/// Set in `GWLP_USERDATA` before we destroy a window ourselves.
const CLOSING_MARK: isize = 0x4C57;

static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
static CLASSES: OnceLock<()> = OnceLock::new();

fn register_classes() {
    CLASSES.get_or_init(|| unsafe {
        let instance = GetModuleHandleW(None).unwrap_or_default();
        for (name, proc_) in [
            (
                SURFACE_CLASS,
                surface_proc as unsafe extern "system" fn(_, _, _, _) -> _,
            ),
            (
                CONTROL_CLASS,
                control_proc as unsafe extern "system" fn(_, _, _, _) -> _,
            ),
        ] {
            let class = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(proc_),
                hInstance: instance.into(),
                hIcon: HICON::default(),
                hCursor: HCURSOR::default(),
                hbrBackground: HBRUSH::default(),
                lpszClassName: name,
                ..Default::default()
            };
            RegisterClassExW(&class);
        }
        TASKBAR_CREATED.store(
            RegisterWindowMessageW(w!("TaskbarCreated")),
            Ordering::Relaxed,
        );
    });
}

/// Hidden top-level window that receives broadcast notifications
/// (display changes, Explorer restarts) and wake-up messages.
pub fn create_control_window() -> windows::core::Result<HWND> {
    register_classes();
    unsafe {
        let instance = GetModuleHandleW(None)?;
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            CONTROL_CLASS,
            w!("LiveWall Renderer"),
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
    }
}

unsafe extern "system" fn control_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let taskbar_created = TASKBAR_CREATED.load(Ordering::Relaxed);
    match msg {
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            push_local(LocalEvent::DisplayChanged);
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            // SPI_SETWORKAREA fires when the taskbar or a monitor moves.
            if wparam.0 == SPI_SETWORKAREA.0 as usize {
                push_local(LocalEvent::DisplayChanged);
            } else if wparam.0 == SPI_SETDESKWALLPAPER.0 as usize {
                push_local(LocalEvent::WallpaperChanged);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ if taskbar_created != 0 && msg == taskbar_created => {
            push_local(LocalEvent::ExplorerRestarted);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn surface_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            BeginPaint(hwnd, &mut paint);
            let _ = EndPaint(hwnd, &paint);
            push_local(LocalEvent::SurfaceExposed(hwnd.0 as isize));
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_DESTROY => {
            if GetWindowLongPtrW(hwnd, GWLP_USERDATA) != CLOSING_MARK {
                push_local(LocalEvent::SurfaceDestroyed(hwnd.0 as isize));
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

struct SwapTarget {
    swapchain: IDXGISwapChain1,
    rtv: Option<ID3D11RenderTargetView>,
    width: u32,
    height: u32,
}

pub struct Surface {
    pub hwnd: HWND,
    pub rect: Rect,
    swap: Option<SwapTarget>,
    /// Content must be drawn again before the next present.
    pub dirty: bool,
    /// The window was destroyed by someone else (Explorer destroying the
    /// parent). The handle must not be used again: Windows may reuse it.
    destroyed: bool,
}

impl Surface {
    /// Creates a wallpaper window. Hidden surfaces are revealed with
    /// [`Surface::show`] once their first frame is ready, so switching
    /// wallpapers never flashes an empty window.
    pub fn create(
        host: &DesktopHost,
        rect: Rect,
        gpu: Option<&Gpu>,
        visible: bool,
    ) -> Result<Self, String> {
        register_classes();
        let hwnd = unsafe {
            let instance = GetModuleHandleW(None).map_err(|e| e.to_string())?;
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                SURFACE_CLASS,
                w!("LiveWall"),
                WS_POPUP,
                rect.x,
                rect.y,
                rect.width.max(1),
                rect.height.max(1),
                None,
                None,
                Some(instance.into()),
                None,
            )
            .map_err(|e| format!("failed to create wallpaper window: {e}"))?
        };
        let mut surface = Self {
            hwnd,
            rect,
            swap: None,
            dirty: true,
            destroyed: false,
        };
        host.attach(hwnd, rect, visible)?;
        if let Some(gpu) = gpu {
            surface
                .create_swapchain(gpu)
                .map_err(|e| format!("failed to create swap chain: {e}"))?;
        }
        Ok(surface)
    }

    pub fn has_swapchain(&self) -> bool {
        self.swap.is_some()
    }

    pub fn size(&self) -> (u32, u32) {
        (
            self.rect.width.max(1) as u32,
            self.rect.height.max(1) as u32,
        )
    }

    fn create_swapchain(&mut self, gpu: &Gpu) -> windows::core::Result<()> {
        let (width, height) = self.size();
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width,
            Height: height,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: false.into(),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            Flags: 0,
        };
        unsafe {
            let swapchain =
                gpu.factory
                    .CreateSwapChainForHwnd(&gpu.device, self.hwnd, &desc, None, None)?;
            let _ = gpu.factory.MakeWindowAssociation(
                self.hwnd,
                DXGI_MWA_NO_ALT_ENTER | DXGI_MWA_NO_WINDOW_CHANGES,
            );
            self.swap = Some(SwapTarget {
                swapchain,
                rtv: None,
                width,
                height,
            });
        }
        self.dirty = true;
        Ok(())
    }

    /// Moves/resizes the window and its swap chain.
    pub fn set_rect(&mut self, host: &DesktopHost, rect: Rect) -> Result<(), String> {
        self.rect = rect;
        host.position(self.hwnd, rect)?;
        let (width, height) = self.size();
        if let Some(swap) = self.swap.as_mut() {
            if swap.width != width || swap.height != height {
                swap.rtv = None;
                unsafe {
                    swap.swapchain
                        .ResizeBuffers(
                            0,
                            width,
                            height,
                            DXGI_FORMAT_UNKNOWN,
                            DXGI_SWAP_CHAIN_FLAG(0),
                        )
                        .map_err(|e| format!("failed to resize swap chain: {e}"))?;
                }
                swap.width = width;
                swap.height = height;
            }
        }
        self.dirty = true;
        Ok(())
    }

    /// Render target for the current back buffer.
    pub fn target(
        &mut self,
        gpu: &Gpu,
    ) -> windows::core::Result<Option<(ID3D11RenderTargetView, (u32, u32))>> {
        let Some(swap) = self.swap.as_mut() else {
            return Ok(None);
        };
        if swap.rtv.is_none() {
            unsafe {
                let buffer: ID3D11Texture2D = swap.swapchain.GetBuffer(0)?;
                let mut rtv = None;
                gpu.device
                    .CreateRenderTargetView(&buffer, None, Some(&mut rtv))?;
                swap.rtv = rtv;
            }
        }
        Ok(swap.rtv.clone().map(|rtv| (rtv, (swap.width, swap.height))))
    }

    pub fn present(&mut self, vsync: bool) -> windows::core::Result<()> {
        let Some(swap) = self.swap.as_ref() else {
            return Ok(());
        };
        self.dirty = false;
        unsafe {
            swap.swapchain
                .Present(u32::from(vsync), DXGI_PRESENT(0))
                .ok()
        }
    }

    pub fn show(&mut self) {
        if self.destroyed {
            return;
        }
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNA);
        }
        self.dirty = true;
    }

    pub fn raw_hwnd(&self) -> isize {
        self.hwnd.0 as isize
    }

    /// Called when the window received `WM_DESTROY` without us asking.
    pub fn mark_destroyed(&mut self) {
        self.destroyed = true;
        self.swap = None;
    }

    pub fn is_alive(&self) -> bool {
        !self.destroyed && owns_window(self.hwnd)
    }

    /// Current state of the window for [`crate::attach::plan`].
    pub fn view(&self) -> SurfaceView {
        let alive = self.is_alive();
        unsafe {
            SurfaceView {
                id: self.hwnd.0 as WindowId,
                alive,
                parent: if alive {
                    GetParent(self.hwnd).map_or(0, |p| p.0 as WindowId)
                } else {
                    0
                },
                visible: alive && IsWindowVisible(self.hwnd).as_bool(),
            }
        }
    }
}

/// The handle still names a window created by this (the UI) thread.
fn owns_window(hwnd: HWND) -> bool {
    unsafe {
        IsWindow(Some(hwnd)).as_bool()
            && GetWindowThreadProcessId(hwnd, None) == GetCurrentThreadId()
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        self.swap = None;
        unsafe {
            if !self.destroyed && owns_window(self.hwnd) {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, CLOSING_MARK);
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}
