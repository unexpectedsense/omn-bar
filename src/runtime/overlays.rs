//! The Wi-Fi, control and sound overlays, one of each per display.

use rune::{
    Align, App, ContentSizing, Display, DisplayTarget, ExclusiveZone, KeyPolicy, OverlayHandle,
    OverlayInput, OverlayOptions, OverlaySpec, ScreenEdge, WaylandLayer,
};

use crate::{
    Bar, SURFACE, WINDOW_H, modules::audio, bar, bar::control_center, modules::network, theme::palette, theme::settings,
};

use crate::modules::audio::panel::{
    MAX_SCREEN_FRACTION, MIN_H, PANEL_GAP, PANEL_W, State as SoundState,
    on_key as sound_on_key, outside_press as sound_outside_press, view as sound_view,
};


/// Maps a display to the target Rune places an overlay on: its id, or the primary output.
fn target(display: &Display) -> DisplayTarget {
    match &display.id {
        Some(id) => DisplayTarget::Id(id.clone()),
        None => DisplayTarget::Primary,
    }
}

/// This display's Wi-Fi panel, anchored below its icon and never taller than the display allows.
pub(super) fn wifi(
    app: &mut App<Bar>,
    display: &Display,
    height: f32,
    palette: palette::Palette,
    config: &network::config::Config,
    commands: &network::provider::Commands,
    interest: &network::provider::Interest,
    borders: &settings::Borders,
) -> OverlayHandle<network::panel::State> {
    // Never ask for a card taller than what is left below the bar on this display.
    let panel_max = network::panel::MAX_H
        .min((height - SURFACE - network::panel::PANEL_GAP).max(network::panel::MIN_H));
    let mut panel_state = network::panel::State::for_display(
        palette,
        config.clone(),
        commands.clone(),
        interest.clone(),
        display.name.clone(),
        borders.clone(),
    );
    panel_state.max_height = panel_max;
    let panel_handle = app.overlay(
        OverlaySpec {
            name: "omn-bar-wifi",
            size: (network::panel::PANEL_W, network::panel::MIN_H),
            edge: ScreenEdge::Top,
            margin: 0.0,
            align: Align::Start,
            inset: 0.0,
            interactive: true,
            view: network::panel::view,
        }
        .options(OverlayOptions {
            display: target(display),
            input: OverlayInput::All,
            keys: KeyPolicy::OnDemand,
            prewarm: true,
            ..Default::default()
        })
        .sizing(ContentSizing::FitHeight)
        .min_size((network::panel::PANEL_W, network::panel::MIN_H))
        .max_size((network::panel::PANEL_W, panel_max))
        .wayland_layer(WaylandLayer::Overlay)
        .exclusive_zone(ExclusiveZone::Ignore)
        .outside(
            match &display.name {
                Some(name) => format!("omn-bar-wifi-{name}"),
                None => "omn-bar-wifi".to_owned(),
            },
            network::panel::outside_press,
        )
        .on_key(network::panel::on_key),
        panel_state,
    );
    let installed = panel_handle.clone();
    panel_handle.update(move |state, _| state.set_handle(installed.clone()));
    panel_handle
}

/// This display's control card, anchored below the control button.
pub(super) fn controls(
    app: &mut App<Bar>,
    display: &Display,
    height: f32,
    palette: palette::Palette,
    borders: &settings::Borders,
    language: &settings::Language,
) -> OverlayHandle<control_center::State> {
    // The control card never asks for more than what is left below the bar either.
    let control_max = control_center::MAX_H
        .min((height - SURFACE - control_center::PANEL_GAP).max(control_center::MIN_H));
    let mut control_state =
        control_center::State::for_display(palette, borders.clone(), language.clone());
    control_state.max_height = control_max;
    let control_handle = app.overlay(
        OverlaySpec {
            name: "omn-bar-controls",
            size: (control_center::PANEL_W, control_center::MIN_H),
            edge: ScreenEdge::Top,
            margin: 0.0,
            align: Align::Start,
            inset: 0.0,
            interactive: true,
            view: control_center::view,
        }
        .options(OverlayOptions {
            display: target(display),
            input: OverlayInput::All,
            keys: KeyPolicy::OnDemand,
            prewarm: true,
            ..Default::default()
        })
        .sizing(ContentSizing::FitHeight)
        .min_size((control_center::PANEL_W, control_center::MIN_H))
        .max_size((control_center::PANEL_W, control_max))
        .wayland_layer(WaylandLayer::Overlay)
        .exclusive_zone(ExclusiveZone::Ignore)
        .outside(
            match &display.name {
                Some(name) => format!("omn-bar-controls-{name}"),
                None => "omn-bar-controls".to_owned(),
            },
            control_center::outside_press,
        )
        .on_key(control_center::on_key),
        control_state,
    );
    let control_installed = control_handle.clone();
    control_handle.update(move |state, _| state.set_handle(control_installed.clone()));
    control_handle
}

