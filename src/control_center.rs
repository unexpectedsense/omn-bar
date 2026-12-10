//! The control centre popup: its state, lifecycle and view.
//!
//! One per display. The bar hands it the button's rect and shows the card below it; the card is
//! an overlay of its own so the Wi-Fi panel and this one never share state.

use rune::{
    Cx, Cursor, El, Family, Key, KeyEvent, OutsideArea, OverlayHandle, OverlayPlacement,
    PointerButton, SystemMaterial, TextStyle, Tx, WindowBackdrop, col, el, row, text, tok,
};

use crate::i18n::{self, Msg};
use crate::theme::palette;
use crate::theme::settings;
use crate::ui::toggle;
use crate::ui::panel;

/// The card's width and its height bounds, and the gap under the bar button.
pub const PANEL_W: f32 = 220.0;
pub const MIN_H: f32 = 110.0;
pub const MAX_H: f32 = 320.0;
pub const PANEL_GAP: f32 = 6.0;

/// The card's title: Inter at its blackest cut, like the Wi-Fi card's heading.
const TITLE: TextStyle = TextStyle::new(13.0, 900.0).family(Family::Named("Inter"));
/// The section label: light and a step under body size, so it separates rather than competes.
const SECTION: TextStyle = TextStyle::new(10.5, 300.0).family(Family::Named("Inter"));
/// The row label beside a switch: the bar's body face, a step under the section label.
const LABEL: TextStyle = TextStyle::new(11.0, 400.0).family(Family::Named("Inter"));

/// The card's own state, one per display.
pub struct State {
    pub palette: palette::Palette,
    pub open: bool,
    pub handle: Option<OverlayHandle<State>>,
    pub trigger: [f32; 4],
    /// Bar rects that must keep receiving clicks while the card is open, such as the Wi-Fi
    /// module; the bar decides what each one does.
    pub pass_through: Vec<[f32; 4]>,
    pub origin: (f32, f32),
    pub card: [f32; 4],
    pub max_height: f32,
    /// The shared popup border weight the card's switch drives.
    pub borders: settings::Borders,
    /// The saved language, shared with the rest of the bar.
    pub language: settings::Language,
    /// Whether the language list is dropped down.
    pub language_open: bool,
}

impl State {
    /// A closed card for one display; the overlay handle arrives when it is created.
    pub fn for_display(
        palette: palette::Palette,
        borders: settings::Borders,
        language: settings::Language,
    ) -> State {
        State {
            palette,
            open: false,
            handle: None,
            trigger: [0.0; 4],
            pass_through: Vec::new(),
            origin: (0.0, 0.0),
            // Start at the cap: until the card reports its own height, an over-covering hole is
            // safer than one that lets a press inside the card act outside it.
            card: [0.0, 0.0, PANEL_W, MAX_H],
            max_height: MAX_H,
            borders,
            language,
            language_open: false,
        }
    }

