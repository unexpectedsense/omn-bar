//! The CPU and RAM wheels: a narrow odometer window per meter.
//!
//! Each wheel shows its value in the centre and the neighbouring numbers above and below, laid
//! out on a cylinder: `y = R * sin(d * θ)`, shrinking and fading with distance. The window is the
//! bar's height less a small margin at each end, so the wheels read as contained gauges beside the
//! centred date and clock.
//!
//! Phase 1 draws fixed values only: `WheelMeter::pos` equals its value. The layout maths is pure
//! ([`row_layout`]) so the geometry is tested without a window; [`view`] paints one wheel and
//! [`block`] the labelled CPU/RAM pair. It owns no colour: [`wheel_colors`] turns the dark or
//! light theme into every token the view paints with.

use std::f32::consts::{FRAC_PI_2, PI};

use rune::text::advance;
use rune::{Color, El, Family, TextStyle, el, row, text};

use crate::SURFACE;

/// The bar's height in points, read from [`SURFACE`] instead of repeating the number. Everything
/// vertical below is proportional to it.
pub const BAR_H: f32 = SURFACE;
/// The quiet margin above and below the window, so the wheel is contained by the bar instead of
/// touching its edges.
pub const WHEEL_V_MARGIN: f32 = 1.5;
/// The wheel window: the bar's height less one margin at each end. Every vertical measure below
/// derives from this, so the wheel keeps its proportions inside the frame.
pub const WHEEL_H: f32 = BAR_H - 2.0 * WHEEL_V_MARGIN;
/// The fixed window width, wide enough for `100` with tabular figures.
pub const WHEEL_W: f32 = 44.0;
/// The window's corner radius; the frame is inset from the bar's edges, so the radius closes on
/// all four corners without a shadow.
pub const WHEEL_CORNER_RADIUS: f32 = 3.0;

/// The angle one step apart sits at on the cylinder.
pub const WHEEL_STEP_ANGLE: f32 = 38.0 * PI / 180.0;
/// The cylinder's radius.
pub const WHEEL_RADIUS: f32 = 0.54 * WHEEL_H;
/// The central number's size as a fraction of the window height. Tune between `0.36` and
/// `0.44`; the neighbours scale from it, so nothing else needs to change.
pub const WHEEL_FONT_RATIO: f32 = 0.44;
pub const WHEEL_FONT_SIZE: f32 = WHEEL_FONT_RATIO * WHEEL_H;
/// The line box around a row, as a multiple of its font size: Rune's default `line-height`.
pub const WHEEL_LINE_HEIGHT: f32 = 1.25;
/// The furthest row that can still be seen. Rows at `|d| >= 2` already have zero opacity, so the
/// renderer drops them; this bound only caps the search.
pub const WHEEL_MAX_D: f32 = 2.5;

/// The side rules: one point wide, clear at their ends, faint gold in the middle.
pub const WHEEL_EDGE_W: f32 = 1.0;
/// The label beside each wheel: 7.2 points, 20% under the original nine, uppercased and with one
/// point of tracking.
pub const WHEEL_LABEL: TextStyle = TextStyle::new(7.2, 500.0)
    .family(Family::Named("Inter"))
    .tracking(1.0);
/// The room between a label and its wheel, and between the two wheels at the centre.
pub const WHEEL_LABEL_GAP: f32 = 6.0;
pub const WHEEL_WHEEL_GAP: f32 = 2.0;
/// The room between the RAM block and the centre group (the same gap the centre row uses).
pub const WHEEL_GROUP_GAP: f32 = 8.0;

/// The bar's face for the wheel digits. Inter is already the bar's text face and its `tnum`
/// feature makes the figures tabular; no new font is bundled.
const WHEEL_FAMILY: Family = Family::Named("Inter");
/// The digits are semibold, like the clock, so the central value carries without shouting.
const WHEEL_WEIGHT: f32 = 600.0;
/// Tabular figures keep the digits from jittering as the value changes.
const WHEEL_FEATURES: &str = "'tnum' 1";

/// The value turns amber here (71 through 90) and red above it.
pub const WHEEL_WARN_AT: i32 = 71;
pub const WHEEL_CRITICAL_AT: i32 = 91;

/// The test values to alternate between by hand; pick one for each meter below.
pub const DEMO_VALUES: [i32; 6] = [0, 7, 63, 88, 99, 100];
/// The labels and the fixed Phase 1 data. Point [`CPU_VALUE`] or [`RAM_VALUE`] at another
/// [`DEMO_VALUES`] entry to preview a different level by hand.
pub const CPU_LABEL: &str = "CPU";
pub const RAM_LABEL: &str = "RAM";
pub const CPU_VALUE: i32 = DEMO_VALUES[2];
pub const RAM_VALUE: i32 = DEMO_VALUES[3];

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

