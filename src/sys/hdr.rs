use crate::{Display, Hdr, before_nul};
use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_PATH_SOURCE_INFO, DISPLAYCONFIG_PATH_TARGET_INFO, DISPLAYCONFIG_SDR_WHITE_LEVEL,
    DISPLAYCONFIG_SOURCE_DEVICE_NAME, DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes,
    QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, DXGI_ERROR_NOT_FOUND, DXGI_OUTPUT_DESC1,
    IDXGIFactory1, IDXGIOutput6,
};
use windows::core::{Error, Interface, Result};

pub(crate) fn query(display: &Display) -> Result<Option<Hdr>> {
    state(output(display), sdr_white_nits)
}

fn output(display: &Display) -> Result<DXGI_OUTPUT_DESC1> {
    // An existing factory does not notice HDR being toggled.
    // SAFETY: The flags contain no pointers. windows-rs owns the new factory.
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)) }?;
    for adapter_index in 0.. {
        // SAFETY: The factory stays live and the index is passed by value.
        let adapter = unsafe { factory.EnumAdapters1(adapter_index) }?;
        for output_index in 0.. {
            // SAFETY: The adapter stays live throughout enumeration.
            let output = match unsafe { adapter.EnumOutputs(output_index) } {
                Ok(output) => output,
                Err(err) if err.code() == DXGI_ERROR_NOT_FOUND => break,
                Err(err) => return Err(err),
            };
            // SAFETY: The output is live and windows-rs supplies the result buffer.
            let desc = unsafe { output.GetDesc() }?;
            if desc.Monitor.0.addr() == display.monitor_id
                && before_nul(&desc.DeviceName) == before_nul(&display.device)
            {
                let output = output.cast::<IDXGIOutput6>()?;
                // SAFETY: The cast returned a live interface. The result is owned.
                return unsafe { output.GetDesc1() };
            }
        }
    }
    Err(Error::from_hresult(DXGI_ERROR_NOT_FOUND))
}

fn state(
    description: Result<DXGI_OUTPUT_DESC1>,
    white: impl FnOnce(&[u16]) -> Option<f32>,
) -> Result<Option<Hdr>> {
    let desc = description?;
    if desc.ColorSpace != DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020 {
        return Ok(None);
    }
    Ok(Some(Hdr {
        peak_nits: desc.MaxLuminance,
        sdr_white_nits: white(before_nul(&desc.DeviceName)),
    }))
}

fn active_paths() -> Result<Vec<DISPLAYCONFIG_PATH_INFO>> {
    let mut nr_paths = 0;
    let mut nr_modes = 0;
    // SAFETY: Both counts are separate, writable locals.
    unsafe {
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &raw mut nr_paths, &raw mut nr_modes)
    }
    .ok()?;
    let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); nr_paths as usize];
    let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nr_modes as usize];
    // SAFETY: Each count is the length of the corresponding array. Windows reports
    // insufficient space if the configuration has grown since GetDisplayConfigBufferSizes.
    unsafe {
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &raw mut nr_paths,
            paths.as_mut_ptr(),
            &raw mut nr_modes,
            modes.as_mut_ptr(),
            None,
        )
    }
    .ok()?;
    paths.truncate(nr_paths as usize);
    Ok(paths)
}

fn source_name(
    source: &DISPLAYCONFIG_PATH_SOURCE_INFO,
) -> Option<DISPLAYCONFIG_SOURCE_DEVICE_NAME> {
    let mut name = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
            size: u32::try_from(size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>()).ok()?,
            adapterId: source.adapterId,
            id: source.id,
        },
        ..Default::default()
    };
    // SAFETY: The header is the first field. Its type and size identify the full output buffer.
    (unsafe { DisplayConfigGetDeviceInfo((&raw mut name).cast()) } == 0).then_some(name)
}

fn unique_target(
    paths: &[DISPLAYCONFIG_PATH_INFO],
    matches: impl Fn(&DISPLAYCONFIG_PATH_SOURCE_INFO) -> Option<bool>,
) -> Option<DISPLAYCONFIG_PATH_TARGET_INFO> {
    let mut target = None;
    for path in paths {
        // A cloned display has more than one target. An unreadable source could be a clone too.
        if !matches(&path.sourceInfo)? {
            continue;
        }
        if target.is_some() {
            return None;
        }
        target = Some(path.targetInfo);
    }
    target
}

fn sdr_white_nits(device_name: &[u16]) -> Option<f32> {
    let paths = active_paths().ok()?;
    let target = unique_target(&paths, |source| {
        Some(before_nul(&source_name(source)?.viewGdiDeviceName) == device_name)
    })?;
    let mut white_level = DISPLAYCONFIG_SDR_WHITE_LEVEL {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
            size: u32::try_from(size_of::<DISPLAYCONFIG_SDR_WHITE_LEVEL>()).ok()?,
            adapterId: target.adapterId,
            id: target.id,
        },
        ..Default::default()
    };
    // SAFETY: The header is the first field and specifies the full size of white_level.
    if unsafe { DisplayConfigGetDeviceInfo((&raw mut white_level).cast()) } != 0 {
        return None;
    }
    Some(nits(white_level.SDRWhiteLevel))
}

fn nits(level: u32) -> f32 {
    // Windows reports thousandths of 80 nits.
    #[expect(
        clippy::cast_precision_loss,
        reason = "report luminance at the same precision as DXGI"
    )]
    let value = level as f32;
    value / 1000.0 * 80.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sdr_white_requires_one_matching_target() {
        let mut paths = [DISPLAYCONFIG_PATH_INFO::default(); 2];
        paths[0].targetInfo.id = 11;
        paths[1].sourceInfo.id = 1;
        paths[1].targetInfo.id = 42;
        let target = unique_target(&paths, |source| Some(source.id == 1)).unwrap();
        assert_eq!(target.id, 42);
        assert!(unique_target(&paths, |_| Some(false)).is_none());
        assert!(unique_target(&paths, |_| Some(true)).is_none());
        assert!(unique_target(&paths, |source| (source.id == 0).then_some(true)).is_none());
    }

    #[test]
    fn distinguish_missing_output_from_disabled_hdr() {
        let missing = state(Err(Error::from_hresult(DXGI_ERROR_NOT_FOUND)), |_| {
            panic!("queried SDR white for a missing output")
        });
        assert_eq!(missing.unwrap_err().code(), DXGI_ERROR_NOT_FOUND);
        let disabled = state(Ok(DXGI_OUTPUT_DESC1::default()), |_| {
            panic!("queried SDR white with HDR disabled")
        });
        assert_eq!(disabled.unwrap(), None);
    }

    #[test]
    fn hdr_luminance_with_and_without_sdr_white() {
        let output = DXGI_OUTPUT_DESC1 {
            ColorSpace: DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020,
            MaxLuminance: 800.0,
            ..Default::default()
        };
        assert_eq!(
            state(Ok(output), |_| None).unwrap(),
            Some(Hdr {
                peak_nits: 800.0,
                sdr_white_nits: None
            })
        );
        assert_eq!(
            state(Ok(output), |_| Some(nits(2500)))
                .unwrap()
                .unwrap()
                .sdr_white_nits,
            Some(200.0)
        );
    }
}
