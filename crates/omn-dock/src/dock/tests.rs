//! Render and layout tests for the dock, read from the drawn tree.

use rune::{Env, Runtime};

use super::layout::*;
use super::previews;
use super::view::view;
use super::*;

fn runtime(dock: Dock) -> Runtime<Dock> {
    let size = (dock.geometry.surface_w(), dock.geometry.window_h());
    Runtime::new(dock, view, size, Env::new(true, 1.0))
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

fn settle_frames(rt: &mut Runtime<Dock>) {
    for _ in 0..24 {
        rt.frame(1.0 / 60.0);
    }
}

fn inside(rect: [f32; 4], surface_w: f32, surface_h: f32) -> bool {
    rect[0] >= -0.01
        && rect[1] >= -0.01
        && rect[0] + rect[2] <= surface_w + 0.01
        && rect[1] + rect[3] <= surface_h + 0.01
}

#[test]
fn ags_equivalence_at_base_24_with_30_items() {
    let g = Geometry::from_icon_size(24.0).with_items(30);
    assert!(close(g.gap, 4.0), "gap 4");
    assert!(close(g.pad_x, 7.0), "horizontal padding 7");
    assert!(close(g.pad_top, 7.0), "top padding 7");
    assert!(close(g.pad_bottom, 6.0), "indicator strip 6");
    assert!(close(g.radius, 5.0), "effective radius 5");
    assert!(close(g.bottom_gap, 0.0), "flush with the bottom edge");
    assert!(close(g.pitch(), 28.0), "pitch 28");
    assert!(close(g.reach(), 84.0), "reach 84 per side");
    assert!(close(g.pill_w(), 850.0), "rest pill 850");
    assert!(close(g.pill_h(), 37.0), "pill height 37");
    assert!(close(g.peak(), 59.136), "real peak base*max*expansion");
    assert!(close(g.rise_max(), 7.09632), "peak elevation 7.10");
    assert!(close(g.headroom(), 35.23232), "headroom from the real peak");
    assert!(close(g.window_h(), 72.23232), "window 72.23");
    assert!(close(g.surface_w(), 1033.168), "worst-case surface");

    let pose = g.pose(Some(g.item_center(14)), Magnify::Full);
    assert!(close(pose.total[14], 2.464), "peak scale 2.2 * 1.12");
    assert!(close(pose.pill[2], 1033.168), "magnified pill 1033.2");
    assert!(
        close(pose.pill[2], g.surface_w()),
        "at the centre the pill exactly fills the surface"
    );
}

#[test]
fn fifteen_items_grow_by_the_bell_not_by_the_thirty_item_delta() {
    let g = Geometry::from_icon_size(24.0).with_items(15);
    assert!(close(g.pill_w(), 430.0), "rest 15: 15*24 + 14*4 + 14");
    let pose = g.pose(Some(g.item_center(7)), Magnify::Full);
    assert!(
        close(pose.pill[2], 569.968),
        "magnified 15 is 569.97, not 613.2: the +183.2 of 30 items includes 2.88 per item of \
         ambient expansion, so the increase is 96.768 + 2.88n, not a constant"
    );
    assert!(
        close(pose.pill[2] - g.pill_w(), 139.968),
        "the increase with 15 items"
    );
    assert!(
        !close(pose.pill[2], 613.2),
        "613.2 would assume the 30-item increase is constant"
    );
}

#[test]
fn every_measure_grows_with_the_icon_size() {
    let sizes = [16.0, 24.0, 32.0, 48.0, 96.0];
    for pair in sizes.windows(2) {
        let (a, b) = (
            Geometry::from_icon_size(pair[0]).with_items(15),
            Geometry::from_icon_size(pair[1]).with_items(15),
        );
        for (name, lo, hi) in [
            ("gap", a.gap, b.gap),
            ("pad_x", a.pad_x, b.pad_x),
            ("radius", a.radius, b.radius),
            ("pill_h", a.pill_h(), b.pill_h()),
            ("pill_w", a.pill_w(), b.pill_w()),
            ("peak", a.peak(), b.peak()),
            ("rise_max", a.rise_max(), b.rise_max()),
            ("headroom", a.headroom(), b.headroom()),
            ("window_h", a.window_h(), b.window_h()),
            ("surface_w", a.surface_w(), b.surface_w()),
            ("pitch", a.pitch(), b.pitch()),
            ("reach", a.reach(), b.reach()),
        ] {
            assert!(hi > lo, "{name} grows from {} to {}", pair[0], pair[1]);
        }
        assert!(
            a.pad_x >= a.pad_top,
            "horizontal padding is at least the top"
        );
        assert!(
            a.pad_x >= a.pad_bottom,
            "horizontal padding is at least the bottom"
        );
    }
}

#[test]
fn the_surface_and_the_headroom_contain_every_pose() {
    let sizes = [16.0, 24.0, 32.0, 48.0, 96.0];
    for size in sizes {
        for items in [5usize, 30] {
            let g = Geometry::from_icon_size(size).with_items(items);
            for mode in [Magnify::Full, Magnify::InPlace] {
                for focus in [0, items / 2, items - 1] {
                    let pose = g.pose(Some(g.item_center(focus)), mode);
                    assert!(
                        inside(pose.pill, g.surface_w(), g.window_h()),
                        "pill {size}/{items}/{focus} stays inside the surface"
                    );
                    assert!(
                        inside(pose.band, g.surface_w(), g.window_h()),
                        "band {size}/{items}/{focus} stays inside the surface"
                    );
                    let pill = pose.pill;
                    assert!(
                        pose.band[0] <= pill[0] + 0.01
                            && pose.band[0] + pose.band[2] >= pill[0] + pill[2] - 0.01
                            && pose.band[1] <= pill[1] + 0.01
                            && pose.band[1] + pose.band[3] >= pill[1] + pill[3] - 0.01,
                        "the band contains the pill"
                    );
                    assert!(
                        g.headroom() >= g.peak() + g.rise_max() - (g.icon + g.pad_top) - 0.01,
                        "the headroom holds the real peak plus its rise"
                    );
                }
            }
        }
    }
}

#[test]
fn the_input_band_is_the_pill_plus_the_overhang() {
    let g = Geometry::from_icon_size(24.0).with_items(15);
    let rest = g.pose(None, Magnify::Full);
    let pill = g.pill_rect();
    assert_eq!(rest.band, pill, "at rest the band is exactly the pill");

    let full = g.pose(Some(g.item_center(7)), Magnify::Full);
    assert!(
        full.band[1] < full.pill[1],
        "the band reaches above the pill"
    );
    assert!(
        close(full.band[1], 0.0),
        "at the peak the band reaches the surface top"
    );

    let inplace = g.pose(Some(g.item_center(0)), Magnify::InPlace);
    assert!(
        inplace.band[0] < inplace.pill[0],
        "in place the drawn icons stick out sideways"
    );
    assert!(
        close(
            inplace.band[0] + inplace.band[2],
            inplace.pill[0] + inplace.pill[2]
        ),
        "the first icon overhangs the left edge; nothing reaches past the right one"
    );
}

#[test]
fn nothing_is_clipped_at_the_ends() {
    let g = Geometry::from_icon_size(24.0).with_items(15);
    let centre = g.pose(Some(g.item_center(7)), Magnify::Full);
    for focus in [0, 14] {
        let pose = g.pose(Some(g.item_center(focus)), Magnify::Full);
        assert!(
            pose.pill[2] < centre.pill[2],
            "the truncated bell is narrower"
        );
        assert!(
            inside(pose.pill, g.surface_w(), g.window_h()),
            "the pill at {focus} fits"
        );
        assert!(
            inside(pose.band, g.surface_w(), g.window_h()),
            "the band at {focus} fits"
        );
        assert!(
            pose.band[0] <= pose.pill[0] + 0.01
                && pose.band[0] + pose.band[2] >= pose.pill[0] + pose.pill[2] - 0.01,
            "the band covers the pill at {focus}"
        );
        for slot in &pose.slots {
            let left = slot[0] - slot[1] / 2.0;
            assert!(
                left >= -0.01 && left + slot[1] <= g.surface_w() + 0.01,
                "every icon at {focus} fits"
            );
        }
    }
}

#[test]
fn the_pill_sits_at_the_bottom_gap_and_centred() {
    let g = Geometry::from_icon_size(24.0);
    let mut rt = runtime(Dock::default());
    rt.frame(0.0);
    let (rect, _) = rt.presented("dock-pill").expect("the pill renders");
    let [x, y, w, h] = rect;
    assert!(close(w, g.pill_w()) && close(h, g.pill_h()));
    assert!(close(x, (g.surface_w() - g.pill_w()) / 2.0), "centred");
    assert!(close(y, g.headroom()), "the pill starts after the headroom");
    assert!(
        close(y + h, g.window_h() - g.bottom_gap),
        "the pill keeps its distance from the bottom edge"
    );
}

#[test]
fn the_rest_padding_is_the_asymmetric_one() {
    let g = Geometry::from_icon_size(24.0);
    let mut rt = runtime(Dock::default());
    rt.frame(0.0);
    let [px, py, pw, ph] = rt.presented("dock-pill").expect("the pill renders").0;
    let first = rt.presented("dock-item-0").expect("item 0 renders").0;
    let last = rt
        .presented(&format!("dock-item-{}", g.items - 1))
        .expect("last item renders")
        .0;
    let left = first[0] - px;
    let right = px + pw - (last[0] + last[2]);
    let top = first[1] - py;
    let bottom = py + ph - (first[1] + first[3]);
    assert!(close(left, g.pad_x), "drawn left padding {left}");
    assert!(close(right, g.pad_x), "drawn right padding {right}");
    assert!(close(top, g.pad_top), "drawn top padding {top}");
    assert!(close(bottom, g.pad_bottom), "drawn bottom strip {bottom}");
}

#[test]
fn the_items_fill_the_pill_in_order() {
    let g = Geometry::from_icon_size(24.0);
    let mut rt = runtime(Dock::default());
    rt.frame(0.0);
    let (pill, _) = rt.presented("dock-pill").expect("the pill renders");
    let mut previous: Option<[f32; 4]> = None;
    for i in 0..g.items {
        let (rect, _) = rt
            .presented(&format!("dock-item-{i}"))
            .unwrap_or_else(|| panic!("item {i} renders"));
        assert!(
            close(rect[2], g.icon) && close(rect[3], g.icon),
            "item {i} is a base square"
        );
        assert!(
            rect[0] >= pill[0] + g.pad_x - 0.01
                && rect[0] + rect[2] <= pill[0] + pill[2] - g.pad_x + 0.01,
            "item {i} stays inside the padding"
        );
        if let Some(last) = previous {
            assert!(close(rect[1], last[1]), "item {i} shares the row");
            assert!(
                close(rect[0] - last[0], g.pitch()),
                "item {i} is one pitch further"
            );
        }
        previous = Some(rect);
    }
}

#[test]
fn only_the_band_takes_input() {
    let g = Geometry::from_icon_size(24.0);
    let mut rt = runtime(Dock::default());
    rt.frame(0.0);
    let [x, y, w, h] = rt.presented("dock-pill").expect("the pill renders").0;
    assert_eq!(
        rt.hit_regions(),
        &[[x, y, x + w, y + h]],
        "the headroom and side margins stay click-through; at rest the band is the pill"
    );

    // Under the pointer the band grows and the native region follows it in the same frame.
    let dock = Dock::default();
    let mut rt = runtime(dock);
    rt.frame(0.0);
    let gx = g.item_center(7);
    let gy = g.headroom() + g.pill_h() / 2.0;
    rt.pointer_move(gx, gy);
    rt.frame(1.0 / 60.0);
    let regions = rt.hit_regions();
    assert_eq!(regions.len(), 1, "one band region");
    assert!(
        regions[0][1] < gy && regions[0][3] > gy,
        "the region grew over the raised icon"
    );
}

#[test]
fn the_curve_peaks_under_the_pointer_and_rests_at_the_radius() {
    let g = Geometry::from_icon_size(24.0).with_items(15);
    let centre = g.item_center(7);
    assert!(close(g.bell_at(centre, 7), g.max_scale), "the peak");
    let beyond = centre + g.reach() + 0.5;
    assert!(
        close(g.bell_at(beyond, 7), 1.0),
        "outside the radius it rests"
    );
    let half = centre + g.reach() / 2.0;
    let expected = 1.0 + (g.max_scale - 1.0) * 0.5;
    assert!(
        close(g.bell_at(half, 7), expected),
        "halfway is half the peak"
    );
    assert!(
        close(g.bell_at(centre, 6), g.bell_at(centre, 8)),
        "the falloff is symmetric between neighbours"
    );
}

#[test]
fn the_rise_follows_the_ags_formula() {
    let g = Geometry::from_icon_size(24.0).with_items(15);
    let pose = g.pose(Some(g.item_center(7)), Magnify::Full);
    assert!(
        close(pose.rises[7], g.rise_max()),
        "the peak rises the most"
    );
    let b = pose.bell[6];
    let t = (b - 1.0) / (g.max_scale - 1.0);
    let expected = g.rise_factor * g.icon * b * g.expansion * t.powf(g.rise_curve);
    assert!(close(pose.rises[6], expected), "the neighbour's rise");
    assert!(
        0.0 < pose.rises[6] && pose.rises[6] < pose.rises[7],
        "neighbours rise less than the peak"
    );
}

#[test]
fn full_magnification_spreads_the_row_without_overlap() {
    let g = Geometry::from_icon_size(24.0).with_items(15);
    let pose = g.pose(Some(g.item_center(7)), Magnify::Full);
    for pair in pose.slots.windows(2) {
        let right = pair[0][0] + pair[0][1] / 2.0;
        let next_left = pair[1][0] - pair[1][1] / 2.0;
        assert!(
            close(next_left - right, g.gap),
            "the gap survives between drawn rects"
        );
    }
    assert!(
        pose.pill[2] > g.pill_w(),
        "the full curve widens the visible pill"
    );
}

#[test]
fn a_press_under_the_pointer_lands_on_the_drawn_icon() {
    let g = Geometry::from_icon_size(24.0).with_items(15);
    let pointer = g.item_center(7);
    let mut dock = Dock::new(g, Magnify::Full);
    dock.settle(Some(pointer));
    let slot = dock.slots[7];
    let right_edge = slot[0] + slot[1] / 2.0 - 0.5;
    let rest_eight = g.item_rects()[8];
    assert!(
        right_edge > rest_eight[0],
        "the grown icon reaches into the neighbour's rest slot"
    );
    assert_eq!(
        dock.slot_at(right_edge),
        Some(7),
        "the drawn icon takes the press"
    );
    assert_eq!(dock.slot_at(pointer), Some(7));

    let mut rt = runtime(dock);
    rt.frame(0.0);
    let y = g.headroom() + g.pill_h() / 2.0;
    rt.pointer_move(pointer, y);
    rt.pointer_down(pointer, y);
    rt.pointer_up(pointer, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.pressed, Some(7));
}

#[test]
fn in_place_magnification_keeps_the_pill_and_maps_the_rest_slot() {
    let g = Geometry::from_icon_size(24.0).with_items(15);
    let centre = g.item_center(7);
    let mut dock = Dock::new(g, Magnify::InPlace);
    dock.settle(Some(centre));
    assert!(
        close(dock.pill.get()[2], g.pill_w()),
        "the pill does not widen"
    );
    assert_eq!(
        dock.offsets[7].get()[0],
        0.0,
        "icons stay on their slot horizontally"
    );
    assert!(
        close(dock.offsets[7].get()[1], -g.rise_max()),
        "the peak still rises"
    );
    let pose = g.pose(Some(centre), Magnify::InPlace);
    let seven = pose.slots[7];
    let eight = pose.slots[8];
    let seven_right = seven[0] + seven[1] / 2.0;
    let eight_left = eight[0] - eight[1] / 2.0;
    assert!(seven_right > eight_left, "the in-place drawn rects overlap");
    assert_eq!(dock.slot_at(seven[0]), Some(7));
    assert_eq!(
        dock.slot_at(eight[0]),
        Some(8),
        "the rest slot decides the press"
    );
}

#[test]
fn the_band_covers_the_magnified_icons() {
    let g = Geometry::from_icon_size(24.0).with_items(15);
    let pose = g.pose(Some(g.item_center(7)), Magnify::Full);
    assert!(
        pose.band[1] < pose.pill[1],
        "the band reaches above the pill"
    );
    assert!(pose.band[1] <= 0.01, "up to the surface's top edge");
    assert!(
        close(pose.band[1] + pose.band[3], pose.pill[1] + pose.pill[3]),
        "the band ends at the pill"
    );
}

#[test]
fn leaving_the_band_rests_the_row() {
    let g = Geometry::from_icon_size(24.0).with_items(15);
    let mut rt = runtime(Dock::new(g, Magnify::Full));
    rt.frame(0.0);
    let x = g.item_center(7);
    let y = g.headroom() + g.pill_h() / 2.0;
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.pointer.is_some());
    settle_frames(&mut rt);
    let (rect, _) = rt.presented("dock-item-7").expect("item 7 renders");
    assert!(
        rect[2] > g.icon * 2.0,
        "the icon draws at its total scale (bell * expansion), got {}",
        rect[2]
    );

    rt.pointer_leave();
    settle_frames(&mut rt);
    settle_frames(&mut rt);
    assert_eq!(rt.state.pointer, None, "leaving rests the curve");
    let (rest, _) = rt.presented("dock-item-7").expect("item 7 renders");
    assert!(
        close(rest[2], g.icon),
        "the icon returns to its base square"
    );
}

