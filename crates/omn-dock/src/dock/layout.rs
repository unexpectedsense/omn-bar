//! The dock's measurements and the magnification curve.
//!
//! Every length is a multiple of one icon size, taken from the AGS reference dock: a base icon of
//! 24 logical points, a 4-point gap, 7 points of horizontal padding, 7 above the row and 6 below
//! it, a 5-point corner radius and a 2.2 peak that the 1.12 base expansion multiplies. The ratios
//! live at the top so the EQ test at 24 can be read against them.
//!
//! The peak is `icon * max_scale * expansion`, not `icon * max_scale`: AGS's `maxIconSize()` drops
//! the expansion and its headroom is short by that factor, so this file uses the real peak.
//!
//! `omn-bar` is a binary crate, so nothing here can import its layout module; these numbers are
//! the dock's own and stay in one place until a third component makes sharing worth it.
//!
//! TODO(shared-theme): move the palette and the pill geometry next to the bar's when it becomes
//! a library.

use std::f32::consts::PI;

use super::Magnify;

/// The icon size, in logical points, the dock uses with no environment override.
pub(crate) const ICON_DEFAULT: f32 = 24.0;
/// The accepted icon sizes: below 16 the labels stop reading, above 96 the row stops fitting.
pub(crate) const ICON_MIN: f32 = 16.0;
pub(crate) const ICON_MAX: f32 = 96.0;
/// The number of items with no environment override: large enough to show the whole bell and
/// both truncated ends.
pub(crate) const ITEMS_DEFAULT: usize = 15;
pub(crate) const ITEMS_MIN: usize = 1;
pub(crate) const ITEMS_MAX: usize = 60;

// The AGS proportions, all measured against one base icon. `gap 4`, `pad 7`, `bottom 6` and
// `radius 5` at base 24 are exactly these ratios.
pub(crate) const GAP_RATIO: f32 = 4.0 / 24.0;
pub(crate) const PAD_RATIO: f32 = 7.0 / 24.0;
/// The strip under the icons: 2 points of gap, the 3-point running-app dot and 1 point to the
/// pill's edge. It is a constant of its own even though the dots are not drawn yet.
pub(crate) const INDICATOR_STRIP_RATIO: f32 = 6.0 / 24.0;
/// The pill is a rounded rectangle, not a capsule: AGS's effective radius is 5 at base 24.
pub(crate) const PILL_RADIUS_RATIO: f32 = 5.0 / 24.0;
/// The placeholder square's radius, kept from step 2.
pub(crate) const ITEM_RADIUS_RATIO: f32 = 0.28;

/// The curve's peak in slots: the icon under the pointer reaches `MAX_SCALE` before expansion.
pub(crate) const MAX_SCALE: f32 = 2.2;
/// The macOS-like growth of every icon while the pointer is inside, with its own slower easing.
pub(crate) const EXPANSION: f32 = 1.12;
/// The vertical elevation at the peak, as a fraction of the drawn icon, and its curve exponent.
pub(crate) const RISE_FACTOR: f32 = 0.12;
pub(crate) const RISE_CURVE: f32 = 1.5;
/// The falloff radius in slots (one slot is a base icon plus a gap), as in AGS.
pub(crate) const RADIUS_SLOTS: f32 = 3.0;
/// The transparent distance between the pill and the bottom edge. AGS sits flush; a different
/// value only grows the surface.
pub(crate) const BOTTOM_GAP: f32 = 0.0;

/// The bell's worst-case extra width, in slots: the peak (1.2) and its three neighbours on each
/// side (0.9 + 0.3 each). The surface is sized from this, so no pointer position can widen the
/// pill past it.
const BELL_EXCESS_SLOTS: f32 = 3.6;

/// One geometry: every measurement derived from one icon size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Geometry {
    /// The square each icon occupies at rest, in points.
    pub(crate) icon: f32,
    pub(crate) items: usize,
    pub(crate) gap: f32,
    /// The pill's horizontal padding, on both sides.
    pub(crate) pad_x: f32,
    /// The padding between the icon's top and the pill's top.
    pub(crate) pad_top: f32,
    /// The indicator strip under the icons, between their bottom and the pill's bottom.
    pub(crate) pad_bottom: f32,
    pub(crate) radius: f32,
    pub(crate) bottom_gap: f32,
    pub(crate) expansion: f32,
    pub(crate) max_scale: f32,
    pub(crate) rise_factor: f32,
    pub(crate) rise_curve: f32,
    pub(crate) radius_slots: f32,
}

