//! `omn-dock`: a bottom dock for the niri compositor.
//!
//! Step 2 of the dock spike: one `wlr-layer-shell` surface per display, anchored to the bottom
//! edge and centred, drawing a pill with five static placeholder squares. It has no apps, no
//! magnification, no compositor query and no configuration yet; those come after the cost
//! measurement.
//!
//! The surface is taller than the pill: the extra space above it is transparent, takes no input
//! and reserves no zone, so a magnified icon will have room to grow without resizing the surface.
//! Only the pill is `.hit()`, and only the pill's height is reserved
//! (`exclusive_zone(ExclusiveZone::Reserve(PILL_H))`), so windows stop above the visible pill
//! rather than above the invisible headroom.
//!
//! ```sh
//! cargo run -p omn-dock
//! cargo run -p omn-dock -- --scene dock-dark --snap crates/omn-dock/snapshots/dock-dark.png \
//!   --size 372x90 --scale 2 --theme dark --at 1.0
//! scripts/verify-dock-snapshots.sh
//! ```

#![forbid(unsafe_code)]

mod dock;
mod runtime;

fn main() {
    runtime::run();
}