    /// Re-reads the language folder when the card opens, so a new file appears without a restart.
    pub fn refresh_languages(&mut self) {
        let (_, warnings) = i18n::refresh(&self.language.setting());
        for warning in warnings {
            eprintln!("omn-bar: language: {warning}");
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

    /// The click-through holes: the bar button, any rects the card must not swallow, and the
    /// card as it was last laid out.
    fn panel_hole(&self) -> OutsideArea {
        let mut pass_through = Vec::with_capacity(self.pass_through.len() + 1);
        pass_through.push(self.trigger);
        pass_through.extend_from_slice(&self.pass_through);
        panel::outside_area(self.origin, self.card, &pass_through)
    }
}

/// Where the card opens: against the display's right edge, six points in.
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
    state.language_open = false;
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

/// The card's only switch: the shared popup border weight, saved when it flips.
pub fn flip_switch(state: &mut State) {
    state.borders.flip();
}

/// The selector's rows: `Automatic` first, then one per catalog.
fn language_rows() -> Vec<(String, String)> {
    let mut rows = vec![(
        settings::DEFAULT_LANGUAGE.to_owned(),
        i18n::t(Msg::ControlLanguageAuto),
    )];
    rows.extend(i18n::choices().into_iter().map(|choice| {
        (
            choice.code,
            format!("{} ({})", choice.name, choice.abbr),
        )
    }));
    rows
}

/// What the closed selector shows: `Automatic`, or the saved catalog's name and abbreviation.
fn current_label(state: &State) -> String {
    let setting = state.language.setting();
    if setting != settings::DEFAULT_LANGUAGE
        && let Some(choice) = i18n::choices().into_iter().find(|choice| choice.code == setting)
    {
        return format!("{} ({})", choice.name, choice.abbr);
    }
    i18n::t(Msg::ControlLanguageAuto)
}

/// Opens or closes the language list.
fn toggle_language_menu(state: &mut State) {
    state.language_open = !state.language_open;
}

/// Saves a language choice and closes the list; the active catalog follows in `select_language`.
fn choose_language(state: &mut State, code: &str) {
    state.language.set(code);
    state.language_open = false;
}

/// Applies a language choice at once: the saved setting, the active catalog and a repaint of
/// every surface (through [`i18n::on_change`]).
pub fn select_language(state: &mut State, code: &str) {
    choose_language(state, code);
    i18n::select(code);
}

/// The Language section: a section label, the value as a button, and the list while it is open.
fn language_section(state: &State, colors: &palette::Colors, t: &tok::Theme) -> El {
    let current = current_label(state);
    let mut trigger = row()
        .w_full()
        .h(28.0)
        .items_center()
        .gap(4.0)
        .px(6.0)
        .radius(4.0)
        .border(1.0, colors.divider)
        .hit()
        .cursor(Cursor::Pointer)
        .role("button")
        .label(format!("{}: {current}", i18n::t(Msg::ControlLanguage)))
        .on_press(|state: &mut State| toggle_language_menu(state))
        .child(
            text(current)
                .font(LABEL)
                .color(colors.base)
                .grow(1.0)
                .truncate(),
        );
    trigger = trigger.hover(t.hover);
    let mut section = col()
        .w_full()
        .gap(4.0)
        .child(
            text(i18n::t(Msg::ControlLanguage))
                .font(SECTION)
                .color(colors.variant)
                .px(6.0)
                .pt(4.0)
                .pb(2.0),
        )
        .child(trigger);
    if state.language_open {
        for (code, label) in language_rows() {
            let active = state.language.setting() == code;
            let pressed = code.clone();
            let shown = label.clone();
            let mut row_el = row()
                .w_full()
                .h(26.0)
                .items_center()
                .px(6.0)
                .radius(4.0)
                .hit()
                .cursor(Cursor::Pointer)
                .role("radio")
                .checked(active)
                .label(label)
                .on_press(move |state: &mut State| select_language(state, &pressed))
                .child(
                    text(shown)
                        .font(LABEL)
                        .color(if active { colors.base } else { colors.variant })
                        .grow(1.0)
                        .truncate(),
                );
            if active {
                row_el = row_el.fill(t.control_off);
            }
            section = section.child(row_el);
        }
    }
    section
}

/// The card: a title, one section label and the Toggle it names.
pub fn view(state: &State, cx: &mut Cx<State>) -> El {
    let dark = cx.system_dark();
    let colors = state.palette.colors(dark);
    let blur = cx.window_backdrop_supported(WindowBackdrop::Blur);
    let switches = toggle::toggle_colors(dark, colors.accent);
    let t = tok::theme(dark);
    col()
        .w(PANEL_W)
        .padding(12.0)
        .gap(6.0)
        .on_layout(|state: &mut State, rect| state.card_layout(rect))
        .fill(state.palette.tint(dark, blur))
        .system_material(SystemMaterial::Glass)
        .radius(6.0)
        .border(state.borders.width(), colors.divider)
        .child(
            row()
                .h(28.0)
                .items_center()
                .child(
                    text(i18n::t(Msg::ControlTitle))
                        .font(TITLE)
                        .color(colors.heading),
                ),
        )
        .child(el().w_full().h(1.0).fill(colors.divider))
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(
                    text(i18n::t(Msg::ControlLookAndFeel))
                        .font(SECTION)
                        .color(colors.variant)
                        .px(6.0)
                        .pt(4.0)
                        .pb(2.0),
                )
                .child(
                    row()
                        .w_full()
                        .h(28.0)
                        .items_center()
                        .justify_between()
                        .px(6.0)
                        .child(
                            text(i18n::t(Msg::ControlThickBorders))
                                .font(LABEL)
                                .color(colors.base),
                        )
                        .child(
                            toggle::view(state.borders.thick(), &switches)
                                .hit()
                                .cursor(Cursor::Pointer)
                                .role("switch")
                                .label(i18n::t(Msg::ControlThickBorders))
                                .checked(state.borders.thick())
                                .on_press(|state: &mut State| flip_switch(state)),
                        ),
                ),
        )
        .child(language_section(state, &colors, &t))
}

#[cfg(test)]
mod tests {
    use rune::{Mods, OverlayPlacement, PointerButton, Tx};

