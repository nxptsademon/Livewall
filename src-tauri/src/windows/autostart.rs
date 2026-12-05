//! "Launch with Windows" through the per-user `Run` registry key.

use windows::core::w;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
};

const RUN_KEY: windows::core::PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const VALUE_NAME: windows::core::PCWSTR = w!("LiveWall");

/// Command line registered for autostart: starts silently in the tray.
fn command_line() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| format!("cannot locate LiveWall: {e}"))?;
    Ok(format!("\"{}\" --silent", exe.display()))
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn open_run_key() -> Result<Key, String> {
    let mut key = HKEY::default();
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE | KEY_QUERY_VALUE,
            None,
            &mut key,
            None,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(format!(
            "cannot open the startup registry key (error {})",
            status.0
        ));
    }
    Ok(Key(key))
}

pub fn set_enabled(enabled: bool) -> Result<(), String> {
    let key = open_run_key()?;
    let status = unsafe {
        if enabled {
            let command = command_line()?;
            let wide: Vec<u16> = command.encode_utf16().chain(std::iter::once(0)).collect();
            let bytes = std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2);
            RegSetValueExW(key.0, VALUE_NAME, None, REG_SZ, Some(bytes))
        } else {
            match RegDeleteValueW(key.0, VALUE_NAME) {
                status if status == ERROR_FILE_NOT_FOUND => ERROR_SUCCESS,
                status => status,
            }
        }
    };
    if status != ERROR_SUCCESS {
        return Err(format!(
            "cannot update the startup registry key (error {})",
            status.0
        ));
    }
    Ok(())
}

/// Whether autostart is registered for the current executable.
pub fn is_enabled() -> bool {
    let Ok(key) = open_run_key() else {
        return false;
    };
    let mut buffer = [0u16; 1024];
    let mut size = (buffer.len() * 2) as u32;
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            VALUE_NAME,
            None,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if status != ERROR_SUCCESS {
        return false;
    }
    let value = super::from_wide(&buffer);
    command_line().is_ok_and(|expected| value.eq_ignore_ascii_case(&expected))
}

/// Keeps the registry entry in sync with the setting (e.g. after the app
/// was moved or updated to a new folder).
pub fn sync(enabled: bool) {
    if enabled != is_enabled() {
        if let Err(err) = set_enabled(enabled) {
            tracing::warn!("{err}");
        }
    }
}
