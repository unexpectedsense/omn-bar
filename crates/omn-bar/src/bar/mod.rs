//! The bar's state and drawing.

use std::sync::Arc;
use std::time::Duration;

use rune::{Live, OverlayHandle, Tx, Waker};

use crate::{
    Clock, SURFACE, epoch_ms, desktop::{apps, niri},
    modules::audio::{
        self,
        panel::{State as SoundState, close, visible_arcs},
    },
    modules::usage::wheel,
    modules::{battery, items, network, usage},
    theme::palette,
};

pub(crate) mod center_group;
pub(crate) mod clock;
pub(crate) mod control_center;
pub(crate) mod layout;
pub(crate) mod motion;
pub(crate) mod previews;
pub(crate) mod view;
pub(crate) mod widgets;

#[cfg(test)]
mod tests;

pub(crate) struct Bar {
    pub(crate) model: Arc<niri::Model>,
    /// The display's output name; `None` shows every workspace.
    output: Option<String>,
    pub(crate) clock: Clock,
    pub(crate) palette: palette::Palette,
    /// The rules that translate window ids into title names, as `apps.jsonc` describes them.
    pub(crate) names: Arc<apps::Names>,
    /// The rules' icons, decoded once per display in [`apps::Icons::load`].
    pub(crate) icons: apps::Icons,
    /// The items each region draws, as `items.jsonc` describes them; shared across displays.
    pub(crate) specs: Arc<items::Specs>,
    /// The configured drawings, rasterized once per display in [`items::Items::load`].
    pub(crate) items: items::Items,
    /// Which item the pointer is over, so its tint turns to `accent` on the next view.
    pub(crate) hovered: Option<usize>,
    /// The system battery: the last reading and whether its tooltip is open.
    pub(crate) battery: battery::State,
    /// The battery's signal settings: which tokens colour it and when it blinks, from
    /// `battery.jsonc`.
    pub(crate) battery_config: battery::config::Config,
    /// The network indicator: the last snapshot and whether its tooltip is open.
    pub(crate) network: network::State,
    /// The module's last laid-out rect, for anchoring the panel below it.
    network_rect: [f32; 4],
    /// This display's Wi-Fi panel overlay, shown when the module is pressed.
    network_panel: Option<OverlayHandle<network::panel::State>>,
    /// The control button's last laid-out rect, for anchoring its card below it.
    controls_rect: [f32; 4],
    /// This display's control centre card, shown when the button is pressed.
    controls_panel: Option<OverlayHandle<control_center::State>>,
    /// The volume icon's last laid-out rect, for anchoring the sound panel below it.
    sound_rect: [f32; 4],
    /// This display's sound panel overlay, shown when the volume icon is pressed.
    sound_panel: Option<OverlayHandle<SoundState>>,
    /// The default sink's volume and mute as last published by the audio provider.
    pub(crate) audio: audio::Level,
    /// The audio provider's inbox, shared with the sound panel.
    audio_commands: audio::provider::Commands,
    /// The provider inbox shared by every display and the panel.
    network_commands: network::provider::Commands,
    /// The count of observers that keep the bandwidth sample alive.
    network_interest: network::provider::Interest,
    /// This display's device pixels per point, for rasterizing the drawings.
    pub(crate) scale: f32,
    /// The bar's width in points, as the display sees it: the centre group is placed from it.
    width: f32,
    /// The overlay's waker, kept so a configuration change can rasterize the new drawings
    /// without waiting for a restart.
    pub(crate) waker: Option<Waker>,
    /// The CPU and RAM wheels: their targets and the positions spinning towards them.
    pub(crate) wheels: wheel::Deck,
    /// The latest CPU/RAM reading: `None` until the sampler publishes, which the wheel paints
    /// as `--`.
    pub(crate) usage: usage::Reading,
    /// Where the bar sits: `[0, 0]` shown, lifted by `motion::LIFT` when hidden.
    pub(crate) slide: Live<[f32; 2]>,
    /// The bar's alpha: `1.0` shown, `0.0` hidden.
    pub(crate) fade: Live<f32>,
}

