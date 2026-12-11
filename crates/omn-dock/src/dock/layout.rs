//! The dock's measurements.
//!
//! `omn-bar` is a binary crate, so nothing here can import its layout module; these numbers are
//! the dock's own and stay in one place until a third component makes sharing worth it.
//!
//! TODO(shared-theme): move the palette and the pill geometry next to the bar's when it becomes
//! a library; nothing is extracted from `omn-bar` for step 2.

/// The square each icon occupies at rest.
pub(crate) const ITEM_BASE: f32 = 40.0;
/// The square the largest icon will occupy once the dock magnifies under the pointer. Step 2
/// draws every item at [`ITEM_BASE`]; the constant is already here so the surface reserves room
/// for it.
pub(crate) const ITEM_MAX: f32 = 64.0;

/// The pill's inner padding and the gap between icons.
pub(crate) const PAD: f32 = 10.0;
pub(crate) const GAP: f32 = 8.0;
/// The five placeholder icons of step 2.
pub(crate) const ITEMS: usize = 5;

/// The visible pill, flush with the bottom edge.
pub(crate) const PILL_H: f32 = ITEM_BASE + 2.0 * PAD;
/// The pill at rest: every icon at [`ITEM_BASE`], with its gaps and paddings.
pub(crate) const PILL_W: f32 = ITEMS as f32 * ITEM_BASE + (ITEMS - 1) as f32 * GAP + 2.0 * PAD;
/// The pill's radius: a full capsule.
pub(crate) const PILL_RADIUS: f32 = PILL_H / 2.0;
/// The rounded square of one icon.
pub(crate) const ITEM_RADIUS: f32 = 11.0;

/// The space above the pill a fully magnified icon grows into. It is transparent, takes no
/// input and reserves no zone; like the bar's `TIP_ROOM`, only the visible pill counts.
pub(crate) const DOCK_HEADROOM: f32 = (ITEM_MAX - ITEM_BASE) + 6.0;
/// The overlay surface: the visible pill plus the transparent headroom.
pub(crate) const WINDOW_H: f32 = PILL_H + DOCK_HEADROOM;
/// The surface is already wide enough for every icon at [`ITEM_MAX`], so a later magnification
/// can grow the pill without resizing the layer surface; the side margins stay transparent and
/// click-through.
pub(crate) const SURFACE_W: f32 = ITEMS as f32 * ITEM_MAX + (ITEMS - 1) as f32 * GAP + 2.0 * PAD;