#[test]
fn the_expansion_animates_on_its_own_clock() {
    let g = Geometry::from_icon_size(24.0).with_items(15);
    let mut dock = Dock::new(g, Magnify::Full);
    dock.settle(None);
    assert!(close(dock.expansion.get(), 1.0), "rest has no expansion");
    dock.move_pointer(g.item_center(7));
    assert!(
        close(dock.total_scale(0), g.expansion),
        "ambient icons expand"
    );
    assert!(
        close(dock.scales[0].get(), 1.0),
        "the bell is stored without the expansion"
    );
    assert!(close(dock.total_scale(7), g.max_scale * g.expansion));
}

#[test]
fn the_band_opens_at_once_and_closes_after_the_exit_delay() {
    let g = Geometry::from_icon_size(24.0).with_items(15);
    let mut rt = runtime(Dock::new(g, Magnify::Full));
    rt.frame(0.0);
    let rest_band = rt.presented("dock-band").expect("the band renders").0;
    assert!(
        close(rest_band[3], g.pill_h()),
        "at rest the band is the pill"
    );

    let x = g.item_center(7);
    let y = g.headroom() + g.pill_h() / 2.0;
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    let open = rt.presented("dock-band").expect("the band renders").0;
    assert!(
        open[1] <= 0.01 && close(open[3], g.window_h() - g.bottom_gap),
        "the region opens to the headroom on the first frame, before the icons finish growing"
    );

    settle_frames(&mut rt);
    rt.pointer_leave();
    // 80 ms: inside the default 120 ms grace, the region is still armed and the row is still up.
    for _ in 0..80 {
        rt.frame(0.001);
    }
    let held = rt.presented("dock-band").expect("the band renders").0;
    assert!(
        close(held[1], open[1]) && close(held[3], open[3]),
        "80 ms after the exit the region is still armed"
    );
    let (icon, _) = rt.presented("dock-item-7").expect("item 7 renders");
    assert!(
        icon[2] > g.icon,
        "the row is still magnified during the grace period"
    );

    // 180 ms after leaving, the grace is over and the row is on its way down.
    for _ in 0..180 {
        rt.frame(0.001);
    }
    let closing = rt.presented("dock-band").expect("the band renders").0;
    assert!(
        close(closing[1], rest_band[1]) && close(closing[3], rest_band[3]),
        "after the grace the band is the pill again"
    );

    for _ in 0..300 {
        rt.frame(0.001);
    }
    let (rest, _) = rt.presented("dock-item-7").expect("item 7 renders");
    assert!(
        close(rest[2], g.icon),
        "the icons rest after the grace period and the exit tween"
    );
}

