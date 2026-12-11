//! The headless states the snapshot runs render. Each `--scene <name>` picks one mutator from
//! the tables below, and `--window <name>` picks the view the state is drawn with.

use rune::tok;
use rune::{Cx, El, col, row};

use crate::{
    Bar, modules::battery, bar::control_center, modules::icons::device_icon, modules::network,
    theme::palette, theme::settings, ui::slider, ui::toggle, modules::icons::volume_icon,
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

/// The toggle's headless preview, one state per scene; `--window omn-bar-toggle` renders it.
#[derive(Clone, Copy, Default)]
pub(crate) struct TogglePreview {
    on: bool,
    dark: bool,
}

pub(crate) fn toggle_preview_init() -> TogglePreview {
    TogglePreview::default()
}

pub(crate) fn toggle_preview(state: &TogglePreview, _cx: &mut Cx<TogglePreview>) -> El {
    // The default dark accent is the bar's own #4392f7; reuse it in both modes so the on ramp
    // stays the same token pair, as the theme defines it.
    let accent = tok::accent(0, true);
    let colors = toggle::toggle_colors(state.dark, accent);
    let backdrop = if state.dark { "#0b1620" } else { "#f2f2f4" };
    col()
        .w_full()
        .h_full()
        .items_center()
        .justify_center()
        .fill(rune::color::hex(backdrop).unwrap())
        .child(toggle::view(state.on, &colors))
}

fn scene_toggle_dark_off(state: &mut TogglePreview) {
    state.on = false;
    state.dark = true;
}

fn scene_toggle_dark_on(state: &mut TogglePreview) {
    state.on = true;
    state.dark = true;
}

fn scene_toggle_light_off(state: &mut TogglePreview) {
    state.on = false;
    state.dark = false;
}

fn scene_toggle_light_on(state: &mut TogglePreview) {
    state.on = true;
    state.dark = false;
}

/// The toggle's headless scenes; `--window omn-bar-toggle --scene toggle-*` renders one.
pub(crate) const TOGGLE_SCENES: &[(&str, fn(&mut TogglePreview))] = &[
    ("toggle-dark-off", scene_toggle_dark_off),
    ("toggle-dark-on", scene_toggle_dark_on),
    ("toggle-light-off", scene_toggle_light_off),
    ("toggle-light-on", scene_toggle_light_on),
];

/// The volume icon's headless preview; `--window omn-bar-volume` renders it enlarged.
pub(crate) fn volume_preview_init() -> palette::Palette {
    palette::Palette::default()
}

pub(crate) fn volume_preview(state: &palette::Palette, _cx: &mut Cx<palette::Palette>) -> El {
    let colors = state.colors(true);
    col()
        .w_full()
        .h_full()
        .items_center()
        .justify_center()
        .fill(rune::color::hex("#0b1620").unwrap())
        .child(volume_icon::view(&colors, volume_icon::ARCS))
}

/// The volume icon's headless scenes; `--window omn-bar-volume --scene volume` renders one.
pub(crate) const VOLUME_SCENES: &[(&str, fn(&mut palette::Palette))] = &[("volume", |_| {})];

/// The device glyphs' headless preview: all three on the bar's ground, enlarged by `--scale`;
/// `--window omn-bar-device-icons` renders it.
pub(crate) fn device_icons_preview(state: &palette::Palette, _cx: &mut Cx<palette::Palette>) -> El {
    let colors = state.colors(true);
    col()
        .w_full()
        .h_full()
        .items_center()
        .justify_center()
        .fill(rune::color::hex("#0b1620").unwrap())
        .child(
            row()
                .gap(16.0)
                .items_center()
                .child(device_icon::view(device_icon::DeviceIcon::Speaker, colors.base))
                .child(device_icon::view(
                    device_icon::DeviceIcon::Headphones,
                    colors.base,
                ))
                .child(device_icon::view(device_icon::DeviceIcon::Monitor, colors.base)),
        )
}

pub(crate) const DEVICE_ICON_SCENES: &[(&str, fn(&mut palette::Palette))] = &[("device-icons", |_| {})];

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

/// The slider's headless preview: one value on the bar's ground, for the geometry snapshots.
#[derive(Clone, Copy)]
pub(crate) struct SliderPreview {
    value: f32,
}

pub(crate) fn slider_preview_init() -> SliderPreview {
    SliderPreview { value: 65.0 }
}

fn scene_slider_0(state: &mut SliderPreview) {
    state.value = 0.0;
}

fn scene_slider_18(state: &mut SliderPreview) {
    state.value = 18.0;
}

fn scene_slider_65(state: &mut SliderPreview) {
    state.value = 65.0;
}

fn scene_slider_100(state: &mut SliderPreview) {
    state.value = 100.0;
}

/// The width the standalone snapshots draw: the sound card's slider with its default border.
const SLIDER_PREVIEW_W: f32 = 212.0;

pub(crate) fn slider_preview(state: &SliderPreview, cx: &mut Cx<SliderPreview>) -> El {
    let dark = cx.system_dark();
    let colors = palette::Palette::default().colors(dark);
    let sc = slider::slider_colors(dark, colors.accent);
    let bg = if dark { "#0b1620" } else { "#f2f2f4" };
    col()
        .w_full()
        .h_full()
        .items_center()
        .justify_center()
        .padding(16.0)
        .fill(rune::color::hex(bg).expect("a six-digit colour literal"))
        .child(slider::view(
            "preview-slider",
            state.value,
            SLIDER_PREVIEW_W,
            &sc,
            false,
        ))
}

/// The slider's headless scenes; `--window omn-bar-slider --scene slider-*`.
pub(crate) const SLIDER_SCENES: &[(&str, fn(&mut SliderPreview))] = &[
    ("slider-0", scene_slider_0),
    ("slider-18", scene_slider_18),
    ("slider-65", scene_slider_65),
    ("slider-100", scene_slider_100),
];

/// The headless states `--scene battery-*` and `--scene network-*` render; `--crop` keeps one
/// module alone.
#[allow(clippy::type_complexity)]
pub(crate) const SCENES: &[(&str, fn(&mut Bar))] = &[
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

