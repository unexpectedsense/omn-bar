//! The headless states `--scene` renders.
//!
//! The live dock has one geometry (from `OMN_DOCK_ICON_SIZE`, `OMN_DOCK_ITEMS` and
//! `OMN_DOCK_ANCHOR`); these scenes pin the icon size, the item count, the anchor and the pointer,
//! and snap the `Live`s, so a capture never depends on `--at` or on an animation still running.
//! `dock-dark` is the golden the verify script checks; the others show the full bell, the
//! truncated bells at the ends, both rest states, the size range, the opt-in glass and the exit
//! sequence. The eight `dock-pointer-*` scenes are the pointer-anchored row at items 8, 5, 3, 2
//! and 1 and the mirrored 15, 14 and 13; they use the smaller pointer-mode surface. The six
//! `dock-exit-*` scenes run the real runtime on a 1 ms clock and freeze the presented frame at 0,
//! 60, 120, 180, 240 and 300 ms after the pointer leaves. `dock-glass` and `dock-blur` pin the
//! white 18 % fill; the compositor blur itself has no pixels in a headless frame, so the two are
//! identical.
//!
//! Each scene is captured with its own surface size (`--size`), which the verify script and the
//! doc comment keep in sync with [`Geometry`]:
//!
//! ```sh
//! cargo run -p omn-dock -- --scene dock-dark --snap /tmp/dock-dark.png \
//!   --size 569.968x72.23232 --scale 2 --theme dark --at 1.0
//! ```

use super::layout::Geometry;
use super::view::view;
use super::{Anchor, Capture, Dock, Magnify, Timing};

use rune::{Env, Runtime};

/// Pin one scene: icon size, item count, mode, opaque backdrop (so the headroom reads in a PNG)
/// and the pointer over icon `focus` (or at rest).
fn scene(s: &mut Dock, icon: f32, items: usize, mode: Magnify, focus: Option<usize>) {
    // A new Dock, not a mutated one: the per-icon `Live`s are sized from the item count.
    *s = Dock::new(
        Geometry::from_icon_size(icon, Anchor::Center.ambient()).with_items(items),
        mode,
    );
    s.backdrop = true;
    // A capture must not be driven by the internal sweep, even if it is enabled in the env.
    s.sweep = false;
    match focus {
        Some(i) => {
            let x = s.item_center(i);
            s.settle(Some(x));
        }
        None => s.settle(None),
    }
}

fn dock_dark(s: &mut Dock) {
    scene(s, 24.0, 15, Magnify::Full, Some(7));
}

fn dock_rest(s: &mut Dock) {
    scene(s, 24.0, 15, Magnify::Full, None);
}

fn dock_near_end(s: &mut Dock) {
    scene(s, 24.0, 15, Magnify::Full, Some(1));
}

fn dock_last(s: &mut Dock) {
    scene(s, 24.0, 15, Magnify::Full, Some(14));
}

fn dock_small(s: &mut Dock) {
    scene(s, 20.0, 15, Magnify::Full, Some(7));
}

fn dock_large(s: &mut Dock) {
    scene(s, 32.0, 15, Magnify::Full, Some(7));
}

fn dock_5(s: &mut Dock) {
    scene(s, 24.0, 5, Magnify::Full, Some(2));
}

fn dock_5_rest(s: &mut Dock) {
    scene(s, 24.0, 5, Magnify::Full, None);
}

fn dock_30_rest(s: &mut Dock) {
    scene(s, 24.0, 30, Magnify::Full, None);
}

/// The pointer-anchored row at 15 items and 24 pt: the same rest geometry as the centred scenes,
/// with no ambient expansion. The scene snaps the pointer to `focus`'s rest centre.
fn pointer_scene(s: &mut Dock, focus: usize) {
    *s = Dock::new(
        Geometry::from_icon_size(24.0, Anchor::Pointer.ambient()).with_items(15),
        Magnify::Full,
    )
    .with_anchor(Anchor::Pointer);
    s.backdrop = true;
    s.sweep = false;
    s.settle(Some(s.item_center(focus)));
}

fn dock_pointer_8(s: &mut Dock) {
    pointer_scene(s, 7);
}

fn dock_pointer_5(s: &mut Dock) {
    pointer_scene(s, 4);
}

fn dock_pointer_3(s: &mut Dock) {
    pointer_scene(s, 2);
}

fn dock_pointer_2(s: &mut Dock) {
    pointer_scene(s, 1);
}

fn dock_pointer_1(s: &mut Dock) {
    pointer_scene(s, 0);
}

fn dock_pointer_15(s: &mut Dock) {
    pointer_scene(s, 14);
}

fn dock_pointer_14(s: &mut Dock) {
    pointer_scene(s, 13);
}

