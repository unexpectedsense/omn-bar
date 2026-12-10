//! The control panel's reusable switch.
//!
//! The shape is a 44x18 pill with a 14x14 knob. It owns no colour: [`toggle_colors`] turns the
//! app theme (its accent, dark or light) into every token the view paints with, so a custom
//! accent re-themes the switch and the light mode only needs activating.

use rune::{Color, El, Shadow, el};

/// The pill's exact box, and the radius that makes its ends semicircular.
pub const TRACK_W: f32 = 44.0;
pub const TRACK_H: f32 = 18.0;
pub const TRACK_RADIUS: f32 = 9.0;
/// The knob's exact box and radius: a 14 pt circle inside the pill.
pub const KNOB_D: f32 = 14.0;
pub const KNOB_RADIUS: f32 = 7.0;
/// The room between the knob and the track's edge.
pub const KNOB_MARGIN: f32 = 2.0;

/// Every colour the switch paints with. Only [`toggle_colors`] builds one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToggleColors {
    pub track_off_top: Color,
    pub track_off_bottom: Color,
    pub track_off_border: Color,
    pub track_on_top: Color,
    pub track_on_bottom: Color,
    pub track_on_border: Color,
    pub track_inset_shadow: Color,
    pub knob_top: Color,
    pub knob_bottom: Color,
    pub knob_highlight: Color,
    pub knob_shadow: Color,
    pub hover_overlay: Color,
}

/// The switch's semantic palette. `dark` picks the neutral tokens and the knob; `accent` is the
/// app's accent token, and the on track is a ramp from it to a deeper shade so another accent
/// re-themes the switch instead of hardcoding a blue. The on ramp is the same in both modes.
pub fn toggle_colors(dark: bool, accent: Color) -> ToggleColors {
    let track_on_bottom = deepen(accent, -0.095, 0.045);
    let track_on_border = deepen(accent, -0.145, 0.035);
    if dark {
        ToggleColors {
            track_off_top: ink("#2c3846"),
            track_off_bottom: ink("#3b4859"),
            track_off_border: ink("#4a5a6c"),
            track_on_top: accent,
            track_on_bottom,
            track_on_border,
            track_inset_shadow: Color::BLACK.alpha(0.40),
            knob_top: ink("#f4f7fa"),
            knob_bottom: ink("#d3dae2"),
            knob_highlight: Color::WHITE.alpha(0.70),
            knob_shadow: Color::BLACK.alpha(0.45),
            hover_overlay: Color::WHITE.alpha(0.08),
        }
    } else {
        ToggleColors {
            track_off_top: ink("#bcbcc2"),
            track_off_bottom: ink("#d1d1d6"),
            track_off_border: ink("#a8a8ae"),
            track_on_top: accent,
            track_on_bottom,
            track_on_border,
            track_inset_shadow: Color::BLACK.alpha(0.25),
            knob_top: ink("#ffffff"),
            knob_bottom: ink("#ececec"),
            knob_highlight: Color::WHITE,
            knob_shadow: Color::BLACK.alpha(0.30),
            hover_overlay: Color::BLACK.alpha(0.05),
        }
    }
}

/// A six-digit token, decoded to the linear sRGB that [`Color`] stores.
fn ink(hex: &str) -> Color {
    rune::color::hex(hex).expect("a six-digit colour literal")
}

/// One step in the on ramp: lower lightness and a little more chroma, keeping the accent's hue.
fn deepen(color: Color, dl: f32, dc: f32) -> Color {
    let [l, a, b, alpha] = color.to_oklab();
    let chroma = (a * a + b * b).sqrt();
    let scale = if chroma > f32::EPSILON {
        (chroma + dc).max(0.0) / chroma
    } else {
        1.0
    };
    Color::from_oklab([(l + dl).clamp(0.0, 1.0), a * scale, b * scale, alpha])
}

/// The two boxes and radii the view draws, in points from the widget's top-left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    pub track: [f32; 4],
    pub knob: [f32; 4],
    pub track_radius: f32,
    pub knob_radius: f32,
}

/// The geometry for one state. The knob is always one margin from the top and bottom, and two
/// from the side it rests against: the left when off, the right when on.
pub fn geometry(on: bool) -> Geometry {
    Geometry {
        track: [0.0, 0.0, TRACK_W, TRACK_H],
        knob: [
            if on {
                TRACK_W - KNOB_MARGIN - KNOB_D
            } else {
                KNOB_MARGIN
            },
            (TRACK_H - KNOB_D) / 2.0,
            KNOB_D,
            KNOB_D,
        ],
        track_radius: TRACK_RADIUS,
        knob_radius: KNOB_RADIUS,
    }
}

/// The switch, drawn from [`geometry`] and [`toggle_colors`], with the pointer wash.
pub fn view(on: bool, colors: &ToggleColors) -> El {
    draw(on, colors, true, metrics(on))
}

/// The same layers as a static icon, in a box of `w` by `h`. Keeping the width and lowering the
/// height stretches the pill; the knob stays a circle and keeps the component's share of it.
pub fn icon(on: bool, colors: &ToggleColors, w: f32, h: f32) -> El {
    draw(on, colors, false, icon_metrics(on, w, h))
}

