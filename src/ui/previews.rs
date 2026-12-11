//! The headless previews of the shared switch and slider.

use rune::tok;
use rune::{Cx, El, col};

use crate::theme::palette;

use super::{slider, toggle};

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
