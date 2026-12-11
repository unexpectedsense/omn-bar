//! Render and layout tests for the dock, read from the drawn tree.

use rune::{Env, Runtime};

use super::layout::*;
use super::previews;
use super::view::view;
use super::*;

fn runtime(backdrop: bool) -> Runtime<Dock> {
    Runtime::new(
        Dock { backdrop },
        view,
        (SURFACE_W, WINDOW_H),
        Env::new(true, 1.0),
    )
}

#[test]
fn the_pill_sits_flush_with_the_bottom_edge_and_centred() {
    let mut rt = runtime(false);
    rt.frame(0.0);
    let (rect, _) = rt.presented("dock-pill").expect("the pill renders");
    let [x, y, w, h] = rect;
    assert_eq!((w, h), (PILL_W, PILL_H));
    assert_eq!(
        x,
        (SURFACE_W - PILL_W) / 2.0,
        "centred along the bottom edge"
    );
    assert_eq!(y, DOCK_HEADROOM, "the pill ends flush with the bottom edge");
}

#[test]
fn five_placeholder_squares_fill_the_pill_in_order() {
    let mut rt = runtime(false);
    rt.frame(0.0);
    let (pill, _) = rt.presented("dock-pill").expect("the pill renders");
    let mut previous: Option<[f32; 4]> = None;
    for i in 0..ITEMS {
        let (rect, _) = rt
            .presented(&format!("dock-item-{i}"))
            .unwrap_or_else(|| panic!("item {i} renders"));
        assert_eq!(
            (rect[2], rect[3]),
            (ITEM_BASE, ITEM_BASE),
            "item {i} is a base square"
        );
        assert!(
            rect[0] >= pill[0] + PAD && rect[0] + rect[2] <= pill[0] + pill[2] - PAD,
            "item {i} stays inside the pill's padding"
        );
        if let Some(last) = previous {
            assert_eq!(rect[1], last[1], "item {i} shares the row");
            assert_eq!(
                rect[0] - last[0],
                ITEM_BASE + GAP,
                "item {i} is evenly spaced"
            );
        }
        previous = Some(rect);
    }
}

#[test]
fn only_the_pill_takes_input() {
    let mut rt = runtime(false);
    rt.frame(0.0);
    let [x, y, w, h] = rt.presented("dock-pill").expect("the pill renders").0;
    assert_eq!(
        rt.hit_regions(),
        &[[x, y, x + w, y + h]],
        "the headroom and the side margins stay click-through"
    );
}

#[test]
fn the_surface_leaves_room_for_the_maximum_magnification() {
    assert_eq!(WINDOW_H, PILL_H + DOCK_HEADROOM);
    const {
        assert!(ITEM_MAX > ITEM_BASE, "the maximum is a magnification");
        assert!(
            DOCK_HEADROOM >= ITEM_MAX - ITEM_BASE,
            "the headroom holds a fully grown icon"
        );
    }
    assert_eq!(
        PILL_W,
        ITEMS as f32 * ITEM_BASE + (ITEMS - 1) as f32 * GAP + 2.0 * PAD
    );
    assert!(
        SURFACE_W >= PILL_W + (ITEM_MAX - ITEM_BASE) * ITEMS as f32,
        "the surface is wide enough for every icon at its maximum"
    );
}

#[test]
fn the_snapshot_scene_paints_the_fixed_backdrop() {
    let mut dock = Dock::default();
    assert!(!dock.backdrop, "the live dock stays transparent");
    let scene = previews::SCENES
        .iter()
        .find(|(name, _)| *name == "dock-dark")
        .map(|(_, scene)| *scene)
        .expect("the dock-dark scene exists");
    scene(&mut dock);
    assert!(dock.backdrop, "the snapshot can read the headroom");
}