/// The draw-time numbers: the boxes plus the widths the layers use, so the bar icon can be a
/// flatter version of the same switch without duplicating its paint.
#[derive(Clone, Copy)]
struct Metrics {
    track: [f32; 4],
    knob: [f32; 4],
    track_radius: f32,
    knob_radius: f32,
    border: f32,
    inset_y: f32,
    inset_blur: f32,
    knob_shadow_y: f32,
    knob_shadow_blur: f32,
    highlight: f32,
}

fn metrics(on: bool) -> Metrics {
    let g = geometry(on);
    Metrics {
        track: g.track,
        knob: g.knob,
        track_radius: g.track_radius,
        knob_radius: g.knob_radius,
        border: 1.0,
        inset_y: 1.0,
        inset_blur: 2.0,
        knob_shadow_y: 1.0,
        knob_shadow_blur: 3.0,
        highlight: 1.0,
    }
}

fn icon_metrics(on: bool, w: f32, h: f32) -> Metrics {
    let knob_d = h * (KNOB_D / TRACK_H);
    let margin = (h - knob_d) / 2.0;
    let edge = knob_d / KNOB_D;
    Metrics {
        track: [0.0, 0.0, w, h],
        knob: [
            if on { w - margin - knob_d } else { margin },
            margin,
            knob_d,
            knob_d,
        ],
        track_radius: h / 2.0,
        knob_radius: knob_d / 2.0,
        border: edge,
        inset_y: edge,
        inset_blur: 2.0 * edge,
        knob_shadow_y: edge,
        knob_shadow_blur: 3.0 * edge,
        highlight: edge,
    }
}

fn draw(on: bool, colors: &ToggleColors, interactive: bool, m: Metrics) -> El {
    let (top, bottom, border) = if on {
        (colors.track_on_top, colors.track_on_bottom, colors.track_on_border)
    } else {
        (
            colors.track_off_top,
            colors.track_off_bottom,
            colors.track_off_border,
        )
    };
    let mut track = el()
        .w(m.track[2])
        .h(m.track[3])
        .radius(m.track_radius)
        .gradient(top, bottom)
        .border(m.border, border)
        // The "calado": an inset shadow shifted down draws a soft dark band along the top edge.
        .box_shadow(Shadow {
            x: 0.0,
            y: m.inset_y,
            blur: m.inset_blur,
            spread: 0.0,
            color: colors.track_inset_shadow,
            inset: true,
        })
        // Keep the knob's elevation inside the pill's box.
        .clip_rounded(m.track_radius);
    if interactive {
        track = track
            // The group lets the overlay layer below react to the pointer anywhere on the pill.
            .hover_group_pointer()
            .child(
                // The hover wash is its own layer so it tints the gradient instead of replacing
                // it.
                el()
                    .absolute(0.0, 0.0)
                    .w(m.track[2])
                    .h(m.track[3])
                    .radius(m.track_radius)
                    .fill(colors.hover_overlay)
                    .group_opacity(0.0, 1.0),
            );
    }
    track.child(knob(m, colors))
}

