#![doc = include_str!("../README.md")]

use std::ffi::OsString;
use std::fmt;
use std::os::windows::ffi::OsStringExt;
use windows::Win32::Foundation::{HWND, RECT};

#[doc(no_inline)]
pub use windows::core::{Error, Result};

mod sys;

/// A display on the Windows desktop.
///
/// The rectangles and primary flag are a snapshot. Coordinates are relative to the top left
/// of the primary display and can be negative. Windows may scale them for the calling thread.
/// Select the display again after a configuration change.
#[derive(Clone)]
pub struct Display {
    device: [u16; 32],
    #[cfg(feature = "hdr")]
    monitor_id: usize,
    /// The whole display, including any taskbars.
    pub bounds: RECT,
    /// Area available to applications, excluding the taskbar and other desktop toolbars.
    pub work_area: RECT,
    /// Whether this is the primary monitor.
    pub is_primary: bool,
}

impl fmt::Debug for Display {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Display")
            .field("device_name", &self.device_name())
            .field("bounds", &self.bounds)
            .field("work_area", &self.work_area)
            .field("is_primary", &self.is_primary)
            .finish_non_exhaustive()
    }
}

/// A display mode in physical pixels, independent of the caller's DPI awareness.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Mode {
    /// Horizontal resolution.
    pub width: u32,
    /// Vertical resolution.
    pub height: u32,
    /// Colour depth in bits per pixel.
    pub bits_per_pixel: u32,
    /// Refresh rate in Hz. Windows reports 0 or 1 for the driver default, both returned as `None`.
    pub refresh_hz: Option<u32>,
}

/// Luminance reported by [`Display::hdr`] when Windows is using HDR.
#[cfg(feature = "hdr")]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hdr {
    /// Maximum luminance reported by DXGI, in nits.
    pub peak_nits: f32,
    /// SDR white level in nits, or `None` if Windows couldn't supply it unambiguously.
    pub sdr_white_nits: Option<f32>,
}

fn before_nul(value: &[u16]) -> &[u16] {
    value.split(|&c| c == 0).next().unwrap_or_default()
}

impl Display {
    /// GDI device name, eg. `\\.\DISPLAY1`. Windows can reuse it after a display change.
    #[must_use]
    pub fn device_name(&self) -> OsString {
        OsString::from_wide(before_nul(&self.device))
    }

    /// Look up the graphics adapter driving this display.
    ///
    /// Returns `None` if Windows can't find the adapter or enumerate display devices.
    #[must_use]
    pub fn adapter_description(&self) -> Option<OsString> {
        sys::adapter_description(&self.device)
    }

    /// Read the mode in use now, including changes since the display was selected.
    ///
    /// # Errors
    /// Returns an error if Windows can no longer read this display's settings.
    pub fn current_mode(&self) -> Result<Mode> {
        sys::current_mode(self)
    }

    /// List modes in driver order, including modes with the same width and height.
    ///
    /// Windows uses the same return value for the end of the list and a failed query.
    /// If the display disappears during enumeration the list may be incomplete.
    ///
    /// # Errors
    /// Returns an error if enumeration fails to return a first mode.
    pub fn modes(&self) -> Result<Vec<Mode>> {
        sys::modes(self)
    }

    /// Read the current HDR state. Requires the `hdr` feature.
    ///
    /// Returns `Ok(Some(hdr))` for an HDR10 output and `Ok(None)` when HDR is off. A failure to
    /// read the SDR white level leaves [`Hdr::sdr_white_nits`] unset.
    ///
    /// ```no_run
    /// fn main() -> ecran::Result<()> {
    ///     if let Some(hdr) = ecran::primary()?.hdr()? {
    ///         println!("peak luminance {} nits", hdr.peak_nits);
    ///     }
    ///     Ok(())
    /// }
    /// ```
    ///
    /// # Errors
    /// Returns an error if DXGI can't identify the output or read its colour space.
    #[cfg(feature = "hdr")]
    pub fn hdr(&self) -> Result<Option<Hdr>> {
        sys::hdr::query(self)
    }
}

/// List the monitors on the desktop, including any reported by mirroring drivers.
///
/// # Errors
/// Returns an error if Windows fails to enumerate monitors or read their bounds.
pub fn displays() -> Result<Vec<Display>> {
    sys::displays()
}

/// Select the primary monitor.
///
/// # Errors
/// Returns an error if the primary monitor is unavailable.
pub fn primary() -> Result<Display> {
    sys::primary()
}

/// Select the display containing the largest part of `window`.
///
/// If the window is off screen, Windows chooses the nearest display. For a minimised window
/// it uses the rectangle from before minimisation.
///
/// # Errors
/// Returns an error if Windows cannot resolve a monitor.
pub fn nearest(window: HWND) -> Result<Display> {
    sys::nearest(window)
}

/// Return the smallest rectangle enclosing all displays, including any gaps between them.
///
/// # Errors
/// Returns an error if the desktop is empty or its bounds overflow.
pub fn virtual_bounds() -> Result<RECT> {
    sys::virtual_bounds()
}
