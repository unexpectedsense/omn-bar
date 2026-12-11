//! Watches every configuration file and repaints the bars, panels and sounds when one changes.

use std::sync::Arc;
use std::time::Duration;

use rune::OverlayHandle;

use crate::{
    Bar, desktop::apps, modules::battery, bar::control_center, i18n, modules::items, modules::items::items_json, modules::network, theme::palette, theme::settings,
};
use crate::modules::audio::panel::State as SoundState;

pub(crate) fn watch_config(
    bars: Vec<OverlayHandle<Bar>>,
    panels: Vec<OverlayHandle<network::panel::State>>,
    controls: Vec<OverlayHandle<control_center::State>>,
    sounds: Vec<OverlayHandle<SoundState>>,
    language: settings::Language,
) {
    let colours = palette::path();
    let battery_path = battery::config::path();
    let network_path = network::config::path();
    let items_path = items_json::path();
    let names_path = apps::path();
    let settings_path = settings::path();
    if colours.is_none()
        && battery_path.is_none()
        && network_path.is_none()
        && items_path.is_none()
        && names_path.is_none()
        && settings_path.is_none()
    {
        return;
    }
    std::thread::spawn(move || {
        let mut last_colours = palette::stamp(colours.as_deref());
        let mut last_battery = battery::config::stamp(battery_path.as_deref());
        let mut last_network = network::config::stamp(network_path.as_deref());
        let mut last_items = palette::stamp(items_path.as_deref());
        let mut last_names = palette::stamp(names_path.as_deref());
        let mut last_settings = palette::stamp(settings_path.as_deref());
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let stamp = palette::stamp(colours.as_deref());
            if stamp != last_colours {
                last_colours = stamp;
                reload_colours(&bars, &panels, &controls, &sounds);
            }
            let stamp = battery::config::stamp(battery_path.as_deref());
            if stamp != last_battery {
                last_battery = stamp;
                reload_battery_config(&bars);
            }
            let stamp = network::config::stamp(network_path.as_deref());
            if stamp != last_network {
                last_network = stamp;
                reload_network_config(&bars, &panels);
            }
            let stamp = palette::stamp(items_path.as_deref());
            if stamp != last_items {
                last_items = stamp;
                reload_items(&bars);
            }
            let stamp = palette::stamp(names_path.as_deref());
            if stamp != last_names {
                last_names = stamp;
                reload_names(&bars);
            }
            let stamp = palette::stamp(settings_path.as_deref());
            if stamp != last_settings {
                last_settings = stamp;
                if let Some(saved) = settings::read_language() {
                    language.remember(&saved);
                    let (_, warnings) = i18n::refresh(&saved);
                    for warning in warnings {
                        eprintln!("omn-bar: language: {warning}");
                    }
                    for control in &controls {
                        control.update(|_, _| {});
                    }
                }
            }
        }
    });
}

/// Repaints every bar with the palette file's colours, or the theme's when the file is gone.
fn reload_colours(
    bars: &[OverlayHandle<Bar>],
    panels: &[OverlayHandle<network::panel::State>],
    controls: &[OverlayHandle<control_center::State>],
    sounds: &[OverlayHandle<SoundState>],
) {
    match palette::read() {
        Ok((next, warnings)) => {
            for warning in warnings {
                eprintln!("omn-bar: {warning}");
            }
            if let Ok((config, _)) = battery::config::read()
                && let Some(warning) = battery::config::contrast_warning(&config, &next)
            {
                eprintln!("omn-bar: {warning}");
            }
            for bar in bars {
                bar.update(move |s, _| s.palette = next);
            }
            for panel in panels {
                panel.update(move |s, _| s.palette = next);
            }
            for control in controls {
                control.update(move |s, _| s.palette = next);
            }
            for sound in sounds {
                sound.update(move |s, _| s.palette = next);
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            // Removed while running: fall back to the theme's colours, but do not write the file
            // again behind the user's back.
            for bar in bars {
                bar.update(move |s, _| s.palette = palette::Palette::default());
            }
            for panel in panels {
                panel.update(move |s, _| s.palette = palette::Palette::default());
            }
            for control in controls {
                control.update(move |s, _| s.palette = palette::Palette::default());
            }
            for sound in sounds {
                sound.update(move |s, _| s.palette = palette::Palette::default());
            }
        }
        Err(err) => eprintln!("omn-bar: {err}"),
    }
}

/// Repaints every bar with the battery file's settings, or the defaults when the file is gone.
fn reload_battery_config(bars: &[OverlayHandle<Bar>]) {
    match battery::config::read() {
        Ok((next, warnings)) => {
            for warning in warnings {
                eprintln!("omn-bar: {warning}");
            }
            let palette = palette::read()
                .map(|(palette, _)| palette)
                .unwrap_or_default();
            if let Some(warning) = battery::config::contrast_warning(&next, &palette) {
                eprintln!("omn-bar: {warning}");
            }
            for bar in bars {
                let next = next.clone();
                bar.update(move |s, _| s.battery_config = next.clone());
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            // Removed while running: fall back to the built-in settings without recreating it.
            for bar in bars {
                bar.update(move |s, _| s.battery_config = battery::config::Config::default());
            }
        }
        Err(err) => eprintln!("omn-bar: {err}"),
    }
}

/// Updates every panel with the configured advanced command (reserved for a future link), or
/// the default when the file is gone.
fn reload_network_config(
    _bars: &[OverlayHandle<Bar>],
    panels: &[OverlayHandle<network::panel::State>],
) {
    match network::config::read() {
        Ok((next, warnings)) => {
            for warning in warnings {
                eprintln!("omn-bar: {warning}");
            }
            for panel in panels {
                let next = next.clone();
                panel.update(move |s, _| s.config = next.clone());
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            // Removed while running: fall back to the built-in command without recreating it.
            for panel in panels {
                panel.update(|s, _| s.config = network::config::Config::default());
            }
        }
        Err(err) => eprintln!("omn-bar: {err}"),
    }
}

/// Repaints every bar with the names file's rules, or the derived names when the file is gone.
fn reload_names(bars: &[OverlayHandle<Bar>]) {
    match apps::read() {
        Ok((next, warnings)) => {
            for warning in warnings {
                eprintln!("omn-bar: {warning}");
            }
            let next = Arc::new(next);
            for bar in bars {
                let next = next.clone();
                bar.update(move |s, _| {
                    s.names = next.clone();
                    // The new rules may name new icons, so decode them before the next view.
                    if let Some(waker) = s.waker.clone() {
                        s.icons.load(waker, s.scale, &s.names);
                    }
                });
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            for bar in bars {
                bar.update(|s, _| {
                    s.names = Arc::new(apps::Names::default());
                    s.icons = apps::Icons::default();
                });
            }
        }
        Err(err) => eprintln!("omn-bar: {err}"),
    }
}

/// Re-rasterizes every bar's items from the file, or the shipped ones when the file is gone.
fn reload_items(bars: &[OverlayHandle<Bar>]) {
    let specs = match items_json::read() {
        Ok((specs, warnings)) => {
            for warning in warnings {
                eprintln!("omn-bar: {warning}");
            }
            specs
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => items::Specs::shipped(),
        Err(err) => {
            eprintln!("omn-bar: {err}");
            return;
        }
    };
    let specs = Arc::new(specs);
    for bar in bars {
        let specs = specs.clone();
        bar.update(move |s, _| {
            // The new list numbers its items from zero again, so the pointer state is stale.
            s.hovered = None;
            if let Some(waker) = s.waker.clone() {
                s.items.load(waker, s.scale, (*specs).clone());
            }
            s.specs = specs.clone();
        });
    }
}
