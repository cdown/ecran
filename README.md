# ecran

ecran is a small Rust library for querying displays and display modes on
Windows 10 and later.

If you're writing a game launcher, for example, you can populate the list
of resolutions and refresh rates for a particular monitor.

Features

- Finding the primary display or the display nearest a window
- Monitor bounds, work areas and the bounds of the virtual desktop
- GDI device names and graphics adapter descriptions
- Resolutions, refresh rates and colour depths
- HDR state, peak luminance and SDR white levels

## Example

Here's how to list the refresh rates available on the primary display at
its current resolution and colour depth.

```rust
use std::collections::BTreeSet;

fn main() -> ecran::Result<()> {
    let display = ecran::primary()?;
    let current = display.current_mode()?;
    let rates: BTreeSet<_> = display
        .modes()?
        .into_iter()
        .filter(|mode| {
            mode.width == current.width
                && mode.height == current.height
                && mode.bits_per_pixel == current.bits_per_pixel
        })
        .filter_map(|mode| mode.refresh_hz)
        .collect();

    for hz in rates {
        println!("{hz} Hz");
    }
    Ok(())
}
```

Windows can list the same refresh rate several times, which you might find
surprising :-) It can also leave the choice up to the driver, in which case
`refresh_hz` is `None`.

You can also use `ecran::nearest(hwnd)?` for a particular window, or
`ecran::displays()?` for all displays.

## HDR

If you also want to know whether Windows has HDR enabled on a particular
display, enable the `hdr` feature in `Cargo.toml`.

```toml
[dependencies]
ecran = { version = "0.1", features = ["hdr"] }
```

`display.hdr()` returns `Ok(None)` if HDR is off and an error if Windows
can't tell us. If HDR is on, you get the peak luminance and, when
available, the SDR white level in nits.

The other display queries work without DXGI.
