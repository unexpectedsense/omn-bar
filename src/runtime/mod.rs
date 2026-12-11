//! The bar's runtime: loads the configuration, builds the app and its overlays, and wires the
//! providers, the control socket and the watchers.

use std::sync::{Arc, Mutex};

use rune::{AnyWindowSpec, App, AppSpec, OverlayHandle, RunOptions, WindowSpec};

use crate::{
    Bar, WINDOW_H, desktop::apps, modules::audio, bar, modules::battery, bar::control_center, i18n, modules::items, modules::network, desktop::niri,
    theme::palette, theme::settings, modules::usage,
};
use crate::modules::audio::panel::State as SoundState;

pub(crate) mod config_watch;
mod headless;
pub(crate) mod ipc;
mod overlays;
mod providers;

pub(crate) fn run() {
    if let Some(command) = std::env::args().nth(1).filter(|arg| !arg.starts_with('-')) {
        std::process::exit(ipc::client::client_mode(&command));
    }
    let (palette, warnings) = palette::load();
    let (battery_config, battery_warnings) = battery::config::load();
    let (network_config, network_warnings) = network::config::load();
    let (sound_config, sound_warnings) = audio::config::load();
    let battery_contrast = battery::config::contrast_warning(&battery_config, &palette);
    let (specs, items_warnings) = items::config::load();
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
            poll: Some(bar::poll),
            scenes: bar::previews::SCENES,
            ..AppSpec::new("omn-bar", (1280.0, WINDOW_H), bar::init, bar::view::view)
        })
        .windowless();
        let (network_commands, provider_rx) = network::provider::channel();
        let (audio_commands, audio_rx) = audio::provider::channel();
        let (usage_commands, usage_rx) = usage::provider::channel();
        let network_interest = network::provider::Interest::default();
        let mut bars: Vec<OverlayHandle<Bar>> = Vec::new();
        let mut panels: Vec<OverlayHandle<network::panel::State>> = Vec::new();
        let mut controls: Vec<OverlayHandle<control_center::State>> = Vec::new();
        let mut sounds: Vec<OverlayHandle<SoundState>> = Vec::new();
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
            let setup = bar::Setup {
                model: model.clone(),
                output: display.name.clone(),
                width,
                scale: display.scale as f32,
                palette,
                names: names.clone(),
                specs: specs.clone(),
                battery_config: battery_config.clone(),
                network_panel: Some(panel_handle),
                controls_panel: Some(control_handle),
                sound_panel: Some(sound_handle),
                audio_commands: audio_commands.clone(),
                network_commands: network_commands.clone(),
                network_interest: network_interest.clone(),
            };
            let handle = overlays::bar(&mut app, display, setup);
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
        // A headless snapshot, or a `--scene` even outside one, keeps the state the scene set:
        // neither the providers nor the compositor watcher may touch it.
        let background = headless::starts_providers(rune::is_headless(), std::env::args());
        if background {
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
        ipc::server::serve(bars.clone(), usage_commands.clone());
        config_watch::watch_config(bars.clone(), panels, controls, sounds, language);
        if background {
            let feeds = bars;
            niri::watch(move |model| {
                for bar in &feeds {
                    let model = model.clone();
                    bar.update(move |s, _| s.model = model.clone());
                }
            });
        }
        let mut windows: Vec<AnyWindowSpec> = vec![WindowSpec::from_app("omn-bar", app).into()];
        windows.extend(headless::windows());
        windows
    });
    providers::stop(&audio_handle, &usage_handle);
}
