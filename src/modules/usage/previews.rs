//! The CPU/RAM wheel's headless preview: one meter over the bar's ground.

use rune::{Cx, El, col};

use super::wheel;

/// The wheel's headless preview: one meter over the bar's ground, enlarged by `--scale`.
#[derive(Clone)]
pub(crate) struct WheelPreview {
    meter: wheel::WheelMeter,
    dark: bool,
}

pub(crate) fn wheel_preview_init() -> WheelPreview {
    WheelPreview {
        meter: wheel::WheelMeter::rest(wheel::CPU_LABEL, wheel::CPU_VALUE),
        dark: true,
    }
}

pub(crate) fn wheel_preview(state: &WheelPreview, _cx: &mut Cx<WheelPreview>) -> El {
    let colors = wheel::wheel_colors(state.dark);
    let backdrop = if state.dark { "#0b1620" } else { "#f2f2f4" };
    col()
        .w_full()
        .h_full()
        .items_center()
        .justify_center()
        .fill(rune::color::hex(backdrop).expect("a six-digit colour literal"))
        .child(wheel::view(&state.meter, &colors).key("wheel"))
}

fn wheel_rest(value: i32, dark: bool) -> WheelPreview {
    WheelPreview {
        meter: wheel::WheelMeter::rest(wheel::CPU_LABEL, value),
        dark,
    }
}

/// The frame at eased progress `t` of a real `from → to` spin: the same belt and duration the bar
/// uses, sampled instead of a copy of the curve.
fn wheel_spin(from: i32, to: i32, t: f64) -> WheelPreview {
    let ms = wheel::spin_duration_ms(wheel::belt(from, to).travel()) as f64;
    WheelPreview {
        meter: wheel::WheelMeter::spin(wheel::CPU_LABEL, from, to, t * ms / 1000.0),
        dark: true,
    }
}

fn scene_wheel_dark_0(state: &mut WheelPreview) {
    *state = wheel_rest(0, true);
}

fn scene_wheel_dark_7(state: &mut WheelPreview) {
    *state = wheel_rest(7, true);
}

fn scene_wheel_dark_63(state: &mut WheelPreview) {
    *state = wheel_rest(63, true);
}

/// The 63→64 hop at its halfway point, for the static look of an in-flight frame.
fn scene_wheel_dark_63_5(state: &mut WheelPreview) {
    *state = wheel_spin(63, 64, 0.5);
}

fn scene_wheel_dark_64(state: &mut WheelPreview) {
    *state = wheel_rest(64, true);
}

fn scene_wheel_dark_100(state: &mut WheelPreview) {
    *state = wheel_rest(100, true);
}

fn scene_wheel_light_63(state: &mut WheelPreview) {
    *state = wheel_rest(63, false);
}

/// The wheel's headless scenes; `--window omn-bar-wheel --scene wheel-*`.
pub(crate) const WHEEL_SCENES: &[(&str, fn(&mut WheelPreview))] = &[
    ("wheel-dark-0", scene_wheel_dark_0),
    ("wheel-dark-7", scene_wheel_dark_7),
    ("wheel-dark-63", scene_wheel_dark_63),
    ("wheel-dark-63-5", scene_wheel_dark_63_5),
    ("wheel-dark-64", scene_wheel_dark_64),
    ("wheel-dark-100", scene_wheel_dark_100),
    ("wheel-light-63", scene_wheel_light_63),
];
