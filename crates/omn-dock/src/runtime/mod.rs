//! The dock's runtime: one bottom overlay per display.

use rune::{
    Align, AnyWindowSpec, App, AppSpec, Display, DisplayTarget, ExclusiveZone, OverlayHandle,
    OverlayInput, OverlayOptions, OverlaySpec, RunOptions, ScreenEdge, WaylandLayer, WindowSpec,
};

use crate::dock::layout::{PILL_H, SURFACE_W, WINDOW_H};
use crate::dock::{self, Dock};

/// Maps a display to the target Rune places an overlay on: its id, or the primary output.
fn target(display: &Display) -> DisplayTarget {
    match &display.id {
        Some(id) => DisplayTarget::Id(id.clone()),
        None => DisplayTarget::Primary,
    }
}

/// This display's dock: the pill anchored to the bottom edge and centred.
fn overlay(app: &mut App<Dock>, display: &Display) -> OverlayHandle<Dock> {
    let handle = app.overlay(
        OverlaySpec {
            name: "omn-dock",
            size: (SURFACE_W, WINDOW_H),
            edge: ScreenEdge::Bottom,
            margin: 0.0,
            align: Align::Center,
            inset: 0.0,
            interactive: true,
            view: dock::view::view,
        }
        .options(OverlayOptions {
            display: target(display),
            // Input is only where the view marks `.hit()`: the pill, never the headroom.
            input: OverlayInput::Regions,
            prewarm: true,
            ..Default::default()
        })
        // Above ordinary windows, like the bar, so toasts and notifications can cover it.
        .wayland_layer(WaylandLayer::Top)
        // Only the visible pill reserves space along the bottom edge; the transparent headroom
        // above it stays out of the zone.
        .exclusive_zone(ExclusiveZone::Reserve(PILL_H as u32)),
        Dock::default(),
    );
    handle.show();
    handle
}

pub(crate) fn run() {
    rune::run_windows_with(RunOptions { accessory: true }, move |displays| {
        let mut app = App::new(AppSpec {
            scenes: dock::previews::SCENES,
            ..AppSpec::new(
                "omn-dock",
                (SURFACE_W, WINDOW_H),
                dock::init,
                dock::view::view,
            )
        })
        .windowless();
        // Kept for the closure's lifetime; step 2 has no live updates to deliver.
        let _docks: Vec<OverlayHandle<Dock>> = displays
            .iter()
            .map(|display| overlay(&mut app, display))
            .collect();
        let windows: Vec<AnyWindowSpec> = vec![WindowSpec::from_app("omn-dock", app).into()];
        windows
    });
}
