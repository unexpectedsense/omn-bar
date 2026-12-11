//! The sound card's headless preview: the state its snapshot window draws.

use rune::{Cx, El, col};

use crate::modules::icons::device_icon::DeviceIcon;
use crate::theme::palette;
use crate::theme::settings;

use super::panel::{DEFAULT_VOLUME, State, view as sound_view};
use super::{InputLevel, Sink, Source};

/// The sound card's headless preview; `--window omn-bar-sound` renders it over the bar's ground.
pub(crate) fn sound_preview_init() -> State {
    let mut state = State::for_display(
        palette::Palette::default(),
        settings::Borders::detached(true),
        super::provider::Commands::detached(),
        Some(vec!["pavucontrol".to_owned()]),
    );
    state.available = true;
    state.sinks = sound_preview_sinks();
    state.default_sink = "alsa_output.pci".to_owned();
    state.sources = sound_preview_sources();
    state.default_source = "alsa_input.pci".to_owned();
    state.input = Some(InputLevel {
        volume: 62.0,
        muted: false,
    });
    state.input_volume = 62.0;
    state.input_muted = false;
    state
}

/// The three outputs the Phase 1 card drew, now as the server would report them.
fn sound_preview_sinks() -> Vec<Sink> {
    [
        (
            "alsa_output.pci",
            "Built-in Speakers",
            DeviceIcon::Speaker,
        ),
        (
            "bluez_output",
            "Bluetooth Headphones",
            DeviceIcon::Headphones,
        ),
        (
            "alsa_output.pci.hdmi-stereo",
            "HDMI / DisplayPort",
            DeviceIcon::Monitor,
        ),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (name, description, icon))| Sink {
        index: index as u32,
        name: name.to_owned(),
        description: description.to_owned(),
        icon,
    })
    .collect()
}

fn scene_sound(state: &mut State) {
    state.volume = DEFAULT_VOLUME;
    state.muted = false;
}

fn scene_sound_muted(state: &mut State) {
    state.volume = DEFAULT_VOLUME;
    state.muted = true;
}

/// The input's muted snapshot: the slashed glyph, the dimmed fill and the same level, so the
/// two states can be compared side by side.
fn scene_sound_input_muted(state: &mut State) {
    state.input_muted = true;
    state.input = Some(InputLevel {
        volume: state.input_volume,
        muted: true,
    });
}

/// The two microphones the `Input` preview lists; the odd USB one checks the row is not
/// hard-coded to the real machine's built-in card.
fn sound_preview_sources() -> Vec<Source> {
    [
        ("alsa_input.pci", "Internal Microphone"),
        ("alsa_input.usb", "USB Microphone"),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (name, description))| Source {
        index: (index + 1) as u32,
        name: name.to_owned(),
        description: description.to_owned(),
    })
    .collect()
}

pub(crate) fn sound_preview(state: &State, cx: &mut Cx<State>) -> El {
    let dark = cx.system_dark();
    let bg = if dark { "#0b1620" } else { "#f2f2f4" };
    col()
        .w_full()
        .h_full()
        .items_center()
        .justify_center()
        .padding(16.0)
        .fill(rune::color::hex(bg).expect("a six-digit colour literal"))
        .child(sound_view(state, cx))
}

/// The sound card's headless scenes; `--window omn-bar-sound --scene panel-sound*`.
pub(crate) const SOUND_SCENES: &[(&str, fn(&mut State))] = &[
    ("panel-sound", scene_sound),
    ("panel-sound-muted", scene_sound_muted),
    ("panel-sound-input-muted", scene_sound_input_muted),
];
