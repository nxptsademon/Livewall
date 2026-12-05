//! HTML wallpapers and websites rendered by WebView2.
//!
//! Each surface hosts its own controller. Local HTML is served from a virtual
//! HTTPS host mapped to the wallpaper folder so ES modules, `fetch` and other
//! APIs that are blocked on `file://` keep working. A bootstrap script exposes
//! `window.livewall` and implements pause/resume, colour adjustments and
//! audio settings inside the page.

use livewall_protocol::{RenderSettings, SourceSpec, WallpaperKind};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    CreateCoreWebView2ControllerCompletedHandler, NavigationCompletedEventHandler,
    ProcessFailedEventHandler, TrySuspendCompletedHandler,
};
use windows::core::{Interface, BOOL};
use windows::Win32::Foundation::{HWND, RECT};

use super::LoadState;
use crate::events::{push_local, LocalEvent};
use crate::util::{describe, WideString};

const BOOTSTRAP: &str = include_str!("web.js");
const VIRTUAL_HOST: &str = "wallpaper.livewall";

struct Instance {
    id: u64,
    host: HWND,
    size: (u32, u32),
    controller: Option<ICoreWebView2Controller>,
    webview: Option<ICoreWebView2>,
    requested: bool,
}

impl Drop for Instance {
    fn drop(&mut self) {
        if let Some(controller) = self.controller.take() {
            unsafe {
                let _ = controller.Close();
            }
        }
    }
}

pub struct WebSource {
    spec: SourceSpec,
    settings: RenderSettings,
    instances: Vec<Instance>,
    playing: bool,
    suspended: bool,
    state: LoadState,
}

impl WebSource {
    pub fn new(spec: SourceSpec, settings: RenderSettings) -> Self {
        Self {
            spec,
            settings,
            instances: Vec::new(),
            playing: false,
            suspended: false,
            state: LoadState::Loading,
        }
    }

    /// Replaces all instances with fresh ones hosted in `hosts`.
    pub fn set_hosts(&mut self, hosts: &[(HWND, (u32, u32))], next_id: &mut u64) {
        self.instances.clear();
        self.state = LoadState::Loading;
        for &(host, size) in hosts {
            *next_id += 1;
            self.instances.push(Instance {
                id: *next_id,
                host,
                size,
                controller: None,
                webview: None,
                requested: false,
            });
        }
    }

    pub fn resize(&mut self, sizes: &[(u32, u32)]) {
        for (instance, &size) in self.instances.iter_mut().zip(sizes) {
            instance.size = size;
            if let Some(controller) = &instance.controller {
                unsafe {
                    let _ = controller.SetBounds(bounds(size));
                }
            }
        }
    }

    pub fn owns(&self, instance: u64) -> bool {
        self.instances.iter().any(|i| i.id == instance)
    }

    pub fn load_state(&self) -> LoadState {
        self.state.clone()
    }

