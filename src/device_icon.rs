//! The Lucide glyphs beside the sound card's outputs, drawn as Rune strokes.
//!
//! Every icon is authored on Lucide's 24x24 grid and stretched by `Shape::view_box` to one shared
//! 16 pt slot, so the three keep the same stroke scale; the slot then paints the glyph with a
//! [`Shape`] and no colour of its own.

use rune::{Color, El, LineCap, Shape, canvas};

/// The icon's slot beside an output name, the same box the placeholder square used.
pub const SLOT: f32 = 16.0;
/// Lucide's authored grid.
pub const GRID: f32 = 24.0;
/// The one scale every icon uses to fit the slot.
pub const SCALE: f32 = SLOT / GRID;
/// Lucide's 2 pt stroke on the grid, in the slot's points.
pub const STROKE: f32 = 2.0 * SCALE;
/// Half of Lucide's stroke, in grid units, for ink bounds.
const HALF_STROKE: f32 = 1.0;

/// A device glyph from Lucide, one per output kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceIcon {
    Speaker,
    Headphones,
    Monitor,
}

// The reference geometry, verbatim from Lucide's 24x24 grid. The two `<rect>`s are written as
// their equivalent rounded-rect path data (same corners, same size); the speaker's two `h.01`
// dots are filled circles of radius 1 so they survive round caps.
const SPEAKER_BODY: &str = "M6 2h12a2 2 0 0 1 2 2v16a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2Z";
const SPEAKER_CONE: &str = "M8 14a4 4 0 1 0 8 0a4 4 0 1 0-8 0Z";
const SPEAKER_DOT_TOP: &str = "M11 6a1 1 0 1 0 2 0a1 1 0 1 0-2 0Z";
const SPEAKER_DOT_MIDDLE: &str = "M11 14a1 1 0 1 0 2 0a1 1 0 1 0-2 0Z";
const HEADPHONES: &str = "M3 14h3a2 2 0 0 1 2 2v3a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-7a9 9 0 0 1 18 0v7a2 2 0 0 1-2 2h-1a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2h3";
const MONITOR_BODY: &str = "M4 3h16a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Z";
const MONITOR_STAND: &str = "M8 21h8M12 17v4";

/// The path geometry's bounds on the grid, `[left, top, right, bottom]`, without the stroke.
fn geometry_bounds(icon: DeviceIcon) -> [f32; 4] {
    match icon {
        DeviceIcon::Speaker => [4.0, 2.0, 20.0, 22.0],
        DeviceIcon::Headphones => [3.0, 3.0, 21.0, 21.0],
        DeviceIcon::Monitor => [2.0, 3.0, 22.0, 21.0],
    }
}

/// The glyph painted in `color`, in a [`SLOT`]-sized box; the grid's own margins keep every
/// glyph centred, so the slot never clips the ink.
pub fn view(icon: DeviceIcon, color: Color) -> El {
    debug_assert!(
        {
            let [l, t, r, b] = ink_box(icon);
            l >= 0.0 && t >= 0.0 && r <= GRID && b <= GRID
        },
        "the glyph's ink stays inside the 24 grid"
    );
    canvas(icon.shape(color)).size(SLOT, SLOT)
}

/// The icon's ink box on the grid, stroke included: `[left, top, right, bottom]` in grid units.
pub fn ink_box(icon: DeviceIcon) -> [f32; 4] {
    let [l, t, r, b] = geometry_bounds(icon);
    [l - HALF_STROKE, t - HALF_STROKE, r + HALF_STROKE, b + HALF_STROKE]
}

impl DeviceIcon {
    /// Every stroke and fill of this glyph, in the grid's coordinates. [`Shape::view_box`]
    /// stretches the grid to the slot and leaves the stroke width in points, so the three icons
    /// keep one weight.
    pub fn shape(self, color: Color) -> Shape {
        match self {
            DeviceIcon::Speaker => Shape::new()
                .stroke_svg(SPEAKER_BODY, STROKE, LineCap::Round, color)
                .stroke_svg(SPEAKER_CONE, STROKE, LineCap::Round, color)
                .fill_svg(SPEAKER_DOT_TOP, color)
                .fill_svg(SPEAKER_DOT_MIDDLE, color),
            DeviceIcon::Headphones => {
                Shape::new().stroke_svg(HEADPHONES, STROKE, LineCap::Round, color)
            }
            DeviceIcon::Monitor => Shape::new()
                .stroke_svg(MONITOR_BODY, STROKE, LineCap::Round, color)
                .stroke_svg(MONITOR_STAND, STROKE, LineCap::Round, color),
        }
        .view_box(GRID, GRID)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [DeviceIcon; 3] = [DeviceIcon::Speaker, DeviceIcon::Headphones, DeviceIcon::Monitor];

    #[test]
    fn every_icon_fits_its_sixteen_point_slot() {
        assert_eq!(SLOT, 16.0);
        for icon in ALL {
            let ink = ink_box(icon);
            let scaled = [
                ink[0] * SCALE,
                ink[1] * SCALE,
                ink[2] * SCALE,
                ink[3] * SCALE,
            ];
            assert!(scaled[0] >= 0.0 && scaled[1] >= 0.0, "{icon:?} overflows");
            assert!(
                scaled[2] <= SLOT && scaled[3] <= SLOT,
                "{icon:?} is clipped by the slot"
            );
            // Centred by its real ink box, so a narrow glyph still sits in the middle.
            assert!(
                ((scaled[0] + scaled[2]) / 2.0 - SLOT / 2.0).abs() < 1e-4,
                "{icon:?} is off-centre across"
            );
            assert!(
                ((scaled[1] + scaled[3]) / 2.0 - SLOT / 2.0).abs() < 1e-4,
                "{icon:?} is off-centre down"
            );
        }
    }

    #[test]
    fn the_three_icons_share_one_stroke_scale() {
        assert!((SCALE - 16.0 / 24.0).abs() < 1e-6);
        assert!((STROKE - 4.0 / 3.0).abs() < 1e-6, "2 pt on the grid");
    }

    #[test]
    fn the_speaker_is_narrower_than_the_slot_but_keeps_its_scale() {
        let ink = ink_box(DeviceIcon::Speaker);
        let width = (ink[2] - ink[0]) * SCALE;
        assert!(width < SLOT && width > 10.0, "speaker ink is {width} pt wide");
    }

    #[test]
    fn the_monitor_ink_is_about_fourteen_by_thirteen() {
        let ink = ink_box(DeviceIcon::Monitor);
        let width = (ink[2] - ink[0]) * SCALE;
        let height = (ink[3] - ink[1]) * SCALE;
        assert!((13.0..16.0).contains(&width), "monitor ink is {width} pt wide");
        assert!((12.0..16.0).contains(&height), "monitor ink is {height} pt tall");
    }

    #[test]
    fn the_component_authors_no_colour() {
        let source = include_str!("device_icon.rs")
            .split("#[cfg(test)]")
            .next()
            .expect("the component's own source");
        assert!(!source.contains("color::hex"), "no hex decoder");
        assert!(!has_colour_literal(source), "no colour literal");
    }

    /// A `#` followed by six hex digits, the shape of an authored colour.
    fn has_colour_literal(source: &str) -> bool {
        source.match_indices('#').any(|(at, _)| {
            let digits: String = source[at + 1..].chars().take(6).collect();
            digits.len() == 6 && digits.chars().all(|c| c.is_ascii_hexdigit())
        })
    }
}