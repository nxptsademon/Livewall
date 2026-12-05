//! `livewall-renderer` — draws wallpapers behind the desktop icons.
//!
//! The process is controlled by `livewall.exe` over stdin/stdout using the
//! line-delimited JSON protocol from `livewall-protocol`. It exits when stdin
//! closes, so a wallpaper can never outlive the application that owns it.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod app;
#[cfg_attr(not(windows), allow(dead_code))]
mod attach;
#[cfg(windows)]
mod desktop;
#[cfg(windows)]
mod desktop_watch;
#[cfg(windows)]
mod events;
#[cfg_attr(not(windows), allow(dead_code))]
mod fit;
#[cfg(windows)]
mod gpu;
#[cfg(windows)]
mod ipc;
#[cfg(windows)]
mod logging;
#[cfg(windows)]
mod monitors;
#[cfg_attr(not(windows), allow(dead_code))]
mod scene;
#[cfg(windows)]
mod sources;
#[cfg(windows)]
mod surface;
#[cfg(windows)]
mod util;

#[cfg(windows)]
fn main() {
    let options = match Options::parse(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("livewall-renderer: {message}");
            std::process::exit(2);
        }
    };
    let _log_guard = logging::init(options.log_dir.as_deref());
    install_panic_hook();
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "renderer starting");

    let code = match app::run(options) {
        Ok(()) => 0,
        Err(err) => {
            tracing::error!("renderer failed: {err:?}");
            ipc::send_event(&livewall_protocol::Event::Error {
                message: err.to_string(),
            });
            1
        }
    };
    tracing::info!(code, "renderer exiting");
    std::process::exit(code);
}

#[cfg(not(windows))]
fn main() {
    eprintln!("livewall-renderer only runs on Windows 10 and Windows 11.");
    std::process::exit(1);
}

/// Command line options passed by the supervisor.
#[cfg(windows)]
#[derive(Debug, Default, Clone)]
pub struct Options {
    pub log_dir: Option<std::path::PathBuf>,
    pub webview_data_dir: Option<std::path::PathBuf>,
    pub gpu_preference: livewall_protocol::GpuPreference,
}

#[cfg(windows)]
impl Options {
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut options = Options::default();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--log-dir" => {
                    options.log_dir = Some(args.next().ok_or("--log-dir needs a value")?.into())
                }
                "--webview-data" => {
                    options.webview_data_dir =
                        Some(args.next().ok_or("--webview-data needs a value")?.into())
                }
                "--gpu" => {
                    options.gpu_preference = match args.next().as_deref() {
                        Some("high-performance") => {
                            livewall_protocol::GpuPreference::HighPerformance
                        }
                        Some("power-saving") => livewall_protocol::GpuPreference::PowerSaving,
                        Some("auto") => livewall_protocol::GpuPreference::Auto,
                        other => return Err(format!("invalid --gpu value {other:?}")),
                    }
                }
                other => return Err(format!("unknown argument `{other}`")),
            }
        }
        Ok(options)
    }
}

#[cfg(windows)]
fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!("panic: {info}");
        ipc::send_event(&livewall_protocol::Event::Error {
            message: format!("renderer panic: {info}"),
        });
        default_hook(info);
        // A panic leaves GPU and COM state undefined; let the supervisor restart us.
        std::process::exit(101);
    }));
}
