//! The volume icon for the bar: a speaker body and three sound waves.
//!
//! Geometry is authored on a 24x24 grid (origin top-left) and scaled by
//! [`VOLUME_ICON_SCALE`]. The scale is measured, not guessed: the real ink box
//! (stroke and round caps included) is 15 grid units tall — the speaker body —
//! so `13.4 / 15` makes it exactly as tall as the Wi-Fi fan. The ink is wider
//! than tall, so the slot takes the resulting width.

use rune::{canvas, el, El, LineCap, Shape};

use crate::theme::palette;

/// The ink's height in points: the Wi-Fi fan's height, and what the scale targets.
pub const SLOT_H: f32 = 13.4;
/// The wave stroke width on the 24-grid; at this scale it paints ~1.16 pt, a
/// touch under the Wi-Fi fan's 1.4 pt stroke, which keeps both at one weight.
pub const WAVE_STROKE: f32 = 1.3;
/// The grid scale, measured from the real ink box: the body spans 15 grid units
/// vertically, so 13.4 / 15 gives the 13.4 pt ink height.
pub const VOLUME_ICON_SCALE: f32 = SLOT_H / 15.0;
/// The ink box's width on the grid (the outer arc reaches x=22, the body x=3,
/// plus the stroke's round cap): the slot takes this width at the scale above.
const GRID_INK_W: f32 = 19.65;
/// A hair of room so float rounding never clips the outermost wave.
const SLOT_PAD: f32 = 0.01;
/// The slot: the ink's real height, and its real width at that scale.
pub const SLOT_W: f32 = GRID_INK_W * VOLUME_ICON_SCALE + SLOT_PAD;

/// Wave radii on the 24x24 grid, centred at (12, 12).
const WAVE_RADII: [f32; 3] = [3.5, 6.75, 10.0];
/// The wave arcs sweep the horizontal, from the top point to the bottom one.
const WAVE_START: f32 = -40.0;
const WAVE_SWEEP: f32 = 80.0;
/// Wave opacities, from the speaker outward.
const WAVE_ALPHAS: [f32; 3] = [0.85, 0.55, 0.30];
/// Points per wave arc; enough to look smooth at this size.
const ARC_STEPS: usize = 16;

/// The speaker body on the grid, in order.
const BODY: [[f32; 2]; 6] = [
    [3.0, 9.0],
    [7.0, 9.0],
    [12.0, 4.5],
    [12.0, 19.5],
    [7.0, 15.0],
    [3.0, 15.0],
];

fn scaled(points: &[[f32; 2]]) -> Vec<[f32; 2]> {
    points
        .iter()
        .map(|p| [p[0] * VOLUME_ICON_SCALE, p[1] * VOLUME_ICON_SCALE])
        .collect()
}

fn wave_points(radius: f32) -> Vec<[f32; 2]> {
    let centre = [12.0 * VOLUME_ICON_SCALE, 12.0 * VOLUME_ICON_SCALE];
    crate::modules::network::arc_points(
        centre,
        radius * VOLUME_ICON_SCALE,
        WAVE_START,
        WAVE_SWEEP,
        ARC_STEPS,
    )
}

fn shift(points: &[[f32; 2]], offset: [f32; 2]) -> Vec<[f32; 2]> {
    points
        .iter()
        .map(|p| [p[0] + offset[0], p[1] + offset[1]])
        .collect()
}

/// The real ink's bounding box in scaled points, `[min_x, min_y, max_x, max_y]`:
/// the body's fill plus each wave's stroke (round caps included). Measured per
/// op so the body's fill does not gain a phantom stroke.
fn ink_bbox() -> [f32; 4] {
    let body = scaled(&BODY);
    let mut min = [f32::INFINITY, f32::INFINITY];
    let mut max = [f32::NEG_INFINITY, f32::NEG_INFINITY];
    for point in body.iter() {
        min[0] = min[0].min(point[0]);
        min[1] = min[1].min(point[1]);
        max[0] = max[0].max(point[0]);
        max[1] = max[1].max(point[1]);
    }
    let cap = WAVE_STROKE * VOLUME_ICON_SCALE / 2.0;
    for radius in WAVE_RADII {
        for point in wave_points(radius).iter() {
            min[0] = min[0].min(point[0] - cap);
            min[1] = min[1].min(point[1] - cap);
            max[0] = max[0].max(point[0] + cap);
            max[1] = max[1].max(point[1] + cap);
        }
    }
    [min[0], min[1], max[0], max[1]]
}