#[test]
fn a_re_entry_during_the_exit_delay_keeps_the_band_open() {
    let g = Geometry::from_icon_size(24.0).with_items(15);
    let mut rt = runtime(Dock::new(g, Magnify::Full));
    rt.frame(0.0);
    let x = g.item_center(7);
    let y = g.headroom() + g.pill_h() / 2.0;
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    let open = rt.presented("dock-band").expect("the band renders").0;
    settle_frames(&mut rt);

    rt.pointer_leave();
    for _ in 0..60 {
        rt.frame(0.001);
    }
    // Back in the headroom, above the pill: the region is still armed, so this lands.
    rt.pointer_move(x, 4.0);
    for _ in 0..220 {
        rt.frame(0.001);
    }
    let band = rt.presented("dock-band").expect("the band renders").0;
    assert!(
        close(band[1], open[1]) && close(band[3], open[3]),
        "the re-entry cancels the delayed close"
    );
    assert_eq!(rt.state.pointer, Some(x), "the curve is live again");
}

#[test]
fn the_band_disarms_on_the_grace_boundary() {
    let g = Geometry::from_icon_size(24.0).with_items(15);
    let mut rt = runtime(Dock::new(g, Magnify::Full).with_timing(Timing::DEFAULT));
    rt.frame(0.0);
    let x = g.item_center(7);
    rt.pointer_move(x, g.headroom() + g.pill_h() / 2.0);
    rt.frame(1.0 / 60.0);
    settle_frames(&mut rt);
    assert_eq!(rt.state.pointer, Some(x), "the pointer is inside the band");

    rt.pointer_leave();
    let mut ms = 0;
    while rt.state.pointer.is_some() {
        rt.frame(0.001);
        ms += 1;
        assert!(ms <= 1_000, "the band never disarms");
    }
    assert_eq!(
        ms,
        120,
        "the region must stay armed for exactly the {:.0} ms grace, got {ms} ms",
        Timing::DEFAULT.exit_delay * 1000.0
    );
}

