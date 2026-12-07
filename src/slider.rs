//! The reusable horizontal slider: a track, an accent fill and a draggable knob.
//!
//! The pixel maths is pure so it can be tested without a window: [`geometry`] places the track
//! and knob for a value and [`value_at`] is its inverse for a pointer position. [`view`] paints
//! them and [`slider`] wires a drag to a callback, so the same component drives the sound panel
//! today and a brightness control later. It owns no colour: [`slider_colors`] turns the app
//! theme into every token, reusing [`crate::toggle::toggle_colors`]'s neutral and accent ramps.

use rune::{Color, Cursor, Drag, El, Phase, Shadow, el, row};

use crate::toggle;

/// The clickable row's height: a press anywhere on the strip moves the knob, not only on the
/// 6 pt track.
pub const ROW_H: f32 = 28.0;
/// The track: a 6 pt bar with semicircular ends.
pub const TRACK_H: f32 = 6.0;
pub const TRACK_RADIUS: f32 = 3.0;
/// The knob: a 16 pt circle centred on the track.
pub const KNOB_D: f32 = 16.0;
pub const KNOB_RADIUS: f32 = 8.0;
/// The track's hairline and the knob's drop shadow.
pub const BORDER: f32 = 1.0;
pub const KNOB_SHADOW_Y: f32 = 1.0;
pub const KNOB_SHADOW_BLUR: f32 = 3.0;
/// The value range, its step, and the fill's opacity while the control is muted.
pub const MIN: f32 = 0.0;
pub const MAX: f32 = 100.0;
pub const STEP: f32 = 1.0;
pub const MUTED_FILL: f32 = 0.5;

/// Every colour the slider paints with. Only [`slider_colors`] builds one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliderColors {
    pub track_bg_top: Color,
    pub track_bg_bottom: Color,
    pub track_border: Color,
    pub fill_top: Color,
    pub fill_bottom: Color,
    pub knob_top: Color,
    pub knob_bottom: Color,
    pub knob_highlight: Color,
    pub knob_shadow: Color,
    pub hover_overlay: Color,
}

/// The slider's palette from the app's accent: the switch's off track becomes the trough, its on
/// ramp the fill, and its knob the knob. Delegating keeps one authored set of neutrals and one
/// accent ramp, so a custom accent re-themes the slider and only the switch needs new hex.
pub fn slider_colors(dark: bool, accent: Color) -> SliderColors {
    let t = toggle::toggle_colors(dark, accent);
    SliderColors {
        track_bg_top: t.track_off_top,
        track_bg_bottom: t.track_off_bottom,
        track_border: t.track_off_border,
        fill_top: t.track_on_top,
        fill_bottom: t.track_on_bottom,
        knob_top: t.knob_top,
        knob_bottom: t.knob_bottom,
        knob_highlight: t.knob_highlight,
        knob_shadow: t.knob_shadow,
        hover_overlay: t.hover_overlay,
    }
}

/// The boxes the view draws, in points from the row's top-left, plus the fill's width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    pub track: [f32; 4],
    /// The fill runs from the track's left edge to the knob's centre.
    pub fill_w: f32,
    pub knob: [f32; 4],
    pub track_radius: f32,
    pub knob_radius: f32,
}

/// The geometry for one value in a row `width` wide. The value is clamped first, so the knob
/// never leaves the track; its centre travels the track minus one knob, keeping the circle fully
/// inside at both ends.
///
/// The view lays the same boxes out with flex growth, which needs no measured width; this keeps
/// the arithmetic testable and is the contract a future caller can size against.
#[allow(dead_code)]
pub fn geometry(value: f32, width: f32) -> Geometry {
    let value = clamp(value);
    let knob_x = (value - MIN) / (MAX - MIN) * (width - KNOB_D).max(0.0);
    let knob_cx = knob_x + KNOB_D / 2.0;
    Geometry {
        track: [0.0, (ROW_H - TRACK_H) / 2.0, width, TRACK_H],
        fill_w: knob_cx,
        knob: [knob_x, (ROW_H - KNOB_D) / 2.0, KNOB_D, KNOB_D],
        track_radius: TRACK_RADIUS,
        knob_radius: KNOB_RADIUS,
    }
}

/// The value a pointer at `x` selects in a row `width` wide: the inverse of [`geometry`], clamped
/// to the range and snapped to [`STEP`], so a drag can continue off the row without escaping it.
pub fn value_at(x: f32, width: f32) -> f32 {
    let travel = (width - KNOB_D).max(f32::EPSILON);
    let value = MIN + (x - KNOB_D / 2.0) / travel * (MAX - MIN);
    snap(clamp(value))
}

