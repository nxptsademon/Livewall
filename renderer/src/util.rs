use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::core::PCWSTR;

/// Null-terminated UTF-16 string that keeps its buffer alive.
pub struct WideString(Vec<u16>);

impl WideString {
    pub fn new(value: &str) -> Self {
        Self(value.encode_utf16().chain(std::iter::once(0)).collect())
    }

    pub fn from_path(path: &Path) -> Self {
        Self(
            path.as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect(),
        )
    }

    pub fn as_pcwstr(&self) -> PCWSTR {
        PCWSTR(self.0.as_ptr())
    }
}

/// Converts a fixed-size, null-terminated UTF-16 buffer to a `String`.
pub fn from_wide_buf(buffer: &[u16]) -> String {
    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..len])
}

/// Human readable message for a COM / Win32 error.
pub fn describe(err: &windows::core::Error) -> String {
    let message = err.message();
    let message = message.trim();
    if message.is_empty() {
        format!("{:#010x}", err.code().0)
    } else {
        format!("{message} ({:#010x})", err.code().0)
    }
}
