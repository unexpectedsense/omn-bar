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
//! [`view()`] paints one wheel and [`block`] the labelled CPU/RAM pair. It owns no colour:
//! [`wheel_colors`] turns the dark or light theme into every token the view paints with.

mod colors;
mod state;
mod view;

pub use colors::{WHEEL_CRITICAL_AT, WHEEL_WARN_AT, WheelColors, wheel_colors};
// The whole list is the module's documented interface, even where only the tests name an item:
// `crate::modules::usage::wheel::…` must keep resolving after the split, so the allow stays here with it.
#[allow(unused_imports)]
pub use state::{
    Belt, CPU_LABEL, CPU_VALUE, Deck, Direction, RAM_LABEL, RAM_VALUE, WHEEL_ANIM_MS_MAX,
    WHEEL_ANIM_MS_MIN, WHEEL_HOLD_MS, WHEEL_MAX_TRAVEL, WHEEL_PAD, WHEEL_ROW_MS,
    WHEEL_SPIN_EASING, WHEEL_VALUES, Wheel, WheelMeter, belt, spin_duration_ms,
};
#[allow(unused_imports)]
pub use view::{
    RowLayout, block, level_color, row_layout, row_layout_with, row_opacity, shown_value, view,
    window_rect,
};

use std::f32::consts::PI;

use rune::{Family, TextStyle};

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

#[cfg(test)]
mod tests;