/// Measure, on a controlled 1 ms clock, how long the pointer has to be gone before icon 7's
/// drawn scale is 90 % of the way from the peak back to rest. The drawn rect includes both the
/// bell and the shared expansion, so this is the total scale a user sees, not a target value.
fn exit_90_ms(timing: Timing) -> f32 {
    let g = Geometry::from_icon_size(24.0).with_items(15);
    let mut rt = runtime(Dock::new(g, Magnify::Full).with_timing(timing));
    rt.frame(0.0);
    let x = g.item_center(7);
    let y = g.headroom() + g.pill_h() / 2.0;
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    settle_frames(&mut rt);

    let peak = g.max_scale * g.expansion;
    let settle_to = 1.0 + 0.1 * (peak - 1.0);
    let (before, _) = rt.presented("dock-item-7").expect("item 7 renders");
    assert!(
        close(before[2] / g.icon, peak),
        "the row starts at the peak, got {}",
        before[2] / g.icon
    );

    rt.pointer_leave();
    for ms in 1..=2_000 {
        rt.frame(0.001);
        let (rect, _) = rt.presented("dock-item-7").expect("item 7 renders");
        if rect[2] / g.icon <= settle_to {
            return ms as f32;
        }
    }
    panic!("the row never reached 90 % of the way to rest");
}