/// The wheel's semantic palette. The two modes are authored here, like [`crate::toggle`]'s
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

/// A reusable meter: its left-hand label, its value and the position the cylinder sits at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelMeter {
    pub label: &'static str,
    pub value: i32,
    /// The continuous position. Phase 1 sets it to `value`; the animation phase will move it.
    pub pos: f32,
}

impl WheelMeter {
    /// The fixed-data meter: `pos` starts on `value`.
    pub const fn fixed(label: &'static str, value: i32) -> Self {
        Self {
            label,
            value,
            pos: value as f32,
        }
    }
}

/// One row's place on the cylinder: its offset from the window's centre (positive downwards), the
/// scale applied to its font size, and its opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowLayout {
    pub y: f32,
    pub scale: f32,
    pub opacity: f32,
}

/// The pure row formula for the wheel window's height.
pub fn row_layout(pos: f32, value: i32) -> RowLayout {
    row_layout_with(WHEEL_H, pos, value)
}

/// [`row_layout`] for any window height, so the proportions can be tested independently.
pub fn row_layout_with(window_h: f32, pos: f32, value: i32) -> RowLayout {
    let d = value as f32 - pos;
    let angle = d * WHEEL_STEP_ANGLE;
    let cos = angle.cos();
    // The authored radius is relative to the window height; a different height keeps that ratio.
    let radius = WHEEL_RADIUS / WHEEL_H * window_h;
    RowLayout {
        y: radius * angle.sin(),
        scale: if angle.abs() < FRAC_PI_2 {
            cos.max(0.0)
        } else {
            0.0
        },
        opacity: (1.0 - 0.5 * d.abs()).clamp(0.0, 1.0),
    }
}

/// Whether a value is close enough to the position to paint. Rows at `|d| >= 2` have zero
/// opacity, so they are never built; out-of-range values never appear.
pub fn is_visible(pos: f32, value: i32) -> bool {
    (0..=100).contains(&value)
        && (value as f32 - pos).abs() <= WHEEL_MAX_D
        && row_layout(pos, value).opacity > 0.0
}

/// The rows to paint, farthest first so the central value lands on top.
pub fn visible_values(pos: f32) -> Vec<i32> {
    let mut values: Vec<i32> = (0..=100).filter(|&value| is_visible(pos, value)).collect();
    values.sort_by(|a, b| {
        let a = (*a as f32 - pos).abs();
        let b = (*b as f32 - pos).abs();
        b.partial_cmp(&a).unwrap_or(std::cmp::Ordering::Equal)
    });
    values
}

/// The colour of the central value: normal through 70, amber at 71–90 and red from 91.
pub fn level_color(colors: &WheelColors, value: i32) -> Color {
    if value >= WHEEL_CRITICAL_AT {
        colors.text_critical
    } else if value >= WHEEL_WARN_AT {
        colors.text_warn
    } else {
        colors.text_normal
    }
}

/// The window's local box: its width and height, which the block centres in the bar.
pub fn window_rect() -> [f32; 4] {
    [0.0, 0.0, WHEEL_W, WHEEL_H]
}

/// The width of the labelled CPU/RAM pair, measured with the same text system that draws the
/// labels. The view places the block from the centre group, so this never hardcodes a margin
/// towards the clock.
pub fn block_width(cpu_label: &str, ram_label: &str) -> f32 {
    advance(cpu_label, WHEEL_LABEL)
        + WHEEL_LABEL_GAP
        + WHEEL_W
        + WHEEL_WHEEL_GAP
        + WHEEL_W
        + WHEEL_LABEL_GAP
        + advance(ram_label, WHEEL_LABEL)
}

/// The block's left edge for a centre group starting at `group_left`: it hangs to the group's
/// left with the centre row's gap. If the date disappears later, the group (and this block)
/// simply move with it, landing beside the clock with no other change.
pub fn block_x(group_left: f32) -> f32 {
    group_left - WHEEL_GROUP_GAP - block_width(CPU_LABEL, RAM_LABEL)
}

/// The labelled pair: `[CPU label][wheel][wheel][RAM label]`. The labels stay outside the pair,
/// and the two windows meet at the centre with a hairline gap.
pub fn block(cpu: WheelMeter, ram: WheelMeter, colors: &WheelColors) -> El {
    row()
        .h(BAR_H)
        .items_center()
        .gap(WHEEL_WHEEL_GAP)
        .child(labelled(cpu, colors, "wheel-cpu", "label-cpu", true))
        .child(labelled(ram, colors, "wheel-ram", "label-ram", false))
}

