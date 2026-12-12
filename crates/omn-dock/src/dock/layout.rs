//! The dock's measurements and the magnification curve.
//!
//! Every length is a multiple of one icon size, taken from the AGS reference dock: a base icon of
//! 24 logical points, a 4-point gap, 7 points of horizontal padding, 7 above the row and 6 below
//! it, a 5-point corner radius and a 2.2 peak that the ambient expansion multiplies. The ratios
//! live at the top so the EQ test at 24 can be read against them.
//!
//! The peak is `icon * max_scale * expansion`, not `icon * max_scale`: AGS's `maxIconSize()` drops
//! the expansion and its headroom is short by that factor, so this file uses the real peak.
//!
//! `expansion` is a parameter because the two anchor modes disagree: the centred row keeps AGS's
//! 1.12 ambient growth, while the pointer-anchored row has none (`1.0`), so its surface, headroom
//! and peak are smaller. The rest row is identical in both modes; only the pointer inside changes.
//!
//! `omn-bar` is a binary crate, so nothing here can import its layout module; these numbers are
//! the dock's own and stay in one place until a third component makes sharing worth it.
//!
//! TODO(shared-theme): move the palette and the pill geometry next to the bar's when it becomes
//! a library.

use std::f32::consts::PI;

use super::{Anchor, Magnify};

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

