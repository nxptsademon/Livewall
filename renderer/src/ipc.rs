//! stdin/stdout transport. Commands are read on a background thread and
//! forwarded to the UI thread; events are written synchronously.

use std::io::{BufRead, Write};
use std::sync::Mutex;

use livewall_protocol::{decode_line, encode_line, Command, Event};

use crate::events::{Signal, SignalSender};

static STDOUT_LOCK: Mutex<()> = Mutex::new(());

/// Starts the stdin reader thread.
pub fn spawn_reader(sender: SignalSender) {
    std::thread::Builder::new()
        .name("ipc-reader".into())
        .spawn(move || {
            let stdin = std::io::stdin();
            let mut line = String::new();
            let mut handle = stdin.lock();
            loop {
                line.clear();
                match handle.read_line(&mut line) {
                    Ok(0) => break,
                    Ok(_) => {
                        if line.trim().is_empty() {
                            continue;
                        }
                        match decode_line::<Command>(&line) {
                            Ok(command) => sender.send(Signal::Command(command)),
                            Err(err) => tracing::warn!("ignoring malformed command: {err}"),
                        }
                    }
                    Err(err) => {
                        tracing::warn!("stdin read failed: {err}");
                        break;
                    }
                }
            }
            sender.send(Signal::HostDisconnected);
        })
        .expect("failed to spawn ipc reader thread");
}

/// Writes an event to the host. Failures mean the host is gone; the reader
/// thread will observe EOF and shut the renderer down.
pub fn send_event(event: &Event) {
    let Ok(line) = encode_line(event) else { return };
    let _guard = STDOUT_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut stdout = std::io::stdout().lock();
    if stdout
        .write_all(line.as_bytes())
        .and_then(|_| stdout.flush())
        .is_err()
    {
        tracing::debug!("host stdout unavailable");
    }
}
