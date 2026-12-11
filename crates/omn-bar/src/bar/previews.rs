//! The headless states the snapshot runs render. Each `--scene <name>` picks one mutator from
//! the tables below, and `--window <name>` picks the view the state is drawn with.

use crate::{
    Bar, Clock, modules::battery, bar::control_center, modules::network,
    modules::usage::Reading as UsageReading, modules::usage::wheel, theme::palette,
    theme::settings,
};

fn scene_battery_85(s: &mut Bar) {
    battery::previews::scene_85(&mut s.battery);
}

fn scene_battery_15(s: &mut Bar) {
    battery::previews::scene_15(&mut s.battery);
}

fn scene_battery_5(s: &mut Bar) {
    battery::previews::scene_5(&mut s.battery);
}

fn scene_battery_charging(s: &mut Bar) {
    battery::previews::scene_charging(&mut s.battery);
}

fn scene_battery_plugged(s: &mut Bar) {
    battery::previews::scene_plugged(&mut s.battery);
}

fn scene_battery_full(s: &mut Bar) {
    battery::previews::scene_full(&mut s.battery);
}

fn scene_network_3(s: &mut Bar) {
    network::previews::scene_wifi_3(&mut s.network);
}

fn scene_network_2(s: &mut Bar) {
    network::previews::scene_wifi_2(&mut s.network);
}

fn scene_network_1(s: &mut Bar) {
    network::previews::scene_wifi_1(&mut s.network);
}

fn scene_network_0(s: &mut Bar) {
    network::previews::scene_wifi_0(&mut s.network);
}

fn scene_network_connecting(s: &mut Bar) {
    network::previews::scene_wifi_connecting(&mut s.network);
}

fn scene_network_off(s: &mut Bar) {
    network::previews::scene_wifi_off(&mut s.network);
}

fn scene_network_ethernet(s: &mut Bar) {
    network::previews::scene_wifi_ethernet(&mut s.network);
}

fn scene_network_limited(s: &mut Bar) {
    network::previews::scene_wifi_limited(&mut s.network);
}

fn scene_network_unavailable(s: &mut Bar) {
    network::previews::scene_wifi_unavailable(&mut s.network);
}

/// The whole bar with every live value pinned: a fixed date and time, and resting CPU and RAM
/// wheels. The clock strings are literals rather than [`Clock::from`] so the capture reads no
/// time zone and no catalog, and the wheels skip the sampler.
fn scene_bar_dark(s: &mut Bar) {
    s.clock = Clock {
        // The scene's own fixed value: `poll` must not replace it with the wall clock.
        pinned: true,
        // 2026-12-01T09:41:00Z, the minute the date and time strings describe.
        minute: 29_935_301,
        time: "11:41".to_owned(),
        weekday: "TUE".to_owned(),
        month: "DEC".to_owned(),
        day: "01".to_owned(),
    };
    s.wheels = wheel::Deck::new(63, 88);
    s.usage = UsageReading {
        cpu: Some(63),
        ram: Some(88),
    };
}

/// The control card's headless preview; `--window omn-bar-controls` renders it.
pub(crate) fn controls_preview_init() -> control_center::State {
    let borders = settings::Borders::detached(true);
    control_center::State::for_display(
        palette::Palette::default(),
        borders.clone(),
        borders.language(),
    )
}

fn scene_controls_off(state: &mut control_center::State) {
    state.borders = settings::Borders::detached(false);
}

fn scene_controls_on(state: &mut control_center::State) {
    state.borders = settings::Borders::detached(true);
}

fn scene_controls_language(state: &mut control_center::State) {
    state.language_open = true;
}

/// The control card's headless scenes; `--window omn-bar-controls --scene controls-*`.
pub(crate) const CONTROL_SCENES: &[(&str, fn(&mut control_center::State))] = &[
    ("controls-off", scene_controls_off),
    ("controls-on", scene_controls_on),
    ("controls-language", scene_controls_language),
];

/// The headless states `--scene battery-*` and `--scene network-*` render; `--crop` keeps one
/// module alone.
#[allow(clippy::type_complexity)]
pub(crate) const SCENES: &[(&str, fn(&mut Bar))] = &[
    ("bar-dark", scene_bar_dark),
    ("battery-85", scene_battery_85),
    ("battery-15", scene_battery_15),
    ("battery-5", scene_battery_5),
    ("battery-charging", scene_battery_charging),
    ("battery-plugged", scene_battery_plugged),
    ("battery-full", scene_battery_full),
    ("network-3", scene_network_3),
    ("network-2", scene_network_2),
    ("network-1", scene_network_1),
    ("network-0", scene_network_0),
    ("network-connecting", scene_network_connecting),
    ("network-off", scene_network_off),
    ("network-ethernet", scene_network_ethernet),
    ("network-limited", scene_network_limited),
    ("network-unavailable", scene_network_unavailable),
];