/// The centred row's worst-case extra width, in slots: the peak (1.2) and its three neighbours
/// on each side (0.9 + 0.3 each). The centred surface is sized from this, so no pointer position
/// can widen the pill past it. The pointer row sizes itself from the bell's whole area instead
/// ([`Geometry::side_growth`]).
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
    /// The geometry of `size`-point icons at the default item count, with `expansion` as the
    /// ambient growth: [`EXPANSION`] for the centred row, `1.0` for the pointer-anchored row.
    pub(crate) fn from_icon_size(size: f32, expansion: f32) -> Self {
        Self {
            icon: size,
            items: ITEMS_DEFAULT,
            gap: size * GAP_RATIO,
            pad_x: size * PAD_RATIO,
            pad_top: size * PAD_RATIO,
            pad_bottom: size * INDICATOR_STRIP_RATIO,
            radius: size * PILL_RADIUS_RATIO,
            bottom_gap: BOTTOM_GAP,
            expansion,
            max_scale: MAX_SCALE,
            rise_factor: RISE_FACTOR,
            rise_curve: RISE_CURVE,
            radius_slots: RADIUS_SLOTS,
        }
    }

    /// The same geometry with `items` icons, for the live row and the tests.
    pub(crate) fn with_items(mut self, items: usize) -> Self {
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
    /// centred row fills this plus the horizontal padding, so the pill can never outgrow it.
    pub(crate) fn max_content_w(&self) -> f32 {
        self.icon * self.expansion * (self.items as f32 + BELL_EXCESS_SLOTS)
            + (self.items.saturating_sub(1)) as f32 * self.gap
    }

    /// The pointer row's margin on one side: the bell's whole area, `A/2 * L` (50.4 at 24 pt).
    ///
    /// The continuous map keeps the rest point under the pointer fixed and adds every icon's
    /// growth to the right of it, so the row cannot grow more than the bell's area on one side.
    /// At full bell the two borders are exactly this far from the row's rest edges, so the pill
    /// fills `pill_w + 2 * side_growth` with nothing left to clip. Unlike the rejected sampled
    /// rule there is no off-centre split to scan: the bound is the same for every pointer.
    pub(crate) fn side_growth(&self) -> f32 {
        (self.max_scale - 1.0) * 0.5 * self.radius_slots * self.pitch()
    }

    /// The overlay's width: the rest row plus the margin the active anchor can need on each
    /// side. The centred row spreads symmetrically by half the bell (`BELL_EXCESS_SLOTS`); the
    /// pointer row grows by the bell's whole area on each side. For 15 items at 24 pt the rest
    /// row is 430, the bell's area is 50.4 per side, and the pointer surface is 530.8.
    pub(crate) fn surface_w(&self) -> f32 {
        // The pointer anchor is the mode with no ambient growth (exactly 1.0); the centred row
        // always keeps AGS's 1.12.
        let margin = if self.expansion <= 1.0 {
            self.side_growth()
        } else {
            (self.max_content_w() - self.rest_content_w()) / 2.0
        };
        self.pill_w() + 2.0 * margin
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

    /// The bell's scale at a displacement `x` from the pointer, with the global gain `g`:
    /// `1` outside the falloff and `1 + g * (max_scale - 1) / 2 * (1 + cos(pi x / L))` inside.
    /// This is the derivative of [`Self::warp`]; at `g = 1` it is the AGS curve. Production
    /// draws only through the integral, so this exists for the tests that differentiate it.
    #[cfg(test)]
    pub(crate) fn curve_at(&self, x: f32, gain: f32) -> f32 {
        let l = self.radius_slots * self.pitch();
        if x.abs() >= l {
            return 1.0;
        }
        let amp = (self.max_scale - 1.0) * gain;
        1.0 + amp * 0.5 * (1.0 + (PI * x / l).cos())
    }

    /// The closed-form integral of the curve above from 0 to `x`: where the rest displacement
    /// `x` from the pointer is drawn. `X(u) = p + warp(u - p)` keeps `u = p` fixed, and its
    /// slope `curve_at(u - p)` is at least 1, so the map is strictly increasing and never
    /// overlaps.
    ///
    /// Inside the falloff the integral is `x + g*A/2 * (x + (L/pi) sin(pi x / L))`; beyond it the
    /// cosine contributes its mean `L`, so the branch is `x + sign(x) * g*A/2 * L`, which joins
    /// the cosine with the same value and slope at `x = +/- L`.
    pub(crate) fn warp(&self, x: f32, gain: f32) -> f32 {
        let l = self.radius_slots * self.pitch();
        let half = (self.max_scale - 1.0) * gain * 0.5;
        if x.abs() <= l {
            x + half * (x + (l / PI) * (PI * x / l).sin())
        } else {
            x + half * l * x.signum()
        }
    }

    /// The AGS rise of an icon drawn at `total` scale (bell times expansion).
    pub(crate) fn rise(&self, total: f32) -> f32 {
        self.rise_for(total, self.expansion)
    }

    /// [`Self::rise`] with an explicit ambient expansion. The pointer row's mapped widths have
    /// no ambient growth, so it passes `1.0`, whatever `expansion` the geometry was built with.
    fn rise_for(&self, total: f32, expansion: f32) -> f32 {
        let denom = expansion * (self.max_scale - 1.0);
        if denom <= 0.0 {
            return 0.0;
        }
        let t = ((total - expansion) / denom).clamp(0.0, 1.0);
        self.rise_factor * self.icon * total * t.powf(self.rise_curve)
    }

    /// The settled layout for `pointer` with the row centred: what each icon draws (bell,
    /// expansion, slide and rise), where the pill draws, and the band that takes input. A pure
    /// function of the pointer's x; [`Self::pose_with`] adds the anchor choice.
    pub(crate) fn pose(&self, pointer: Option<f32>, mode: Magnify) -> Pose {
        self.pose_with(pointer, mode, Anchor::Center)
    }

    /// The settled layout for `pointer` with `anchor`. [`Anchor::Center`] centres the row on the
    /// surface (the step-2 behaviour). [`Anchor::Pointer`] keeps the rest point under the pointer
    /// fixed through the continuous map. `pointer` and the rest row are in surface points.
    pub(crate) fn pose_with(&self, pointer: Option<f32>, mode: Magnify, anchor: Anchor) -> Pose {
        self.pose_gain(pointer, mode, anchor, 1.0)
    }

    /// [`Self::pose_with`] with the pointer row's global gain: `0` draws the rest row, `1` the
    /// settled bell. Only the map's amplitude scales with `gain`; the pointer itself does not.
    pub(crate) fn pose_gain(
        &self,
        pointer: Option<f32>,
        mode: Magnify,
        anchor: Anchor,
        gain: f32,
    ) -> Pose {
        if mode == Magnify::Full
            && anchor == Anchor::Pointer
            && let Some(x) = pointer
        {
            return self.warped(x, gain, &self.item_rects(), &self.pill_rect());
        }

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
                let (pill, slots, offsets) = self.centred_row(&widths, &rest_items, &rises);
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

    /// The centred row: the step-2 layout. The pill widens symmetrically around the surface's
    /// centre, so the two ends spread together.
    fn centred_row(
        &self,
        widths: &[f32],
        rest_items: &[[f32; 4]],
        rises: &[f32],
    ) -> ([f32; 4], Vec<[f32; 2]>, Vec<[f32; 2]>) {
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
        (pill, slots, offsets)
    }

    /// The mapped pointer row: every rest coordinate `u` draws at `p + warp(u - p)`, so `p`
    /// itself stays put. An icon's slot is the post-image of its rest interval, `[X(left),
    /// X(right)]`: its width is the interval average of the bell, its centre the midpoint of the
    /// drawn interval, and the gap between two icons is the post-image of the rest 4 pt gap, so
    /// gaps grow with the same curve and never shrink. The pill borders are the post-image of the
    /// first icon's rest left edge minus `pad_x` and the last one's rest right edge plus `pad_x`.
    ///
    /// The rise reads the drawn width as its scale, so the item under the pointer is square and
    /// rises like the centred row's peak. The mapped peak is slightly under `max_scale`
    /// (`52.32` of `52.8` at 24 pt) because it averages the cosine over the 24 pt interval.
    fn warped(&self, p: f32, gain: f32, rest_items: &[[f32; 4]], rest_pill: &[f32; 4]) -> Pose {
        let pitch = self.pitch();
        let first = rest_items[0][0];
        let last_right = rest_items[self.items - 1][0] + rest_items[self.items - 1][2];
        let x = |u: f32| p + self.warp(u - p, gain);

        let mut scales = Vec::with_capacity(self.items);
        let mut widths = Vec::with_capacity(self.items);
        let mut slots = Vec::with_capacity(self.items);
        let mut offsets = Vec::with_capacity(self.items);
        let mut rises = Vec::with_capacity(self.items);
        for (i, rest) in rest_items.iter().enumerate() {
            let left = x(first + i as f32 * pitch);
            let right = x(first + i as f32 * pitch + self.icon);
            let width = (right - left).max(0.0);
            let centre = (left + right) / 2.0;
            let scale = width / self.icon;
            let rise = self.rise_for(scale, 1.0);
            scales.push(scale);
            widths.push(width);
            slots.push([centre, width]);
            offsets.push([centre - (rest[0] + rest[2] / 2.0), -rise]);
            rises.push(rise);
        }
        let left = x(first) - self.pad_x;
        let right = x(last_right) + self.pad_x;
        let pill = [left, rest_pill[1], right - left, rest_pill[3]];
        let band = self.band(pill, rest_items, &widths, &slots, &rises);
        let total = scales.clone();
        Pose {
            bell: scales,
            expansion: 1.0,
            total,
            offsets,
            pill,
            band,
            slots,
            rises,
        }
    }

    /// The rest item whose slot contains `x` and the fraction of it left of `x`. A slot is one
    /// pitch (icon plus gap); inside the gap `f` clamps to 1. This split belonged to the rejected
    /// sampled rule; the continuous map does not read it, and it stays for the comparison test.
    #[cfg(test)]
    pub(crate) fn anchor_at(&self, x: f32) -> (usize, f32) {
        let first = self.pill_rect()[0] + self.pad_x;
        let u = (x - first) / self.pitch();
        let last = self.items - 1;
        let k = if u <= 0.0 {
            0
        } else if u >= last as f32 {
            last
        } else {
            u.floor() as usize
        };
        let icon_left = first + k as f32 * self.pitch();
        let f = ((x - icon_left) / self.icon).clamp(0.0, 1.0);
        (k, f)
    }

    /// The input band: the union of the rest pill, the drawn pill and every drawn icon, rise
    /// included, so the pointer can rest on a magnified icon above the pill without leaving the
    /// dock and collapsing the curve. At rest it is exactly the pill.
    ///
    /// The rest pill is part of the union because the continuous map slides the drawn pill with
    /// the pointer: a pointer that enters on the 7 pt padding at either end would otherwise fall
    /// outside the band as the near border moves away, and the row would collapse under it. The
    /// rest pill is invisible and always inside the surface; the centred row's widening pill
    /// already contains it, so this changes nothing there.
    #[allow(clippy::too_many_arguments)]
    fn band(
        &self,
        pill: [f32; 4],
        items: &[[f32; 4]],
        widths: &[f32],
        slots: &[[f32; 2]],
        rises: &[f32],
    ) -> [f32; 4] {
        let rest = self.pill_rect();
        let mut left = pill[0].min(rest[0]);
        let mut right = (pill[0] + pill[2]).max(rest[0] + rest[2]);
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
    /// The scale each icon draws at before expansion: the pointwise cosine in the centred row,
    /// the interval average of the mapped row. The view reads it as the square's scale.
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
        Self::from_icon_size(ICON_DEFAULT, EXPANSION)
    }
}
