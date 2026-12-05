//! Data model and line-delimited JSON protocol shared by the LiveWall
//! backend (`livewall.exe`) and the wallpaper renderer (`livewall-renderer.exe`).
//!
//! The backend owns the *desired* state and always sends complete scenes, so a
//! renderer that crashed and was restarted can be brought back to the exact
//! previous state with a single [`ipc::Command::SetScene`].

pub mod ipc;
pub mod model;

pub use ipc::*;
pub use model::*;

/// Bumped whenever the wire format changes incompatibly.
pub const PROTOCOL_VERSION: u32 = 1;

/// Encodes a message as a single JSON line (terminated by `\n`).
pub fn encode_line<T: serde::Serialize>(message: &T) -> serde_json::Result<String> {
    let mut line = serde_json::to_string(message)?;
    line.push('\n');
    Ok(line)
}

/// Decodes a single JSON line produced by [`encode_line`].
pub fn decode_line<'a, T: serde::Deserialize<'a>>(line: &'a str) -> serde_json::Result<T> {
    serde_json::from_str(line.trim_end())
}