    /// Starts creating controllers once the environment exists.
    pub fn request_controllers(&mut self, environment: &ICoreWebView2Environment) {
        for instance in self.instances.iter_mut().filter(|i| !i.requested) {
            instance.requested = true;
            let id = instance.id;
            let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
                move |result, controller| {
                    let outcome = match (result, controller) {
                        (Ok(()), Some(controller)) => Ok(controller),
                        (Err(err), _) => Err(describe(&err)),
                        (Ok(()), None) => Err("WebView2 returned no controller".to_string()),
                    };
                    push_local(LocalEvent::WebController {
                        instance: id,
                        result: outcome,
                    });
                    Ok(())
                },
            ));
            unsafe {
                if let Err(err) = environment.CreateCoreWebView2Controller(instance.host, &handler)
                {
                    self.state =
                        LoadState::Failed(format!("cannot create web view: {}", describe(&err)));
                }
            }
        }
    }

    pub fn fail(&mut self, message: String) {
        self.state = LoadState::Failed(message);
    }

    pub fn on_controller(
        &mut self,
        instance_id: u64,
        result: Result<ICoreWebView2Controller, String>,
    ) {
        let controller = match result {
            Ok(controller) => controller,
            Err(message) => {
                self.state = LoadState::Failed(format!("cannot create web view: {message}"));
                return;
            }
        };
        let initial = self.script_state();
        let (spec, settings, suspended) = (self.spec.clone(), self.settings, self.suspended);
        let Some(instance) = self.instances.iter_mut().find(|i| i.id == instance_id) else {
            unsafe {
                let _ = controller.Close();
            }
            return;
        };
        match unsafe { configure(&controller, instance, &spec, &settings, &initial, suspended) } {
            Ok(webview) => {
                instance.webview = Some(webview);
                instance.controller = Some(controller);
            }
            Err(err) => {
                unsafe {
                    let _ = controller.Close();
                }
                self.state = LoadState::Failed(format!("cannot load page: {}", describe(&err)));
            }
        }
    }

    pub fn on_navigated(&mut self, instance_id: u64, success: bool) {
        if !self.owns(instance_id) {
            return;
        }
        self.state = if success {
            LoadState::Ready
        } else {
            LoadState::Failed("the page failed to load".into())
        };
        self.push_state();
    }

    pub fn apply_settings(&mut self, settings: RenderSettings) {
        self.settings = settings;
        for instance in &self.instances {
            if let Some(webview) = &instance.webview {
                unsafe {
                    apply_color(instance.controller.as_ref(), &settings);
                    if let Ok(webview8) = webview.cast::<ICoreWebView2_8>() {
                        let _ = webview8.SetIsMuted(settings.playback.muted);
                    }
                }
            }
        }
        self.push_state();
    }

    pub fn set_playing(&mut self, playing: bool) {
        if self.playing != playing {
            self.playing = playing;
            self.push_state();
        }
    }

    /// Hides and suspends the renderer process while the desktop is covered.
    pub fn set_suspended(&mut self, suspended: bool) {
        if self.suspended == suspended {
            return;
        }
        self.suspended = suspended;
        for instance in &self.instances {
            let (Some(controller), Some(webview)) = (&instance.controller, &instance.webview)
            else {
                continue;
            };
            unsafe { set_visibility(controller, webview, !suspended) };
        }
    }

    pub fn reload(&mut self) {
        for instance in &self.instances {
            if let Some(webview) = &instance.webview {
                unsafe {
                    let _ = webview.Reload();
                }
            }
        }
    }

    fn script_state(&self) -> String {
        let settings = serde_json::to_string(&self.settings).unwrap_or_else(|_| "{}".into());
        format!(r#"{{"playing":{},"settings":{settings}}}"#, self.playing)
    }

    fn push_state(&self) {
        let script = format!(
            "window.__livewallUpdate && window.__livewallUpdate({});",
            self.script_state()
        );
        let wide = WideString::new(&script);
        for webview in self.instances.iter().filter_map(|i| i.webview.as_ref()) {
            unsafe {
                let _ = webview.ExecuteScript(
                    wide.as_pcwstr(),
                    None::<&ICoreWebView2ExecuteScriptCompletedHandler>,
                );
            }
        }
    }
}

fn bounds(size: (u32, u32)) -> RECT {
    RECT {
        left: 0,
        top: 0,
        right: size.0 as i32,
        bottom: size.1 as i32,
    }
}

unsafe fn apply_color(controller: Option<&ICoreWebView2Controller>, settings: &RenderSettings) {
    if let Some(controller2) = controller.and_then(|c| c.cast::<ICoreWebView2Controller2>().ok()) {
        let [r, g, b] = settings.background;
        let _ = controller2.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
            A: 255,
            R: r,
            G: g,
            B: b,
        });
    }
}

unsafe fn set_visibility(
    controller: &ICoreWebView2Controller,
    webview: &ICoreWebView2,
    visible: bool,
) {
    let webview3 = webview.cast::<ICoreWebView2_3>().ok();
    if visible {
        if let Some(webview3) = &webview3 {
            let _ = webview3.Resume();
        }
        let _ = controller.SetIsVisible(true);
    } else {
        let _ = controller.SetIsVisible(false);
        if let Some(webview3) = &webview3 {
            let handler = TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(())));
            let _ = webview3.TrySuspend(&handler);
        }
    }
}