/// One labelled wheel. `label_before` puts the CPU's label on the outside left and the RAM's on
/// the outside right, so neither label sits between the two windows.
fn labelled(
    meter: WheelMeter,
    colors: &WheelColors,
    wheel_key: &'static str,
    label_key: &'static str,
    label_before: bool,
) -> El {
    let label = text(meter.label.to_owned())
        .font(WHEEL_LABEL)
        .color(colors.label)
        .key(label_key);
    let wheel = view(&meter, colors).key(wheel_key);
    let pair = row()
        .h(BAR_H)
        .items_center()
        .gap(WHEEL_LABEL_GAP);
    if label_before {
        pair.child(label).child(wheel)
    } else {
        pair.child(wheel).child(label)
    }
}

/// One wheel: the clipped window, its vignette, the visible rows and the two fading side rules.
pub fn view(meter: &WheelMeter, colors: &WheelColors) -> El {
    let [_, _, width, height] = window_rect();
    let mut wheel = el()
        .w(width)
        .h(height)
        .radius(WHEEL_CORNER_RADIUS)
        .clip_rounded(WHEEL_CORNER_RADIUS)
        .linear_gradient(
            PI,
            [
                (0.0, colors.wheel_bg_edge),
                (0.5, colors.wheel_bg_center),
                (1.0, colors.wheel_bg_edge),
            ],
        )
        .role("image")
        .label(format!("{} {}", meter.label, meter.value));

    for value in visible_values(meter.pos) {
        let layout = row_layout(meter.pos, value);
        if layout.scale <= 0.0 || layout.opacity <= 0.0 {
            continue;
        }
        let style = digit_style(layout.scale);
        let line_h = style.size * WHEEL_LINE_HEIGHT;
        let top = WHEEL_H / 2.0 + layout.y - line_h / 2.0;
        let color = if value == meter.value {
            level_color(colors, value)
        } else {
            colors.text_normal
        };
        wheel = wheel.child(
            row()
                .absolute(0.0, top)
                .w(WHEEL_W)
                .h(line_h)
                .items_center()
                .justify_center()
                .opacity(layout.opacity)
                .child(text(value.to_string()).font(style).color(color)),
        );
    }

    let edge = [
        (0.0, colors.wheel_edge.alpha(0.0)),
        (0.5, colors.wheel_edge),
        (1.0, colors.wheel_edge.alpha(0.0)),
    ];
    wheel
        // The side rules fade towards the top and bottom; the window has no horizontal rules.
        .child(
            el()
                .absolute(0.0, 0.0)
                .w(WHEEL_EDGE_W)
                .h(WHEEL_H)
                .linear_gradient(PI, edge),
        )
        .child(
            el()
                .absolute(WHEEL_W - WHEEL_EDGE_W, 0.0)
                .w(WHEEL_EDGE_W)
                .h(WHEEL_H)
                .linear_gradient(PI, edge),
        )
}

