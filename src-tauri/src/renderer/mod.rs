//! Supervises `livewall-renderer.exe`: starts it, forwards commands,
//! delivers its events and restarts it with exponential backoff if it
//! crashes. If it keeps crashing the supervisor gives up and reports the
//! failure instead of looping forever.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command as Process, Stdio};
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use livewall_core::paths::AppPaths;
use livewall_protocol::{decode_line, encode_line, Command, Event, GpuPreference};
use parking_lot::{Condvar, Mutex};
use serde::Serialize;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MAX_FAILURES: usize = 5;
const FAILURE_WINDOW: Duration = Duration::from_secs(120);
const STABLE_RUN: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", content = "message", rename_all = "snake_case")]
pub enum RendererStatus {
    Starting,
    Running,
    Restarting,
    Failed(String),
    Stopped,
}

pub enum RendererEvent {
    Protocol(Event),
    Status(RendererStatus),
}

type EventSink = Arc<dyn Fn(RendererEvent) + Send + Sync>;

#[derive(Default)]
struct Control {
    shutdown: bool,
    /// Bumped to request an immediate restart.
    generation: u64,
    gpu: GpuPreference,
}

struct Inner {
    control: Mutex<Control>,
    wake: Condvar,
    writer: Mutex<Option<Sender<Command>>>,
    child: Mutex<Option<Child>>,
}

#[derive(Clone)]
pub struct RendererHandle {
    inner: Arc<Inner>,
}

impl RendererHandle {
    pub fn start(paths: &AppPaths, gpu: GpuPreference, sink: EventSink) -> Self {
        let inner = Arc::new(Inner {
            control: Mutex::new(Control {
                gpu,
                ..Default::default()
            }),
            wake: Condvar::new(),
            writer: Mutex::new(None),
            child: Mutex::new(None),
        });
        let handle = Self {
            inner: inner.clone(),
        };
        let spawn = SpawnConfig {
            exe: renderer_path(),
            log_dir: paths.logs(),
            webview_dir: paths.webview_data(),
        };
        let spawned = std::thread::Builder::new()
            .name("renderer-supervisor".into())
            .spawn(move || supervise(inner, spawn, sink));
        if let Err(err) = spawned {
            tracing::error!("cannot start renderer supervisor: {err}");
        }
        handle
    }

    /// Sends a command if the renderer is running. Commands sent while it
    /// restarts are dropped: the full state is re-sent once it is ready.
    pub fn send(&self, command: Command) {
        if let Some(writer) = self.inner.writer.lock().as_ref() {
            let _ = writer.send(command);
        }
    }

    /// Restarts the renderer (optionally with a different GPU preference).
    pub fn restart(&self, gpu: Option<GpuPreference>) {
        {
            let mut control = self.inner.control.lock();
            if let Some(gpu) = gpu {
                control.gpu = gpu;
            }
            control.generation += 1;
        }
        self.inner.wake.notify_all();
        self.kill_child();
    }

    /// Stops the renderer gracefully (it repaints the system wallpaper).
    pub fn stop(&self) {
        self.inner.control.lock().shutdown = true;
        self.inner.wake.notify_all();
        self.send(Command::Shutdown);
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            let exited = match self.inner.child.lock().as_mut() {
                Some(child) => child
                    .try_wait()
                    .map(|status| status.is_some())
                    .unwrap_or(true),
                None => true,
            };
            if exited {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        self.kill_child();
    }

    fn kill_child(&self) {
        if let Some(child) = self.inner.child.lock().as_mut() {
            let _ = child.kill();
        }
    }
}

struct SpawnConfig {
    exe: PathBuf,
    log_dir: PathBuf,
    webview_dir: PathBuf,
}

fn renderer_path() -> PathBuf {
    let dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_default();
    dir.join("livewall-renderer.exe")
}

fn gpu_arg(gpu: GpuPreference) -> &'static str {
    match gpu {
        GpuPreference::Auto => "auto",
        GpuPreference::HighPerformance => "high-performance",
        GpuPreference::PowerSaving => "power-saving",
    }
}