/// The knob: its vertical gradient, the drop shadow that lifts it, and the top light. An inset
/// shadow shifted down one point paints the crescent along the top half of the circle.
fn knob(m: Metrics, colors: &ToggleColors) -> El {
    el()
        .absolute(m.knob[0], m.knob[1])
        .w(m.knob[2])
        .h(m.knob[3])
        .radius(m.knob_radius)
        .gradient(colors.knob_top, colors.knob_bottom)
        .box_shadow(Shadow {
            x: 0.0,
            y: m.knob_shadow_y,
            blur: m.knob_shadow_blur,
            spread: 0.0,
            color: colors.knob_shadow,
            inset: false,
        })
        .box_shadow(Shadow {
            x: 0.0,
            y: m.highlight,
            blur: 0.0,
            spread: 0.0,
            color: colors.knob_highlight,
            inset: true,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_widget_is_a_44_by_18_box() {
        assert_eq!(geometry(false).track, [0.0, 0.0, 44.0, 18.0]);
        assert_eq!(geometry(true).track, [0.0, 0.0, 44.0, 18.0]);
    }

    #[test]
    fn both_shapes_are_circles_at_the_ends() {
        let off = geometry(false);
        assert_eq!(off.track_radius, 9.0, "the pill's ends are semicircles");
        assert_eq!(off.knob_radius, 7.0, "the knob is a circle");
    }

    #[test]
    fn the_knob_is_square() {
        for on in [false, true] {
            let [_, _, w, h] = geometry(on).knob;
            assert_eq!((w, h), (14.0, 14.0));
        }
    }

    #[test]
    fn off_places_the_knob_two_points_from_the_left() {
        assert_eq!(geometry(false).knob[0], 2.0);
    }

    #[test]
    fn on_places_the_knob_two_points_from_the_right() {
        let [x, _, w, _] = geometry(true).knob;
        assert_eq!(x, 28.0);
        assert_eq!(44.0 - x - w, 2.0);
    }

    #[test]
    fn the_knob_keeps_two_points_above_and_below() {
        for on in [false, true] {
            let [_, y, _, h] = geometry(on).knob;
            assert_eq!(y, 2.0);
            assert_eq!(18.0 - y - h, 2.0);
        }
    }

    #[test]
    fn the_knob_never_leaves_the_track() {
        for on in [false, true] {
            let g = geometry(on);
            let [tx, ty, tw, th] = g.track;
            let [kx, ky, kw, kh] = g.knob;
            assert!(kx >= tx && ky >= ty);
            assert!(kx + kw <= tx + tw && ky + kh <= ty + th);
        }
    }

    fn ink(hex: &str) -> Color {
        rune::color::hex(hex).expect("a six-digit colour literal")
    }

    fn accent() -> Color {
        ink("#4392f7")
    }

    #[test]
    fn dark_sets_every_token() {
        let c = toggle_colors(true, accent());
        assert_eq!(c.track_off_top, ink("#2c3846"));
        assert_eq!(c.track_off_bottom, ink("#3b4859"));
        assert_eq!(c.track_off_border, ink("#4a5a6c"));
        assert_eq!(c.track_inset_shadow, Color::BLACK.alpha(0.40));
        assert_eq!(c.knob_top, ink("#f4f7fa"));
        assert_eq!(c.knob_bottom, ink("#d3dae2"));
        assert_eq!(c.knob_highlight, Color::WHITE.alpha(0.70));
        assert_eq!(c.knob_shadow, Color::BLACK.alpha(0.45));
        assert_eq!(c.hover_overlay, Color::WHITE.alpha(0.08));
    }

    #[test]
    fn light_sets_every_token() {
        let c = toggle_colors(false, accent());
        assert_eq!(c.track_off_top, ink("#bcbcc2"));
        assert_eq!(c.track_off_bottom, ink("#d1d1d6"));
        assert_eq!(c.track_off_border, ink("#a8a8ae"));
        assert_eq!(c.track_inset_shadow, Color::BLACK.alpha(0.25));
        assert_eq!(c.knob_top, ink("#ffffff"));
        assert_eq!(c.knob_bottom, ink("#ececec"));
        assert_eq!(c.knob_highlight, Color::WHITE);
        assert_eq!(c.knob_shadow, Color::BLACK.alpha(0.30));
        assert_eq!(c.hover_overlay, Color::BLACK.alpha(0.05));
    }

    #[test]
    fn the_on_ramp_comes_from_the_accent() {
        let blue = toggle_colors(true, ink("#4392f7"));
        assert_eq!(blue.track_on_top, ink("#4392f7"));
        assert!(
            blue.track_on_bottom.luminance() < blue.track_on_top.luminance(),
            "the track darkens toward the bottom"
        );
        assert!(
            blue.track_on_border.luminance() < blue.track_on_bottom.luminance(),
            "the border is the deepest step"
        );

        let orange = toggle_colors(true, ink("#e8891a"));
        assert_eq!(orange.track_on_top, ink("#e8891a"));
        assert_ne!(orange.track_on_bottom, blue.track_on_bottom);
    }

    #[test]
    fn both_modes_share_the_same_on_ramp() {
        let dark = toggle_colors(true, accent());
        let light = toggle_colors(false, accent());
        assert_eq!(dark.track_on_top, light.track_on_top);
        assert_eq!(dark.track_on_bottom, light.track_on_bottom);
        assert_eq!(dark.track_on_border, light.track_on_border);
    }

    #[test]
    fn the_off_track_stands_out_from_the_navy_bar() {
        let bar = ink("#0b1620");
        let c = toggle_colors(true, accent());
        assert!(
            c.track_off_top.luminance() > bar.luminance(),
            "the dark pill must read against the bar"
        );
    }

    #[test]
    fn the_icon_keeps_the_width_and_stretches_the_pill() {
        let m = icon_metrics(false, 22.0, 6.75);
        assert_eq!(m.track, [0.0, 0.0, 22.0, 6.75], "same width, lower height");
        assert!(
            22.0 / 6.75 > TRACK_W / TRACK_H,
            "the icon pill is wider for its height than the component"
        );
        assert!((m.track_radius - 3.375).abs() < 1e-4);
        assert!((m.knob[2] - 5.25).abs() < 1e-4);
        assert!((m.knob[3] - 5.25).abs() < 1e-4);
        assert!((m.knob_radius - 2.625).abs() < 1e-4);
    }

    #[test]
    fn the_icon_knob_stays_a_circle_inside_the_pill() {
        for on in [false, true] {
            let m = icon_metrics(on, 22.0, 6.75);
            let [kx, ky, kw, kh] = m.knob;
            assert!((kw - kh).abs() < 1e-4, "the knob stays a circle");
            assert!((ky - 0.75).abs() < 1e-4);
            assert!((6.75 - ky - kh - 0.75).abs() < 1e-4);
            let expected_x = if on { 16.0 } else { 0.75 };
            assert!((kx - expected_x).abs() < 1e-4);
            if on {
                assert!((22.0 - kx - kw - 0.75).abs() < 1e-4);
            } else {
                assert!((kx - 0.75).abs() < 1e-4);
            }
        }
    }
}