pub(crate) struct Setup {
    pub(crate) model: Arc<niri::Model>,
    pub(crate) output: Option<String>,
    pub(crate) width: f32,
    pub(crate) scale: f32,
    pub(crate) palette: palette::Palette,
    pub(crate) names: Arc<apps::Names>,
    pub(crate) specs: Arc<items::Specs>,
    pub(crate) battery_config: battery::config::Config,
    pub(crate) network_panel: Option<OverlayHandle<network::panel::State>>,
    pub(crate) controls_panel: Option<OverlayHandle<control_center::State>>,
    pub(crate) sound_panel: Option<OverlayHandle<SoundState>>,
    pub(crate) audio_commands: audio::provider::Commands,
    pub(crate) network_commands: network::provider::Commands,
    pub(crate) network_interest: network::provider::Interest,
}

impl Bar {
    /// The bar for one display: the state the runtime filled from the configuration, plus the
    /// defaults every display starts with.
    pub(crate) fn for_display(setup: Setup) -> Bar {
        Bar {
            model: setup.model,
            output: setup.output,
            clock: Clock::now(),
            palette: setup.palette,
            names: setup.names,
            icons: apps::Icons::default(),
            specs: setup.specs,
            items: items::Items::default(),
            hovered: None,
            battery: battery::State::default(),
            battery_config: setup.battery_config,
            network: network::State::default(),
            network_rect: [0.0; 4],
            network_panel: setup.network_panel,
            controls_rect: [0.0; 4],
            controls_panel: setup.controls_panel,
            sound_rect: [0.0; 4],
            sound_panel: setup.sound_panel,
            audio: audio::Level::default(),
            audio_commands: setup.audio_commands,
            network_commands: setup.network_commands,
            network_interest: setup.network_interest,
            scale: setup.scale,
            width: setup.width,
            waker: None,
            wheels: wheel::Deck::new(wheel::CPU_VALUE, wheel::RAM_VALUE),
            usage: usage::Reading::default(),
            slide: Live::new([0.0, 0.0]),
            fade: Live::new(1.0),
        }
    }

    fn close_wifi(&mut self) {
        if let Some(panel) = &self.network_panel {
            panel.update(network::panel::close);
        }
    }

    /// Hides this display's control card if it is open.
    fn close_controls(&mut self) {
        if let Some(panel) = &self.controls_panel {
            panel.update(control_center::close);
        }
    }

    /// Hides this display's sound panel if it is open.
    fn close_sound(&mut self) {
        if let Some(panel) = &self.sound_panel {
            panel.update(close);
        }
    }

    /// Hides every popup but the one being opened, so only one is ever open.
    fn close_others(&mut self, keep: Popup) {
        if Popup::Wifi.is_closed_by(keep) {
            self.close_wifi();
        }
        if Popup::Controls.is_closed_by(keep) {
            self.close_controls();
        }
        if Popup::Sound.is_closed_by(keep) {
            self.close_sound();
        }
    }

    /// Shows this display's panel under the module, or hides it if it is already open.
    fn toggle_panel(&mut self) {
        let (Some(panel), rect, width, other, sound) = (
            self.network_panel.clone(),
            self.network_rect,
            self.width,
            self.controls_rect,
            self.sound_rect,
        ) else {
            return;
        };
        // Only one popup is open at a time; a press on this icon switches from the others.
        self.close_others(Popup::Wifi);
        panel.update(move |state, _| {
            state.trigger = under_bar(rect);
            state.pass_through = vec![other, sound];
            state.toggle(width);
        });
    }

    /// Shows this display's control card under the button, or hides it if already open.
    fn toggle_controls(&mut self) {
        let (Some(panel), rect, width, other, sound) = (
            self.controls_panel.clone(),
            self.controls_rect,
            self.width,
            self.network_rect,
            self.sound_rect,
        ) else {
            return;
        };
        self.close_others(Popup::Controls);
        panel.update(move |state, _| {
            // The trigger is the bar-height strip at the button, so the card hangs a fixed gap
            // below the bar instead of below the shorter 24 pt button.
            if !state.open {
                state.refresh_languages();
            }
            state.trigger = under_bar(rect);
            state.pass_through = vec![other, sound];
            state.toggle(width);
        });
    }

