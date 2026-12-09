//! The wheel's drawing: the window, its rows and the palette it asks for.

use std::f32::consts::{FRAC_PI_2, PI};

use rune::{Color, El, Family, TextStyle, el, row, text};

use super::*;

/// The bar's face for the wheel digits. Inter is already the bar's text face and its `tnum`
/// feature makes the figures tabular; no new font is bundled.
pub(super) const WHEEL_FAMILY: Family = Family::Named("Inter");
/// The digits are semibold, like the clock, so the central value carries without shouting.
pub(super) const WHEEL_WEIGHT: f32 = 600.0;
/// Tabular figures keep the digits from jittering as the value changes.
pub(super) const WHEEL_FEATURES: &str = "'tnum' 1";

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
pub(super) fn drawn_rows(meter: &WheelMeter) -> Vec<(usize, i32, RowLayout)> {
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
pub(super) fn digit_style() -> TextStyle {
    TextStyle::new(WHEEL_FONT_SIZE, WHEEL_WEIGHT)
        .family(WHEEL_FAMILY)
        .features(WHEEL_FEATURES)
}
