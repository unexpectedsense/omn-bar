//! The sound panel: its own state, lifecycle and view.
//!
//! Phase one is visual only: the slider's value, the mute flag and the chosen output are local
//! state that drives no system command. The panel mirrors the Wi-Fi card — same width, radius,
//! fill, border and title — and opens under the bar's volume icon. One per display, an overlay of
//! its own so it never shares state with the Wi-Fi panel or the control card.

use rune::tok::{self, type_};
use rune::{
    Cursor, Cx, El, Family, Key, KeyEvent, OutsideArea, OverlayHandle, OverlayPlacement,
    PointerButton, SystemMaterial, TextStyle, Tx, WindowBackdrop, col, el, row, text,
};

use crate::network::panel;
use crate::palette;
use crate::settings;
use crate::slider;
use crate::volume;

/// The card's width, its height bounds and the gap under the bar module: the Wi-Fi card's own.
pub const PANEL_W: f32 = 270.0;
pub const MIN_H: f32 = 180.0;
pub const MAX_H: f32 = 380.0;
pub const PANEL_GAP: f32 = 6.0;

/// The card's title: Inter at its blackest cut, like the Wi-Fi and control cards.
const HEADING: TextStyle = TextStyle::new(13.0, 900.0).family(Family::Named("Inter"));
/// The section label: light and a step under body size, like the Wi-Fi card's.
const SECTION: TextStyle = TextStyle::new(10.5, 300.0).family(Family::Named("Inter"));
/// The percentage: small, dim, and tabular so the digits do not jitter as the value changes.
const PERCENT: TextStyle = TextStyle::new(10.5, 500.0)
    .family(Family::Named("Inter"))
    .features("'tnum' 1");

/// The card's inner padding and the gap between its rows, matching the Wi-Fi card.
const CARD_PAD: f32 = 12.0;
const CARD_GAP: f32 = 6.0;
/// The title row's height, matching the Wi-Fi card's.
const TITLE_H: f32 = 28.0;
/// The mute button's width and the gap to the slider, as authored.
const MUTE_W: f32 = 20.0;
const MUTE_GAP: f32 = 10.0;
/// The selectable outputs, in order; the first is selected on open.
pub const OUTPUTS: [&str; 3] = ["Altavoces internos", "Auriculares Bluetooth", "HDMI / DisplayPort"];
/// The placeholder icon's box beside an output name.
const OUTPUT_ICON: f32 = 16.0;
/// The default volume the panel opens at, in points.
pub const DEFAULT_VOLUME: f32 = 65.0;

/// The card's own state, one per display. Every field is local: nothing here drives the system.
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
    /// The slider's value, 0–100.
    pub volume: f32,
    /// Whether the output is muted; local only.
    pub muted: bool,
    /// Which output the check marks; local only.
    pub output: usize,
}

impl State {
    /// A closed card for one display; the overlay handle arrives when it is created.
    pub fn for_display(palette: palette::Palette, borders: settings::Borders) -> State {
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
            output: 0,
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

/// The title's percentage, rounded and tabular.
pub fn percent_label(volume: f32) -> String {
    format!("{}%", volume.round().clamp(slider::MIN, slider::MAX) as i32)
}

/// Sets the local volume: clamped to the range and snapped to the step.
pub fn set_volume(state: &mut State, value: f32) {
    state.volume = value.clamp(slider::MIN, slider::MAX).round();
}

/// Marks one output as checked; the others are cleared by the single index.
pub fn select_output(state: &mut State, index: usize) {
    state.output = index.min(OUTPUTS.len() - 1);
}

/// The card: the title, the slider, the output list and the footer.
pub fn view(state: &State, cx: &mut Cx<State>) -> El {
    let dark = cx.system_dark();
    let colors = state.palette.colors(dark);
    let t = tok::theme(dark);
    let sc = slider::slider_colors(dark, colors.accent);
    let blur = cx.window_backdrop_supported(WindowBackdrop::Blur);
    col()
        .w(PANEL_W)
        .padding(CARD_PAD)
        .gap(CARD_GAP)
        .on_layout(|state: &mut State, rect| state.card_layout(rect))
        .fill(state.palette.tint(dark, blur))
        .system_material(SystemMaterial::Glass)
        .radius(6.0)
        .border(state.borders.width(), colors.divider)
        .child(title_row(state, &colors))
        .child(slider_row(state, &colors, &sc, &t))
        .child(outputs(state, &colors, &t))
        .child(el().w_full().h(1.0).fill(colors.divider))
        .child(footer(&colors, &t))
}

/// The title row: `Sonido` on the left, the value on the right.
fn title_row(state: &State, colors: &palette::Colors) -> El {
    row()
        .h(TITLE_H)
        .items_center()
        .child(text("Sonido").font(HEADING).color(colors.heading))
        .child(el().grow(1.0))
        .child(
            text(percent_label(state.volume))
                .font(PERCENT)
                .color(colors.variant),
        )
}

/// The slider row: the mute button, a gap, then the slider filling the rest.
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
                .label(if state.muted { "Unmute" } else { "Mute" })
                .on_press(|state: &mut State| state.muted = !state.muted)
                .child(volume::view(colors, arcs)),
        )
        .child(slider::slider(
            state.volume,
            sc,
            state.muted,
            |state: &mut State, value| set_volume(state, value),
        ))
}

