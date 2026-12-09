//! The CPU and RAM wheels: a narrow odometer window per meter.
//!
//! Each wheel paints a short *belt* of rows. At rest the belt is the value and [`WHEEL_PAD`]
//! consecutive neighbours on each side; the meter is a ring, so the padding past `100` paints `0`
//! and the padding before `0` paints `100`. A change replaces the belt with a temporary one that starts on
//! the old value and ends on the new one. A short hop keeps every integer between the two; a jump
//! longer than [`WHEEL_MAX_TRAVEL`] compresses to five rows with two evenly spaced fillers, so a
//! 75→87 or a 100→0 never spends more than five rows' worth of time on screen. One continuous
//! position `pos`, in belt indices, eases from the start row to the end row on an ease-in-out
//! curve; rows are laid out by their centre so the transform never moves them.
//!
//! A reading that arrives mid-spin waits in a one-slot queue (the last one wins) and the next spin
//! starts only after [`WHEEL_HOLD_MS`], so the value stays legible between movements. [`belt`] and
//! [`row_layout`] are pure, so the geometry, the queue and the timing are tested without a window;
//! [`view`] paints one wheel and [`block`] the labelled CPU/RAM pair. It owns no colour:
//! [`wheel_colors`] turns the dark or light theme into every token the view paints with.

mod colors;
mod state;

pub use colors::{WHEEL_CRITICAL_AT, WHEEL_WARN_AT, WheelColors, wheel_colors};
pub use state::{
    CPU_LABEL, CPU_VALUE, Deck, RAM_VALUE, WHEEL_VALUES, WheelMeter, belt, spin_duration_ms,
};

use std::f32::consts::{FRAC_PI_2, PI};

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
/// The bar's face for the wheel digits. Inter is already the bar's text face and its `tnum`
/// feature makes the figures tabular; no new font is bundled.
const WHEEL_FAMILY: Family = Family::Named("Inter");
/// The digits are semibold, like the clock, so the central value carries without shouting.
const WHEEL_WEIGHT: f32 = 600.0;
/// Tabular figures keep the digits from jittering as the value changes.
const WHEEL_FEATURES: &str = "'tnum' 1";

/// The number a belt slot paints. Rows past either end of the ring wrap, so the strip below
/// `100` ends on `0` and the strip above `0` starts on `100`; the dial closes on itself.
pub fn shown_value(value: i32) -> i32 {
    value.rem_euclid(WHEEL_VALUES)
}

/// One row's place on the cylinder: its offset from the window's centre (positive downwards), the
/// scale applied around that centre, and its opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowLayout {
    pub y: f32,
    pub scale: f32,
    pub opacity: f32,
}

/// The pure row formula for the wheel window's height.
pub fn row_layout(d: f32) -> RowLayout {
    row_layout_with(WHEEL_H, d)
}

/// [`row_layout`] for any window height, so the proportions can be tested independently. `d` is
/// the distance from the window's centre in belt rows; `y` is the row's centre, independent of
/// the scale that transform applies afterwards.
pub fn row_layout_with(window_h: f32, d: f32) -> RowLayout {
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
        opacity: row_opacity(d),
    }
}

/// How visible a row is: full in the centre, `0.5` one row out, then linearly to nothing at 1.5
/// rows. Rows at or beyond 1.5 are never painted.
pub fn row_opacity(d: f32) -> f32 {
    let distance = d.abs();
    if distance <= 1.0 {
        1.0 - 0.5 * distance
    } else {
        (1.5 - distance).clamp(0.0, 1.0)
    }
}

