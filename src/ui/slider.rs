//! The reusable horizontal slider: a thick pill, an accent fill and a knob inside it.
//!
//! The pixel maths is pure so it can be tested without a window: [`geometry`] places the pill,
//! the fill and the knob for a value and a width, and [`value_at`] is its inverse for a pointer
//! position. [`view`] paints them and [`slider`] wires a drag to a callback, so the same component
//! drives the sound panel today and a brightness control later. It owns no colour:
//! [`slider_colors`] turns the app theme into every token, reusing [`crate::ui::toggle::toggle_colors`]
//! so the track, the fill, the "calado" and the knob are the switch's own ramps.

use rune::{Color, Cursor, Drag, El, Phase, Shadow, el, row};

use crate::ui::toggle;

/// The clickable row's height: a press anywhere on the strip moves the knob, not only on the
/// 18 pt pill.
pub const ROW_H: f32 = 28.0;
/// The track: an 18 pt pill with semicircular ends, centred vertically in the row.
pub const TRACK_H: f32 = 18.0;
pub const TRACK_RADIUS: f32 = 9.0;
/// The knob: a 14 pt circle that travels inside the pill with two points of air all round.
pub const KNOB_D: f32 = 14.0;
pub const KNOB_RADIUS: f32 = 7.0;
pub const KNOB_MARGIN: f32 = 2.0;
/// The track's hairline, its inset "calado", and the knob's drop shadow.
pub const BORDER: f32 = 1.0;
pub const TRACK_INSET_Y: f32 = 1.0;
pub const TRACK_INSET_BLUR: f32 = 2.0;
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
    pub track_inset_shadow: Color,
    pub fill_top: Color,
    pub fill_bottom: Color,
    pub fill_border: Color,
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
        track_inset_shadow: t.track_inset_shadow,
        fill_top: t.track_on_top,
        fill_bottom: t.track_on_bottom,
        fill_border: t.track_on_border,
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
    /// The fill runs from the track's left edge to the knob's centre; zero at 0%, so no accent
    /// dot is left behind the knob.
    pub fill_w: f32,
    pub knob: [f32; 4],
    pub track_radius: f32,
    pub knob_radius: f32,
}

/// The geometry for one value in a row `width` wide. The value is clamped first; the knob keeps
/// its margin from each end, so its centre travels the pill minus the margins and one knob and
/// the circle never touches the track's edge.
pub fn geometry(value: f32, width: f32) -> Geometry {
    let value = clamp(value);
    let track_y = (ROW_H - TRACK_H) / 2.0;
    let travel = (width - 2.0 * KNOB_MARGIN - KNOB_D).max(0.0);
    let knob_x = KNOB_MARGIN + fraction(value) * travel;
    let centre = knob_x + KNOB_D / 2.0;
    Geometry {
        track: [0.0, track_y, width, TRACK_H],
        fill_w: if value > MIN { centre } else { 0.0 },
        knob: [knob_x, track_y + KNOB_MARGIN, KNOB_D, KNOB_D],
        track_radius: TRACK_RADIUS,
        knob_radius: KNOB_RADIUS,
    }
}

/// The value a pointer at `x` selects in a row `width` wide: the inverse of [`geometry`], clamped
/// to the range and snapped to [`STEP`], so a drag can continue off the row without escaping it.
pub fn value_at(x: f32, width: f32) -> f32 {
    let travel = (width - 2.0 * KNOB_MARGIN - KNOB_D).max(f32::EPSILON);
    let value = MIN + (x - KNOB_MARGIN - KNOB_D / 2.0) / travel * (MAX - MIN);
    snap(clamp(value))
}

