//! Monitor enumeration with stable identifiers and friendly names.

use std::collections::HashMap;

use livewall_protocol::{MonitorInfo, Rect};
use windows::core::BOOL;
use windows::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig,
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME, QDC_ONLY_ACTIVE_PATHS,
};
use windows::Win32::Foundation::{ERROR_SUCCESS, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, EnumDisplaySettingsW, GetMonitorInfoW, DEVMODEW, ENUM_CURRENT_SETTINGS,
    HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;

use crate::util::{from_wide_buf, WideString};

struct TargetName {
    friendly: String,
    path: String,
}

/// Enumerates active monitors, primary first, then left-to-right.
pub fn enumerate() -> Vec<MonitorInfo> {
    let names = display_config_names();
    let mut handles: Vec<HMONITOR> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(collect_monitor),
            LPARAM(&mut handles as *mut Vec<HMONITOR> as isize),
        );
    }

    let mut monitors: Vec<MonitorInfo> = handles
        .into_iter()
        .enumerate()
        .filter_map(|(index, handle)| describe(handle, index, &names))
        .collect();
    monitors.sort_by_key(|m| (!m.primary, m.rect.x, m.rect.y));
    monitors
}

unsafe extern "system" fn collect_monitor(
    monitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    data: LPARAM,
) -> BOOL {
    let handles = &mut *(data.0 as *mut Vec<HMONITOR>);
    handles.push(monitor);
    BOOL::from(true)
}

fn describe(
    handle: HMONITOR,
    index: usize,
    names: &HashMap<String, TargetName>,
) -> Option<MonitorInfo> {
    unsafe {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(handle, &mut info as *mut MONITORINFOEXW as *mut MONITORINFO).as_bool()
        {
            return None;
        }
        let device_name = from_wide_buf(&info.szDevice);

        let mut dpi_x = 96u32;
        let mut dpi_y = 96u32;
        let _ = GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);

        let mut mode = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        let device_w = WideString::new(&device_name);
        let refresh_rate =
            if EnumDisplaySettingsW(device_w.as_pcwstr(), ENUM_CURRENT_SETTINGS, &mut mode)
                .as_bool()
            {
                mode.dmDisplayFrequency.max(1)
            } else {
                60
            };

        let (id, name) = match names.get(&device_name) {
            Some(target) if !target.path.is_empty() => {
                let name = if target.friendly.is_empty() {
                    format!("Display {}", index + 1)
                } else {
                    target.friendly.clone()
                };
                (target.path.clone(), name)
            }
            _ => (device_name.clone(), format!("Display {}", index + 1)),
        };

        Some(MonitorInfo {
            id,
            name,
            device_name,
            rect: to_rect(&info.monitorInfo.rcMonitor),
            work_area: to_rect(&info.monitorInfo.rcWork),
            primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
            refresh_rate: if refresh_rate <= 1 { 60 } else { refresh_rate },
            scale_factor: dpi_x as f32 / 96.0,
        })
    }
}

pub fn to_rect(rect: &RECT) -> Rect {
    Rect {
        x: rect.left,
        y: rect.top,
        width: rect.right - rect.left,
        height: rect.bottom - rect.top,
    }
}

/// Maps GDI device names (`\\.\DISPLAY1`) to the EDID name and device path
/// of the monitor currently attached to that output.
fn display_config_names() -> HashMap<String, TargetName> {
    let mut result = HashMap::new();
    unsafe {
        let mut path_count = 0u32;
        let mut mode_count = 0u32;
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count)
            != ERROR_SUCCESS
        {
            return result;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
        if QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut path_count,
            paths.as_mut_ptr(),
            &mut mode_count,
            modes.as_mut_ptr(),
            None,
        ) != ERROR_SUCCESS
        {
            return result;
        }
        paths.truncate(path_count as usize);

        for path in &paths {
            let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    size: std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                    adapterId: path.sourceInfo.adapterId,
                    id: path.sourceInfo.id,
                },
                ..Default::default()
            };
            if DisplayConfigGetDeviceInfo(&mut source.header) != 0 {
                continue;
            }
            let gdi_name = from_wide_buf(&source.viewGdiDeviceName);
            if result.contains_key(&gdi_name) {
                continue;
            }

            let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                    size: std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                    adapterId: path.targetInfo.adapterId,
                    id: path.targetInfo.id,
                },
                ..Default::default()
            };
            if DisplayConfigGetDeviceInfo(&mut target.header) != 0 {
                continue;
            }
            result.insert(
                gdi_name,
                TargetName {
                    friendly: from_wide_buf(&target.monitorFriendlyDeviceName),
                    path: from_wide_buf(&target.monitorDevicePath),
                },
            );
        }
    }
    result
}
