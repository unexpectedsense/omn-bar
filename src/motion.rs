//! How the bar fades and lifts when it hides or shows.
//!
//! Wayland's `fade_in`/`fade_out` do nothing on its surfaces, so the bar animates itself: one
//! `Live` offset and opacity on the whole bar, then the surface unmaps. The feel is a quick
//! ease-out — a slide and fade mostly done before the eye catches it. [`CURVE`], [`LIFT`] and
//! [`SETTLE`] are the three numbers to tune.

use std::time::Duration;

use rune::{Anim, Curve, Easing, Tx};

use crate::{Bar, SURFACE};

/// How a bound value moves to its new target: a 110 ms ease-out.
const CURVE: Curve = Curve::tween(0.11, Easing::EASE_OUT);
/// Points the bar lifts as it hides; the same distance it settles back through.
const LIFT: f32 = SURFACE;
/// How long to leave the surface mapped before unmapping it: the tween's exact duration.
pub(crate) const SETTLE: Duration = Duration::from_millis(110);

/// The animation a bound value runs to its new target.
pub(crate) fn anim() -> Anim {
    Anim::new(CURVE)
}

/// One bar's hide target: lifted off the edge and faded out. Its surface unmaps a moment later,
/// once the fade has played out.
pub(crate) fn hide_target(s: &mut Bar, _tx: &mut Tx) {
    s.slide.set([0.0, -LIFT]);
    s.fade.set(0.0);
}

/// One bar's show target: back flush with the edge and opaque.
pub(crate) fn show_target(s: &mut Bar, _tx: &mut Tx) {
    s.slide.set([0.0, 0.0]);
    s.fade.set(1.0);
}