fn fraction(value: f32) -> f32 {
    (value - MIN) / (MAX - MIN)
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

/// The slider: the pill with its hairline and "calado", the accent fill up to the knob, the hover
/// wash and the knob. `muted` dims the fill (and its border) without hiding it, so the value still
/// reads. The row is the hover group, so the wash brightens the whole 28 pt strip. `key` names
/// the element, since one card can hold more than one slider.
pub fn view(key: &'static str, value: f32, width: f32, colors: &SliderColors, muted: bool) -> El {
    let g = geometry(value, width);    let (fill_top, fill_bottom, fill_border) = if muted {
        (
            colors.fill_top.alpha(MUTED_FILL),
            colors.fill_bottom.alpha(MUTED_FILL),
            colors.fill_border.alpha(MUTED_FILL),
        )
    } else {
        (colors.fill_top, colors.fill_bottom, colors.fill_border)
    };

    let mut track = el()
        .absolute(g.track[0], g.track[1])
        .w(g.track[2])
        .h(g.track[3])
        .radius(g.track_radius)
        .gradient(colors.track_bg_top, colors.track_bg_bottom)
        .border(BORDER, colors.track_border)
        // The "calado": an inset shadow shifted down draws a soft dark band along the top edge.
        .box_shadow(Shadow {
            x: 0.0,
            y: TRACK_INSET_Y,
            blur: TRACK_INSET_BLUR,
            spread: 0.0,
            color: colors.track_inset_shadow,
            inset: true,
        })
        // Every child is clipped to the pill, so the fill's left end is the track's own cap.
        .clip_rounded(g.track_radius);
    if g.fill_w > 0.0 {
        track = track.child(
            el()
                .absolute(0.0, 0.0)
                .w(g.fill_w)
                .h(g.track[3])
                .radius(g.track_radius)
                .gradient(fill_top, fill_bottom)
                .border(BORDER, fill_border),
        );
    }
    let track = track
        .child(
            // The hover wash is its own layer so it tints the gradient instead of replacing it.
            el()
                .absolute(0.0, 0.0)
                .w(g.track[2])
                .h(g.track[3])
                .radius(g.track_radius)
                .fill(colors.hover_overlay)
                .group_opacity(0.0, 1.0),
        )
        .child(knob(
            colors,
            g.knob[0] - g.track[0],
            g.knob[1] - g.track[1],
        ));

    row()
        .key(key)
        .w(width)
        .h(ROW_H)
        .hover_group_pointer()
        .child(track)
}

/// The knob: its vertical gradient, the drop shadow that lifts it, and the top light. An inset
/// shadow shifted down one point paints the crescent along the top half of the circle.
fn knob(colors: &SliderColors, x: f32, y: f32) -> El {
    el()
        .absolute(x, y)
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
}

/// The value a drag phase selects: a press and a drag move the knob, the release only reports the
/// gesture ending so the panel can send the final value it already holds.
pub fn dragged(phase: Phase, x: f32, width: f32) -> Option<f32> {
    match phase {
        Phase::Up => None,
        Phase::Down | Phase::Move => Some(value_at(x, width)),
    }
}

/// The slider with a drag wired to `on_change`: a press jumps to the pointer, a drag follows it
/// continuously (and keeps following off the row, since the gesture is captured), and the value
/// is clamped and stepped through [`value_at`]. `width` is the row's exact width, which places
/// the knob by [`geometry`]. `on_phase` hears every phase, so the panel can tell a drag that is
/// still moving from a release that has to send its final value and re-read the server.
pub fn slider<S: 'static>(
    key: &'static str,
    value: f32,
    width: f32,
    colors: &SliderColors,
    muted: bool,
    on_change: impl Fn(&mut S, f32) + 'static,
    on_phase: impl Fn(&mut S, Phase) + 'static,
) -> El {
    view(key, value, width, colors, muted)
        .hit()
        .cursor(Cursor::Pointer)
        .role("slider")
        .on_drag(move |state: &mut S, d: &mut Drag, _tx| {
            if let Some(value) = dragged(d.phase, d.x, d.w) {
                on_change(state, value);
            }
            on_phase(state, d.phase);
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
    fn a_release_reports_no_new_value_and_a_drag_does() {
        assert_eq!(dragged(Phase::Up, 100.0, W), None, "the release keeps the last value");
        assert_eq!(
            dragged(Phase::Down, 100.0, W),
            Some(value_at(100.0, W)),
            "a press jumps to the pointer"
        );
        assert_eq!(
            dragged(Phase::Move, 100.0, W),
            Some(value_at(100.0, W)),
            "a drag follows it"
        );
    }

    #[test]
    fn the_row_is_twenty_eight_and_the_track_is_an_eighteen_high_pill() {
        let g = geometry(50.0, W);
        assert_eq!(ROW_H, 28.0);
        assert_eq!(g.track[3], 18.0, "the trough is a pill");
        assert_eq!(g.track_radius, 9.0, "its ends are semicircles");
        assert_eq!(g.track[1], 5.0, "the pill is centred in the row");
        assert_eq!(ROW_H - (g.track[1] + g.track[3]), 5.0);
        assert_eq!(g.track[0], 0.0);
        assert_eq!(g.track[2], W);
    }

    #[test]
    fn the_knob_is_a_fourteen_circle_two_points_inside_the_pill() {
        let g = geometry(50.0, W);
        assert_eq!((g.knob[2], g.knob[3]), (14.0, 14.0));
        assert_eq!(g.knob_radius, 7.0);
        assert_eq!(g.knob[1] - g.track[1], 2.0, "two points of air above");
        assert_eq!(
            g.track[1] + g.track[3] - (g.knob[1] + g.knob[3]),
            2.0,
            "and below"
        );
    }

    #[test]
    fn the_knob_keeps_two_points_from_each_end() {
        let at0 = geometry(0.0, W);
        assert_eq!(at0.knob[0] - at0.track[0], 2.0);
        let at100 = geometry(100.0, W);
        assert_eq!(
            at100.track[0] + at100.track[2] - (at100.knob[0] + at100.knob[2]),
            2.0
        );
        for value in [0.0, 18.0, 65.0, 100.0] {
            let g = geometry(value, W);
            assert!(g.knob[0] >= g.track[0], "value {value}");
            assert!(
                g.knob[0] + g.knob[2] <= g.track[0] + g.track[2],
                "value {value}"
            );
            assert!(g.knob[1] >= g.track[1], "value {value}");
            assert!(
                g.knob[1] + g.knob[3] <= g.track[1] + g.track[3],
                "value {value}"
            );
        }
    }

    #[test]
    fn the_knob_centre_matches_the_formula_at_0_18_65_100() {
        for value in [0.0_f32, 18.0, 65.0, 100.0] {
            let g = geometry(value, W);
            let expected = 2.0 + value / 100.0 * (W - 4.0 - 14.0) + 7.0;
            let centre = g.knob[0] + g.knob[2] / 2.0;
            assert!((centre - expected).abs() < 1e-4, "value {value}");
        }
    }

    #[test]
    fn the_fill_runs_from_the_left_edge_to_the_knob_centre() {
        for value in [18.0_f32, 65.0, 100.0] {
            let g = geometry(value, W);
            let expected = g.knob[0] + 7.0 - g.track[0];
            assert!((g.fill_w - expected).abs() < 1e-4, "value {value}");
        }
    }

    #[test]
    fn a_zero_value_draws_no_fill() {
        assert_eq!(geometry(0.0, W).fill_w, 0.0);
        assert_eq!(geometry(-3.0, W).fill_w, 0.0);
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
        for value in [0.0_f32, 18.0, 65.0, 100.0] {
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
            assert_ne!(colors.track_inset_shadow, Color::TRANSPARENT);
            assert_ne!(colors.fill_border, colors.fill_top);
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
            assert_eq!(s.track_inset_shadow, t.track_inset_shadow);
            assert_eq!(s.fill_top, t.track_on_top);
            assert_eq!(s.fill_bottom, t.track_on_bottom);
            assert_eq!(s.fill_border, t.track_on_border);
            assert_eq!(s.knob_top, t.knob_top);
            assert_eq!(s.knob_bottom, t.knob_bottom);
            assert_eq!(s.knob_highlight, t.knob_highlight);
            assert_eq!(s.knob_shadow, t.knob_shadow);
            assert_eq!(s.hover_overlay, t.hover_overlay);
        }
    }
}