//! The sound panel: its own state, lifecycle and view.
//!
//! Phase one is visual only: the slider's value, the mute flag and the chosen output are local
//! state that drives no system command. The panel mirrors the Wi-Fi card — same width, radius,
//! fill, border and title — and opens under the bar's volume icon. One per display, an overlay of
//! its own so it never shares state with the Wi-Fi panel or the control card.

use rune::tok::{self, type_};
use rune::{
    Cursor, Cx, El, Family, Key, KeyEvent, OutsideArea, OverlayHandle, OverlayPlacement, Phase,
    PointerButton, ScrollSpec, SystemMaterial, TextStyle, Tx, WindowBackdrop, col, el, row, text,
};

pub mod config;

use crate::modules::audio;
use crate::i18n::{self, Msg};
use crate::modules::icons::device_icon::{self, DeviceIcon};
use crate::theme::palette;
use crate::theme::settings;
use crate::ui::slider;
use crate::ui::panel;
use crate::modules::icons::volume;

/// The card's width, its height bounds and the gap under the bar module: the Wi-Fi card's own.
pub const PANEL_W: f32 = 270.0;
pub const MIN_H: f32 = 180.0;
pub const MAX_H: f32 = 380.0;
pub const PANEL_GAP: f32 = 6.0;

/// The card's title: Inter at its blackest cut, like the Wi-Fi and control cards.
const HEADING: TextStyle = TextStyle::new(13.0, 900.0).family(Family::Named("Inter"));
/// The section label: light and a step under body size, like the Wi-Fi card's.
const SECTION: TextStyle = TextStyle::new(10.5, 300.0).family(Family::Named("Inter"));
/// The percentage: the card's loudest number, extrabold and tabular so the digits do not jitter
/// as the value changes. The negative tracking pulls the digits together; tabular figures carry
/// wide side bearings of their own.
const PERCENT: TextStyle = TextStyle::new(19.2, 800.0)
    .family(Family::Named("Inter"))
    .features("'tnum' 1")
    .tracking(-1.25);
/// The `%` marker: a quarter under the digits and light, so it reads as a unit rather than a
/// digit of its own. It is its own text so it can be centred against the digits instead of
/// riding their baseline, and a hair of margin keeps it off the last digit. A touch of alpha
/// sets it back behind the number.
const PERCENT_SYMBOL: TextStyle = TextStyle::new(14.4, 300.0).family(Family::Named("Inter"));
const PERCENT_SYMBOL_GAP: f32 = 3.0;
const PERCENT_SYMBOL_ALPHA: f32 = 0.85;
const PERCENT_MARKER: &str = "%";
/// The `Input` row's percentage: a step under the title's digits, so the microphone never
/// competes with the card's own number, tabular for the same reason.
const INPUT_PERCENT: TextStyle = TextStyle::new(13.0, 600.0)
    .family(Family::Named("Inter"))
    .features("'tnum' 1")
    .tracking(-0.4);
/// The column the input percentage occupies, wide enough for `100%`.
pub const INPUT_PERCENT_W: f32 = 38.0;

/// The card's inner padding and the gap between its rows, matching the Wi-Fi card.
const CARD_PAD: f32 = 12.0;
const CARD_GAP: f32 = 6.0;
/// The title row's height, matching the Wi-Fi card's.
const TITLE_H: f32 = 28.0;
/// The footer row's height, and the hairline above it.
const FOOTER_H: f32 = 28.0;
/// The mute button's width and the gap to the slider, as authored.
const MUTE_W: f32 = 20.0;
const MUTE_GAP: f32 = 10.0;
/// The tallest card, as a share of the display, before its body scrolls instead of growing.
pub const MAX_SCREEN_FRACTION: f32 = 0.70;
/// The high-water mark of the scrolling output list: five 24 pt rows and their hairlines, so a
/// sixth sink scrolls inside the card instead of growing it.
pub const LIST_MAX_H: f32 = 5.0 * 24.0 + 4.0 * 1.0;
/// The default volume the card opens at, in points, before the provider answers.
pub const DEFAULT_VOLUME: f32 = 65.0;

/// The card's own state, one per display. Its controls drive the real default sink through the
/// provider's inbox; the fields here mirror the last snapshot so the frame loop never blocks.
pub struct State {
    pub palette: palette::Palette,
    /// The shared popup border weight, set by the control card's switch.
    pub borders: settings::Borders,
    pub open: bool,
    pub handle: Option<OverlayHandle<State>>,
    pub trigger: [f32; 4],
    /// Bar rects that must keep receiving clicks while the card is open, such as the Wi-Fi
    /// module; the bar decides what each one does.
    pub pass_through: Vec<[f32; 4]>,
    pub origin: (f32, f32),
    pub card: [f32; 4],
    pub max_height: f32,
    /// The slider's value, 0–100; the provider's snapshot may carry more than 100, and only the
    /// digits show it.
    pub volume: f32,
    /// Whether the default sink is muted.
    pub muted: bool,
    /// Whether the provider could read the sound server at all.
    pub available: bool,
    /// The outputs the server lists, in its own order.
    pub sinks: Vec<audio::Sink>,
    /// The name of the default sink; the check follows this, not a list position.
    pub default_sink: String,
    /// The default source's volume and mute, or `None` when `wpctl` could not read it.
    pub input: Option<audio::InputLevel>,
    /// The inputs the server lists, monitors already dropped.
    pub sources: Vec<audio::Source>,
    /// The name of the default source; the input check follows this.
    pub default_source: String,
    /// The input slider's value, 0–100, mirroring the default source until a drag owns it.
    pub input_volume: f32,
    /// Whether the default source is muted.
    pub input_muted: bool,
    /// Whether the input slider has the pointer down.
    pub input_dragging: bool,
    /// A short message after a failed action, translated when drawn; never a tool's own text.
    pub error: Option<Msg>,
    /// Inactive one-sink card outputs derived from the current cards and sinks.
    pub candidates: Vec<audio::ActivationProfile>,
    /// Whether the provider is switching a card profile right now; the list ignores presses.
    pub busy: bool,
    /// The argv the footer runs, or `None` when the footer must hide.
    pub settings: Option<Vec<String>>,
    /// Whether the slider has the pointer down; incoming snapshots do not move the knob then.
    pub dragging: bool,
    /// The provider's inbox, shared with the bar.
    pub commands: audio::provider::Commands,
}

