//! The dock's runtime: one bottom overlay per display.

use rune::{
    Align, AnyWindowSpec, App, AppSpec, Display, DisplayTarget, ExclusiveZone, OverlayHandle,
    OverlayInput, OverlayOptions, OverlaySpec, RunOptions, ScreenEdge, WaylandLayer,
    WindowBackdrop, WindowSpec,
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

/// This display's dock: the pill anchored to the bottom edge, centred on the display, with the
/// row itself anchored to the centre or the pointer. The overlay is exactly as wide as the
/// worst-case magnified row, so no pointer position can outgrow it.
fn overlay(
    app: &mut App<Dock>,
    display: &Display,
    geometry: Geometry,
    mode: Magnify,
    anchor: dock::Anchor,
    timing: dock::Timing,
    style: dock::Style,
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
    // `OMN_DOCK_BLUR=1`: ask the compositor for a blurred backdrop behind the translucent glass
    // (`ext_background_effect_v1`, with the KDE blur fallback). niri 26.04 advertises the protocol
    // and receives `set_blur_region`, but only blurs a namespace whose `layer-rule` enables it; the
    // dock's namespace is `omn-dock`, and the block is documented in the design note, not applied.
    let spec = if dock::blur_enabled() {
        spec.window_backdrop(WindowBackdrop::Blur)
    } else {
        spec
    };
    // The pointer drives the centred row through `.hit()` handlers, so that mode registers no
    // poll at all and rests between gestures. The pointer row animates one gain and snaps the
    // bound values from it, so it registers the poll; while no ramp is running the poll returns
    // false without a wake and costs nothing. The cost measurement's sweep also needs a poll.
    let spec = if dock::sweep_enabled() || anchor == dock::Anchor::Pointer {
        spec.poll(dock::poll)
    } else {
        spec
    };
    let handle = app.overlay(
        spec,
        Dock::new(geometry, mode)
            .with_anchor(anchor)
            .with_timing(timing)
            .with_style(style),
    );
    handle.show();
    handle
}

pub(crate) fn run() {
    rune::run_windows_with(RunOptions { accessory: true }, move |displays| {
        // One geometry for every display: the size, count and anchor switches are process-wide.
        // The ambient factor follows the anchor, so the pointer mode's surface and headroom are
        // sized for its own peak instead of the centred mode's 1.12.
        let anchor = dock::anchor_from_env();
        let geometry =
            Geometry::from_icon_size(dock::icon_size(), anchor.ambient()).with_items(dock::items());
        let mode = dock::mode_from_env();
        let timing = dock::timing_from_env();
        let style = dock::Style::from_env();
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
            .map(|display| overlay(&mut app, display, geometry, mode, anchor, timing, style))
            .collect();
        let windows: Vec<AnyWindowSpec> = vec![WindowSpec::from_app("omn-dock", app).into()];
        windows
    });
}