#[test]
fn the_exit_reaches_ninety_percent_within_the_target() {
    let default = exit_90_ms(Timing::DEFAULT);
    let slow = exit_90_ms(Timing {
        exit_delay: 0.350,
        ..Timing::DEFAULT
    });
    let original = exit_90_ms(Timing {
        exit_delay: 0.350,
        out: 0.215,
        base_out: 0.344,
    });
    println!(
        "exit to 90 %: defaults ({:.0} ms grace, {:.0}/{:.0} ms out) = {:.0} ms; \
         350 ms grace = {:.0} ms; original 350/215/344 = {:.0} ms",
        Timing::DEFAULT.exit_delay * 1000.0,
        Timing::DEFAULT.out * 1000.0,
        Timing::DEFAULT.base_out * 1000.0,
        default,
        slow,
        original
    );
    assert!(
        default <= 300.0,
        "the default exit must reach 90 % within 300 ms, took {default} ms"
    );
    assert!(
        slow > default,
        "the old 350 ms grace is measurably slower ({slow} vs {default} ms)"
    );
    assert!(
        original > slow,
        "the original 215/344 ms curves are slower than the new 150/200 ({original} vs {slow} ms)"
    );
}

/// Count, over `cycles` leave/re-enter pairs, how many times the dock disarmed: a gap that fits
/// in the grace must never disarm, and a longer one must disarm exactly once per cycle (no
/// intermediate arm/disarm chatter).
fn flicker_cycles(timing: Timing, gap_ms: u32, cycles: usize) -> (usize, usize) {
    let g = Geometry::from_icon_size(24.0).with_items(15);
    let mut rt = runtime(Dock::new(g, Magnify::Full).with_timing(timing));
    rt.frame(0.0);
    let x = g.item_center(7);
    let pill_y = g.headroom() + g.pill_h() / 2.0;
    // Enter through the pill, then climb to the very top of the surface: at the peak the band's
    // top edge is exactly y = 0, so this is where a real pointer jitters.
    rt.pointer_move(x, pill_y);
    rt.frame(1.0 / 60.0);
    settle_frames(&mut rt);
    rt.pointer_move(x, 0.5);
    rt.frame(0.001);
    assert_eq!(rt.state.pointer, Some(x), "the top edge is inside the band");

    let mut disarms = 0;
    let mut was_armed = true;
    for _ in 0..cycles {
        rt.pointer_leave();
        for _ in 0..gap_ms {
            rt.frame(0.001);
        }
        let armed = rt.state.pointer.is_some();
        if was_armed && !armed {
            disarms += 1;
        }
        // Re-enter from the top while the band is armed; after a disarm the top is outside the
        // rest region, so cross the pill first and then climb back to the edge.
        let y = if armed { 0.5 } else { pill_y };
        rt.pointer_move(x, y);
        rt.frame(0.001);
        if !armed {
            rt.pointer_move(x, 0.5);
            rt.frame(0.001);
        }
        was_armed = rt.state.pointer.is_some();
        assert!(was_armed, "the dock re-arms after {gap_ms} ms away");
    }
    (disarms, cycles)
}