impl State {
    /// A closed card for one display; the overlay handle arrives when it is created.
    pub fn for_display(
        palette: palette::Palette,
        borders: settings::Borders,
        commands: audio::provider::Commands,
        settings: Option<Vec<String>>,
    ) -> State {
        State {
            palette,
            borders,
            open: false,
            handle: None,
            trigger: [0.0; 4],
            pass_through: Vec::new(),
            origin: (0.0, 0.0),
            // Start at the cap: until the card reports its own height, an over-covering hole is
            // safer than one that lets a press inside the card act outside it.
            card: [0.0, 0.0, PANEL_W, MAX_H],
            max_height: MAX_H,
            volume: DEFAULT_VOLUME,
            muted: false,
            available: false,
            sinks: Vec::new(),
            default_sink: String::new(),
            input: None,
            sources: Vec::new(),
            default_source: String::new(),
            input_volume: DEFAULT_VOLUME,
            input_muted: false,
            input_dragging: false,
            error: None,
            candidates: Vec::new(),
            busy: false,
            settings,
            dragging: false,
            commands,
        }
    }

    /// Installs the overlay handle once `App::overlay` has created it.
    pub fn set_handle(&mut self, handle: OverlayHandle<State>) {
        self.handle = Some(handle);
    }

    /// Opens under the trigger, or closes if already open; returns whether it is now open.
    pub fn toggle(&mut self, display_width: f32) -> bool {
        if self.open {
            shut(self);
            return false;
        }
        self.open = true;
        // A card remembered from another layout must not poke past what this display allows.
        self.card[3] = self.card[3].clamp(MIN_H, self.max_height.max(MIN_H));
        let placed = placement(self.trigger, display_width);
        if let OverlayPlacement::Rect { x, y, .. } = placed {
            self.origin = (x, y);
        }
        if let Some(handle) = &self.handle {
            handle.set_placement(Some(placed));
            handle.show();
            handle.request_keys();
            handle.set_outside(Some(self.panel_hole()));
        }
        self.commands
            .command(audio::provider::Command::PanelOpened);
        true
    }

    /// Keeps the outside catcher's card hole in step with the laid-out card.
    pub fn card_layout(&mut self, rect: [f32; 4]) {
        if !self.open {
            return;
        }
        self.card = rect;
        if let Some(handle) = &self.handle {
            handle.set_outside(Some(self.panel_hole()));
        }
    }

    /// The click-through holes: the bar module, any rects the card must not swallow, and the
    /// card as it was last laid out.
    fn panel_hole(&self) -> OutsideArea {
        let mut pass_through = Vec::with_capacity(self.pass_through.len() + 1);
        pass_through.push(self.trigger);
        pass_through.extend_from_slice(&self.pass_through);
        panel::outside_area(self.origin, self.card, &pass_through)
    }
}

/// Where the card opens: against the display's right edge, six points in, like the Wi-Fi card.
pub fn placement(trigger: [f32; 4], display_width: f32) -> OverlayPlacement {
    let x = (display_width - PANEL_W - PANEL_GAP).max(PANEL_GAP);
    let y = trigger[1] + trigger[3] + PANEL_GAP;
    OverlayPlacement::Rect {
        x,
        y,
        width: PANEL_W,
        height: MIN_H,
    }
}

/// The shared close path; `false` means there was no overlay to hide.
fn shut(state: &mut State) -> bool {
    if !state.open {
        return true;
    }
    state.open = false;
    state.commands
        .command(audio::provider::Command::PanelClosed);
    match &state.handle {
        Some(handle) => {
            handle.release_keys();
            handle.set_outside(None);
            handle.hide();
            true
        }
        None => false,
    }
}

/// Closes once, or the preview window when there is no overlay.
pub fn close(state: &mut State, tx: &mut Tx) {
    if !shut(state) {
        tx.close_window();
    }
}

/// Escape closes the card.
pub fn escape(state: &mut State) -> bool {
    shut(state);
    true
}

/// The card's keys: Escape closes.
pub fn on_key(state: &mut State, event: &KeyEvent, _tx: &mut Tx) -> bool {
    match event.key {
        Key::Escape => {
            escape(state);
            true
        }
        _ => false,
    }
}

/// A press outside the card and the button dismisses the card.
pub fn outside_press(state: &mut State, button: PointerButton, tx: &mut Tx) {
    if button == PointerButton::Primary {
        close(state, tx);
    }
}

/// The wave count the icon shows for a value: muted or silent is the bare speaker, then one wave
/// up to a third, two up to two thirds, three above.
pub fn visible_arcs(volume: f32, muted: bool) -> usize {
    if muted || volume <= 0.0 {
        0
    } else if volume <= 33.0 {
        1
    } else if volume <= 66.0 {
        2
    } else {
        3
    }
}

/// The percentage's digits; the marker is painted as its own, smaller text beside them. Values
/// above 100 are real (`wpctl` allows them), so they are shown as they are; only the slider is
/// clamped.
pub fn percent_digits(volume: f32) -> String {
    (volume.round().max(0.0) as i32).to_string()
}

/// Whether the title has a number to show: audio being unavailable hides the digits and the
/// marker rather than claim a value.
pub fn title_shows_percent(state: &State) -> bool {
    state.available
}

/// Sets the local volume: clamped to the range and snapped to the step. A snapshot from the
/// server may carry more than 100, but the knob and what the slider sends never leave 0–100.
pub fn set_volume(state: &mut State, value: f32) {
    state.volume = value.clamp(slider::MIN, slider::MAX).round();
}

impl State {
    /// Takes one snapshot from the provider. A drag owns the knob until it is released, so an
    /// event that lands mid-gesture cannot tug it away.
    pub fn apply(&mut self, snapshot: audio::Snapshot) {
        if !self.dragging {
            self.volume = snapshot.level.volume;
            self.muted = snapshot.level.muted;
        }
        if !self.input_dragging
            && let Some(input) = snapshot.input
        {
            self.input_volume = input.volume;
            self.input_muted = input.muted;
        }
        self.available = snapshot.available;
        self.candidates = audio::activation_profiles(&snapshot.cards, &snapshot.sinks);
        self.sinks = snapshot.sinks;
        self.default_sink = snapshot.default_sink;
        self.input = snapshot.input;
        self.sources = snapshot.sources;
        self.default_source = snapshot.default_source;
        self.error = snapshot.error;
        self.busy = snapshot.busy;
    }
}

/// Whether the card shows the `Input` section at all: only when `wpctl` could read the default
/// source. A machine with no microphone fails that read and keeps the section hidden, while a
/// readable level with no usable source is what reaches the empty list instead.
pub fn input_visible(state: &State) -> bool {
    state.input.is_some()
}

/// The list position of the default source, or `None` when the check does not name a listed one.
pub fn active_input_index(state: &State) -> Option<usize> {
    state
        .sources
        .iter()
        .position(|source| source.name == state.default_source)
}

/// Sets the local input volume: clamped to the range and snapped to the step, like the output.
pub fn set_input_volume(state: &mut State, value: f32) {
    state.input_volume = value.clamp(slider::MIN, slider::MAX).round();
}