fn supervise(inner: Arc<Inner>, spawn: SpawnConfig, sink: EventSink) {
    let mut failures: VecDeque<Instant> = VecDeque::new();
    let mut first = true;
    loop {
        let (generation, gpu) = {
            let control = inner.control.lock();
            if control.shutdown {
                break;
            }
            (control.generation, control.gpu)
        };
        sink(RendererEvent::Status(if first {
            RendererStatus::Starting
        } else {
            RendererStatus::Restarting
        }));
        first = false;

        let started = Instant::now();
        match run_once(&inner, &spawn, gpu, &sink) {
            Ok(()) => {}
            Err(message) => {
                tracing::error!("{message}");
                sink(RendererEvent::Status(RendererStatus::Failed(message)));
                wait_for_restart(&inner, generation);
                continue;
            }
        }

        let mut control = inner.control.lock();
        if control.shutdown {
            break;
        }
        if control.generation != generation {
            continue;
        }
        if started.elapsed() > STABLE_RUN {
            failures.clear();
        }
        failures.push_back(Instant::now());
        while failures
            .front()
            .is_some_and(|t| t.elapsed() > FAILURE_WINDOW)
        {
            failures.pop_front();
        }
        if failures.len() >= MAX_FAILURES {
            drop(control);
            let message =
                "The wallpaper renderer stopped repeatedly. Check the logs, then restart it."
                    .to_string();
            sink(RendererEvent::Status(RendererStatus::Failed(message)));
            wait_for_restart(&inner, generation);
            failures.clear();
            continue;
        }
        let backoff = Duration::from_secs(1 << (failures.len() - 1).min(5));
        tracing::warn!(?backoff, "renderer exited unexpectedly; restarting");
        inner.wake.wait_for(&mut control, backoff);
    }
    sink(RendererEvent::Status(RendererStatus::Stopped));
}

/// Blocks until a restart is requested or the app shuts down.
fn wait_for_restart(inner: &Inner, generation: u64) {
    let mut control = inner.control.lock();
    while !control.shutdown && control.generation == generation {
        inner.wake.wait(&mut control);
    }
}

fn run_once(
    inner: &Arc<Inner>,
    spawn: &SpawnConfig,
    gpu: GpuPreference,
    sink: &EventSink,
) -> Result<(), String> {
    if !spawn.exe.is_file() {
        return Err(format!(
            "The wallpaper renderer is missing: {}",
            spawn.exe.display()
        ));
    }
    let mut child = Process::new(&spawn.exe)
        .arg("--log-dir")
        .arg(&spawn.log_dir)
        .arg("--webview-data")
        .arg(&spawn.webview_dir)
        .arg("--gpu")
        .arg(gpu_arg(gpu))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("The wallpaper renderer could not be started: {e}"))?;
    let stdin = child.stdin.take().ok_or("renderer stdin unavailable")?;
    let stdout = child.stdout.take().ok_or("renderer stdout unavailable")?;
    tracing::info!(pid = child.id(), "renderer started");
    *inner.child.lock() = Some(child);

    let (tx, rx) = channel::<Command>();
    *inner.writer.lock() = Some(tx);
    let writer = std::thread::Builder::new()
        .name("renderer-writer".into())
        .spawn(move || write_commands(stdin, rx))
        .map_err(|e| e.to_string())?;

    for line in BufReader::new(stdout).lines() {
        let Ok(line) = line else { break };
        match decode_line::<Event>(&line) {
            Ok(event) => {
                if matches!(event, Event::Ready { .. }) {
                    sink(RendererEvent::Status(RendererStatus::Running));
                }
                sink(RendererEvent::Protocol(event));
            }
            Err(err) => tracing::warn!("invalid renderer event: {err}"),
        }
    }

    *inner.writer.lock() = None;
    let _ = writer.join();
    if let Some(mut child) = inner.child.lock().take() {
        let status = child.wait().map(|s| s.code());
        tracing::info!(?status, "renderer exited");
    }
    Ok(())
}

fn write_commands(mut stdin: ChildStdin, rx: std::sync::mpsc::Receiver<Command>) {
    for command in rx {
        let Ok(line) = encode_line(&command) else {
            continue;
        };
        if stdin
            .write_all(line.as_bytes())
            .and_then(|_| stdin.flush())
            .is_err()
        {
            break;
        }
    }
}