#[test]
fn anti_flicker_holds_up_to_the_default_grace() {
    let mut first_unstable = None;
    for gap in (20..=200).step_by(20) {
        let (disarms, cycles) = flicker_cycles(Timing::DEFAULT, gap, 5);
        if disarms > 0 && first_unstable.is_none() {
            first_unstable = Some(gap);
        }
        // No chatter: either the grace covered the whole absence or each absence disarmed once.
        assert!(
            disarms == 0 || disarms == cycles,
            "{gap} ms produced {disarms} disarms in {cycles} cycles"
        );
        // A gap comfortably inside the grace (one 20 ms sample of margin) never disarms.
        if gap + 20 <= (Timing::DEFAULT.exit_delay * 1000.0) as u32 {
            assert_eq!(
                disarms,
                0,
                "{gap} ms is inside the {} ms grace but disarmed",
                Timing::DEFAULT.exit_delay * 1000.0
            );
        }
    }
    let (long, _) = flicker_cycles(Timing::DEFAULT, 200, 3);
    assert!(long > 0, "a 200 ms absence must outlast the 120 ms grace");
    println!(
        "anti-flicker: {} ms grace; 20..200 ms jitter, first unstable gap {:?} ms",
        Timing::DEFAULT.exit_delay * 1000.0,
        first_unstable
    );
}