/// This display's sound card, anchored below the volume icon.
pub(super) fn sound(
    app: &mut App<Bar>,
    display: &Display,
    height: f32,
    palette: palette::Palette,
    borders: &settings::Borders,
    audio_commands: &audio::provider::Commands,
    settings_command: &Option<Vec<String>>,
) -> OverlayHandle<SoundState> {
    // The sound card never asks for more than what is left below the bar either, nor more
    // than the share of the display its body can fill before it scrolls.
    let sound_max = (height * MAX_SCREEN_FRACTION)
        .min((height - SURFACE - PANEL_GAP).max(MIN_H));
    let mut sound_state = SoundState::for_display(
        palette,
        borders.clone(),
        audio_commands.clone(),
        settings_command.clone(),
    );
    sound_state.max_height = sound_max;
    let sound_handle = app.overlay(
        OverlaySpec {
            name: "omn-bar-sound",
            size: (PANEL_W, MIN_H),
            edge: ScreenEdge::Top,
            margin: 0.0,
            align: Align::Start,
            inset: 0.0,
            interactive: true,
            view: sound_view,
        }
        .options(OverlayOptions {
            display: target(display),
            input: OverlayInput::All,
            keys: KeyPolicy::OnDemand,
            prewarm: true,
            ..Default::default()
        })
        .sizing(ContentSizing::FitHeight)
        .min_size((PANEL_W, MIN_H))
        .max_size((PANEL_W, sound_max))
        .wayland_layer(WaylandLayer::Overlay)
        .exclusive_zone(ExclusiveZone::Ignore)
        .outside(
            match &display.name {
                Some(name) => format!("omn-bar-sound-{name}"),
                None => "omn-bar-sound".to_owned(),
            },
            sound_outside_press,
        )
        .on_key(sound_on_key),
        sound_state,
    );
    let sound_installed = sound_handle.clone();
    sound_handle.update(move |state, _| state.set_handle(sound_installed.clone()));
    sound_handle
}

/// The bar itself: one overlay per display, anchored to the top edge and reserving its height.
pub(super) fn bar(
    app: &mut App<Bar>,
    display: &Display,
    setup: bar::Setup,
) -> OverlayHandle<Bar> {
    let width = setup.width;
    let handle = app.overlay(
        OverlaySpec {
            name: "omn-bar",
            size: (width, WINDOW_H),
            edge: ScreenEdge::Top,
            margin: 0.0,
            align: Align::Start,
            inset: 0.0,
            interactive: true,
            view: bar::view::view,
        }
        .options(OverlayOptions {
            display: target(display),
            input: OverlayInput::Regions,
            prewarm: true,
            ..Default::default()
        })
        // Maximized windows start below the bar instead of under it.
        .wayland_layer(WaylandLayer::Top)
        .exclusive_zone(ExclusiveZone::Reserve(SURFACE as u32))
        .span_edge(true)
        // Rasterizes the configured drawings with this display's scale, before the first
        // frame, and hands the overlay's waker to the image cache so a late decode
        // redraws the bar.
        .setup(bar::widgets::items_setup)
        .poll(bar::poll),
        Bar::for_display(setup),
    );
    handle.show();
    handle
}