/// Asks the provider to make one listed input the default; the check moves when the server
/// reports the new default, not before.
pub fn select_input(state: &mut State, index: usize) {
    if state.busy {
        return;
    }
    if let Some(source) = state.sources.get(index) {
        state
            .commands
            .command(audio::provider::Command::SetDefaultSource(
                source.name.clone(),
            ));
    }
}

/// The list position of the default sink, or `None` when the check does not name a listed one.
pub fn active_index(state: &State) -> Option<usize> {
    state
        .sinks
        .iter()
        .position(|sink| sink.name == state.default_sink)
}

/// Asks the provider to make one listed sink the default; the check moves when it reports the new
/// default, not before. A profile switch in flight owns the list, so presses wait.
pub fn select_sink(state: &mut State, index: usize) {
    if state.busy {
        return;
    }
    if let Some(sink) = state.sinks.get(index) {
        state
            .commands
            .command(audio::provider::Command::SetDefaultSink(sink.name.clone()));
    }
}

/// Asks the provider to switch to one card output; the row disappears only when the server
/// reports the new sink.
pub fn select_profile(state: &mut State, index: usize) {
    if state.busy {
        return;
    }
    if let Some(profile) = state.candidates.get(index) {
        state
            .commands
            .command(audio::provider::Command::ActivateProfile {
                card: profile.card.clone(),
                profile: profile.profile.clone(),
                inferred_sink: profile.inferred_sink.clone(),
            });
    }
}

/// The row label for an activation-only output, per the approved wording.
pub fn candidate_label(profile: &audio::ActivationProfile) -> String {
    i18n::t(Msg::SoundCandidate {
        description: profile.description.clone(),
    })
}

/// The list's section label: `Changing…` while a profile switch runs, `Output` otherwise.
pub fn list_heading(state: &State) -> String {
    if state.busy {
        i18n::t(Msg::SoundChanging)
    } else {
        i18n::t(Msg::SoundOutput)
    }
}

/// Runs the configured sound settings program and closes the card; `false` leaves the card open
/// with a short message when it could not start.
pub fn open_settings(state: &mut State) -> bool {
    let Some(command) = state.settings.as_ref() else {
        return false;
    };
    let Some((program, args)) = command.split_first() else {
        return false;
    };
    match std::process::Command::new(program).args(args).spawn() {
        Ok(mut child) => {
            // Reap it on a thread so a long-lived bar does not collect zombies.
            std::thread::spawn(move || {
                drop(child.wait());
            });
            shut(state);
            true
        }
        Err(error) => {
            eprintln!("omn-bar: sound settings: {error}");
            state.error = Some(Msg::AudioOpenSettings);
            false
        }
    }
}

/// The card: the title, then the body — sliders, error and lists — the rule and the footer. The
/// body scrolls once the card has reached its display's cap, so `Input` can grow the card
/// without ever pushing the footer off the screen.
pub fn view(state: &State, cx: &mut Cx<State>) -> El {
    let dark = cx.system_dark();
    let colors = state.palette.colors(dark);
    let t = tok::theme(dark);
    let sc = slider::slider_colors(dark, colors.accent);
    let blur = cx.window_backdrop_supported(WindowBackdrop::Blur);
    let mut card = col()
        .w(PANEL_W)
        .padding(CARD_PAD)
        .gap(CARD_GAP)
        .on_layout(|state: &mut State, rect| state.card_layout(rect))
        .fill(state.palette.tint(dark, blur))
        .system_material(SystemMaterial::Glass)
        .radius(6.0)
        .border(state.borders.width(), colors.divider)
        .child(title_row(state, &colors));
    if !state.available {
        return card.child(unavailable_row(&colors, &t));
    }
    let mut body = col()
        .key("sound-body")
        .w_full()
        .gap(CARD_GAP)
        .shrink()
        .min_h(0.0)
        .max_h(body_max_height(state))
        .scroll(ScrollSpec::default())
        .child(slider_row(state, &colors, &sc, &t));
    if state.error.is_some() {
        body = body.child(error_row(state, &colors));
    }
    body = body.child(outputs(state, &colors, &t));
    if input_visible(state) {
        body = body.child(input_section(state, &colors, &sc, &t));
    }
    card = card.child(body);
    if state.settings.is_some() {
        card = card
            .child(el().w_full().h(1.0).fill(colors.divider))
            .child(footer(&colors, &t));
    }
    card
}

/// The tallest the scrolling body may be on this display: the card's cap minus its padding,
/// border, title, footer and the gaps between them.
pub fn body_max_height(state: &State) -> f32 {
    let border = state.borders.width();
    let has_footer = state.settings.is_some();
    let footer = if has_footer { 1.0 + FOOTER_H } else { 0.0 };
    let gaps = if has_footer { 3.0 } else { 1.0 };
    (state.max_height - 2.0 * (CARD_PAD + border) - TITLE_H - footer - gaps * CARD_GAP).max(0.0)
}

/// The title row: `Sound` on the left, the value on the right. The digits and the marker are
/// two texts centred on each other, so the small `%` sits in the middle of the digits rather
/// than on their baseline. Audio that could not be read shows no number at all.
fn title_row(state: &State, colors: &palette::Colors) -> El {
    let title = row()
        .h(TITLE_H)
        .items_center()
        .child(
            text(i18n::t(Msg::SoundTitle))
                .font(HEADING)
                .color(colors.heading),
        )
        .child(el().grow(1.0));
    if !title_shows_percent(state) {
        return title;
    }
    title.child(
        row()
            .items_center()
            .child(
                text(percent_digits(state.volume))
                    .font(PERCENT)
                    .color(colors.heading),
            )
            .child(
                text(PERCENT_MARKER)
                    .font(PERCENT_SYMBOL)
                    .color(colors.heading.alpha(PERCENT_SYMBOL_ALPHA))
                    .ml(PERCENT_SYMBOL_GAP),
            ),
    )
}

/// The slider's exact width: what the card's content box leaves beside the mute button and the
/// gap. Its edge has to be known here because the knob is placed from the width, not from a
/// measured layout.
pub fn slider_width(border: f32) -> f32 {
    PANEL_W - 2.0 * (CARD_PAD + border) - MUTE_W - MUTE_GAP
}