#[test]
fn a_longer_grace_covers_the_worst_jitter() {
    let slow = Timing {
        exit_delay: 0.350,
        ..Timing::DEFAULT
    };
    for gap in (20..=200).step_by(20) {
        let (disarms, _) = flicker_cycles(slow, gap, 3);
        assert_eq!(disarms, 0, "{gap} ms disarmed inside the 350 ms grace");
    }
}

#[test]
fn the_exit_scenes_descend_from_the_peak_to_rest() {
    let mut dock = Dock::default();
    let mut seen = Vec::new();
    for ms in [0, 60, 120, 180, 240, 300] {
        let name = format!("dock-exit-{ms}");
        let scene = previews::SCENES
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, scene)| *scene)
            .unwrap_or_else(|| panic!("the {name} scene exists"));
        scene(&mut dock);
        let c = dock
            .capture
            .as_ref()
            .expect("the exit scene freezes a pose");
        assert_eq!(c.scales.len(), 15, "{name}: one scale per icon");
        seen.push((ms, c.scales[7], c.pill[2]));
    }
    let peak = dock.geometry.max_scale * dock.geometry.expansion;
    assert!(close(seen[0].1, peak), "t = 0 is still at the peak");
    assert!(close(seen[1].1, peak), "the 120 ms grace holds to 60 ms");
    for pair in seen.windows(2) {
        assert!(
            pair[1].1 <= pair[0].1 + 0.001,
            "the scale descends: {} ms {:.3} -> {} ms {:.3}",
            pair[0].0,
            pair[0].1,
            pair[1].0,
            pair[1].1
        );
        assert!(
            pair[1].2 <= pair[0].2 + 0.01,
            "the pill narrows with the row"
        );
    }
    assert!(
        close(seen[5].1, 1.0),
        "300 ms after leaving the row is at rest, got {:.3}",
        seen[5].1
    );
}

#[test]
fn the_glass_style_is_white_18_and_a_white_hairline() {
    let glass = theme::pill(true);
    assert!(close(glass.a, 0.18), "white at 18 %, got {}", glass.a);
    assert!(
        close(glass.r, 1.0) && close(glass.g, 1.0) && close(glass.b, 1.0),
        "the glass fill is white"
    );
    assert_ne!(
        theme::pill(false),
        glass,
        "the dark panel stays the default"
    );
    assert!(
        close(theme::border(true).a, 0.30),
        "the glass hairline is white at 30 %"
    );

    // Both opt-in scenes paint the glass, and the blur scene is a headless copy of the fill.
    let mut dock = Dock::default();
    for name in ["dock-glass", "dock-blur"] {
        let scene = previews::SCENES
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, scene)| *scene)
            .unwrap_or_else(|| panic!("the {name} scene exists"));
        scene(&mut dock);
        assert!(dock.style.glass, "{name} paints the glass fill");
        assert!(dock.backdrop, "{name} keeps the fixed snapshot backdrop");
    }
}

