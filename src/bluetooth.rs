//! The Bluetooth icon for the bar: the classic bound-rune glyph, drawn as one
//! stroked polyline on Rune's `canvas` — no SVG, no image.
//!
//! Geometry is authored on a 24x24 grid and scaled by [`SCALE`]. The scale is
//! measured, not guessed: the real ink box (stroke and round joins included) is
//! what must land on the bar's 13.4 pt ink height, at the Wi-Fi fan's 1.4 pt
//! stroke weight.

use rune::{canvas, el, El, LineCap, Shape};

use crate::palette;

/// The ink's height in points: the Wi-Fi fan's height, and what the scale targets.
pub const SLOT_H: f32 = 13.4;
/// The stroke weight in points, exactly the Wi-Fi fan's; it is not scaled, so the
/// glyph keeps one weight with the fan at any slot height.
pub const STROKE: f32 = 1.4;
/// A hair of room so float rounding never clips the glyph's edge.
const SLOT_PAD: f32 = 0.01;

/// The glyph on the grid, in order: one open polyline, Lucide's Bluetooth rune,
/// verbatim. Down-right from the upper left, through the spine's centre, to the
/// lower-right vertex; in to the bottom tip; straight up the spine to the top tip;
/// out to the upper-right vertex; and back down-left through the centre to the
/// lower left. Both diagonals pass through `(12, 12)`, the middle of the spine:
/// that crossing is the glyph's whole face, and the rune is tall and narrow —
/// wider proportions read as a star, not a rune.
const GLYPH: [[f32; 2]; 6] = [
    [7.0, 7.0],
    [17.0, 17.0],
    [12.0, 22.0],
    [12.0, 2.0],
    [17.0, 7.0],
    [7.0, 17.0],
];

/// The spine on the grid, tip to tip, in grid units: Lucide's 2→22.
const SPINE: f32 = 20.0;
/// The stroke on the grid: the point weight divided by the scale, so it lands on
/// [`STROKE`] in points.
const GRID_STROKE: f32 = STROKE / SCALE;
/// The ink box's height on the grid, stroke included: the spine runs 2→22, and
/// the round join at each end adds half the stroke beyond it.
const GRID_INK_HEIGHT: f32 = SPINE + GRID_STROKE;
/// The ink box's width on the grid: from the left corners (x=7) to the right
/// vertices (x=17), plus the stroke's round joins on both sides.
const GRID_INK_WIDTH: f32 = (17.0 - 7.0) + GRID_STROKE;

/// The grid scale, measured from the real ink box: 13.4 pt of ink over
/// [`GRID_INK_HEIGHT`] grid units, with [`STROKE`] of that being the stroke itself.
pub const SCALE: f32 = (SLOT_H - STROKE) / SPINE;
/// The slot: the ink's real height, and its real width at that scale.
pub const SLOT_W: f32 = GRID_INK_WIDTH * SCALE + SLOT_PAD;

fn scaled(points: &[[f32; 2]]) -> Vec<[f32; 2]> {
    points
        .iter()
        .map(|p| [p[0] * SCALE, p[1] * SCALE])
        .collect()
}

fn shift(points: &[[f32; 2]], offset: [f32; 2]) -> Vec<[f32; 2]> {
    points
        .iter()
        .map(|p| [p[0] + offset[0], p[1] + offset[1]])
        .collect()
}

/// The real ink's bounding box in scaled points, `[min_x, min_y, max_x, max_y]`:
/// the path's extremes plus the stroke's round joins and caps.
fn ink_bbox() -> [f32; 4] {
    let cap = GRID_STROKE * SCALE / 2.0;
    let scaled = scaled(&GLYPH);
    let mut min = [f32::INFINITY, f32::INFINITY];
    let mut max = [f32::NEG_INFINITY, f32::NEG_INFINITY];
    for point in &scaled {
        min[0] = min[0].min(point[0] - cap);
        min[1] = min[1].min(point[1] - cap);
        max[0] = max[0].max(point[0] + cap);
        max[1] = max[1].max(point[1] + cap);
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

/// The Bluetooth icon: the bound rune stroked in the base ink. Decorative for
/// now — the temporary text button still launches bluetuith; this slot gains
/// its own behaviour with the bar's Bluetooth.
pub fn view(colors: &palette::Colors) -> El {
    let offset = ink_offset();
    let shape = Shape::new().stroke_with(
        shift(&scaled(&GLYPH), offset),
        false,
        STROKE,
        LineCap::Round,
        colors.base,
    );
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
    fn the_ink_height_is_134() {
        // The scale is measured from the real ink box, so its height lands on 13.4 pt.
        let bbox = ink_bbox();
        assert!((bbox[3] - bbox[1] - SLOT_H).abs() < 1e-4);
        assert_eq!(SLOT_H, 13.4);
    }

    #[test]
    fn the_slot_holds_the_measured_ink() {
        // The slot takes the ink's own width, so the row's gaps are not padded by empty box.
        let ink_w = ink_bbox()[2] - ink_bbox()[0];
        assert!((SLOT_W - SLOT_PAD - ink_w).abs() < 1e-3);
        assert!(SLOT_W > 0.0, "slot width {}", SLOT_W);
    }

    #[test]
    fn the_ink_is_centred_in_the_slot() {
        let bbox = centred_bbox();
        let centre = [(bbox[0] + bbox[2]) / 2.0, (bbox[1] + bbox[3]) / 2.0];
        assert!((centre[0] - SLOT_W / 2.0).abs() < 1e-6);
        assert!((centre[1] - SLOT_H / 2.0).abs() < 1e-6);
    }

    #[test]
    fn the_two_diagonals_cross_on_the_spine() {
        // The rune reads as the classic bowtie only while both diagonals pass through the
        // spine's middle. Diagonals that run nearly parallel fuse the right side into one
        // blob, which reads as a clipped, oversized glyph — exactly the bug this test pins.
        let (x, y) = intersection(GLYPH[0], GLYPH[1], GLYPH[4], GLYPH[5]);
        assert!((x - 12.0).abs() < 0.2, "the diagonals cross at x {x}");
        assert!((y - 12.0).abs() < 0.2, "the diagonals cross at y {y}");
    }

    #[test]
    fn the_rune_is_tall_and_narrow_with_the_fans_stroke() {
        // The stroke lands on the Wi-Fi fan's 1.4 pt exactly.
        assert!((GRID_STROKE * SCALE - 1.4).abs() < 1e-5);
        // Lucide's rune is about 0.55 of its height across. Anything near square reads as a
        // star at bar size, which is what an over-wide authoring grid produced.
        let ink_w = ink_bbox()[2] - ink_bbox()[0];
        let aspect = ink_w / SLOT_H;
        assert!((0.53..0.57).contains(&aspect), "aspect {aspect}");
    }

    /// Where the segments `a`–`b` and `c`–`d` meet.
    fn intersection(a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2]) -> (f32, f32) {
        let den = (a[0] - b[0]) * (c[1] - d[1]) - (a[1] - b[1]) * (c[0] - d[0]);
        let t = ((a[0] - c[0]) * (c[1] - d[1]) - (a[1] - c[1]) * (c[0] - d[0])) / den;
        (a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1]))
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
