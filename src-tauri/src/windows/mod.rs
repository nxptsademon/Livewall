//! Windows integrations: autostart, system condition monitoring, media
//! inspection and OS version detection.

pub mod autostart;
pub mod media;
pub mod system;
pub mod version;

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::core::PCWSTR;

/// Null-terminated UTF-16 buffer.
pub struct Wide(Vec<u16>);

impl Wide {
    pub fn new(value: &str) -> Self {
        Self(value.encode_utf16().chain(std::iter::once(0)).collect())
    }

    pub fn path(path: &Path) -> Self {
        Self(
            path.as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect(),
        )
    }

    pub fn pcwstr(&self) -> PCWSTR {
        PCWSTR(self.0.as_ptr())
    }
}

pub fn from_wide(buffer: &[u16]) -> String {
    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..len])
}

pub fn describe(err: &windows::core::Error) -> String {
    let message = err.message();
    let message = message.trim();
    if message.is_empty() {
        format!("error {:#010x}", err.code().0)
    } else {
        format!("{message} ({:#010x})", err.code().0)
    }
}