impl Geometry {
    /// The geometry of `size`-point icons at the default item count.
    pub(crate) fn from_icon_size(size: f32) -> Self {
        Self {
            icon: size,
            items: ITEMS_DEFAULT,
            gap: size * GAP_RATIO,
            pad_x: size * PAD_RATIO,
            pad_top: size * PAD_RATIO,
            pad_bottom: size * INDICATOR_STRIP_RATIO,
            radius: size * PILL_RADIUS_RATIO,
            bottom_gap: BOTTOM_GAP,
            expansion: EXPANSION,
            max_scale: MAX_SCALE,
            rise_factor: RISE_FACTOR,
            rise_curve: RISE_CURVE,
            radius_slots: RADIUS_SLOTS,
        }
    }

    /// The same geometry with `items` icons, for the live row and the tests.
    pub(crate) const fn with_items(mut self, items: usize) -> Self {
        self.items = items;
        self
    }

    /// The tallest drawn icon: the real peak, expansion included.
    pub(crate) fn peak(&self) -> f32 {
        self.icon * self.max_scale * self.expansion
    }

    /// The elevation of the tallest icon above its rest top.
    pub(crate) fn rise_max(&self) -> f32 {
        self.rise_factor * self.peak()
    }

    /// The pill: the icon plus the asymmetric padding.
    pub(crate) fn pill_h(&self) -> f32 {
        self.icon + self.pad_top + self.pad_bottom
    }

    /// The transparent room above the pill a magnified, risen icon grows into.
    pub(crate) fn headroom(&self) -> f32 {
        (self.peak() + self.rise_max() - (self.icon + self.pad_top)).max(0.0)
    }

    /// The overlay's height: headroom, pill and bottom gap.
    pub(crate) fn window_h(&self) -> f32 {
        self.headroom() + self.pill_h() + self.bottom_gap
    }

    /// The row at rest, gaps included.
    pub(crate) fn rest_content_w(&self) -> f32 {
        self.items as f32 * self.icon + (self.items.saturating_sub(1)) as f32 * self.gap
    }

    /// The pill at rest.
    pub(crate) fn pill_w(&self) -> f32 {
        self.rest_content_w() + 2.0 * self.pad_x
    }

    /// The widest the row can draw: every icon at the expanded peak plus the whole bell. The
    /// surface is this plus the horizontal padding, so the pill can never outgrow it.
    pub(crate) fn max_content_w(&self) -> f32 {
        self.icon * self.expansion * (self.items as f32 + BELL_EXCESS_SLOTS)
            + (self.items.saturating_sub(1)) as f32 * self.gap
    }

    /// The overlay's width: the worst-case row plus the pill's padding.
    pub(crate) fn surface_w(&self) -> f32 {
        self.max_content_w() + 2.0 * self.pad_x
    }

    /// One slot: the pitch between two rest icon centres.
    pub(crate) fn pitch(&self) -> f32 {
        self.icon + self.gap
    }

    /// How far the curve reaches from a rest centre, in points. The falloff itself works in
    /// slots; the tests read the reach to check where the bell rests.
    #[cfg(test)]
    pub(crate) fn reach(&self) -> f32 {
        self.radius_slots * self.pitch()
    }

    /// The rounded square of one placeholder icon.
    pub(crate) fn item_radius(&self) -> f32 {
        self.icon * ITEM_RADIUS_RATIO
    }

    /// The pill at rest, in surface points: `[x, y, w, h]`.
    pub(crate) fn pill_rect(&self) -> [f32; 4] {
        let w = self.pill_w();
        [
            (self.surface_w() - w) / 2.0,
            self.headroom(),
            w,
            self.pill_h(),
        ]
    }

    /// The rest squares, left to right, in surface points.
    pub(crate) fn item_rects(&self) -> Vec<[f32; 4]> {
        let pill = self.pill_rect();
        (0..self.items)
            .map(|i| {
                [
                    pill[0] + self.pad_x + i as f32 * self.pitch(),
                    pill[1] + self.pad_top,
                    self.icon,
                    self.icon,
                ]
            })
            .collect()
    }

    /// The rest centre of icon `i`, in surface points.
    pub(crate) fn item_center(&self, i: usize) -> f32 {
        let r = self.item_rects()[i];
        r[0] + r[2] / 2.0
    }

    /// The AGS cosine falloff (before expansion), measured from the icon's rest centre:
    /// `1` at and beyond the radius, `max_scale` under the pointer.
    pub(crate) fn bell_at(&self, pointer: f32, i: usize) -> f32 {
        let d = (pointer - self.item_center(i)).abs() / self.pitch();
        if d >= self.radius_slots {
            return 1.0;
        }
        let amp = self.max_scale - 1.0;
        1.0 + amp * 0.5 * (1.0 + (PI * d / self.radius_slots).cos())
    }

    /// One bell value per icon; `None` (the pointer away) rests them all at 1.
    pub(crate) fn bell(&self, pointer: Option<f32>) -> Vec<f32> {
        match pointer {
            None => vec![1.0; self.items],
            Some(x) => (0..self.items).map(|i| self.bell_at(x, i)).collect(),
        }
    }