fn dock_pointer_13(s: &mut Dock) {
    pointer_scene(s, 12);
}

/// The opt-in glass: the same pose as `dock-dark`, with the white 18 % fill and its hairline.
/// `OMN_DOCK_GLASS=1` draws exactly this against the desktop.
fn dock_glass(s: &mut Dock) {
    scene(s, 24.0, 15, Magnify::Full, Some(7));
    s.style.glass = true;
}

/// `OMN_DOCK_BLUR=1`: the same glass fill plus `WindowBackdrop::Blur`. The compositor blur is not
/// part of a headless frame, so this PNG is byte-identical to `dock-glass`; it pins the fill the
/// blur sits behind, not a simulated blur.
fn dock_blur(s: &mut Dock) {
    dock_glass(s);
}

/// Capture the real exit sequence at `ms` after the pointer leaves. A live `Runtime` is stepped
/// with a 1 ms clock — the same animation and hover-delay machinery the shipped dock runs — and
/// the presented rects are frozen into a [`Capture`], so the snapshot is that frame, not a guess.
fn exit_scene(s: &mut Dock, ms: u32) {
    let g = Geometry::from_icon_size(24.0, Anchor::Center.ambient()).with_items(15);
    let mut live = Dock::new(g, Magnify::Full).with_timing(Timing::DEFAULT);
    live.sweep = false;
    let x = live.item_center(7);
    let mut rt = Runtime::new(
        live,
        view,
        (g.surface_w(), g.window_h()),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt.pointer_move(x, g.headroom() + g.pill_h() / 2.0);
    rt.frame(1.0 / 60.0);
    for _ in 0..24 {
        rt.frame(1.0 / 60.0);
    }
    // Leaving at t = 0, then the requested slice of the grace and both exit tweens.
    rt.pointer_leave();
    for _ in 0..ms {
        rt.frame(0.001);
    }

    let rest = g.item_rects();
    let mut scales = Vec::with_capacity(g.items);
    let mut offsets = Vec::with_capacity(g.items);
    for (i, base) in rest.iter().enumerate() {
        let Some((r, _)) = rt.presented(&format!("dock-item-{i}")) else {
            panic!("the exit scene did not present icon {i}");
        };
        scales.push(r[2] / g.icon);
        offsets.push([
            r[0] + r[2] / 2.0 - (base[0] + g.icon / 2.0),
            r[1] + r[3] - (base[1] + g.icon),
        ]);
    }
    let Some((pill, _)) = rt.presented("dock-pill") else {
        panic!("the exit scene did not present the pill");
    };
    let Some((band, _)) = rt.presented("dock-band") else {
        panic!("the exit scene did not present the band");
    };
    let capture = Capture {
        scales,
        offsets,
        pill,
        band,
    };

    *s = Dock::new(g, Magnify::Full);
    s.backdrop = true;
    s.sweep = false;
    s.capture = Some(capture);
}

fn dock_exit_0(s: &mut Dock) {
    exit_scene(s, 0);
}

fn dock_exit_60(s: &mut Dock) {
    exit_scene(s, 60);
}

fn dock_exit_120(s: &mut Dock) {
    exit_scene(s, 120);
}

fn dock_exit_180(s: &mut Dock) {
    exit_scene(s, 180);
}

fn dock_exit_240(s: &mut Dock) {
    exit_scene(s, 240);
}

fn dock_exit_300(s: &mut Dock) {
    exit_scene(s, 300);
}

#[allow(clippy::type_complexity)]
pub(crate) const SCENES: &[(&str, fn(&mut Dock))] = &[
    ("dock-dark", dock_dark),
    ("dock-rest", dock_rest),
    ("dock-near-end", dock_near_end),
    ("dock-last", dock_last),
    ("dock-small", dock_small),
    ("dock-large", dock_large),
    ("dock-5", dock_5),
    ("dock-5-rest", dock_5_rest),
    ("dock-30-rest", dock_30_rest),
    ("dock-pointer-8", dock_pointer_8),
    ("dock-pointer-5", dock_pointer_5),
    ("dock-pointer-3", dock_pointer_3),
    ("dock-pointer-2", dock_pointer_2),
    ("dock-pointer-1", dock_pointer_1),
    ("dock-pointer-15", dock_pointer_15),
    ("dock-pointer-14", dock_pointer_14),
    ("dock-pointer-13", dock_pointer_13),
    ("dock-glass", dock_glass),
    ("dock-blur", dock_blur),
    ("dock-exit-0", dock_exit_0),
    ("dock-exit-60", dock_exit_60),
    ("dock-exit-120", dock_exit_120),
    ("dock-exit-180", dock_exit_180),
    ("dock-exit-240", dock_exit_240),
    ("dock-exit-300", dock_exit_300),
];