    /// Shows this display's sound panel under the volume icon, or hides it if already open.
    fn toggle_sound(&mut self) {
        let (Some(panel), rect, width, wifi, controls) = (
            self.sound_panel.clone(),
            self.sound_rect,
            self.width,
            self.network_rect,
            self.controls_rect,
        ) else {
            return;
        };
        self.close_others(Popup::Sound);
        panel.update(move |state, _| {
            // The icon's own rect is shorter than the bar, so the card would otherwise overlap
            // it; the bar-height strip hangs every card the same gap below the glass.
            state.trigger = under_bar(rect);
            // Both other icons stay clickable, so either can switch the open popup directly.
            state.pass_through = vec![wifi, controls];
            state.toggle(width);
        });
    }
}
/// The default bar a headless snapshot and the render tests start from.
pub(crate) fn init() -> Bar {
    Bar::for_display(Setup {
        model: Arc::new(niri::Model::default()),
        output: None,
        width: 1280.0,
        scale: 1.0,
        palette: palette::Palette::default(),
        names: Arc::new(apps::Names::default()),
        specs: Arc::new(items::Specs::shipped()),
        battery_config: battery::config::Config::default(),
        network_panel: None,
        controls_panel: None,
        sound_panel: None,
        audio_commands: audio::provider::Commands::detached(),
        network_commands: network::provider::Commands::detached(),
        network_interest: network::provider::Interest::default(),
    })
}

/// The bar-height strip at `rect`: the trigger every card is anchored to, so the three popups
/// hang their own [`PANEL_GAP`] below the bar's edge rather than below a shorter icon or button.
fn under_bar(rect: [f32; 4]) -> [f32; 4] {
    [rect[0], 0.0, rect[2], SURFACE]
}

/// Which popup a press is opening, so the others can be closed first.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Popup {
    Wifi,
    Controls,
    Sound,
}

impl Popup {
    /// Whether opening `keep` hides this popup: every other one, never itself.
    fn is_closed_by(self, keep: Popup) -> bool {
        self != keep
    }
}

/// A wheel movement's volume command: positive `dy` is away from the user (up), negative toward
/// it (down). The compositor reports the raw axis sign, so the mapping lives here.
fn wheel_step(dy: f32) -> Option<audio::provider::Command> {
    if dy > 0.0 {
        Some(audio::provider::Command::WheelUp)
    } else if dy < 0.0 {
        Some(audio::provider::Command::WheelDown)
    } else {
        None
    }
}

/// The arcs the bar's volume icon draws: the same ranges as the panel, and the three-arc
/// placeholder while the sound server could not be read.
fn bar_arcs(level: audio::Level) -> usize {
    if level.available {
        visible_arcs(level.volume, level.muted)
    } else {
        3
    }
}

pub(crate) fn poll(s: &mut Bar, now: f64, tx: &mut Tx) -> bool {
    let ms = epoch_ms();
    let mut changed = false;
    // A scene's clock is a fixed value: re-reading the minute would race the capture, so a
    // pinned clock neither moves nor asks for a redraw. The live bar keeps following the wall
    // clock.
    if !s.clock.pinned {
        let minute = ms.div_euclid(60_000);
        changed = minute != s.clock.minute;
        if changed {
            s.clock = Clock::at(minute);
        }
    }
    // A reading that arrives mid-spin is queued and starts after the hold; `Deck::wait` asks for
    // the frame that starts it, so a settled wheel still does not redraw.
    changed |= s.wheels.set_reading(s.usage, now);
    if s.wheels.step(now) {
        changed = true;
    }
    let minute_wait = (60_000 - ms.rem_euclid(60_000)).max(1) as f64 / 1000.0;
    let mut wait = minute_wait;
    if let Some(seconds) = s.wheels.wait(now) {
        wait = wait.min(seconds);
    }
    tx.wake_after(Duration::from_secs_f64(wait));
    changed
}