/// The slider row: the mute button, a gap, then the slider filling the rest. A drag reports its
/// phases so the provider knows when to send and when to re-read; the mute button asks for a
/// real toggle.
fn slider_row(
    state: &State,
    colors: &palette::Colors,
    sc: &slider::SliderColors,
    t: &tok::Theme,
) -> El {
    let arcs = visible_arcs(state.volume, state.muted);
    row()
        .w_full()
        .h(slider::ROW_H)
        .gap(MUTE_GAP)
        .items_center()
        .child(
            row()
                .w(MUTE_W)
                .h(slider::ROW_H)
                .center()
                .radius(6.0)
                .hover(t.hover)
                .hit()
                .cursor(Cursor::Pointer)
                .role("button")
                .label(if state.muted {
                    i18n::t(Msg::SoundUnmute)
                } else {
                    i18n::t(Msg::SoundMute)
                })
                .on_press(|state: &mut State| {
                    state
                        .commands
                        .command(audio::provider::Command::ToggleMute);
                })
                .child(volume::view(colors, arcs)),
        )
        .child(slider::slider(
            "slider",
            state.volume,
            slider_width(state.borders.width()),
            sc,
            state.muted,
            |state: &mut State, value| {
                set_volume(state, value);
                if state.dragging {
                    let value = state.volume;
                    state
                        .commands
                        .command(audio::provider::Command::DragMoved(value));
                }
            },
            |state: &mut State, phase| match phase {
                Phase::Down => {
                    state.dragging = true;
                    state
                        .commands
                        .command(audio::provider::Command::DragStarted);
                }
                Phase::Move => {}
                Phase::Up => {
                    state.dragging = false;
                    let value = state.volume;
                    state
                        .commands
                        .command(audio::provider::Command::DragReleased(value));
                }
            },
        ))
}

/// The `Input` section: its label, the input's slider (once there is a source to slide) and one
/// row per microphone. It follows `Output` in the same body, so the card grows with it until the
/// display's cap and then scrolls.
fn input_section(
    state: &State,
    colors: &palette::Colors,
    sc: &slider::SliderColors,
    t: &tok::Theme,
) -> El {
    let mut section = col()
        .w_full()
        .gap(1.0)
        .child(
            text(i18n::t(Msg::SoundInput))
                .font(SECTION)
                .color(colors.variant)
                .px(6.0)
                .pt(4.0)
                .pb(2.0)
                .single_line()
                .truncate(),
        );
    // No inputs means no knob: an empty list has nothing to slide.
    if state.input.is_some() && !state.sources.is_empty() {
        section = section.child(input_slider_row(state, colors, sc, t));
    }
    section.child(input_list(state, colors, t))
}

/// The input's exact width: what the card's content box leaves beside the mute button, the two
/// gaps and the percentage column.
pub fn input_slider_width(border: f32) -> f32 {
    PANEL_W
        - 2.0 * (CARD_PAD + border)
        - MUTE_W
        - 2.0 * MUTE_GAP
        - INPUT_PERCENT_W
}

/// The input slider row: the microphone's mute button, the slider and the value. The button draws
/// the slashed glyph while the source is muted, and the drag reports its phases so the provider
/// can throttle the writes and re-read on release.
fn input_slider_row(
    state: &State,
    colors: &palette::Colors,
    sc: &slider::SliderColors,
    t: &tok::Theme,
) -> El {
    let muted = state.input_muted;
    row()
        .w_full()
        .h(slider::ROW_H)
        .gap(MUTE_GAP)
        .items_center()
        .child(
            row()
                .w(MUTE_W)
                .h(slider::ROW_H)
                .center()
                .radius(6.0)
                .hover(t.hover)
                .hit()
                .cursor(Cursor::Pointer)
                .role("button")
                .label(if muted {
                    i18n::t(Msg::SoundUnmuteInput)
                } else {
                    i18n::t(Msg::SoundMuteInput)
                })
                .on_press(|state: &mut State| {
                    state
                        .commands
                        .command(audio::provider::Command::ToggleInputMute);
                })
                .child(device_icon::view(
                    if muted {
                        DeviceIcon::MicOff
                    } else {
                        DeviceIcon::Mic
                    },
                    colors.variant,
                )),
        )
        .child(slider::slider(
            "input-slider",
            state.input_volume,
            input_slider_width(state.borders.width()),
            sc,
            muted,
            |state: &mut State, value| {
                set_input_volume(state, value);
                if state.input_dragging {
                    let value = state.input_volume;
                    state
                        .commands
                        .command(audio::provider::Command::InputDragMoved(value));
                }
            },
            |state: &mut State, phase| match phase {
                Phase::Down => {
                    state.input_dragging = true;
                    state
                        .commands
                        .command(audio::provider::Command::InputDragStarted);
                }
                Phase::Move => {}
                Phase::Up => {
                    state.input_dragging = false;
                    let value = state.input_volume;
                    state
                        .commands
                        .command(audio::provider::Command::InputDragReleased(value));
                }
            },
        ))
        .child(input_percent(state, colors))
}

/// The input's percentage, right-aligned in its column.
fn input_percent(state: &State, colors: &palette::Colors) -> El {
    row()
        .w(INPUT_PERCENT_W)
        .items_center()
        .child(el().grow(1.0))
        .child(
            text(format!("{}{PERCENT_MARKER}", percent_digits(state.input_volume)))
                .font(INPUT_PERCENT)
                .color(colors.heading)
                .single_line(),
        )
}

/// The `Input` list: one row per microphone, or the muted notice when there is none.
fn input_list(state: &State, colors: &palette::Colors, t: &tok::Theme) -> El {
    let mut rows = col()
        .key("sound-inputs")
        .w_full()
        .gap(1.0)
        .shrink()
        .min_h(0.0);
    if state.sources.is_empty() {
        rows = rows.child(
            text(i18n::t(Msg::SoundNoInputDevices))
                .font(type_::LABEL)
                .color(colors.variant)
                .px(6.0)
                .py(4.0)
                .single_line()
                .truncate(),
        );
    } else {
        let checked = active_input_index(state);
        for (index, source) in state.sources.iter().enumerate() {
            rows = rows.child(source_row(
                index,
                source,
                checked == Some(index),
                colors,
                t,
            ));
        }
    }
    rows
}

