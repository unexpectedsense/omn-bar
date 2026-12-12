//! The dock's runtime: one bottom overlay per display.

use rune::{
    Align, AnyWindowSpec, App, AppSpec, Display, DisplayTarget, ExclusiveZone, OverlayHandle,
    OverlayInput, OverlayOptions, OverlaySpec, RunOptions, ScreenEdge, WaylandLayer, WindowSpec,
};

use crate::dock::layout::Geometry;
use crate::dock::{self, Dock, Magnify};

/// Maps a display to the target Rune places an overlay on: its id, or the primary output.
fn target(display: &Display) -> DisplayTarget {
    match &display.id {
        Some(id) => DisplayTarget::Id(id.clone()),
        None => DisplayTarget::Primary,
    }
}

/// This display's dock: the pill anchored to the bottom edge and centred. The overlay is exactly
/// as wide as the worst-case magnified row, so no pointer position can outgrow it.
fn overlay(
    app: &mut App<Dock>,
    display: &Display,
    geometry: Geometry,
    mode: Magnify,
    timing: dock::Timing,
) -> OverlayHandle<Dock> {
    let spec = OverlaySpec {
        name: "omn-dock",
        size: (geometry.surface_w(), geometry.window_h()),
        edge: ScreenEdge::Bottom,
        margin: 0.0,
        align: Align::Center,
        inset: 0.0,
        interactive: true,
        view: dock::view::view,
    }
    .options(OverlayOptions {
        display: target(display),
        // Input is only where the view marks `.hit()`: the band, never the headroom.
        input: OverlayInput::Regions,
        prewarm: true,
        ..Default::default()
    })
    // Above ordinary windows, like the bar, so toasts and notifications can cover it.
    .wayland_layer(WaylandLayer::Top)
    // The visible pill and the gap under it reserve space along the bottom edge; the
    // transparent headroom above stays out of the zone.
    .exclusive_zone(ExclusiveZone::Reserve(
        (geometry.pill_h() + geometry.bottom_gap) as u32,
    ));
    // The pointer drives the curve through `.hit()` handlers, so the live dock registers no
    // poll at all and rests between gestures. Only the cost measurement's internal sweep needs
    // one, and a registered poll keeps the overlay on the monitor clock, so it stays opt-in.
    let spec = if dock::sweep_enabled() {
        spec.poll(dock::poll)
    } else {
        spec
    };
    let handle = app.overlay(spec, Dock::new(geometry, mode).with_timing(timing));
    handle.show();
    handle
}

pub(crate) fn run() {
    rune::run_windows_with(RunOptions { accessory: true }, move |displays| {
        // One geometry for every display: the size and count switches are process-wide.
        let geometry = Geometry::from_icon_size(dock::icon_size()).with_items(dock::items());
        let mode = dock::mode_from_env();
        let timing = dock::timing_from_env();
        let mut app = App::new(AppSpec {
            scenes: dock::previews::SCENES,
            ..AppSpec::new(
                "omn-dock",
                (geometry.surface_w(), geometry.window_h()),
                dock::init,
                dock::view::view,
            )
        })
        .windowless();
        // Kept for the closure's lifetime; step 2 has no live updates to deliver.
        let _docks: Vec<OverlayHandle<Dock>> = displays
            .iter()
            .map(|display| overlay(&mut app, display, geometry, mode, timing))
            .collect();
        let windows: Vec<AnyWindowSpec> = vec![WindowSpec::from_app("omn-dock", app).into()];
        windows
    });
}
