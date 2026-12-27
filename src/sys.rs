#![expect(
    unsafe_code,
    reason = "Copy Windows display information into owned values"
)]

use crate::{Display, Mode, before_nul};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use windows::Win32::Foundation::{E_FAIL, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    DEVMODEW, DISPLAY_DEVICEW, ENUM_CURRENT_SETTINGS, ENUM_DISPLAY_SETTINGS_MODE,
    EnumDisplayDevicesW, EnumDisplayMonitors, EnumDisplaySettingsW, GetMonitorInfoW, HDC, HMONITOR,
    MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MONITORINFOEXW, MonitorFromPoint,
    MonitorFromWindow,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, MONITORINFOF_PRIMARY, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SYSTEM_METRICS_INDEX,
};
use windows::core::{BOOL, Error, PCWSTR, Result};

#[cfg(feature = "hdr")]
pub(super) mod hdr;

fn info(monitor: HMONITOR) -> Result<Display> {
    let mut details = MONITORINFOEXW::default();
    details.monitorInfo.cbSize = u32::try_from(size_of::<MONITORINFOEXW>())
        .expect("BUG: MONITORINFOEXW size exceeds a DWORD");
    // SAFETY: monitorInfo is the first member. Its size covers the full output including the name.
    unsafe { GetMonitorInfoW(monitor, (&raw mut details).cast()) }.ok()?;
    if details.szDevice[0] == 0 || !details.szDevice.contains(&0) {
        return Err(Error::new(E_FAIL, "invalid monitor device name"));
    }
    Ok(Display {
        device: details.szDevice,
        #[cfg(feature = "hdr")]
        // We only compare this value with DXGI's monitor handle.
        monitor_id: monitor.0.addr(),
        bounds: details.monitorInfo.rcMonitor,
        work_area: details.monitorInfo.rcWork,
        is_primary: details.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
    })
}

pub(super) fn primary() -> Result<Display> {
    // SAFETY: Both arguments are passed by value.
    info(unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) })
}

pub(super) fn nearest(window: HWND) -> Result<Display> {
    // SAFETY: Windows validates the window handle and retains no pointers.
    info(unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) })
}

pub(super) fn displays() -> Result<Vec<Display>> {
    /// # Safety
    /// `data` must point to a live `Vec<HMONITOR>` borrowed exclusively for the callback.
    unsafe extern "system" fn collect(
        monitor: HMONITOR,
        _: HDC,
        _: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        // SAFETY: The synchronous callback has exclusive access to this live vector.
        let monitors = unsafe { &mut *(data.0 as *mut Vec<HMONITOR>) };
        if monitors.try_reserve(1).is_err() {
            return BOOL(0);
        }
        monitors.push(monitor);
        BOOL(1)
    }
    let mut monitors = Vec::<HMONITOR>::new();
    let data = LPARAM(&raw mut monitors as isize);
    // SAFETY: Only collect accesses the vector until EnumDisplayMonitors returns.
    if !unsafe { EnumDisplayMonitors(None, None, Some(collect), data) }.as_bool() {
        return Err(Error::new(E_FAIL, "failed to enumerate monitors"));
    }
    monitors.into_iter().map(info).collect()
}

pub(super) fn adapter_description(name: &[u16]) -> Option<OsString> {
    for index in 0.. {
        let mut device = DISPLAY_DEVICEW {
            cb: u32::try_from(size_of::<DISPLAY_DEVICEW>()).ok()?,
            ..Default::default()
        };
        // SAFETY: A null name selects adapters. The output has its full size set.
        if !unsafe { EnumDisplayDevicesW(None, index, &raw mut device, 0) }.as_bool() {
            break;
        }
        if before_nul(&device.DeviceName) == before_nul(name) {
            let description = before_nul(&device.DeviceString);
            return (!description.is_empty()).then(|| OsString::from_wide(description));
        }
    }
    None
}

fn mode(display: &Display, index: ENUM_DISPLAY_SETTINGS_MODE) -> Option<Mode> {
    let mut raw = DEVMODEW {
        dmSize: u16::try_from(size_of::<DEVMODEW>()).ok()?,
        ..Default::default()
    };
    // SAFETY: info checked the device name terminator. dmDriverExtra is zero, so Windows
    // needs only the space occupied by DEVMODEW itself.
    unsafe { EnumDisplaySettingsW(PCWSTR(display.device.as_ptr()), index, &raw mut raw) }
        .as_bool()
        .then(|| convert(&raw))
}

fn convert(raw: &DEVMODEW) -> Mode {
    Mode {
        width: raw.dmPelsWidth,
        height: raw.dmPelsHeight,
        bits_per_pixel: raw.dmBitsPerPel,
        refresh_hz: (raw.dmDisplayFrequency > 1).then_some(raw.dmDisplayFrequency),
    }
}

pub(super) fn current_mode(display: &Display) -> Result<Mode> {
    mode(display, ENUM_CURRENT_SETTINGS)
        .ok_or_else(|| Error::new(E_FAIL, "failed to read the current display mode"))
}

pub(super) fn modes(display: &Display) -> Result<Vec<Mode>> {
    let modes: Vec<_> = (0..u32::MAX)
        .map_while(|i| mode(display, ENUM_DISPLAY_SETTINGS_MODE(i)))
        .collect();
    if modes.is_empty() {
        Err(Error::new(E_FAIL, "no display modes returned"))
    } else {
        Ok(modes)
    }
}

pub(super) fn virtual_bounds() -> Result<RECT> {
    fn metric(index: SYSTEM_METRICS_INDEX) -> i32 {
        // SAFETY: GetSystemMetrics takes and returns integers by value.
        unsafe { GetSystemMetrics(index) }
    }
    bounds(
        metric(SM_XVIRTUALSCREEN),
        metric(SM_YVIRTUALSCREEN),
        metric(SM_CXVIRTUALSCREEN),
        metric(SM_CYVIRTUALSCREEN),
    )
    .ok_or_else(|| Error::new(E_FAIL, "invalid virtual desktop bounds"))
}

fn bounds(left: i32, top: i32, width: i32, height: i32) -> Option<RECT> {
    if width <= 0 || height <= 0 {
        return None;
    }
    Some(RECT {
        left,
        top,
        right: left.checked_add(width)?,
        bottom: top.checked_add(height)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_null_monitor() {
        assert!(info(HMONITOR::default()).is_err());
    }

    #[test]
    fn bounds_with_negative_origin() {
        let area = bounds(-1920, -300, 3840, 1380).unwrap();
        assert_eq!(
            (area.left, area.top, area.right, area.bottom),
            (-1920, -300, 1920, 1080)
        );
        assert!(bounds(i32::MAX, 0, 1, 1).is_none());
        assert!(bounds(0, 0, 0, 5).is_none());
    }

    #[test]
    fn mode_preserves_refresh_rate_and_colour_depth() {
        let mut raw = DEVMODEW {
            dmPelsWidth: 1920,
            dmPelsHeight: 1080,
            dmBitsPerPel: 32,
            ..Default::default()
        };
        for (hz, expected) in [(0, None), (1, None), (60, Some(60)), (144, Some(144))] {
            raw.dmDisplayFrequency = hz;
            let mode = convert(&raw);
            assert_eq!(mode.refresh_hz, expected);
            assert_eq!(mode.bits_per_pixel, 32);
        }
        let previous = convert(&raw);
        raw.dmBitsPerPel = 16;
        assert_ne!(previous, convert(&raw));
    }
}