#[test]
fn every_scene_resizes_the_row() {
    for (name, scene) in previews::SCENES {
        let mut dock = Dock::default();
        scene(&mut dock);
        let n = dock.geometry.items;
        assert_eq!(dock.scales.len(), n, "{name}: one bell per icon");
        assert_eq!(dock.offsets.len(), n, "{name}: one offset per icon");
        assert_eq!(dock.slots.len(), n, "{name}: one target slot per icon");
    }
}

#[test]
fn the_snapshot_scene_pins_the_pointer() {
    let mut dock = Dock::default();
    assert!(!dock.backdrop, "the live dock stays transparent");
    let scene = previews::SCENES
        .iter()
        .find(|(name, _)| *name == "dock-dark")
        .map(|(_, scene)| *scene)
        .expect("the dock-dark scene exists");
    scene(&mut dock);
    assert!(dock.backdrop, "the snapshot can read the headroom");
    assert!(dock.pointer.is_some(), "the scene pins a pointer");
    assert_eq!(dock.geometry.items, 15, "the default scene has 15 items");
    assert!(close(dock.scales[7].get(), dock.geometry.max_scale));
    assert!(close(
        dock.total_scale(7),
        dock.geometry.max_scale * dock.geometry.expansion
    ));
}

#[test]
fn the_end_scenes_do_not_clip() {
    let mut dock = Dock::default();
    for (name, focus) in [("dock-near-end", 1usize), ("dock-last", 14), ("dock-5", 2)] {
        let scene = previews::SCENES
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, scene)| *scene)
            .unwrap_or_else(|| panic!("the {name} scene exists"));
        scene(&mut dock);
        let g = dock.geometry;
        let pose = g.pose(Some(g.item_center(focus)), Magnify::Full);
        assert!(
            inside(pose.pill, g.surface_w(), g.window_h()),
            "{name} pill"
        );
        assert!(
            inside(pose.band, g.surface_w(), g.window_h()),
            "{name} band"
        );
    }
}

#[test]
fn a_headless_scene_settles_on_the_first_frame() {
    let g = Geometry::default();
    let spec = rune::AppSpec {
        scenes: previews::SCENES,
        ..rune::AppSpec::new("omn-dock", (g.surface_w(), g.window_h()), init, view)
    };
    let state = rune::tooling::initial_state(&spec, Some("dock-dark"));
    assert!(
        state.scales[7].get() > 2.0,
        "the scene left the curve at rest"
    );
    let mut rt = runtime(state);
    rt.frame(0.0);
    let (rect, _) = rt.presented("dock-item-7").expect("item 7 renders");
    assert!(rect[2] > g.icon * 2.0, "the scene's settled pose is drawn");
}

#[test]
fn the_size_and_count_switches_clamp() {
    assert!(close(clamp_icon(10.0), ICON_MIN));
    assert!(close(clamp_icon(200.0), ICON_MAX));
    assert!(close(clamp_icon(24.0), 24.0));
    assert_eq!(clamp_items(0), ITEMS_MIN);
    assert_eq!(clamp_items(500), ITEMS_MAX);
    assert_eq!(clamp_items(15), 15);
}

#[test]
fn the_sweep_covers_both_ends() {
    let g = Geometry::from_icon_size(24.0).with_items(15);
    let first = g.item_center(0);
    let last = g.item_center(14);
    assert_eq!(
        sweep_x(0.0, first, last),
        Some(first),
        "starts on the first"
    );
    assert_eq!(
        sweep_x(SWEEP_HOLD - 0.001, first, last),
        Some(first),
        "holds on the first"
    );
    let mid = sweep_x(SWEEP_HOLD + SWEEP_SECONDS / 2.0, first, last).unwrap();
    assert!(
        close(mid, (first + last) / 2.0),
        "crosses through the middle"
    );
    assert_eq!(
        sweep_x(SWEEP_HOLD + SWEEP_SECONDS + 0.001, first, last),
        Some(last),
        "ends on the last"
    );
    assert_eq!(sweep_x(2.0 * SWEEP_HOLD + SWEEP_SECONDS, first, last), None);
}