/// One input row: the microphone's glyph, its name and, when it is the server's default, the
/// check. Every input shares the one glyph, per the approved phase.
fn source_row(
    index: usize,
    source: &audio::Source,
    active: bool,
    colors: &palette::Colors,
    t: &tok::Theme,
) -> El {
    row()
        .key(format!("input-{index}"))
        .h(24.0)
        .px(6.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .hover(t.hover)
        .hit()
        .role("button")
        .label(i18n::t(Msg::SoundUse {
            device: source.description.clone(),
        }))
        .on_press(move |state: &mut State| select_input(state, index))
        .child(device_icon::view(
            DeviceIcon::Mic,
            if active { colors.base } else { colors.variant },
        ))
        .child(
            text(source.description.clone())
                .font(type_::LABEL)
                .color(if active { colors.base } else { colors.variant })
                .grow(1.0)
                .single_line()
                .truncate(),
        )
        .child(if active {
            panel::check(colors)
        } else {
            el().size(8.0, 8.0)
        })
}

/// The `Output` section: its label and one scrolling row per sink the server lists.
fn outputs(state: &State, colors: &palette::Colors, t: &tok::Theme) -> El {
    let mut rows = col()
        .key("sound-outputs")
        .w_full()
        .gap(1.0)
        .shrink()
        .min_h(0.0)
        .max_h(LIST_MAX_H)
        .scroll(ScrollSpec::default());
    if state.sinks.is_empty() && state.candidates.is_empty() {
        rows = rows.child(
            text(i18n::t(Msg::SoundNoOutputDevices))
                .font(type_::LABEL)
                .color(colors.variant)
                .px(6.0)
                .py(4.0)
                .single_line()
                .truncate(),
        );
    } else {
        let checked = active_index(state);
        for (index, sink) in state.sinks.iter().enumerate() {
            rows = rows.child(output_row(index, sink, checked == Some(index), colors, t));
        }
        for (index, profile) in state.candidates.iter().enumerate() {
            rows = rows.child(activation_row(index, profile, colors, t));
        }
    }
    col()
        .w_full()
        .gap(1.0)
        .child(
            text(list_heading(state))
                .font(SECTION)
                .color(colors.variant)
                .px(6.0)
                .pt(4.0)
                .pb(2.0)
                .single_line()
                .truncate(),
        )
        .child(rows)
}

/// One output row: the device's glyph, its name and, when it is the server's default, the check.
fn output_row(
    index: usize,
    sink: &audio::Sink,
    active: bool,
    colors: &palette::Colors,
    t: &tok::Theme,
) -> El {
    row()
        .key(format!("output-{index}"))
        .h(24.0)
        .px(6.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .hover(t.hover)
        .hit()
        .role("button")
        .label(i18n::t(Msg::SoundUse {
            device: sink.description.clone(),
        }))
        .on_press(move |state: &mut State| select_sink(state, index))
        .child(device_icon::view(
            sink.icon,
            if active { colors.base } else { colors.variant },
        ))
        .child(
            text(sink.description.clone())
                .font(type_::LABEL)
                .color(if active { colors.base } else { colors.variant })
                .grow(1.0)
                .single_line()
                .truncate(),
        )
        .child(if active {
            panel::check(colors)
        } else {
            el().size(8.0, 8.0)
        })
}

/// An inactive card output: the same row as a sink, with `(activate)` and no check.
fn activation_row(
    index: usize,
    profile: &audio::ActivationProfile,
    colors: &palette::Colors,
    t: &tok::Theme,
) -> El {
    let label = candidate_label(profile);
    row()
        .key(format!("profile-{index}"))
        .h(24.0)
        .px(6.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .hover(t.hover)
        .hit()
        .role("button")
        .label(i18n::t(Msg::SoundActivate { label: label.clone() }))
        .on_press(move |state: &mut State| select_profile(state, index))
        .child(device_icon::view(profile.icon, colors.variant))
        .child(
            text(label)
                .font(type_::LABEL)
                .color(colors.variant)
                .grow(1.0)
                .single_line()
                .truncate(),
        )
        .child(el().size(8.0, 8.0))
}

/// The card when the sound server could not be read: one muted line, no controls to press.
fn unavailable_row(colors: &palette::Colors, t: &tok::Theme) -> El {
    row()
        .w_full()
        .h(24.0)
        .px(6.0)
        .items_center()
        .radius(8.0)
        .hover(t.hover)
        .child(
            text(i18n::t(Msg::SoundUnavailable))
                .font(type_::LABEL)
                .color(colors.variant),
        )
}

/// A failed action's short message; the tool's own text stays in the log.
fn error_row(state: &State, colors: &palette::Colors) -> El {
    text(
        state
            .error
            .clone()
            .map(i18n::t)
            .unwrap_or_default(),
    )
        .font(type_::LABEL)
        .color(colors.variant)
        .padding(6.0)
        .single_line()
        .truncate()
}

/// The footer: `Sound settings…`, which runs the configured program and closes the card.
fn footer(colors: &palette::Colors, t: &tok::Theme) -> El {
    row()
        .w_full()
        .h(28.0)
        .center()
        .radius(8.0)
        .hover(t.hover)
        .hit()
        .role("button")
        .label(i18n::t(Msg::SoundSettingsAccessible))
        .on_press(|state: &mut State| {
            open_settings(state);
        })
        .child(
            text(i18n::t(Msg::SoundSettings))
                .font(type_::LABEL)
                .color(colors.variant),
        )
}

#[cfg(test)]
mod tests {
    use rune::{Mods, PointerButton, Tx};

    use super::*;
    use crate::modules::audio::provider::{channel, Command, Message};
    use crate::modules::audio::{Level, Sink, Snapshot};
    use crate::modules::icons::device_icon::DeviceIcon;

    fn state_with(commands: audio::provider::Commands) -> State {
        let mut state = State::for_display(
            palette::Palette::default(),
            settings::Borders::detached(true),
            commands,
            Some(vec!["pavucontrol".to_owned()]),
        );
        state.max_height = 300.0;
        state
    }

    fn state() -> State {
        state_with(audio::provider::Commands::detached())
    }

    fn sink(name: &str) -> Sink {
        Sink {
            index: 0,
            name: name.to_owned(),
            description: name.to_owned(),
            icon: DeviceIcon::Speaker,
        }
    }

    fn snapshot(volume: f32, muted: bool, sinks: Vec<Sink>, default: &str) -> Snapshot {
        Snapshot {
            level: Level {
                volume,
                muted,
                available: true,
            },
            sinks,
            default_sink: default.to_owned(),
            available: true,
            error: None,
            cards: Vec::new(),
            busy: false,
            sources: Vec::new(),
            default_source: String::new(),
            input: None,
        }
    }

    fn source(name: &str) -> audio::Source {
        audio::Source {
            index: 1,
            name: name.to_owned(),
            description: name.to_owned(),
        }
    }

    /// A snapshot with a readable input, the two microphones and the first one default.
    fn with_input(volume: f32, muted: bool) -> Snapshot {
        let mut snapshot = snapshot(50.0, false, Vec::new(), "");
        snapshot.sources = vec![source("internal"), source("usb")];
        snapshot.default_source = "internal".to_owned();
        snapshot.input = Some(audio::InputLevel { volume, muted });
        snapshot
    }

    #[test]
    fn the_card_sits_six_points_inside_the_right_edge() {
        let placed = placement([900.0, 0.0, 30.0, 33.0], 1280.0);
        assert_eq!(
            placed,
            OverlayPlacement::Rect {
                x: 1280.0 - PANEL_W - PANEL_GAP,
                y: 39.0,
                width: PANEL_W,
                height: MIN_H
            }
        );
    }

    #[test]
    fn the_slider_takes_the_cards_remaining_width() {
        // Border-box: the card's width carries its border, so the content shrinks with it.
        for border in [1.0_f32, 2.0] {
            let content = PANEL_W - 2.0 * (CARD_PAD + border);
            assert_eq!(slider_width(border) + MUTE_W + MUTE_GAP, content);
            assert!(slider_width(border) > slider::ROW_H, "the pill still fits");
        }
        assert_eq!(slider_width(1.0), PANEL_W - 2.0 * 13.0 - 30.0);
    }

    #[test]
    fn the_input_row_fits_the_mute_button_the_slider_and_the_percentage() {
        for border in [1.0_f32, 2.0] {
            let content = PANEL_W - 2.0 * (CARD_PAD + border);
            assert_eq!(
                input_slider_width(border) + MUTE_W + 2.0 * MUTE_GAP + INPUT_PERCENT_W,
                content
            );
            assert!(
                input_slider_width(border) > slider::ROW_H,
                "the input pill still fits beside the percentage"
            );
        }
    }

    #[test]
    fn the_input_section_appears_only_with_a_readable_level() {
        let mut state = state();
        assert!(!input_visible(&state), "no level, no section");
        state.sources = vec![source("usb")];
        assert!(
            !input_visible(&state),
            "a list without a level cannot show a knob"
        );
        state.input = Some(audio::InputLevel {
            volume: 40.0,
            muted: false,
        });
        assert!(input_visible(&state));
    }

    #[test]
    fn the_input_check_follows_the_default_source() {
        let mut state = state();
        state.apply(with_input(50.0, false));
        assert_eq!(active_input_index(&state), Some(0));
        let mut moved = with_input(50.0, false);
        moved.default_source = "usb".to_owned();
        state.apply(moved);
        assert_eq!(active_input_index(&state), Some(1));
    }

    #[test]
    fn a_source_press_asks_for_the_default_and_the_check_waits_for_the_server() {
        let (commands, rx) = channel();
        let mut state = state_with(commands);
        state.apply(with_input(50.0, false));
        select_input(&mut state, 1);
        assert_eq!(
            active_input_index(&state),
            Some(0),
            "no optimistic check before the new default is read"
        );
        assert!(matches!(
            rx.try_recv(),
            Ok(Message::Command(Command::SetDefaultSource(name))) if name == "usb"
        ));
    }

    #[test]
    fn the_local_input_value_is_clamped_and_stepped_like_the_output() {
        let mut state = state();
        set_input_volume(&mut state, 140.0);
        assert_eq!(state.input_volume, slider::MAX);
        set_input_volume(&mut state, -4.0);
        assert_eq!(state.input_volume, slider::MIN);
        set_input_volume(&mut state, 47.4);
        assert_eq!(state.input_volume, 47.0);
    }

    #[test]
    fn a_drag_owns_the_input_knob_and_its_mute_until_the_release() {
        let mut state = state();
        state.apply(with_input(30.0, false));
        state.input_dragging = true;
        set_input_volume(&mut state, 70.0);
        state.apply(with_input(12.0, true));
        assert_eq!(state.input_volume, 70.0, "the drag owns the knob");
        assert!(!state.input_muted, "and the mute state it was dragging with");
        state.input_dragging = false;
        state.apply(with_input(12.0, true));
        assert_eq!(state.input_volume, 12.0);
        assert!(state.input_muted);
    }

    #[test]
    fn the_body_is_capped_so_the_footer_never_leaves_the_display() {
        let mut state = state();
        state.max_height = 300.0 * MAX_SCREEN_FRACTION;
        let body = body_max_height(&state);
        let total = 2.0 * (CARD_PAD + state.borders.width())
            + TITLE_H
            + body
            + 1.0
            + FOOTER_H
            + 3.0 * CARD_GAP;
        assert!(
            total <= state.max_height + 0.01,
            "the card's rows fit inside its cap"
        );
        assert_eq!(
            body,
            state.max_height
                - 2.0 * (CARD_PAD + state.borders.width())
                - TITLE_H
                - (1.0 + FOOTER_H)
                - 3.0 * CARD_GAP
        );
    }

    #[test]
    fn the_input_rows_render_the_mic_and_the_percentage() {
        let mut state = state();
        state.apply(with_input(62.0, false));
        let mut rt = rune::Runtime::new(
            state,
            view,
            (PANEL_W, 700.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let tree = rt.accessibility_json();
        assert!(tree.to_string().contains("Input"), "the section is titled");
        let internal = node_by_key(&tree, "input-0").expect("the built-in microphone renders");
        assert_eq!(internal["name"], "Use internal");
        let usb = node_by_key(&tree, "input-1").expect("the USB microphone renders");
        assert_eq!(usb["name"], "Use usb");
        let knob = node_by_key(&tree, "input-slider").expect("the input slider renders");
        assert_eq!(knob["role"], "slider");
    }

    #[test]
    fn an_empty_input_list_says_so_and_hides_the_knob() {
        let mut state = state();
        state.available = true;
        state.input = Some(audio::InputLevel {
            volume: 40.0,
            muted: false,
        });
        state.input_volume = 40.0;
        let mut rt = rune::Runtime::new(
            state,
            view,
            (PANEL_W, 700.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let tree = rt.accessibility_json();
        assert!(
            tree.to_string().contains("No input devices"),
            "the empty list names its state"
        );
        assert!(
            node_by_key(&tree, "input-slider").is_none(),
            "nothing to slide without an input"
        );
    }

    #[test]
    fn pressing_the_icon_twice_closes_the_card() {
        let mut state = state();
        state.trigger = [900.0, 0.0, 30.0, 33.0];
        assert!(state.toggle(1280.0));
        assert!(!state.toggle(1280.0));
        assert!(!state.open);
    }

    #[test]
    fn opening_and_closing_tell_the_provider() {
        let (commands, rx) = channel();
        let mut state = state_with(commands);
        state.trigger = [900.0, 0.0, 30.0, 33.0];
        assert!(state.toggle(1280.0));
        assert!(matches!(
            rx.try_recv(),
            Ok(Message::Command(Command::PanelOpened))
        ));
        assert!(!state.toggle(1280.0));
        assert!(matches!(
            rx.try_recv(),
            Ok(Message::Command(Command::PanelClosed))
        ));
    }

    #[test]
    fn escape_and_a_primary_press_close_but_other_buttons_do_not() {
        let mut state = state();
        state.toggle(1280.0);
        assert!(escape(&mut state));
        assert!(!state.open);

        state.toggle(1280.0);
        let mut tx = Tx::default();
        outside_press(&mut state, PointerButton::Secondary, &mut tx);
        assert!(state.open, "a secondary press leaves the card alone");
        outside_press(&mut state, PointerButton::Primary, &mut tx);
        assert!(!state.open);
    }

    #[test]
    fn escape_is_the_only_key_the_card_claims() {
        let mut state = state();
        state.toggle(1280.0);
        let mut tx = Tx::default();
        let escape = KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        };
        assert!(on_key(&mut state, &escape, &mut tx));
        assert!(!state.open);
        let tab = KeyEvent {
            key: Key::Tab,
            mods: Mods::default(),
        };
        assert!(!on_key(&mut state, &tab, &mut tx));
    }

    #[test]
    fn the_hole_keeps_a_pass_through_icon_clickable() {
        let mut state = state();
        state.trigger = [900.0, 0.0, 30.0, 33.0];
        state.pass_through = vec![[1250.0, 0.0, 26.0, 24.0]];
        state.toggle(1280.0);
        state.card_layout([0.0, 0.0, PANEL_W, 260.0]);
        assert_eq!(
            state.panel_hole().holes,
            vec![
                [900.0, 0.0, 30.0, 33.0],
                [1250.0, 0.0, 26.0, 24.0],
                [1280.0 - PANEL_W - PANEL_GAP, 39.0, PANEL_W, 260.0]
            ]
        );
    }

    #[test]
    fn muted_or_silent_shows_no_waves() {
        assert_eq!(visible_arcs(0.0, false), 0);
        assert_eq!(visible_arcs(65.0, true), 0);
        assert_eq!(visible_arcs(0.0, true), 0);
    }

    #[test]
    fn each_range_lights_its_wave() {
        for value in [1.0, 20.0, 33.0] {
            assert_eq!(visible_arcs(value, false), 1, "value {value}");
        }
        for value in [34.0, 50.0, 66.0] {
            assert_eq!(visible_arcs(value, false), 2, "value {value}");
        }
        for value in [67.0, 90.0, 100.0, 120.0] {
            assert_eq!(visible_arcs(value, false), 3, "value {value}");
        }
    }

    #[test]
    fn the_percentage_shows_values_above_one_hundred() {
        assert_eq!(percent_digits(120.0), "120");
        assert_eq!(percent_digits(-3.0), "0");
    }

    #[test]
    fn the_title_has_no_number_when_audio_is_unavailable() {
        let mut state = state();
        state.available = false;
        assert!(!title_shows_percent(&state));
        state.available = true;
        assert!(title_shows_percent(&state));
    }

    #[test]
    fn the_percent_digits_are_tightened() {
        assert_eq!(PERCENT.tracking, -1.25, "the digits are pulled together");
    }

    #[test]
    fn the_percent_marker_is_a_quarter_smaller_and_light() {
        assert_eq!(PERCENT_SYMBOL.size, 14.4);
        assert_eq!(PERCENT_SYMBOL.weight, 300.0);
        assert!(
            (PERCENT_SYMBOL.size / PERCENT.size - 0.75).abs() < 1e-6,
            "25% under the digits"
        );
        // A touch of alpha sets the marker back behind the number.
        assert_eq!(PERCENT_SYMBOL_ALPHA, 0.85);
        let heading = rune::color::hex("#e6ebf1").expect("a six-digit colour literal");
        assert_eq!(heading.a, 1.0);
        assert!((heading.alpha(PERCENT_SYMBOL_ALPHA).a - 0.85).abs() < 1e-6);
        assert_eq!(PERCENT_SYMBOL_GAP, 3.0, "a hair of separation");
        // The digits and the marker still spell the whole label.
        for (volume, label) in [(0.0_f32, "0%"), (65.0, "65%"), (100.0, "100%")] {
            assert_eq!(
                format!("{}{PERCENT_MARKER}", percent_digits(volume)),
                label
            );
        }
    }

    #[test]
    fn setting_the_volume_clamps_and_steps() {
        let mut state = state();
        set_volume(&mut state, 42.4);
        assert_eq!(state.volume, 42.0);
        set_volume(&mut state, -10.0);
        assert_eq!(state.volume, 0.0);
        set_volume(&mut state, 250.0);
        assert_eq!(state.volume, 100.0);
        // A drag that ran off the row can never leave the range.
        assert_eq!(percent_digits(state.volume), "100");
    }

    #[test]
    fn apply_takes_the_real_volume_mute_and_sinks() {
        let mut state = state();
        state.apply(snapshot(
            120.0,
            true,
            vec![sink("a"), sink("b")],
            "b",
        ));
        assert_eq!(state.volume, 120.0, "an over-amplified value is shown as it is");
        assert!(state.muted);
        assert_eq!(state.sinks.len(), 2);
        assert_eq!(active_index(&state), Some(1));
        assert!(state.available);
    }

    #[test]
    fn the_check_follows_the_default_sink_not_the_index_order() {
        let mut state = state();
        state.sinks = vec![sink("a"), sink("b")];
        state.default_sink = "a".to_owned();
        assert_eq!(active_index(&state), Some(0));
        state.default_sink = "b".to_owned();
        assert_eq!(active_index(&state), Some(1));
    }

    #[test]
    fn an_unknown_default_checks_nothing() {
        let mut state = state();
        state.sinks = vec![sink("a")];
        state.default_sink = "gone".to_owned();
        assert_eq!(active_index(&state), None);
    }

    fn candidate() -> audio::ActivationProfile {
        audio::ActivationProfile {
            card: "alsa_card.pci-0".to_owned(),
            profile: "output:analog+input:mic".to_owned(),
            description: "Internal Audio".to_owned(),
            inferred_sink: "alsa_output.pci-0.analog".to_owned(),
            icon: DeviceIcon::Speaker,
        }
    }

    fn card(active: &str) -> audio::Card {
        audio::parse_cards(&format!(
            r#"[{{
              "name":"alsa_card.pci-0",
              "active_profile":"{active}",
              "profiles":{{
                "output:hdmi+input:mic":{{"description":"HDMI Audio","n_sinks":1,"n_sources":1,"availability":"yes","priority":60}},
                "output:analog+input:mic":{{"description":"Internal Audio","n_sinks":1,"n_sources":1,"availability":"yes","priority":65}}
              }}
            }}]"#
        ))
        .unwrap()
        .remove(0)
    }

    fn with_cards(
        sinks: Vec<Sink>,
        default: &str,
        active: &str,
    ) -> Snapshot {
        let mut snapshot = snapshot(50.0, false, sinks, default);
        snapshot.cards = vec![card(active)];
        snapshot
    }

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!(
            "{}/tests/fixtures/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .expect("the real pactl fixture")
    }

    fn node_by_key<'a>(node: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
        if node.get("key").and_then(serde_json::Value::as_str) == Some(key) {
            return Some(node);
        }
        node.get("children")?
            .as_array()?
            .iter()
            .find_map(|child| node_by_key(child, key))
    }

    #[test]
    fn real_card_fixture_lists_hdmi_checked_and_internal_audio_to_activate() {
        let cards = audio::parse_cards(&fixture("cards-real.json")).expect("real cards parse");
        let sinks = audio::parse_sinks(&fixture("sinks-real.json")).expect("real sinks parse");
        let mut snapshot = snapshot(
            30.0,
            false,
            sinks,
            "alsa_output.pci-0000_00_1f.3.hdmi-stereo",
        );
        snapshot.cards = cards;
        let mut state = state();
        state.apply(snapshot);

        assert_eq!(state.sinks.len(), 1, "the HDMI sink is listed");
        assert_eq!(active_index(&state), Some(0), "the HDMI sink carries the check");
        assert_eq!(state.candidates.len(), 1, "the analog output is offered");
        assert_eq!(
            candidate_label(&state.candidates[0]),
            "Analog Stereo Duplex (activate)"
        );
        assert_eq!(
            state.candidates[0].profile,
            "output:analog-stereo+input:analog-stereo"
        );
        assert_eq!(
            state.candidates[0].inferred_sink,
            "alsa_output.pci-0000_00_1f.3.analog-stereo"
        );

        let mut rt = rune::Runtime::new(
            state,
            view,
            (PANEL_W, 600.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let tree = rt.accessibility_json();
        let hdmi = node_by_key(&tree, "output-0").expect("the HDMI row renders");
        assert_eq!(hdmi["name"], "Use Built-in Audio Digital Stereo (HDMI)");
        let analog = node_by_key(&tree, "profile-0").expect("the activation row renders");
        assert_eq!(analog["name"], "Activate Analog Stereo Duplex (activate)");
    }

    #[test]
    fn an_active_hdmi_lists_the_analog_output_as_an_activation_row() {
        let mut state = state();
        state.apply(with_cards(
            vec![sink("alsa_output.pci-0.hdmi")],
            "alsa_output.pci-0.hdmi",
            "output:hdmi+input:mic",
        ));
        assert_eq!(active_index(&state), Some(0), "the real sink keeps its check");
        assert_eq!(state.sinks.len(), 1, "no duplicate sink rows");
        assert_eq!(state.candidates.len(), 1);
        assert_eq!(candidate_label(&state.candidates[0]), "Internal Audio (activate)");
        assert_eq!(
            state.candidates[0].inferred_sink,
            "alsa_output.pci-0.analog"
        );
        assert_eq!(state.candidates[0].icon, DeviceIcon::Speaker);
    }

    #[test]
    fn an_active_analog_lists_hdmi_as_an_activation_row_with_a_monitor_icon() {
        let mut state = state();
        state.apply(with_cards(
            vec![sink("alsa_output.pci-0.analog")],
            "alsa_output.pci-0.analog",
            "output:analog+input:mic",
        ));
        assert_eq!(active_index(&state), Some(0));
        assert_eq!(state.candidates.len(), 1);
        assert_eq!(candidate_label(&state.candidates[0]), "HDMI Audio (activate)");
        assert_eq!(state.candidates[0].icon, DeviceIcon::Monitor);
    }

    #[test]
    fn a_candidate_whose_sink_already_exists_is_not_listed_again() {
        let mut state = state();
        state.apply(with_cards(
            vec![
                sink("alsa_output.pci-0.hdmi"),
                sink("alsa_output.pci-0.analog"),
            ],
            "alsa_output.pci-0.hdmi",
            "output:hdmi+input:mic",
        ));
        assert_eq!(state.sinks.len(), 2);
        assert!(state.candidates.is_empty());
    }

    #[test]
    fn a_candidate_press_sends_the_card_profile_and_inferred_sink() {
        let (commands, rx) = channel();
        let mut state = state_with(commands);
        state.candidates = vec![candidate()];
        select_profile(&mut state, 0);
        assert!(matches!(
            rx.try_recv(),
            Ok(Message::Command(Command::ActivateProfile {
                card,
                profile,
                inferred_sink,
            })) if card == "alsa_card.pci-0"
                && profile == "output:analog+input:mic"
                && inferred_sink == "alsa_output.pci-0.analog"
        ));
    }

    #[test]
    fn busy_blocks_sink_and_candidate_presses_and_the_heading_says_changing() {
        let (commands, rx) = channel();
        let mut state = state_with(commands);
        state.sinks = vec![sink("speakers")];
        state.candidates = vec![candidate()];
        state.busy = true;
        assert_eq!(list_heading(&state), "Changing…");
        select_sink(&mut state, 0);
        select_profile(&mut state, 0);
        assert!(
            rx.try_recv().is_err(),
            "no command leaves the card while the switch runs"
        );
        state.busy = false;
        assert_eq!(list_heading(&state), "Output");
    }

    #[test]
    fn apply_takes_the_candidate_list_and_busy_flag_from_the_snapshot() {
        let mut state = state();
        let mut snapshot = with_cards(
            vec![sink("alsa_output.pci-0.hdmi")],
            "alsa_output.pci-0.hdmi",
            "output:hdmi+input:mic",
        );
        snapshot.busy = true;
        state.apply(snapshot);
        assert_eq!(state.candidates.len(), 1);
        assert!(state.busy);
    }

    #[test]
    fn a_sink_press_sends_its_name() {
        let (commands, rx) = channel();
        let mut state = state_with(commands);
        state.sinks = vec![sink("bluez")];
        select_sink(&mut state, 0);
        assert!(matches!(
            rx.try_recv(),
            Ok(Message::Command(Command::SetDefaultSink(name))) if name == "bluez"
        ));
    }

    #[test]
    fn the_list_scrolls_at_five_rows() {
        assert_eq!(LIST_MAX_H, 5.0 * 24.0 + 4.0 * 1.0);
    }

    #[test]
    fn an_incoming_snapshot_does_not_move_the_knob_mid_drag() {
        let mut state = state();
        state.dragging = true;
        state.volume = 70.0;
        state.apply(snapshot(40.0, false, Vec::new(), ""));
        assert_eq!(state.volume, 70.0, "the drag owns the knob");
        state.dragging = false;
        state.apply(snapshot(42.0, false, Vec::new(), ""));
        assert_eq!(state.volume, 42.0, "the release syncs again");
    }

    #[test]
    fn a_missing_settings_program_reports_a_short_error() {
        let mut state = state();
        state.settings = Some(vec!["/nonexistent-omn-bar-sound".to_owned()]);
        assert!(!open_settings(&mut state));
        assert_eq!(
            state.error,
            Some(Msg::AudioOpenSettings)
        );
        assert!(!state.open, "a failed launch leaves the card open");
    }
}