/// The offset that centres the ink's box inside the slot.
fn ink_offset() -> [f32; 2] {
    let bbox = ink_bbox();
    [
        SLOT_W / 2.0 - (bbox[0] + bbox[2]) / 2.0,
        SLOT_H / 2.0 - (bbox[1] + bbox[3]) / 2.0,
    ]
}

/// The wave count the bar's icon draws.
pub const ARCS: usize = 3;

/// The volume icon: a filled speaker body and up to three waves in the base ink. `arcs` (0–3) is
/// how many waves are drawn, so a muted or silent control keeps the speaker body and drops the
/// sound waves. The body stays where it is whatever the count, so only the waves switch.
pub fn view(colors: &palette::Colors, arcs: usize) -> El {
    let offset = ink_offset();
    let base = colors.base;
    let mut shape = Shape::new().fill(shift(&scaled(&BODY), offset), base);
    let arcs = arcs.min(WAVE_RADII.len());
    for (radius, alpha) in WAVE_RADII.iter().zip(WAVE_ALPHAS).take(arcs) {
        shape = shape.stroke_with(
            shift(&wave_points(*radius), offset),
            false,
            WAVE_STROKE * VOLUME_ICON_SCALE,
            LineCap::Round,
            base.alpha(alpha),
        );
    }
    el().size(SLOT_W, SLOT_H)
        .child(canvas(shape).size(SLOT_W, SLOT_H))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The real ink box, after centring it in the slot.
    fn centred_bbox() -> [f32; 4] {
        let bbox = ink_bbox();
        let offset = ink_offset();
        [
            bbox[0] + offset[0],
            bbox[1] + offset[1],
            bbox[2] + offset[0],
            bbox[3] + offset[1],
        ]
    }

    #[test]
    fn the_ink_height_is_the_wifi_fans_134() {
        // The scale is measured from the real ink box, so its height lands on 13.4 pt.
        let bbox = ink_bbox();
        assert!((bbox[3] - bbox[1] - SLOT_H).abs() < 1e-4);
        assert_eq!(SLOT_H, 13.4);
    }

    #[test]
    fn the_slot_is_the_ink_width_by_134() {
        // The ink is wider than 16.8 pt, so the slot takes the resulting width.
        let ink_w = ink_bbox()[2] - ink_bbox()[0];
        assert!((SLOT_W - SLOT_PAD - ink_w).abs() < 1e-3);
        assert!(SLOT_W > 16.8 && SLOT_W < 18.0, "slot width {}", SLOT_W);
        assert_eq!(SLOT_H, 13.4);
    }

    #[test]
    fn the_ink_is_centred_in_the_slot() {
        let bbox = centred_bbox();
        let centre = [(bbox[0] + bbox[2]) / 2.0, (bbox[1] + bbox[3]) / 2.0];
        assert!((centre[0] - SLOT_W / 2.0).abs() < 1e-6);
        assert!((centre[1] - SLOT_H / 2.0).abs() < 1e-6);
    }

    #[test]
    fn the_ink_is_within_the_slot() {
        // Never relaxed: the measured ink must fit without clipping. The 1e-5 is
        // float slop only, since the ink height equals the slot height exactly.
        const SLOP: f32 = 1e-5;
        let bbox = centred_bbox();
        assert!(bbox[0] >= -SLOP && bbox[1] >= -SLOP, "min {bbox:?}");
        assert!(bbox[2] <= SLOT_W + SLOP && bbox[3] <= SLOT_H + SLOP, "max {bbox:?}");
    }
}
