//! The dock's temporary colours.
//!
//! TODO(shared-theme): `omn-bar` is a binary crate, so the dock cannot import its `theme`
//! module. These literals stand in for it and are the one thing to replace when the palette
//! becomes shared. They are written in OKLCH so they read like the bar's own colours.

use rune::{Color, oklcha};

/// The pill's fill: dark and slightly translucent normally, or white 18 % for the opt-in glass
/// (`OMN_DOCK_GLASS=1` / `OMN_DOCK_BLUR=1`). Step 2 has no theme handling.
pub(crate) fn pill(glass: bool) -> Color {
    if glass {
        oklcha(1.0, 0.0, 0.0, 0.18)
    } else {
        oklcha(0.20, 0.012, 265.0, 0.86)
    }
}

/// The pill's hairline: white 30 % over glass, a point lighter than the dark fill otherwise.
pub(crate) fn border(glass: bool) -> Color {
    if glass {
        oklcha(1.0, 0.0, 0.0, 0.30)
    } else {
        oklcha(0.32, 0.014, 265.0, 0.72)
    }
}

/// One muted tint per placeholder icon, so the row reads as five distinct squares.
pub(crate) fn item(i: usize) -> Color {
    const HUES: [f32; 5] = [265.0, 210.0, 160.0, 25.0, 330.0];
    oklcha(0.70, 0.09, HUES[i % HUES.len()], 0.95)
}

/// The index inside a placeholder: near-white, legible on every tint above.
pub(crate) fn label() -> Color {
    oklcha(0.96, 0.004, 265.0, 0.92)
}

/// The fixed opaque backdrop the headless scene paints behind the transparent headroom, so the
/// PNG can be read and hashed without a wallpaper behind it. The live dock never draws it.
pub(crate) fn snapshot_backdrop() -> Color {
    oklcha(0.16, 0.02, 265.0, 1.0)
}