    /// The AGS rise of an icon drawn at `total` scale (bell times expansion).
    pub(crate) fn rise(&self, total: f32) -> f32 {
        let denom = self.expansion * (self.max_scale - 1.0);
        if denom <= 0.0 {
            return 0.0;
        }
        let t = ((total - self.expansion) / denom).clamp(0.0, 1.0);
        self.rise_factor * self.icon * total * t.powf(self.rise_curve)
    }

    /// The settled layout for `pointer`: what each icon draws (bell, expansion, slide and rise),
    /// where the pill draws, and the band that takes input. A pure function of the pointer's x.
    pub(crate) fn pose(&self, pointer: Option<f32>, mode: Magnify) -> Pose {
        let expansion = if pointer.is_some() {
            self.expansion
        } else {
            1.0
        };
        let bell = self.bell(pointer);
        let total: Vec<f32> = bell.iter().map(|b| b * expansion).collect();
        let rest_items = self.item_rects();
        let rest_pill = self.pill_rect();
        let rises: Vec<f32> = total.iter().map(|t| self.rise(*t)).collect();

        match mode {
            Magnify::Full => {
                let widths: Vec<f32> = total.iter().map(|t| self.icon * t).collect();
                let content: f32 = widths.iter().sum::<f32>() + (self.items - 1) as f32 * self.gap;
                let start = (self.surface_w() - content) / 2.0;
                let mut slots = Vec::with_capacity(self.items);
                let mut offsets = Vec::with_capacity(self.items);
                let mut cursor = start;
                for (i, width) in widths.iter().enumerate() {
                    let center = cursor + width / 2.0;
                    slots.push([center, *width]);
                    let rest_center = rest_items[i][0] + rest_items[i][2] / 2.0;
                    offsets.push([center - rest_center, -rises[i]]);
                    cursor += width + self.gap;
                }
                let pill_w = content + 2.0 * self.pad_x;
                let pill = [
                    (self.surface_w() - pill_w) / 2.0,
                    self.headroom(),
                    pill_w,
                    self.pill_h(),
                ];
                let band = self.band(pill, &rest_items, &widths, &slots, &rises);
                Pose {
                    bell,
                    expansion,
                    total,
                    offsets,
                    pill,
                    band,
                    slots,
                    rises,
                }
            }
            Magnify::InPlace => {
                let widths: Vec<f32> = total.iter().map(|t| self.icon * t).collect();
                let slots: Vec<[f32; 2]> = rest_items
                    .iter()
                    .zip(&widths)
                    .map(|(r, w)| [r[0] + r[2] / 2.0, *w])
                    .collect();
                let offsets: Vec<[f32; 2]> = (0..self.items).map(|i| [0.0, -rises[i]]).collect();
                let band = self.band(rest_pill, &rest_items, &widths, &slots, &rises);
                Pose {
                    bell,
                    expansion,
                    total,
                    offsets,
                    pill: rest_pill,
                    band,
                    slots,
                    rises,
                }
            }
        }
    }

    /// The input band: the union of the pill and every drawn icon, rise included, so the pointer
    /// can rest on a magnified icon above the pill without leaving the dock and collapsing the
    /// curve. At rest it is exactly the pill.
    #[allow(clippy::too_many_arguments)]
    fn band(
        &self,
        pill: [f32; 4],
        items: &[[f32; 4]],
        widths: &[f32],
        slots: &[[f32; 2]],
        rises: &[f32],
    ) -> [f32; 4] {
        let mut left = pill[0];
        let mut right = pill[0] + pill[2];
        let bottom = pill[1] + pill[3];
        let mut top = pill[1];
        for (i, rect) in items.iter().enumerate() {
            let bottom_i = rect[1] + rect[3] - rises[i];
            left = left.min(slots[i][0] - widths[i] / 2.0);
            right = right.max(slots[i][0] + widths[i] / 2.0);
            top = top.min(bottom_i - widths[i]);
        }
        [left, top, right - left, bottom - top]
    }
}

/// A settled magnification state: the drawn geometry, not the animated values.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pose {
    /// The cosine falloff before expansion, one per icon.
    pub(crate) bell: Vec<f32>,
    /// The all-icons expansion: 1 at rest, 1.12 with the pointer inside.
    pub(crate) expansion: f32,
    /// `bell[i] * expansion`, the scale each icon draws at.
    pub(crate) total: Vec<f32>,
    pub(crate) offsets: Vec<[f32; 2]>,
    pub(crate) pill: [f32; 4],
    pub(crate) band: [f32; 4],
    /// The target `[centre, width]` of each icon, used to map a press to the icon it lands on.
    pub(crate) slots: Vec<[f32; 2]>,
    /// The rise of each icon, in points.
    pub(crate) rises: Vec<f32>,
}

impl Default for Geometry {
    fn default() -> Self {
        Self::from_icon_size(ICON_DEFAULT)
    }
}
