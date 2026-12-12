//! The dock's drawing: one pill, a live row of placeholder icons and an input band.

use rune::{Cx, El, Family, PointerEvent, TextStyle, Tx, el, text};

use super::Dock;
use super::theme;
use super::{Anchor, anim_band, anim_expansion, anim_in};

/// The small index inside each placeholder square: the text-scale probe, and what makes the
/// snapshot show which icon is which.
const LABEL: TextStyle = TextStyle::new(13.0, 600.0).family(Family::Named("Inter"));

pub(crate) fn view(s: &Dock, _cx: &mut Cx<Dock>) -> El {
    let g = s.geometry;
    let rest = g.pill_rect();
    let items = g.item_rects();

    // The root draws nothing in the live dock: the headroom above the pill stays transparent,
    // takes no input (no `.hit()`) and clips whatever a magnified icon draws there.
    let mut root = el().w_full().h_full();
    if s.backdrop {
        root = root.fill(theme::snapshot_backdrop());
    }

    // A headless capture paints the settled pose directly: a snapshot renders one frame, and a
    // `Live` snapped before the tree attaches reaches the paint on the next one. Scenes set
    // `backdrop`, so it doubles as the "captured, not animated" switch. The live dock keeps the
    // bindings, and its motion is covered by the render tests.
    let settled = s.backdrop;
    // An exit scene paints a frozen pose taken from a real animated run: every value below is
    // what that run presented, so the capture and the live frame agree.
    let capture = s.capture.as_ref();
    let frozen = settled || capture.is_some();

    // The pill behind the row. Its live rect widens with the curve in full mode and stays at rest
    // in place mode; the fill is the dark panel or the opt-in white glass, and the hairline is a
    // point lighter than either. The radius is AGS's 5/24, so the shape is a rounded rectangle,
    // not a capsule.
    let pill_rect = match capture {
        Some(c) => c.pill,
        None if settled => s.pill.get(),
        None => rest,
    };
    let mut pill = el()
        .key("dock-pill")
        .absolute(pill_rect[0], pill_rect[1])
        .w(pill_rect[2])
        .h(pill_rect[3])
        .fill(theme::pill(s.style.glass))
        .border(1.0, theme::border(s.style.glass))
        .radius(g.radius);
    if !frozen {
        pill = if s.anchor == Anchor::Pointer {
            // The pointer row's gain is the motion; the rect is snapped from it every frame, so
            // binding the live rect directly lets one global ramp drive it without a second
            // spring (and without the per-icon smoothing the old rule was rejected for).
            pill.live_rect(&s.pill)
        } else {
            pill.live_rect(s.pill.smooth_with(anim_in()).rest_with(s.timing.anim_out()))
        };
    }
    root = root.child(pill);

    // Each icon is three nested boxes so the two animated factors compose: the slot carries the
    // spread and the rise (neither is scaled by the expansion), the expander carries the shared
    // 1 -> 1.12 growth on its own 344 ms entry easing, and the square carries the cosine bell on
    // the 150 ms entry and the dock's exit curve.
    for (i, r) in items.iter().enumerate() {
        let mut slot = el()
            .key(format!("dock-slot-{i}"))
            .absolute(r[0], r[1])
            .w(r[2])
            .h(r[3])
            .origin(0.5, 1.0)
            // Rune snaps animated offsets to whole device pixels unless a scale or rotation is
            // above them. The pointer anchor needs the exact fractional slot position: a snapped
            // half-point would move the rest point under the pointer and open a gap in the row.
            // The centred row and its approved captures keep the snap.
            .pixel_snap(s.anchor != Anchor::Pointer);
        let mut expander = el()
            .key(format!("dock-expand-{i}"))
            .w_full()
            .h_full()
            .origin(0.5, 1.0);
        let mut square = el()
            .key(format!("dock-item-{i}"))
            .w_full()
            .h_full()
            .origin(0.5, 1.0)
            .radius(g.item_radius())
            .fill(theme::item(i))
            .items_center()
            .justify_center()
            .child(
                text(format!("{}", i + 1))
                    .key(format!("dock-label-{i}"))
                    .font(LABEL)
                    .color(theme::label()),
            );
        if let Some(c) = capture {
            let offset = c.offsets[i];
            slot = slot.offset(offset[0], offset[1]);
            expander = expander.scale(1.0);
            square = square.scale(c.scales[i]);
        } else if settled {
            let offset = s.offsets[i].get();
            slot = slot.offset(offset[0], offset[1]);
            expander = expander.scale(s.expansion.get());
            square = square.scale(s.scales[i].get());
        } else if s.anchor == Anchor::Pointer {
            // One global gain already carries the motion: bind the values the per-frame snap
            // publishes, with no spring of their own. The expander is a constant 1 here.
            slot = slot.live_offset(&s.offsets[i]);
            expander = expander.scale(1.0);
            square = square.live_scale(&s.scales[i]);
        } else {
            slot = slot.live_offset(
                s.offsets[i]
                    .smooth_with(anim_in())
                    .rest_with(s.timing.anim_out()),
            );
            expander = expander.live_scale(
                s.expansion
                    .smooth_with(anim_expansion())
                    .rest_with(s.timing.anim_base_out()),
            );
            square = square.live_scale(
                s.scales[i]
                    .smooth_with(anim_in())
                    .rest_with(s.timing.anim_out()),
            );
        }
        root = root.child(slot.child(expander.child(square)));
    }

    // The input band sits above the glass and the row but paints nothing. It is the union of the
    // pill, every drawn icon and its rise, so the pointer can stay on a magnified icon above the
    // pill without leaving the dock and collapsing the curve (the anti-flicker reset). It opens
    // instantly and reports "outside" only after the dock's exit delay, so the region is always
    // ahead of the pointer on the way in and still armed for a re-entry on the way out.
    let band_rect = match capture {
        Some(c) => c.band,
        None if settled => s.band.get(),
        None => rest,
    };
    let mut band = el()
        .key("dock-band")
        .absolute(band_rect[0], band_rect[1])
        .w(band_rect[2])
        .h(band_rect[3])
        .hit()
        .hover_delays(std::time::Duration::ZERO, s.timing.exit_delay())
        .on_pointer_move_local(moved)
        .on_hover_change(changed)
        .on_press_tx(pressed);
    if !frozen {
        band = if s.anchor == Anchor::Pointer {
            band.live_rect(&s.band)
        } else {
            band.live_rect(s.band.smooth_with(anim_band()))
        };
    }
    root.child(band)
}

fn moved(s: &mut Dock, p: PointerEvent, tx: &mut Tx) {
    s.move_pointer(p.window_x);
    tx.live_only();
    // The pointer row's gain is frame-driven: ask for the poll round that starts or continues
    // the ramp in this same frame. A poll with no ramp is quiet.
    if s.anchor == Anchor::Pointer {
        tx.request_poll();
    }
}

fn changed(s: &mut Dock, inside: bool, tx: &mut Tx) {
    if !inside {
        s.rest();
        tx.live_only();
        if s.anchor == Anchor::Pointer {
            tx.request_poll();
        }
    }
}

fn pressed(s: &mut Dock, tx: &mut Tx) {
    s.press();
    tx.live_only();
}