    use super::*;

    fn state() -> State {
        let mut state = State::for_display(
            palette::Palette::default(),
            settings::Borders::detached(true),
            settings::Language::detached(settings::DEFAULT_LANGUAGE),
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
                x: 1054.0,
                y: 39.0,
                width: PANEL_W,
                height: MIN_H
            }
        );
    }

    #[test]
    fn a_narrow_display_keeps_the_card_six_points_in() {
        let placed = placement([0.0, 0.0, 10.0, 33.0], 200.0);
        assert_eq!(
            placed,
            OverlayPlacement::Rect {
                x: 6.0,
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
        assert_eq!(state.origin, (1054.0, 39.0));
        assert!(!state.toggle(1280.0));
        assert!(!state.open);
    }

    #[test]
    fn the_border_preference_keeps_its_state_across_reopen() {
        let mut state = state();
        flip_switch(&mut state);
        state.toggle(1280.0);
        state.toggle(1280.0);
        assert!(!state.borders.thick());
        state.toggle(1280.0);
        assert!(
            !state.borders.thick(),
            "the popup remembers the switch, not resets it"
        );
    }

    #[test]
    fn a_remembered_taller_card_is_clamped_to_the_display_cap() {
        let mut state = state();
        state.card[3] = 900.0;
        state.toggle(1280.0);
        assert_eq!(state.card[3], 300.0);
    }

    #[test]
    fn the_hole_follows_the_laid_out_card_only_while_open() {
        let mut state = state();
        state.trigger = [900.0, 0.0, 30.0, 33.0];
        state.card_layout([0.0, 0.0, PANEL_W, 140.0]);
        assert_eq!(
            state.card[3], MAX_H,
            "a closed card ignores layout and keeps the cap"
        );
        state.toggle(1280.0);
        state.card_layout([2.0, 3.0, PANEL_W, 140.0]);
        assert_eq!(state.card, [2.0, 3.0, PANEL_W, 140.0]);
        assert_eq!(
            state.panel_hole().holes[1],
            [state.origin.0 + 2.0, state.origin.1 + 3.0, PANEL_W, 140.0]
        );
    }

    #[test]
    fn the_first_open_hole_starts_at_the_display_cap() {
        let mut state = state();
        state.trigger = [900.0, 0.0, 30.0, 33.0];
        assert!(state.toggle(1280.0));
        assert_eq!(state.card[3], 300.0);
        assert_eq!(
            state.panel_hole().holes[1],
            [1054.0, 39.0, PANEL_W, 300.0]
        );
    }

    #[test]
    fn the_switch_flips_the_shared_border() {
        let mut state = state();
        assert_eq!(state.borders.width(), settings::THICK_WIDTH);
        flip_switch(&mut state);
        assert!(!state.borders.thick());
        assert_eq!(state.borders.width(), settings::THIN_WIDTH);
        flip_switch(&mut state);
        assert!(state.borders.thick());
    }

    #[test]
    fn closing_without_an_overlay_falls_back_to_the_window() {
        let mut state = state();
        state.open = true;
        let mut tx = Tx::default();
        close(&mut state, &mut tx);
        assert!(!state.open, "the preview window gets the close request");
    }

    #[test]
    fn the_hole_keeps_a_pass_through_icon_clickable() {
        let mut state = state();
        state.trigger = [900.0, 0.0, 30.0, 33.0];
        state.pass_through = vec![[1250.0, 0.0, 26.0, 24.0]];
        state.toggle(1280.0);
        state.card_layout([0.0, 0.0, PANEL_W, 116.0]);
        assert_eq!(
            state.panel_hole().holes,
            vec![
                [900.0, 0.0, 30.0, 33.0],
                [1250.0, 0.0, 26.0, 24.0],
                [1054.0, 39.0, PANEL_W, 116.0]
            ]
        );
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
    fn the_language_trigger_names_the_saved_catalog() {
        let state = state();
        assert_eq!(current_label(&state), "Automatic");
        state.language.set("es");
        assert_eq!(current_label(&state), "Español (ES)");
        state.language.set("gone");
        assert_eq!(
            current_label(&state),
            "Automatic",
            "a catalog that disappeared reads as automatic"
        );
    }

    #[test]
    fn the_language_menu_lists_automatic_then_each_catalog() {
        let rows = language_rows();
        assert_eq!(rows[0], ("auto".to_owned(), "Automatic".to_owned()));
        assert!(
            rows.iter()
                .any(|(code, label)| code == "en" && label == "English (EN)")
        );
        assert!(
            rows.iter()
                .any(|(code, label)| code == "es" && label == "Español (ES)")
        );
    }

    #[test]
    fn choosing_a_language_saves_it_and_closes_the_menu() {
        let mut state = state();
        state.language_open = true;
        choose_language(&mut state, "es");
        assert_eq!(state.language.setting(), "es");
        assert!(!state.language_open);
        choose_language(&mut state, settings::DEFAULT_LANGUAGE);
        assert_eq!(state.language.setting(), settings::DEFAULT_LANGUAGE);
    }

    #[test]
    fn the_menu_starts_closed_and_toggles() {
        let mut state = state();
        assert!(!state.language_open);
        toggle_language_menu(&mut state);
        assert!(state.language_open);
        toggle_language_menu(&mut state);
        assert!(!state.language_open);
    }

    #[test]
    fn a_card_without_an_overlay_still_saves_the_choice() {
        let mut state = state();
        state.language = settings::Language::detached(settings::DEFAULT_LANGUAGE);
        choose_language(&mut state, "en");
        assert_eq!(state.language.setting(), "en");
    }

    fn accessibility_names(node: &serde_json::Value, names: &mut Vec<String>) {
        if let Some(name) = node.get("name").and_then(serde_json::Value::as_str) {
            names.push(name.to_owned());
        }
        if let Some(children) = node.get("children").and_then(serde_json::Value::as_array) {
            for child in children {
                accessibility_names(child, names);
            }
        }
    }

    #[test]
    fn the_open_menu_lists_automatic_and_every_catalog() {
        let mut state = state();
        state.language_open = true;
        let mut rt = rune::Runtime::new(
            state,
            view,
            (PANEL_W, 300.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let tree = rt.accessibility_json();
        let mut names = Vec::new();
        accessibility_names(&tree, &mut names);
        for name in ["Automatic", "English (EN)", "Español (ES)"] {
            assert!(names.iter().any(|name_| name_ == name), "{names:?}");
        }
    }

    #[test]
    fn closing_the_card_folds_the_language_menu_away() {
        let mut state = state();
        state.toggle(1280.0);
        toggle_language_menu(&mut state);
        assert!(state.language_open);
        escape(&mut state);
        assert!(!state.open);
        assert!(!state.language_open, "a reopen starts from the closed menu");
    }

    #[test]
    fn escape_is_the_only_key_the_card_claims() {
        let mut state = state();
        state.toggle(1280.0);
        let mut tx = Tx::default();
        let event = KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        };
        assert!(on_key(&mut state, &event, &mut tx));
        assert!(!state.open);
        let tab = KeyEvent {
            key: Key::Tab,
            mods: Mods::default(),
        };
        assert!(!on_key(&mut state, &tab, &mut tx));
    }
}