/// The row's type: Inter at the scaled size, tabular figures.
fn digit_style(scale: f32) -> TextStyle {
    TextStyle::new(WHEEL_FONT_SIZE * scale, WHEEL_WEIGHT)
        .family(WHEEL_FAMILY)
        .features(WHEEL_FEATURES)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn the_window_keeps_the_bar_height_less_a_margin_at_each_end() {
        assert_eq!(BAR_H, SURFACE);
        assert_eq!(WHEEL_V_MARGIN, 1.5);
        assert_eq!(WHEEL_H, BAR_H - 2.0 * WHEEL_V_MARGIN);
        assert_eq!(WHEEL_H, 30.0);
        assert_eq!(window_rect(), [0.0, 0.0, 44.0, WHEEL_H]);
    }

    #[test]
    fn the_vertical_metrics_scale_with_the_window_height() {
        assert!(close(WHEEL_RADIUS / WHEEL_H, 0.54));
        assert!(
            (0.36..=0.44).contains(&WHEEL_FONT_RATIO),
            "the tunable ratio stays within the tested range"
        );
        assert!(close(WHEEL_FONT_SIZE / WHEEL_H, WHEEL_FONT_RATIO));
        for h in [WHEEL_H, 36.0, 50.0] {
            let r = WHEEL_RADIUS / WHEEL_H * h;
            let font = WHEEL_FONT_SIZE / WHEEL_H * h;
            assert!(close(font / h, WHEEL_FONT_RATIO));
            let near = row_layout_with(h, 40.0, 41);
            assert!(close(near.y, r * WHEEL_STEP_ANGLE.sin()));
        }
    }

    #[test]
    fn an_integer_position_centres_its_own_row() {
        let layout = row_layout(63.0, 63);
        assert_eq!(layout.y, 0.0);
        assert_eq!(layout.scale, 1.0);
        assert_eq!(layout.opacity, 1.0);
    }

    #[test]
    fn the_neighbours_mirror_each_other() {
        let up = row_layout(63.0, 62);
        let down = row_layout(63.0, 64);
        assert!(close(up.y, -down.y));
        assert!(close(up.y, -WHEEL_RADIUS * WHEEL_STEP_ANGLE.sin()));
        assert!(up.y < 0.0 && down.y > 0.0, "positive y is downward");
        assert_eq!(up.scale, down.scale);
        assert_eq!(up.opacity, down.opacity);
    }

    #[test]
    fn scale_and_opacity_fall_with_distance() {
        let rows: Vec<_> = (0..=3).map(|d| row_layout(50.0, 50 + d)).collect();
        for pair in rows.windows(2) {
            assert!(pair[1].scale <= pair[0].scale);
            assert!(pair[1].opacity <= pair[0].opacity);
        }
        assert!(rows[1].scale < rows[0].scale);
        assert!(rows[1].opacity < rows[0].opacity);
        assert_eq!(rows[3].opacity, 0.0);
    }

    #[test]
    fn a_half_position_splits_the_two_rows() {
        let low = row_layout(63.5, 63);
        let high = row_layout(63.5, 64);
        assert!(close(low.y, -high.y));
        assert!(close(low.y, -WHEEL_RADIUS * (0.5 * WHEEL_STEP_ANGLE).sin()));
        assert!(low.y < 0.0 && high.y > 0.0);
        assert_eq!(low.scale, high.scale);
        assert_eq!(low.opacity, high.opacity);
        assert_eq!(low.opacity, 0.75);
    }

    #[test]
    fn far_rows_and_out_of_range_values_are_not_visible() {
        assert!(is_visible(63.0, 62));
        assert!(is_visible(63.0, 63));
        assert!(is_visible(63.0, 64));
        assert!(!is_visible(63.0, 61), "d = -2 has zero opacity");
        assert!(!is_visible(63.0, 65), "d = 2 has zero opacity");
        assert!(!is_visible(0.0, -1));
        assert!(!is_visible(100.0, 101));
        assert_eq!(visible_values(0.0).len(), 2, "0 and 1 only");
        assert_eq!(visible_values(100.0).len(), 2, "99 and 100 only");
        assert!(!visible_values(0.0).contains(&-1));
        assert!(!visible_values(100.0).contains(&101));
    }

    #[test]
    fn a_hundred_fits_across_the_tunable_range() {
        for ratio in [0.36, WHEEL_FONT_RATIO, 0.44] {
            let style = TextStyle::new(ratio * WHEEL_H, WHEEL_WEIGHT)
                .family(WHEEL_FAMILY)
                .features(WHEEL_FEATURES);
            let width = advance("100", style);
            assert!(
                width <= WHEEL_W - 2.0 * WHEEL_EDGE_W,
                "\"100\" is {width} wide at ratio {ratio} in a {} pt window",
                WHEEL_W
            );
        }
    }

    #[test]
    fn the_central_colour_changes_at_the_thresholds() {
        let colors = wheel_colors(true);
        assert_eq!(level_color(&colors, 0), colors.text_normal);
        assert_eq!(level_color(&colors, 70), colors.text_normal);
        assert_eq!(level_color(&colors, 71), colors.text_warn);
        assert_eq!(level_color(&colors, 90), colors.text_warn);
        assert_eq!(level_color(&colors, 91), colors.text_critical);
        assert_eq!(level_color(&colors, 100), colors.text_critical);
    }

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
        let source = include_str!("wheel.rs");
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
    }

    #[test]
    fn the_block_hangs_left_of_the_centre_group() {
        let group_left = 640.0 - crate::center::divider_left("Monday", "07", "20:13");
        let x = block_x(group_left);
        let right = x + block_width(CPU_LABEL, RAM_LABEL);
        assert!(x > 0.0);
        assert!(close(right, group_left - WHEEL_GROUP_GAP));
        assert!(right < group_left);
    }

    #[test]
    fn the_fixed_meters_start_on_their_values() {
        let cpu = WheelMeter::fixed(CPU_LABEL, CPU_VALUE);
        let ram = WheelMeter::fixed(RAM_LABEL, RAM_VALUE);
        assert_eq!(cpu.pos, 63.0);
        assert_eq!(ram.pos, 88.0);
        assert!(DEMO_VALUES.contains(&cpu.value));
        assert!(DEMO_VALUES.contains(&ram.value));
    }
}