unsafe fn configure(
    controller: &ICoreWebView2Controller,
    instance: &Instance,
    spec: &SourceSpec,
    settings: &RenderSettings,
    initial_state: &str,
    suspended: bool,
) -> windows::core::Result<ICoreWebView2> {
    controller.SetBounds(bounds(instance.size))?;
    apply_color(Some(controller), settings);
    let webview = controller.CoreWebView2()?;

    let config = webview.Settings()?;
    config.SetAreDefaultContextMenusEnabled(false)?;
    config.SetAreDevToolsEnabled(false)?;
    config.SetIsStatusBarEnabled(false)?;
    config.SetIsZoomControlEnabled(false)?;
    config.SetAreDefaultScriptDialogsEnabled(false)?;
    config.SetIsBuiltInErrorPageEnabled(true)?;
    if let Ok(webview8) = webview.cast::<ICoreWebView2_8>() {
        let _ = webview8.SetIsMuted(settings.playback.muted);
    }

    let script = BOOTSTRAP.replace("__LIVEWALL_INITIAL__", initial_state);
    let script_w = WideString::new(&script);
    webview.AddScriptToExecuteOnDocumentCreated(
        script_w.as_pcwstr(),
        None::<&ICoreWebView2AddScriptToExecuteOnDocumentCreatedCompletedHandler>,
    )?;

    let id = instance.id;
    let mut token = 0i64;
    let navigated = NavigationCompletedEventHandler::create(Box::new(move |_, args| {
        let mut success = BOOL::from(false);
        if let Some(args) = args {
            let _ = args.IsSuccess(&mut success);
        }
        push_local(LocalEvent::WebNavigated {
            instance: id,
            success: success.as_bool(),
        });
        Ok(())
    }));
    webview.add_NavigationCompleted(&navigated, &mut token)?;
    let failed = ProcessFailedEventHandler::create(Box::new(move |_, _| {
        push_local(LocalEvent::WebProcessFailed { instance: id });
        Ok(())
    }));
    webview.add_ProcessFailed(&failed, &mut token)?;

    let url = match spec.kind {
        WallpaperKind::Web => {
            let path = std::path::Path::new(&spec.location);
            let folder = path.parent().ok_or_else(windows::core::Error::empty)?;
            let file = path
                .file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_default();
            let webview3 = webview.cast::<ICoreWebView2_3>()?;
            let host_w = WideString::new(VIRTUAL_HOST);
            let folder_w = WideString::from_path(folder);
            webview3.SetVirtualHostNameToFolderMapping(
                host_w.as_pcwstr(),
                folder_w.as_pcwstr(),
                COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW,
            )?;
            format!("https://{VIRTUAL_HOST}/{}", percent_encode(&file))
        }
        _ => spec.location.clone(),
    };
    let url_w = WideString::new(&url);
    webview.Navigate(url_w.as_pcwstr())?;
    set_visibility(controller, &webview, !suspended);
    Ok(webview)
}

fn percent_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Creates the shared WebView2 environment asynchronously.
pub fn create_environment(user_data: Option<&std::path::Path>) -> Result<(), String> {
    use webview2_com::{
        CoreWebView2EnvironmentOptions, CreateCoreWebView2EnvironmentCompletedHandler,
    };
    let options = CoreWebView2EnvironmentOptions::default();
    unsafe {
        options.set_additional_browser_arguments(
            "--autoplay-policy=no-user-gesture-required --disable-features=msSmartScreenProtection"
                .into(),
        );
    }
    let options: ICoreWebView2EnvironmentOptions = options.into();
    let handler =
        CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(|result, environment| {
            let outcome = match (result, environment) {
                (Ok(()), Some(environment)) => Ok(environment),
                (Err(err), _) => Err(describe(&err)),
                (Ok(()), None) => Err("WebView2 returned no environment".to_string()),
            };
            push_local(LocalEvent::WebEnvironment(outcome));
            Ok(())
        }));
    let data_dir = user_data.map(WideString::from_path);
    unsafe {
        CreateCoreWebView2EnvironmentWithOptions(
            windows::core::PCWSTR::null(),
            data_dir
                .as_ref()
                .map(|d| d.as_pcwstr())
                .unwrap_or(windows::core::PCWSTR::null()),
            &options,
            &handler,
        )
        .map_err(|e| format!("WebView2 runtime is not available: {}", describe(&e)))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn encodes_file_names() {
        assert_eq!(super::percent_encode("my page.html"), "my%20page.html");
        assert_eq!(super::percent_encode("index.html"), "index.html");
    }
}
