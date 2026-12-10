//! The wheel's semantic palette: the only place a colour literal may live.

use rune::Color;

/// The value turns amber here (71 through 90) and red above it.
pub const WHEEL_WARN_AT: i32 = 71;
pub const WHEEL_CRITICAL_AT: i32 = 91;

/// Every colour a wheel paints with. Only [`wheel_colors`] builds one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelColors {
    /// The vignette at the top and bottom edge, and its slightly lighter middle.
    pub wheel_bg_edge: Color,
    pub wheel_bg_center: Color,
    /// The vertical rules at the left and right edges.
    pub wheel_edge: Color,
    /// The neighbours' ink, and the central value below the warning threshold.
    pub text_normal: Color,
    pub text_warn: Color,
    pub text_critical: Color,
    /// The `CPU` and `RAM` labels.
    pub label: Color,
}

/// The wheel's semantic palette. The two modes are authored here, like [`crate::ui::toggle`]'s
/// switch: the view never names a colour of its own.
pub fn wheel_colors(dark: bool) -> WheelColors {
    if dark {
        WheelColors {
            wheel_bg_edge: ink("#04070b"),
            wheel_bg_center: ink("#0e1620"),
            wheel_edge: ink("#5a5a48"),
            text_normal: ink("#e8edf5"),
            text_warn: ink("#f0b45a"),
            text_critical: ink("#f06a5a"),
            label: ink("#8b98a6"),
        }
    } else {
        WheelColors {
            wheel_bg_edge: ink("#dfe2e6"),
            wheel_bg_center: ink("#f4f6f8"),
            wheel_edge: ink("#b9b19b"),
            text_normal: ink("#1f2933"),
            text_warn: ink("#a15c00"),
            text_critical: ink("#b3342a"),
            label: ink("#5c6672"),
        }
    }
}

/// A six-digit token, decoded to the linear sRGB that [`Color`] stores. A malformed literal can
/// only come from this file, and the token tests compare every one, so the fallback is never
/// reached in practice.
fn ink(hex: &str) -> Color {
    rune::color::hex(hex).unwrap_or(Color::TRANSPARENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_themes_fill_every_token() {
        let dark = wheel_colors(true);
        let light = wheel_colors(false);
        assert_eq!(dark.wheel_bg_edge, ink("#04070b"));
        assert_eq!(dark.wheel_bg_center, ink("#0e1620"));
        assert_eq!(dark.wheel_edge, ink("#5a5a48"));
        assert_eq!(dark.text_normal, ink("#e8edf5"));
        assert_eq!(dark.text_warn, ink("#f0b45a"));
        assert_eq!(dark.text_critical, ink("#f06a5a"));
        assert_eq!(dark.label, ink("#8b98a6"));
        assert_eq!(light.wheel_bg_edge, ink("#dfe2e6"));
        assert_eq!(light.wheel_bg_center, ink("#f4f6f8"));
        assert_eq!(light.wheel_edge, ink("#b9b19b"));
        assert_eq!(light.text_normal, ink("#1f2933"));
        assert_eq!(light.text_warn, ink("#a15c00"));
        assert_eq!(light.text_critical, ink("#b3342a"));
        assert_eq!(light.label, ink("#5c6672"));
        assert_ne!(dark.text_normal, light.text_normal);
    }

    #[test]
    fn every_colour_literal_lives_in_the_palette() {
        // The view must ask the palette for each colour. Every six-digit literal in this file is
        // inside `wheel_colors`, so a stray hex in the view would fail here.
        let source = include_str!("colors.rs");
        let code = source
            .split("#[cfg(test)]")
            .next()
            .expect("the file has a test module");
        let palette_start = code
            .find("pub fn wheel_colors")
            .expect("the palette builder");
        let palette_end = code
            .find("/// A six-digit token")
            .expect("the helper after the palette");
        for (offset, _) in code.match_indices("ink(\"#") {
            assert!(
                offset > palette_start && offset < palette_end,
                "a colour literal sits outside wheel_colors"
            );
        }
        assert!(palette_start < palette_end);
        assert!(
            !include_str!("view.rs").contains("ink(\"#"),
            "the view must ask the palette for every colour"
        );
    }
}