fn clamp(value: f32) -> f32 {
    if value.is_nan() {
        MIN
    } else {
        value.clamp(MIN, MAX)
    }
}

fn snap(value: f32) -> f32 {
    (value / STEP).round() * STEP
}

/// The slider: the trough, the accent fill up to the knob, and the knob itself. `muted` dims the
/// fill without hiding it, so the value still reads. The row is a hover group, so the knob (and
/// the wash over the trough) brightens while the pointer is on it.
pub fn view(value: f32, colors: &SliderColors, muted: bool) -> El {
    let value = clamp(value);
    let fill_top = if muted {
        colors.fill_top.alpha(MUTED_FILL)
    } else {
        colors.fill_top
    };
    let fill_bottom = if muted {
        colors.fill_bottom.alpha(MUTED_FILL)
    } else {
        colors.fill_bottom
    };
    let track_y = (ROW_H - TRACK_H) / 2.0;

    row()
        .key("slider")
        .h(ROW_H)
        .grow(1.0)
        .items_center()
        .hover_group_pointer()
        // The trough, under everything, with its hairline.
        .child(
            el()
                .absolute(0.0, track_y)
                .w_full()
                .h(TRACK_H)
                .radius(TRACK_RADIUS)
                .gradient(colors.track_bg_top, colors.track_bg_bottom)
                .border(BORDER, colors.track_border),
        )
        // The hover wash tints the trough without replacing its gradient.
        .child(
            el()
                .absolute(0.0, track_y)
                .w_full()
                .h(TRACK_H)
                .radius(TRACK_RADIUS)
                .fill(colors.hover_overlay)
                .group_opacity(0.0, 1.0),
        )
        // The fill grows with the value; the knob then sits at its right edge, so its centre is
        // the fill's end. The remainder absorbs the rest.
        .child(
            el()
                .h(TRACK_H)
                .grow(value - MIN)
                .radius(TRACK_RADIUS)
                .gradient(fill_top, fill_bottom),
        )
        .child(knob(colors))
        .child(el().grow(MAX - value))
}

/// The knob: its vertical gradient, the drop shadow that lifts it, the top light, and a hover
/// overlay so it brightens with the row's hover group.
fn knob(colors: &SliderColors) -> El {
    el()
        .w(KNOB_D)
        .h(KNOB_D)
        .radius(KNOB_RADIUS)
        .gradient(colors.knob_top, colors.knob_bottom)
        .box_shadow(Shadow {
            x: 0.0,
            y: KNOB_SHADOW_Y,
            blur: KNOB_SHADOW_BLUR,
            spread: 0.0,
            color: colors.knob_shadow,
            inset: false,
        })
        .box_shadow(Shadow {
            x: 0.0,
            y: 1.0,
            blur: 0.0,
            spread: 0.0,
            color: colors.knob_highlight,
            inset: true,
        })
        .child(
            el()
                .absolute(0.0, 0.0)
                .w(KNOB_D)
                .h(KNOB_D)
                .radius(KNOB_RADIUS)
                .fill(colors.hover_overlay)
                .group_opacity(0.0, 1.0),
        )
}