/// The rows this meter paints, in belt order: their index, wrapped value and layout. A row past
/// either end of the ring paints the other side's value; invisible rows are dropped.
fn drawn_rows(meter: &WheelMeter) -> Vec<(usize, i32, RowLayout)> {
    meter
        .rows
        .iter()
        .enumerate()
        .filter_map(|(index, &value)| {
            let layout = row_layout(index as f32 - meter.pos);
            (layout.opacity > 0.0 && layout.scale > 0.0)
                .then_some((index, shown_value(value), layout))
        })
        .collect()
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
        .label(if meter.blank {
            format!("{} --", meter.label)
        } else {
            format!("{} {}", meter.label, meter.value)
        });

    if meter.blank {
        wheel = wheel.child(
            row()
                .key("row-blank")
                .absolute(0.0, WHEEL_H / 2.0 - WHEEL_FONT_SIZE / 2.0)
                .w(WHEEL_W)
                .h(WHEEL_FONT_SIZE)
                .items_center()
                .justify_center()
                .child(text("--").font(digit_style()).color(colors.text_normal)),
        );
    }
    let mut rows = if meter.blank { Vec::new() } else { drawn_rows(meter) };
    // Farthest first, so the central value lands on top of its neighbours.
    rows.sort_by(|a, b| {
        let a = (a.0 as f32 - meter.pos).abs();
        let b = (b.0 as f32 - meter.pos).abs();
        b.partial_cmp(&a).unwrap_or(std::cmp::Ordering::Equal)
    });
    for (_, value, layout) in rows {
        // The box is always the font's size and sits by its centre; the scale is a transform
        // around that centre, so a row's y never depends on its scale.
        let top = WHEEL_H / 2.0 + layout.y - WHEEL_FONT_SIZE / 2.0;
        let color = if value == meter.value {
            level_color(colors, value)
        } else {
            colors.text_normal
        };
        wheel = wheel.child(
            row()
                // The rows are appended farthest-first, so their order changes as the belt
                // moves. A key per value keeps each box (its text, place and transform) with
                // its own row across those reorderings; without it the reconciler can pair a
                // row with its neighbour's box for a frame and the numbers swap.
                .key(format!("row-{value}"))
                .absolute(0.0, top)
                .w(WHEEL_W)
                .h(WHEEL_FONT_SIZE)
                .items_center()
                .justify_center()
                .opacity(layout.opacity)
                .scale(layout.scale)
                .child(text(value.to_string()).font(digit_style()).color(color)),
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

/// The row's type: Inter at the window's font size, tabular figures. The motion scales the whole
/// row as a transform instead of changing this size.
fn digit_style() -> TextStyle {
    TextStyle::new(WHEEL_FONT_SIZE, WHEEL_WEIGHT)
        .family(WHEEL_FAMILY)
        .features(WHEEL_FEATURES)
}

#[cfg(test)]
mod tests {
    use rune::text::advance;

    use super::state::{
        Direction, RAM_LABEL, WHEEL_ANIM_MS_MAX, WHEEL_ANIM_MS_MIN, WHEEL_MAX_TRAVEL, WHEEL_PAD,
        WHEEL_ROW_MS, Wheel, rest_rows,
    };
    use super::*;
    use crate::usage::Reading;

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
            let near = row_layout_with(h, 1.0);
            assert!(close(near.y, r * WHEEL_STEP_ANGLE.sin()));
        }
    }

    #[test]
    fn an_integer_position_centres_its_own_row() {
        let layout = row_layout(0.0);
        assert_eq!(layout.y, 0.0);
        assert_eq!(layout.scale, 1.0);
        assert_eq!(layout.opacity, 1.0);
    }

    #[test]
    fn the_neighbours_mirror_each_other() {
        let up = row_layout(-1.0);
        let down = row_layout(1.0);
        assert!(close(up.y, -down.y));
        assert!(close(down.y, WHEEL_RADIUS * WHEEL_STEP_ANGLE.sin()));
        assert!(up.y < 0.0 && down.y > 0.0, "positive y is downward");
        assert_eq!(up.scale, down.scale);
        assert_eq!(up.opacity, down.opacity);
    }

    #[test]
    fn the_row_centre_is_the_sinusoid_and_does_not_shrink_with_the_scale() {
        let one = row_layout(1.0);
        let expected = WHEEL_RADIUS * WHEEL_STEP_ANGLE.sin();
        assert!(close(one.y, expected), "the centre stays on the cylinder");
        assert!(one.scale < 1.0, "the neighbour is drawn smaller");
        assert!(
            !close(one.y, expected * one.scale),
            "the centre is not the scaled offset; the transform does the shrinking"
        );
        let half = row_layout(0.5);
        assert!(close(
            half.y,
            WHEEL_RADIUS * (0.5 * WHEEL_STEP_ANGLE).sin()
        ));
    }

    #[test]
    fn scale_and_opacity_fall_with_distance() {
        let rows: Vec<_> = (0..=3).map(|d| row_layout(d as f32)).collect();
        for pair in rows.windows(2) {
            assert!(pair[1].scale <= pair[0].scale);
            assert!(pair[1].opacity <= pair[0].opacity);
        }
        assert!(rows[1].scale < rows[0].scale);
        assert!(rows[1].opacity < rows[0].opacity);
        assert_eq!(rows[3].opacity, 0.0);
    }

    #[test]
    fn opacity_fades_from_full_to_nothing_at_one_and_a_half_rows() {
        assert_eq!(row_opacity(0.0), 1.0);
        assert_eq!(row_opacity(0.5), 0.75);
        assert_eq!(row_opacity(1.0), 0.5);
        assert_eq!(row_opacity(1.25), 0.25);
        assert_eq!(row_opacity(1.5), 0.0);
        assert_eq!(row_opacity(2.0), 0.0);
        assert_eq!(row_opacity(-0.5), row_opacity(0.5));
    }

    #[test]
    fn a_half_position_splits_the_two_rows() {
        let low = row_layout(-0.5);
        let high = row_layout(0.5);
        assert!(close(low.y, -high.y));
        assert!(close(high.y, WHEEL_RADIUS * (0.5 * WHEEL_STEP_ANGLE).sin()));
        assert!(low.y < 0.0 && high.y > 0.0);
        assert_eq!(low.scale, high.scale);
        assert_eq!(low.opacity, high.opacity);
        assert_eq!(low.opacity, 0.75);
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
    fn the_fixed_meters_start_on_their_values() {
        let cpu = WheelMeter::rest(CPU_LABEL, CPU_VALUE);
        let ram = WheelMeter::rest(RAM_LABEL, RAM_VALUE);
        assert_eq!(cpu.rows, rest_rows(63));
        assert_eq!(ram.rows, rest_rows(88));
        assert_eq!(cpu.pos, WHEEL_PAD as f32);
        assert_eq!(ram.pos, WHEEL_PAD as f32);
        assert_eq!(cpu.rows[WHEEL_PAD], 63);
        assert_eq!(ram.rows[WHEEL_PAD], 88);
    }

    #[test]
    fn a_short_hop_keeps_every_integer_between_the_two_values() {
        let one = belt(63, 64);
        assert_eq!(one.rows, (60..=67).collect::<Vec<_>>());
        assert_eq!((one.start, one.end), (3, 4));
        assert_eq!(one.direction, Direction::Up);
        assert_eq!(one.travel(), 1);

        let five = belt(50, 55);
        assert_eq!(five.rows, (47..=58).collect::<Vec<_>>());
        assert_eq!((five.start, five.end), (3, 8));
        assert_eq!(five.travel(), 5);
        assert_eq!(five.direction, Direction::Up);

        let back = belt(55, 50);
        assert_eq!(back.rows, five.rows);
        assert_eq!((back.start, back.end), (8, 3));
        assert_eq!(back.travel(), 5);
        assert_eq!(back.direction, Direction::Down);
    }

    #[test]
    fn the_two_worked_examples_roll_exactly_as_specified() {
        // 75 -> 87: 76, then the fillers 79 and 83, then 86.
        let up = belt(75, 87);
        assert_eq!(
            up.rows,
            vec![72, 73, 74, 75, 76, 79, 83, 86, 87, 88, 89, 90]
        );
        assert_eq!((up.start, up.end), (3, 8));
        assert_eq!(up.travel(), 5);
        assert_eq!(up.direction, Direction::Up);

        // 87 -> 23: 24, then 45 and 65, then 86.
        let down = belt(87, 23);
        assert_eq!(
            down.rows,
            vec![20, 21, 22, 23, 24, 45, 65, 86, 87, 88, 89, 90]
        );
        assert_eq!((down.start, down.end), (8, 3));
        assert_eq!(down.travel(), 5);
        assert_eq!(down.direction, Direction::Down);
    }

    #[test]
    fn a_six_row_jump_compresses_with_two_strict_fillers() {
        let jump = belt(50, 56);
        assert_eq!(
            jump.rows,
            vec![47, 48, 49, 50, 51, 52, 54, 55, 56, 57, 58, 59]
        );
        assert_eq!((jump.start, jump.end), (3, 8));
        assert_eq!(jump.travel(), 5);
    }

    #[test]
    fn the_extremes_keep_the_ring_rows_on_the_belt() {
        let up = belt(0, 100);
        assert_eq!(
            up.rows,
            vec![-3, -2, -1, 0, 1, 34, 66, 99, 100, 101, 102, 103]
        );
        assert_eq!((up.start, up.end), (3, 8));
        assert_eq!(up.direction, Direction::Up);

        let down = belt(100, 0);
        assert_eq!(down.rows, up.rows);
        assert_eq!((down.start, down.end), (8, 3));
        assert_eq!(down.direction, Direction::Down);
        assert_eq!(down.rows.len(), WHEEL_PAD * 2 + 6);
    }

    #[test]
    fn the_extremes_wrap_to_the_other_end_of_the_ring() {
        assert_eq!(shown_value(-1), 100);
        assert_eq!(shown_value(-3), 98);
        assert_eq!(shown_value(101), 0);
        assert_eq!(shown_value(103), 2);
        assert_eq!(shown_value(50), 50);

        // The visible strip at each end is the three rows around the value.
        let picture = |value| {
            let mut rows = drawn_rows(&WheelMeter::rest(CPU_LABEL, value));
            rows.sort_by(|a, b| a.2.y.total_cmp(&b.2.y));
            rows.into_iter().map(|(_, value, _)| value).collect::<Vec<_>>()
        };
        assert_eq!(picture(0), vec![100, 0, 1]);
        assert_eq!(picture(100), vec![99, 100, 0]);
        assert_eq!(picture(1), vec![0, 1, 2]);
        assert_eq!(picture(99), vec![98, 99, 100]);
    }

    #[test]
    fn the_ring_wraps_in_the_temporary_belts_too() {
        // 0 -> 100 opens above 0 with 100 and closes below 100 with 0, matching both rests.
        let up = belt(0, 100);
        let at = |pos| {
            let meter = WheelMeter {
                label: CPU_LABEL,
                value: 100,
                rows: up.rows.clone(),
                pos,
                blank: false,
            };
            let mut rows = drawn_rows(&meter);
            rows.sort_by(|a, b| a.2.y.total_cmp(&b.2.y));
            rows.into_iter().map(|(_, value, _)| value).collect::<Vec<_>>()
        };
        assert_eq!(at(up.start as f32), vec![100, 0, 1]);
        assert_eq!(at(up.end as f32), vec![99, 100, 0]);
    }

    #[test]
    fn an_unchanged_value_has_no_belt_to_roll() {
        let same = belt(63, 63);
        assert_eq!(same.rows, (60..=66).collect::<Vec<_>>());
        assert_eq!(same.start, same.end);
        assert_eq!(same.travel(), 0);
        assert_eq!(spin_duration_ms(same.travel()), 0);
        assert!(WheelMeter::spin(CPU_LABEL, 63, 63, 0.0) == WheelMeter::rest(CPU_LABEL, 63));
    }

    #[test]
    fn every_belt_is_strictly_monotonic_and_starts_and_ends_on_its_values() {
        for from in 0..=100 {
            for to in 0..=100 {
                let belt = belt(from, to);
                assert_eq!(belt.rows[belt.start], from, "{from}->{to} start");
                assert_eq!(belt.rows[belt.end], to, "{from}->{to} end");
                assert_eq!(
                    belt.travel(),
                    (to - from).unsigned_abs().min(WHEEL_MAX_TRAVEL as u32) as usize,
                    "{from}->{to} travel"
                );
                for pair in belt.rows.windows(2) {
                    assert!(
                        pair[0] < pair[1],
                        "{from}->{to}: {:?} is not strictly monotonic",
                        belt.rows
                    );
                }
                if (to - from).unsigned_abs() as usize <= WHEEL_MAX_TRAVEL {
                    assert_eq!(belt.rows.len(), (to - from).unsigned_abs() as usize + 7);
                } else {
                    assert_eq!(belt.rows.len(), WHEEL_PAD * 2 + 6);
                    // The fillers are strictly inside the neighbours and as even as integers go.
                    let [lo, hi] = [belt.rows[4], belt.rows[7]];
                    let [f1, f2] = [belt.rows[5], belt.rows[6]];
                    assert!(lo < f1 && f1 < f2 && f2 < hi);
                    let gaps = [f1 - lo, f2 - f1, hi - f2];
                    assert!(
                        gaps.iter().max().unwrap() - gaps.iter().min().unwrap() <= 1,
                        "{from}->{to}: fillers {f1}, {f2} are not evenly spaced"
                    );
                }
            }
        }
    }

    #[test]
    fn the_seams_stay_outside_the_window_at_both_landings() {
        for from in 0..=100i32 {
            for to in 0..=100i32 {
                if from == to {
                    continue;
                }
                let belt = belt(from, to);
                for (pos, label) in [
                    (belt.start as f32, "start"),
                    (belt.end as f32, "end"),
                ] {
                    let meter = WheelMeter {
                        label: CPU_LABEL,
                        value: to,
                        rows: belt.rows.clone(),
                        pos,
                        blank: false,
                    };
                    let values: Vec<i32> = drawn_rows(&meter).into_iter().map(|r| r.1).collect();
                    for pair in values.windows(2) {
                        assert_eq!(
                            pair[1],
                            (pair[0] + 1).rem_euclid(WHEEL_VALUES),
                            "{from}->{to} {label}: a seam shows between {} and {}",
                            pair[0],
                            pair[1]
                        );
                    }
                }
            }
        }
    }

    /// The drawn rows keyed by value, for comparing two pictures without the palette.
    fn picture(meter: &WheelMeter) -> Vec<(i32, RowLayout)> {
        drawn_rows(meter)
            .into_iter()
            .map(|(_, value, layout)| (value, layout))
            .collect()
    }

    #[test]
    fn the_first_and_last_frames_are_the_resting_strips_without_a_pop() {
        for from in 0..=100i32 {
            for to in 0..=100i32 {
                if from == to {
                    continue;
                }
                let belt = belt(from, to);
                let at_start = WheelMeter {
                    label: CPU_LABEL,
                    value: to,
                    rows: belt.rows.clone(),
                    pos: belt.start as f32,
                    blank: false,
                };
                assert_eq!(
                    picture(&at_start),
                    picture(&WheelMeter::rest(CPU_LABEL, from)),
                    "{from}->{to}: the first frame differs from the rest strip of {from}"
                );
                let at_end = WheelMeter {
                    label: CPU_LABEL,
                    value: to,
                    rows: belt.rows.clone(),
                    pos: belt.end as f32,
                    blank: false,
                };
                assert_eq!(
                    picture(&at_end),
                    picture(&WheelMeter::rest(CPU_LABEL, to)),
                    "{from}->{to}: the last frame differs from the rest strip of {to}"
                );
            }
        }
    }

    /// The ink height of a digit at the wheel's fixed font size. The layout box is taller than the
    /// glyphs, so the non-overlap property measures what is actually drawn.
    fn glyph_height() -> f32 {
        rune::text::ink("0", digit_style())
            .expect("Inter digits rasterize in the wheel's style")
            .bounds[3]
    }

    #[test]
    fn no_two_visible_rows_overlap_at_any_point_of_a_belt() {
        let ink = glyph_height();
        assert!(ink > 0.0, "the glyph has ink");
        for (from, to) in [
            (75, 76),
            (75, 87),
            (87, 23),
            (0, 100),
            (100, 0),
            (50, 56),
        ] {
            let belt = belt(from, to);
            let steps = (belt.travel() as f32 / 0.05).ceil() as usize;
            for step in 0..=steps {
                let pos = belt.start as f32
                    + (belt.end as f32 - belt.start as f32) * step as f32 / steps as f32;
                let meter = WheelMeter {
                    label: CPU_LABEL,
                    value: to,
                    rows: belt.rows.clone(),
                    pos,
                    blank: false,
                };
                let rows = drawn_rows(&meter);
                for pair in rows.windows(2) {
                    let (_, _, lower) = pair[0];
                    let (_, _, upper) = pair[1];
                    let lower_bottom = lower.y + ink * lower.scale / 2.0;
                    let upper_top = upper.y - ink * upper.scale / 2.0;
                    assert!(
                        upper_top >= lower_bottom - 1e-3,
                        "{from}->{to} at pos {pos}: rows overlap ({upper_top} < {lower_bottom})"
                    );
                }
            }
        }
    }

    #[test]
    fn a_spin_takes_the_row_time_within_the_minimum_and_the_cap() {
        assert_eq!(spin_duration_ms(0), 0);
        assert_eq!(spin_duration_ms(1), WHEEL_ANIM_MS_MIN);
        assert_eq!(spin_duration_ms(2), WHEEL_ANIM_MS_MIN);
        assert_eq!(spin_duration_ms(3), 330);
        assert_eq!(spin_duration_ms(4), 440);
        assert_eq!(spin_duration_ms(5), 550);
        assert_eq!(spin_duration_ms(6), WHEEL_ANIM_MS_MAX);
        assert_eq!(spin_duration_ms(90), WHEEL_ANIM_MS_MAX);
        for rows in [3, 4, 5] {
            assert_eq!(spin_duration_ms(rows), rows as u32 * WHEEL_ROW_MS);
        }
    }

    #[test]
    fn a_long_jump_runs_for_exactly_its_five_rows() {
        let mut wheel = Wheel::new(CPU_LABEL, 75);
        assert!(wheel.set(87, 0.0));
        assert_eq!(wheel.meter().value, 87);
        assert_eq!(wheel.meter().rows, belt(75, 87).rows);
        assert_eq!(wheel.meter().pos, 3.0);
        assert!(wheel.is_spinning());
        wheel.step(0.549);
        assert!(wheel.is_spinning());
        assert!(wheel.meter().pos > 3.0 && wheel.meter().pos < 8.0);
        wheel.step(0.55);
        assert!(!wheel.is_spinning());
        assert_eq!(wheel.meter().rows, rest_rows(87));
        assert_eq!(wheel.meter().pos, WHEEL_PAD as f32);
        assert_eq!(wheel.meter().rows[WHEEL_PAD], 87);
    }

    #[test]
    fn the_target_decides_the_number_and_colour_while_the_position_moves() {
        let mut wheel = Wheel::new(CPU_LABEL, 70);
        assert!(wheel.set(71, 0.0));
        assert_eq!(wheel.meter().value, 71);
        wheel.step(0.05);
        let meter = wheel.meter();
        assert_eq!(meter.value, 71);
        // 70 -> 71 is one row, so the temporary belt starts at index 3 and ends at 4.
        assert!(meter.pos > 3.0 && meter.pos < 4.0);
        let colors = wheel_colors(true);
        assert_eq!(level_color(&colors, meter.value), colors.text_warn);
    }

    #[test]
    fn an_unchanged_target_leaves_the_wheel_at_rest() {
        let mut wheel = Wheel::new(RAM_LABEL, 88);
        assert_eq!(wheel.meter().value, 88);
        assert!(!wheel.set(88, 0.0));
        assert!(!wheel.is_spinning());
        assert!(!wheel.step(0.0));
        assert!(!wheel.step(1.0));
    }

    #[test]
    fn the_first_value_starts_without_a_spin_from_zero() {
        let wheel = Wheel::new(RAM_LABEL, 88);
        assert_eq!(wheel.meter().value, 88);
        assert_eq!(wheel.meter().rows, rest_rows(88));
        assert_eq!(wheel.meter().pos, WHEEL_PAD as f32);
        assert!(!wheel.is_spinning());
    }

    #[test]
    fn only_the_last_reading_queues_and_the_hold_keeps_the_landing_visible() {
        let mut wheel = Wheel::new(CPU_LABEL, 0);
        assert!(wheel.set(100, 0.0), "0 -> 100 starts at once");
        wheel.step(0.2);
        assert!(wheel.set(20, 0.2), "a reading mid-spin is queued");
        wheel.step(0.3);
        assert!(wheel.set(30, 0.3), "the later reading replaces it");
        wheel.step(0.55);
        assert!(!wheel.is_spinning(), "the first spin lands on its own target");
        assert_eq!(wheel.meter().value, 100);
        // The hold started at 0.55 and lasts 1.2 s: nothing may move before 1.75.
        wheel.step(1.749);
        assert!(!wheel.is_spinning(), "the hold still runs");
        assert_eq!(wheel.meter().value, 100, "the landing stays put during the hold");
        wheel.step(1.75);
        assert!(wheel.is_spinning(), "the queued reading starts after the hold");
        assert_eq!(wheel.meter().value, 30, "and it is the last one, not 20");
        wheel.step(2.31);
        assert!(!wheel.is_spinning());
        assert_eq!(wheel.meter().value, 30);
        assert_eq!(wheel.meter().rows, rest_rows(30));
    }

    #[test]
    fn a_queued_reading_equal_to_the_landing_does_not_animate_again() {
        let mut wheel = Wheel::new(CPU_LABEL, 0);
        wheel.set(100, 0.0);
        wheel.step(0.2);
        assert!(!wheel.set(100, 0.2), "already the target");
        wheel.step(0.55);
        assert!(!wheel.is_spinning());
        wheel.step(2.0);
        assert!(!wheel.is_spinning(), "the queue had nothing new to show");
        assert_eq!(wheel.meter().value, 100);
    }

    #[test]
    fn the_wait_sleeps_until_the_hold_and_wakes_for_the_queue() {
        let mut wheel = Wheel::new(CPU_LABEL, 0);
        assert_eq!(wheel.wait(0.0), None, "at rest there is nothing to wait for");
        wheel.set(100, 0.0);
        assert_eq!(wheel.wait(0.2), Some(0.0), "a spin wants every frame");
        wheel.step(0.2);
        wheel.set(30, 0.2);
        wheel.step(0.55);
        assert_eq!(wheel.wait(0.75), Some(1.0), "the hold has one second left");
        assert_eq!(wheel.wait(1.75), Some(0.0), "the queued reading is due");
        wheel.step(1.75);
        wheel.step(2.31);
        assert_eq!(wheel.wait(3.0), None, "after the second landing, rest");
    }

    #[test]
    fn a_deck_spins_both_wheels_and_then_rests() {
        let mut deck = Deck::new(63, 88);
        assert!(!deck.spinning());
        assert!(deck.set(64, 89, 0.0));
        assert!(deck.spinning());
        let mut now = 0.0;
        while deck.step(now + 1.0 / 60.0) {
            now += 1.0 / 60.0;
            assert!(now < 5.0);
        }
        assert!(!deck.spinning());
        assert_eq!(deck.cpu.meter().rows, rest_rows(64));
        assert_eq!(deck.ram.meter().rows, rest_rows(89));
        assert!(!deck.step(now + 1.0));
        assert_eq!(deck.wait(now + 1.0), None);
    }

    #[test]
    fn a_missing_reading_blanks_the_wheel_and_a_new_one_rests_on_it() {
        let mut wheel = Wheel::new(CPU_LABEL, 75);
        assert!(wheel.blank());
        let meter = wheel.meter();
        assert!(meter.blank);
        assert_eq!(meter.value, 75);
        assert!(!wheel.blank(), "already blank");
        assert!(!wheel.step(1.0), "a blank wheel needs no frames");

        assert!(wheel.set(10, 2.0));
        let meter = wheel.meter();
        assert!(!meter.blank);
        assert_eq!(meter.value, 10);
        assert_eq!(meter.rows, rest_rows(10));
        assert_eq!(meter.pos, WHEEL_PAD as f32);
        assert!(!wheel.step(2.1), "recovery rests at once, without a spin");
    }

    #[test]
    fn a_deck_takes_each_side_of_a_reading() {
        let mut deck = Deck::new(63, 88);
        assert!(deck.set_reading(
            Reading {
                cpu: None,
                ram: Some(50),
            },
            0.0
        ));
        assert!(deck.cpu.meter().blank);
        assert!(!deck.ram.meter().blank);
        assert_eq!(deck.ram.meter().value, 50);

        assert!(deck.set_reading(
            Reading {
                cpu: Some(10),
                ram: None,
            },
            1.0
        ));
        assert!(!deck.cpu.meter().blank);
        assert!(deck.ram.meter().blank);
        assert_eq!(deck.cpu.meter().value, 10);
    }
}
