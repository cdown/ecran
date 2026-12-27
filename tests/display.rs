//! Compare independent queries of the live desktop.

#[test]
fn display_is_send_and_sync() {
    fn check<T: Send + Sync>() {}
    check::<ecran::Display>();
}

#[test]
#[expect(unsafe_code, reason = "borrow a real window for MonitorFromWindow")]
fn nearest_to_desktop_window_is_enumerated() -> ecran::Result<()> {
    // SAFETY: The desktop owns the window and we only use the handle for a query.
    let window = unsafe { windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow() };
    let nearest = ecran::nearest(window)?;
    assert!(
        ecran::displays()?
            .iter()
            .any(|d| d.device_name() == nearest.device_name()),
        "no display named {:?}",
        nearest.device_name()
    );
    Ok(())
}

#[test]
fn primary_display_bounds_and_work_area() -> ecran::Result<()> {
    let display = ecran::primary()?;
    let monitors = ecran::displays()?;
    assert!(
        monitors
            .iter()
            .any(|d| d.is_primary && d.device_name() == display.device_name()),
        "no primary display named {:?}",
        display.device_name()
    );
    let desktop = ecran::virtual_bounds()?;
    let bounds = display.bounds;
    let work = display.work_area;
    assert!(desktop.left <= bounds.left && desktop.top <= bounds.top);
    assert!(desktop.right >= bounds.right && desktop.bottom >= bounds.bottom);
    assert!(
        work.left >= bounds.left
            && work.top >= bounds.top
            && work.right <= bounds.right
            && work.bottom <= bounds.bottom,
        "work area {work:?} extends outside {bounds:?}"
    );
    assert!(!display.device_name().is_empty());
    if let Some(adapter) = display.adapter_description() {
        assert!(!adapter.is_empty());
    }
    Ok(())
}

#[test]
fn primary_display_modes() -> ecran::Result<()> {
    let display = ecran::primary()?;
    let current = display.current_mode()?;
    assert!(current.width > 0 && current.height > 0);
    let modes = display.modes()?;
    assert!(
        !modes.is_empty(),
        "no modes for {:?}",
        display.device_name()
    );
    for mode in modes {
        assert!(mode.width > 0 && mode.height > 0, "empty mode {mode:?}");
        assert!(
            mode.refresh_hz.is_none_or(|hz| hz > 1),
            "invalid refresh rate in {mode:?}"
        );
    }
    Ok(())
}

#[cfg(feature = "hdr")]
#[test]
fn primary_display_luminance_when_available() -> ecran::Result<()> {
    if let Ok(Some(hdr)) = ecran::primary()?.hdr() {
        assert!(hdr.peak_nits >= 0.0);
        assert!(hdr.sdr_white_nits.is_none_or(f32::is_finite));
    }
    Ok(())
}