/// The `Salida` section: its label and one row per fixed output.
fn outputs(state: &State, colors: &palette::Colors, t: &tok::Theme) -> El {
    let mut list = col()
        .w_full()
        .gap(1.0)
        .child(
            text("Salida")
                .font(SECTION)
                .color(colors.variant)
                .px(6.0)
                .pt(4.0)
                .pb(2.0)
                .single_line()
                .truncate(),
        );
    for (index, name) in OUTPUTS.iter().enumerate() {
        list = list.child(output_row(index, name, state.output == index, colors, t));
    }
    list
}

/// One output row: a placeholder icon, its name and, when checked, the check.
fn output_row(
    index: usize,
    name: &'static str,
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
        .label(format!("Use {name}"))
        .on_press(move |state: &mut State| select_output(state, index))
        .child(output_icon(colors))
        .child(
            text(name)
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

/// A placeholder output icon: a muted rounded square, until a drawn glyph lands for each kind.
fn output_icon(colors: &palette::Colors) -> El {
    el()
        .size(OUTPUT_ICON, OUTPUT_ICON)
        .radius(4.0)
        .fill(colors.variant.alpha(0.35))
}

/// The footer: `Sound settings…`, hover only for now.
fn footer(colors: &palette::Colors, t: &tok::Theme) -> El {
    row()
        .w_full()
        .h(28.0)
        .center()
        .radius(8.0)
        .hover(t.hover)
        .hit()
        .child(
            text("Configuración de sonido…")
                .font(type_::LABEL)
                .color(colors.variant),
        )
}

#[cfg(test)]
mod tests {
    use rune::{Mods, PointerButton, Tx};

    use super::*;

    fn state() -> State {
        let mut state = State::for_display(
            palette::Palette::default(),
            settings::Borders::detached(true),
        );
        state.max_height = 300.0;
        state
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
    fn pressing_the_icon_twice_closes_the_card() {
        let mut state = state();
        state.trigger = [900.0, 0.0, 30.0, 33.0];
        assert!(state.toggle(1280.0));
        assert!(!state.toggle(1280.0));
        assert!(!state.open);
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
        for value in [67.0, 90.0, 100.0] {
            assert_eq!(visible_arcs(value, false), 3, "value {value}");
        }
    }

    #[test]
    fn the_title_percentage_tracks_the_value() {
        assert_eq!(percent_label(65.0), "65%");
        assert_eq!(percent_label(0.0), "0%");
        assert_eq!(percent_label(100.0), "100%");
        // Out-of-range values still read within the range.
        assert_eq!(percent_label(-4.0), "0%");
        assert_eq!(percent_label(140.0), "100%");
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
        assert_eq!(percent_label(state.volume), "100%");
    }

    #[test]
    fn the_output_check_is_exclusive() {
        let mut state = state();
        assert_eq!(state.output, 0, "the first output is checked on open");
        select_output(&mut state, 2);
        let active: Vec<usize> = (0..OUTPUTS.len())
            .filter(|index| *index == state.output)
            .collect();
        assert_eq!(active, vec![2], "exactly one row is checked");
        select_output(&mut state, 99);
        assert_eq!(state.output, OUTPUTS.len() - 1, "an index past the end is clamped");
    }

    #[test]
    fn muting_toggles_only_the_local_flag() {
        let mut state = state();
        let before = state.volume;
        state.muted = !state.muted;
        assert!(state.muted);
        assert_eq!(state.volume, before, "muting does not change the value");
        assert_eq!(visible_arcs(state.volume, state.muted), 0);
    }

    #[test]
    fn the_interactions_stay_local() {
        // Every control here mutates only the panel's own fields: a drag, a mute and an output
        // pick leave the value in range and touch nothing the bar could act on. There is no
        // command channel to reach, by construction.
        let mut state = state();
        let drag = -500.0_f32;
        set_volume(&mut state, drag);
        assert_eq!(state.volume, slider::MIN);
        set_volume(&mut state, 65.0);
        state.muted = true;
        select_output(&mut state, 1);
        assert!(state.muted);
        assert_eq!(state.output, 1);
        assert_eq!(state.volume, 65.0);
    }
}