/// The slider with a drag wired to `on_change`: a press jumps to the pointer, a drag follows it
/// continuously (and keeps following off the row, since the gesture is captured), and the value
/// is clamped and stepped through [`value_at`].
pub fn slider<S: 'static>(
    value: f32,
    colors: &SliderColors,
    muted: bool,
    on_change: impl Fn(&mut S, f32) + 'static,
) -> El {
    view(value, colors, muted)
        .hit()
        .cursor(Cursor::Pointer)
        .role("slider")
        .on_drag(move |state: &mut S, d: &mut Drag, _tx| match d.phase {
            Phase::Up => {}
            _ => on_change(state, value_at(d.x, d.w)),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A six-digit token, decoded to the linear sRGB that [`Color`] stores.
    fn ink(hex: &str) -> Color {
        rune::color::hex(hex).expect("a six-digit colour literal")
    }

    const W: f32 = 216.0;

    #[test]
    fn the_knob_stays_inside_the_track_at_both_ends() {
        for value in [0.0, 65.0, 100.0] {
            let g = geometry(value, W);
            assert!(g.knob[0] >= g.track[0], "value {value}");
            assert!(
                g.knob[0] + g.knob[2] <= g.track[0] + g.track[2],
                "value {value}"
            );
        }
    }

    #[test]
    fn the_knob_centre_matches_the_formula_at_0_65_100() {
        for value in [0.0_f32, 65.0, 100.0] {
            let g = geometry(value, W);
            let expected = value / 100.0 * (W - KNOB_D) + KNOB_D / 2.0;
            let centre = g.knob[0] + g.knob[2] / 2.0;
            assert!((centre - expected).abs() < 1e-4, "value {value}");
        }
    }

    #[test]
    fn the_fill_ends_at_the_knob_centre() {
        for value in [0.0_f32, 65.0, 100.0] {
            let g = geometry(value, W);
            let centre = g.knob[0] + g.knob[2] / 2.0;
            assert!((g.fill_w - centre).abs() < 1e-4, "value {value}");
        }
    }

    #[test]
    fn the_knob_is_a_sixteen_circle_centred_on_the_track() {
        let g = geometry(50.0, W);
        assert_eq!(g.knob[2], KNOB_D);
        assert_eq!(g.knob[3], KNOB_D);
        assert_eq!(g.knob_radius, KNOB_RADIUS);
        let track_centre = g.track[1] + g.track[3] / 2.0;
        let knob_centre = g.knob[1] + g.knob[3] / 2.0;
        assert!((track_centre - knob_centre).abs() < 1e-6);
    }

    #[test]
    fn the_value_is_clamped_and_stepped() {
        // A press left of the track, right of it, and exactly on a knob edge.
        assert_eq!(value_at(-500.0, W), MIN);
        assert_eq!(value_at(5_000.0, W), MAX);
        for x in [-1000.0_f32, -1.0, 0.0, 1.0, 7.5, 108.0, 215.0, 216.0, 900.0] {
            let v = value_at(x, W);
            assert!((MIN..=MAX).contains(&v), "x {x} -> {v}");
            assert_eq!(v, v.round(), "the step is one point");
        }
    }

    #[test]
    fn the_value_mapping_inverts_the_geometry() {
        for value in [0.0_f32, 25.0, 65.0, 100.0] {
            let centre = geometry(value, W).knob[0] + KNOB_D / 2.0;
            assert_eq!(value_at(centre, W), value);
        }
    }

    #[test]
    fn a_snap_keeps_the_range_for_non_finite_input() {
        assert_eq!(value_at(f32::NAN, W), MIN);
        assert_eq!(value_at(f32::INFINITY, W), MAX);
    }

    #[test]
    fn both_modes_return_every_token() {
        let accent = ink("#4392f7");
        let dark = slider_colors(true, accent);
        let light = slider_colors(false, accent);
        for colors in [dark, light] {
            assert_eq!(colors.fill_top, accent);
            assert_ne!(colors.fill_bottom, colors.fill_top);
            assert_ne!(colors.track_bg_top, colors.track_bg_bottom);
            assert_ne!(colors.knob_top, colors.knob_bottom);
            assert_ne!(colors.knob_shadow, Color::TRANSPARENT);
            assert_ne!(colors.knob_highlight, Color::TRANSPARENT);
            assert_ne!(colors.hover_overlay, Color::TRANSPARENT);
        }
        // The trough and the knob differ between the modes; the accent ramp does not.
        assert_ne!(dark.track_bg_top, light.track_bg_top);
        assert_ne!(dark.knob_top, light.knob_top);
        assert_eq!(dark.fill_bottom, light.fill_bottom);
    }

    #[test]
    fn the_palette_reuses_the_switchs_own_tokens() {
        // Every token comes from `toggle_colors`, so the slider authors no colour of its own.
        let accent = ink("#e8891a");
        for dark in [false, true] {
            let t = toggle::toggle_colors(dark, accent);
            let s = slider_colors(dark, accent);
            assert_eq!(s.track_bg_top, t.track_off_top);
            assert_eq!(s.track_bg_bottom, t.track_off_bottom);
            assert_eq!(s.track_border, t.track_off_border);
            assert_eq!(s.fill_top, t.track_on_top);
            assert_eq!(s.fill_bottom, t.track_on_bottom);
            assert_eq!(s.knob_top, t.knob_top);
            assert_eq!(s.knob_bottom, t.knob_bottom);
            assert_eq!(s.knob_highlight, t.knob_highlight);
            assert_eq!(s.knob_shadow, t.knob_shadow);
            assert_eq!(s.hover_overlay, t.hover_overlay);
        }
    }
}
