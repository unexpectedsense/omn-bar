//! The bar's runtime: loads the configuration, builds the app and its overlays, and wires the
//! providers, the control socket and the watchers.

use std::sync::{Arc, Mutex};

use rune::{
    Align, AnyWindowSpec, App, AppSpec, ExclusiveZone, Live,
    OverlayHandle, OverlayInput, OverlayOptions, OverlaySpec, RunOptions, ScreenEdge, WaylandLayer,
    WindowSpec,
};

use crate::{
    Bar, SURFACE, WINDOW_H, apps, audio, bar, battery, control_center, i18n, init, items, items_json,
    items_setup, network, niri, palette, poll, settings, sound, usage, view, wheel,
};

pub(crate) mod client;
pub(crate) mod config_watch;

mod headless;
mod overlays;
mod providers;
mod socket;

pub(crate) fn run() {
    if let Some(command) = std::env::args().nth(1).filter(|arg| !arg.starts_with('-')) {
        std::process::exit(client::client_mode(&command));
    }
    let (palette, warnings) = palette::load();
    let (battery_config, battery_warnings) = battery::config::load();
    let (network_config, network_warnings) = network::config::load();
    let (sound_config, sound_warnings) = sound::config::load();
    let battery_contrast = battery::config::contrast_warning(&battery_config, &palette);
    let (specs, items_warnings) = items_json::load();
    let (names, names_warnings) = apps::load();
    let (borders, settings_warnings) = settings::load();
    let language = borders.language();
    let registry = i18n::Registry::load();
    for warning in registry.warnings() {
        eprintln!("omn-bar: language: {warning}");
    }
    let saved = language.setting();
    let mut resolved = i18n::resolve(&registry, &saved);
    if saved != settings::DEFAULT_LANGUAGE && registry.lang(&saved).is_none() {
        language.set(settings::DEFAULT_LANGUAGE);
        resolved = i18n::resolve(&registry, settings::DEFAULT_LANGUAGE);
    }
    i18n::install(registry, resolved);
    for warning in warnings
        .into_iter()
        .chain(items_warnings)
        .chain(names_warnings)
        .chain(battery_warnings)
        .chain(network_warnings)
        .chain(sound_warnings)
        .chain(settings_warnings)
        .chain(battery_contrast)
    {
        eprintln!("omn-bar: {warning}");
    }
    // The footer can only exist if the configured program is on this PATH; a missing
    // `pavucontrol` hides the row instead of offering a dead press.
    let sound_settings = if sound_config
        .settings_program(rune::env::var("PATH").as_deref())
        .is_some()
    {
        sound_config.command()
    } else {
        None
    };
    let specs = Arc::new(specs);
    let names = Arc::new(names);
    let audio_handle: Arc<Mutex<Option<audio::provider::Handle>>> = Arc::new(Mutex::new(None));
    let audio_slot = Arc::clone(&audio_handle);
    let usage_handle: Arc<Mutex<Option<usage::provider::Handle>>> = Arc::new(Mutex::new(None));
    let usage_slot = Arc::clone(&usage_handle);
    rune::run_windows_with(RunOptions { accessory: true }, move |displays| {
        let model = Arc::new(niri::Model::default());
        let mut app = App::new(AppSpec {
            poll: Some(poll),
            scenes: bar::previews::SCENES,
            ..AppSpec::new("omn-bar", (1280.0, WINDOW_H), init, view)
        })
        .windowless();
        let (network_commands, provider_rx) = network::provider::channel();
        let (audio_commands, audio_rx) = audio::provider::channel();
        let (usage_commands, usage_rx) = usage::provider::channel();
        let network_interest = network::provider::Interest::default();
        let mut bars: Vec<OverlayHandle<Bar>> = Vec::new();
        let mut panels: Vec<OverlayHandle<network::panel::State>> = Vec::new();
        let mut controls: Vec<OverlayHandle<control_center::State>> = Vec::new();
        let mut sounds: Vec<OverlayHandle<sound::State>> = Vec::new();
        for display in displays {
            let width = (display.size.0 as f32 / display.scale.max(0.1) as f32).max(64.0);
            let height = (display.size.1 as f32 / display.scale.max(0.1) as f32).max(64.0);
            let panel_handle = overlays::wifi(
                &mut app,
                display,
                height,
                palette,
                &network_config,
                &network_commands,
                &network_interest,
                &borders,
            );
            panels.push(panel_handle.clone());
            let control_handle = overlays::controls(
                &mut app,
                display,
                height,
                palette,
                &borders,
                &language,
            );
            controls.push(control_handle.clone());
            let sound_handle = overlays::sound(
                &mut app,
                display,
                height,
                palette,
                &borders,
                &audio_commands,
                &sound_settings,
            );
            sounds.push(sound_handle.clone());
            let handle = app.overlay(
                OverlaySpec {
                    name: "omn-bar",
                    size: (width, WINDOW_H),
                    edge: ScreenEdge::Top,
                    margin: 0.0,
                    align: Align::Start,
                    inset: 0.0,
                    interactive: true,
                    view,
                }
                .options(OverlayOptions {
                    display: client::target(display),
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
                .setup(items_setup)
                .poll(poll),
                Bar {
                    model: model.clone(),
                    output: display.name.clone(),
                    clock: crate::Clock::now(),
                    palette,
                    names: names.clone(),
                    icons: apps::Icons::default(),
                    specs: specs.clone(),
                    items: items::Items::default(),
                    hovered: None,
                    battery: battery::State::default(),
                    battery_config: battery_config.clone(),
                    network: network::State::default(),
                    network_rect: [0.0; 4],
                    network_panel: Some(panel_handle),
                    controls_rect: [0.0; 4],
                    controls_panel: Some(control_handle),
                    sound_rect: [0.0; 4],
                    sound_panel: Some(sound_handle),
                    audio: audio::Level::default(),
                    audio_commands: audio_commands.clone(),
                    network_commands: network_commands.clone(),
                    network_interest: network_interest.clone(),
                    scale: display.scale as f32,
                    width,
                    waker: None,
                    wheels: wheel::Deck::new(wheel::CPU_VALUE, wheel::RAM_VALUE),
                    usage: usage::Reading::default(),
                    slide: Live::new([0.0, 0.0]),
                    fade: Live::new(1.0),
                },
            );
            handle.show();
            bars.push(handle);
        }
        // A language change reaches every surface through this hook: the bar relabels its clock
        // and repaints, and the two panels plus the control card redraw with the new text.
        let bars_for_language = bars.clone();
        let panels_for_language = panels.clone();
        let controls_for_language = controls.clone();
        let sounds_for_language = sounds.clone();
        i18n::on_change(Arc::new(move || {
            for bar in &bars_for_language {
                bar.update(|state, _| state.clock.relabel());
            }
            for panel in &panels_for_language {
                panel.update(|_, _| {});
            }
            for control in &controls_for_language {
                control.update(|_, _| {});
            }
            for sound in &sounds_for_language {
                sound.update(|_, _| {});
            }
        }));
        // A headless snapshot, or a `--scene` even outside one, keeps the state the scene set.
        if client::starts_providers(rune::is_headless(), std::env::args()) {
            providers::start(
                &bars,
                &panels,
                &sounds,
                &network_commands,
                provider_rx,
                &network_interest,
                &audio_commands,
                audio_rx,
                &audio_slot,
                &usage_commands,
                usage_rx,
                &usage_slot,
            );
        }
        socket::serve(bars.clone(), usage_commands.clone());
        config_watch::watch_config(bars.clone(), panels, controls, sounds, language);
        let feeds = bars;
        niri::watch(move |model| {
            for bar in &feeds {
                let model = model.clone();
                bar.update(move |s, _| s.model = model.clone());
            }
        });
        let mut windows: Vec<AnyWindowSpec> = vec![WindowSpec::from_app("omn-bar", app).into()];
        windows.extend(headless::windows());
        windows
    });
    providers::stop(&audio_handle, &usage_handle);
}
