//! The Wi-Fi panel's state, its reducers and its view.
//!
//! The provider owns the data; this module owns the UI-only state that must survive an update:
//! which row is expanded, the typed secret, the row an attempt belongs to, and the last error.
//! A provider snapshot replaces [`PanelData`] and [`State::apply`] reconciles the rest.

use rune::tok::{self, type_};
use rune::{
    Align, Color, Cx, El, Family, Key, KeyEvent, LineCap, LoopSpec, OverlayHandle, OverlayPlacement,
    OutsideArea, PointerButton, ScrollSpec, Shape, SystemMaterial, TextEdit, TextStyle, Tx,
    WindowBackdrop, canvas, col, el, oklch, row, text, text_input,
};

use crate::i18n::{self, Msg};
use crate::network::{
    Current, Known, Network, Outcome, PanelData, Path, Pose, arc_points, fan, parse_dns, provider,
};
use crate::palette;
use crate::settings;

/// The card's width, its height bounds and the gap under the bar module.
pub const PANEL_W: f32 = 270.0;
pub const MIN_H: f32 = 220.0;
pub const MAX_H: f32 = 420.0;
pub const PANEL_GAP: f32 = 6.0;

/// The card's title: the installed Inter at its blackest cut. The built-in faces stop at
/// SemiBold, so naming the family loads the full set from the system; without it, weight 900
/// still resolves to the closest bundled face.
const HEADING: TextStyle = TextStyle::new(13.0, 900.0).family(Family::Named("Inter"));
/// The section labels: light and a step under body size, so they separate rather than compete.
const SECTION: TextStyle = TextStyle::new(10.5, 300.0).family(Family::Named("Inter"));
/// The small row action (`forget`): one step under the network name so it never competes.
const ACTION: TextStyle = TextStyle::new(10.5, 400.0).family(Family::Named("Inter"));
const CHECK: [[f32; 2]; 3] = [[0.6, 3.8], [2.9, 6.1], [7.2, 1.2]];

/// The details view's title: the bar's one text face, Inter.
const DETAILS_TITLE: TextStyle = TextStyle::new(14.0, 700.0).family(Family::Named("Inter"));
/// The state line under the SSID: small, spaced out, uppercase in the copy.
const DETAILS_STATUS: TextStyle =
    TextStyle::new(10.0, 500.0).family(Family::Named("Inter")).tracking(1.0);
/// The grid's labels and values: Inter, one step under the status.
const DETAILS_LABEL: TextStyle = TextStyle::new(10.0, 400.0).family(Family::Named("Inter"));
const DETAILS_VALUE: TextStyle = TextStyle::new(10.0, 500.0).family(Family::Named("Inter"));
/// The DNS section title.
const DETAILS_SECTION: TextStyle =
    TextStyle::new(10.0, 500.0).family(Family::Named("Inter")).tracking(1.0);
/// The four DNS presets; the slight negative tracking lets "Custom" fit its quarter.
const DETAILS_DNS: TextStyle =
    TextStyle::new(8.0, 500.0).family(Family::Named("Inter")).tracking(-0.3);
/// The portal note and the VPN demo note.
const DETAILS_NOTE: TextStyle = TextStyle::new(9.0, 400.0).family(Family::Named("Inter"));
/// The portal button's label.
const DETAILS_BUTTON: TextStyle = TextStyle::new(10.0, 500.0).family(Family::Named("Inter"));
/// The SSID shown when no network is connected in a headless or demo scene.
const DEMO_SSID: &str = "AGUIBAL-5.8Ghz";

/// Which view the card shows; it always opens on `Main`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PanelView {
    #[default]
    Main,
    Details,
}

/// Phase 1's two static looks.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DetailsState {
    #[default]
    Connected,
    /// The captive-portal look; reachable by changing `DETAILS_PREVIEW`.
    #[allow(dead_code)]
    Portal,
}

/// The hand switch for the two static looks; change it to `Portal` and rebuild.
pub const DETAILS_PREVIEW: DetailsState = DetailsState::Connected;

/// The DNS presets shown by the static selector.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DnsChoice {
    #[default]
    Dhcp,
    Cloudflare,
    Google,
    Custom,
}

/// The attempt the panel is waiting on, whether typed here or started elsewhere.
#[derive(Clone, Debug, PartialEq)]
pub struct Pending {
    pub ap: Path,
    pub ssid: String,
    pub typed: bool,
    /// A saved profile activated without an access point in range.
    pub saved: bool,
    /// The row advertises a protected network, so a failure may be a changed key.
    pub secured: bool,
}

/// What pressing a row should do.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RowAction {
    Connect { secret: bool },
    Expand,
    Current,
    /// A row that must not react, kept for backend-specific rows that the panel may hide later.
    #[allow(dead_code)]
    Ignore,
}

/// The current network stays put; known or open networks connect; new secured ones ask first.
pub fn row_action(row: &Network, current: &Option<Current>) -> RowAction {
    if current
        .as_ref()
        .is_some_and(|current| current.ssid == row.ssid)
    {
        RowAction::Current
    } else if row.profile.is_some() || !row.secured {
        RowAction::Connect { secret: false }
    } else {
        RowAction::Expand
    }
}

/// Opens a secured row's field, or folds it away when the same row is pressed again.
fn toggle_expanded(state: &mut State, ap: &Path) {
    if state.expanded.as_ref() == Some(ap) {
        state.expanded = None;
    } else {
        state.expanded = Some(ap.clone());
    }
    state.error = None;
    state.secret.clear();
}

/// The panel's own state, one per display.
pub struct State {
    pub data: PanelData,
    pub palette: palette::Palette,
    /// The shared popup border weight, set by the control card's switch.
    pub borders: settings::Borders,
    pub config: crate::network::config::Config,
    pub commands: provider::Commands,
    pub interest: provider::Interest,
    pub open: bool,
    pub handle: Option<OverlayHandle<State>>,
    pub trigger: [f32; 4],
    /// Bar rects that must keep receiving clicks while the card is open, such as the other
    /// popup's icon; the bar decides what each one does.
    pub pass_through: Vec<[f32; 4]>,
    pub origin: (f32, f32),
    pub expanded: Option<Path>,
    pub secret: TextEdit,
    pub pending: Option<Pending>,
    pub error: Option<(Path, String)>,
    pub confirm_forget: Option<Path>,
    /// The last card rect the layout reported, so reopening starts with the right hole.
    pub card: [f32; 4],
    /// The tallest card this display allows; a remembered rect is clamped to it on open.
    pub max_height: f32,
    /// Which view the card shows; `toggle` and `shut` always return it to `Main`.
    pub view: PanelView,
    /// The static details look in phase 1.
    pub details: DetailsState,
    /// The custom DNS editor is open under the presets.
    pub dns_editing: bool,
    /// The addresses typed in that editor.
    pub dns_custom: TextEdit,
    pub last_outcome: u64,
}

impl State {
    /// A closed panel for one display; the overlay handle arrives when it is created.
    pub fn for_display(
        palette: palette::Palette,
        config: crate::network::config::Config,
        commands: provider::Commands,
        interest: provider::Interest,
        _output: Option<String>,
        borders: settings::Borders,
    ) -> State {
        State {
            data: PanelData::default(),
            palette,
            borders,
            config,
            commands,
            interest,
            open: false,
            handle: None,
            trigger: [0.0; 4],
            pass_through: Vec::new(),
            origin: (0.0, 0.0),
            expanded: None,
            secret: TextEdit::new(""),
            pending: None,
            error: None,
            confirm_forget: None,
            card: [0.0, 0.0, PANEL_W, MAX_H],
            max_height: MAX_H,
            view: PanelView::Main,
            details: DETAILS_PREVIEW,
            dns_editing: false,
            dns_custom: TextEdit::new(""),
            last_outcome: 0,
        }
    }

    /// Replaces the provider data while keeping the UI state that still applies.
    pub fn apply(&mut self, mut next: PanelData) {
        if let Some(outcome) = next.outcome.take() {
            if outcome.seq > self.last_outcome {
                self.last_outcome = outcome.seq;
                self.finish(&outcome);
            }
        }
        if let Some(ap) = &self.expanded
            && !next.networks.iter().any(|network| &network.ap == ap)
        {
            self.expanded = None;
            self.secret.clear();
        }
        // An error is keyed by the access point or by the saved profile, so drop it when
        // neither is in the new data.
        if let Some((path, _)) = &self.error {
            let present = next.networks.iter().any(|network| &network.ap == path)
                || next.known.iter().any(|saved| &saved.profile == path);
            if !present {
                self.error = None;
            }
        }
        if let Some(profile) = &self.confirm_forget {
            let saved = next.known.iter().find(|saved| &saved.profile == profile);
            let current = next.current.as_ref().map(|current| current.ssid.as_str());
            // The row disappears when its profile is gone or becomes the current SSID, which
            // would otherwise keep the confirmation armed out of sight.
            if saved.is_none() || current == saved.map(|saved| saved.ssid.as_str()) {
                self.confirm_forget = None;
            }
        }
        self.data = next;
    }

    /// Consumes one attempt's result; an old result for another row is ignored.
    pub fn finish(&mut self, outcome: &Outcome) {
        let Some(pending) = self.pending.as_ref() else {
            return;
        };
        if pending.ssid != outcome.ssid {
            return;
        }
        let ap = pending.ap.clone();
        let saved = pending.saved;
        let secured = pending.secured;
        self.pending = None;
        self.secret.clear();
        if outcome.ok {
            self.expanded = None;
            self.error = None;
        } else if !saved && (outcome.typed || outcome.no_secrets || secured) {
            // A protected row reopens the field: the saved key may have changed even when NM
            // reports a supplicant failure instead of NO_SECRETS.
            self.expanded = Some(ap.clone());
            self.error = Some((ap, i18n::t(Msg::WifiCouldntConnectPassword)));
        } else {
            self.error = Some((ap, i18n::t(Msg::WifiCouldntConnect)));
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
        self.view = PanelView::Main;
        self.expanded = None;
        self.error = None;
        self.pending = None;
        self.confirm_forget = None;
        self.secret.clear();
        self.dns_editing = false;
        self.dns_custom.clear();
        // A card remembered from another layout must not poke past what this display allows.
        self.card[3] = self.card[3].clamp(MIN_H, self.max_height.max(MIN_H));
        let placed = placement(self.trigger, display_width);
        if let OverlayPlacement::Rect { x, y, .. } = placed {
            self.origin = (x, y);
        }
        self.interest.enter();
        self.commands.command(provider::Command::PanelOpened);
        if let Some(handle) = &self.handle {
            handle.set_placement(Some(placed));
            handle.show();
            handle.request_keys();
            // The first frame may report a taller card; start from the last measured one so a
            // reopen does not leave the lower half under the outside catcher. On the very first
            // open this starts at the maximum, which over-covers: a too-large hole only lets a
            // click through, while a too-small one closes the panel.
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
        outside_area(self.origin, self.card, &pass_through)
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

/// The click-through holes: the given bar rects first, then the card itself, so `holes[1]` stays
/// the card when only the trigger is passed through.
pub fn outside_area(origin: (f32, f32), card: [f32; 4], pass_through: &[[f32; 4]]) -> OutsideArea {
    let mut holes = Vec::with_capacity(pass_through.len() + 1);
    holes.extend_from_slice(pass_through);
    holes.push([origin.0 + card[0], origin.1 + card[1], card[2], card[3]]);
    OutsideArea { holes }
}

/// The shared close path; `false` means there was no overlay to hide.
fn shut(state: &mut State) -> bool {
    if !state.open {
        return true;
    }
    state.open = false;
    state.view = PanelView::Main;
    state.interest.leave();
    state.commands.command(provider::Command::PanelClosed);
    state.secret.clear();
    state.expanded = None;
    state.error = None;
    state.pending = None;
    state.confirm_forget = None;
    state.dns_editing = false;
    state.dns_custom.clear();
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

/// The footer's action: replace the main content with the network details.
pub fn open_details(state: &mut State) {
    state.view = PanelView::Details;
    // The details view has no password field: drop anything the main view was holding so no
    // key path can submit a secret the user can no longer see.
    state.secret.clear();
    state.expanded = None;
    state.error = None;
    state.dns_editing = false;
    state.dns_custom.clear();
}

/// The back arrow and Escape: return to the main content without closing the panel.
pub fn go_back(state: &mut State) {
    state.view = PanelView::Main;
}

/// The addresses a preset applies; DHCP restores automatic DNS.
pub fn preset_addresses(choice: DnsChoice) -> Option<Vec<String>> {
    match choice {
        DnsChoice::Dhcp => None,
        DnsChoice::Cloudflare => Some(vec!["1.1.1.1".to_owned(), "1.0.0.1".to_owned()]),
        DnsChoice::Google => Some(vec!["8.8.8.8".to_owned(), "8.8.4.4".to_owned()]),
        DnsChoice::Custom => None,
    }
}

/// Which preset the live profile matches; custom while its editor is open.
pub fn dns_choice(state: &State) -> DnsChoice {
    if state.dns_editing {
        return DnsChoice::Custom;
    }
    let dns = &state.data.dns;
    if dns.automatic {
        return DnsChoice::Dhcp;
    }
    for choice in [DnsChoice::Cloudflare, DnsChoice::Google] {
        if preset_addresses(choice).as_deref() == Some(dns.servers.as_slice()) {
            return choice;
        }
    }
    DnsChoice::Custom
}

/// A preset press writes immediately; Custom only opens the editor.
pub fn select_dns(state: &mut State, choice: DnsChoice) {
    if !state.data.dns.editable || state.data.dns.pending {
        return;
    }
    match choice {
        DnsChoice::Custom => {
            state.dns_editing = true;
            state.dns_custom.text = state.data.dns.servers.join(", ");
            state.data.dns.error = None;
            state.data.dns.notice = None;
        }
        _ => {
            state.dns_editing = false;
            state.commands.command(provider::Command::SetDns {
                servers: preset_addresses(choice),
            });
        }
    }
}

/// Applies the typed list; invalid or empty input sends nothing.
pub fn apply_dns(state: &mut State) {
    if !state.data.dns.editable || state.data.dns.pending {
        return;
    }
    let Some(servers) = parse_dns(&state.dns_custom.text) else {
        return;
    };
    state.commands.command(provider::Command::SetDns {
        servers: Some(servers),
    });
    // The live profile is the source of truth: a failure must not leave Custom
    // highlighted, so collapse the editor as soon as the write is sent.
    state.dns_editing = false;
}

/// Escape goes back from the details view first; from the main view it collapses an expanded
/// row before it closes the panel.
pub fn escape(state: &mut State) -> bool {
    state.confirm_forget = None;
    if state.view == PanelView::Details {
        go_back(state);
        return true;
    }
    if state.expanded.take().is_some() {
        state.secret.clear();
        state.error = None;
    } else {
        shut(state);
    }
    true
}

/// The panel's keys: Escape collapses or closes, and Enter submits an enabled secret.
pub fn on_key(state: &mut State, event: &KeyEvent, _tx: &mut Tx) -> bool {
    match event.key {
        Key::Escape => {
            escape(state);
            true
        }
        Key::Enter => {
            // Enter submits the main view's expanded password field; the details view has no
            // such field and must never reach the provider.
            if state.view != PanelView::Main {
                return false;
            }
            let Some(ap) = state.expanded.clone() else {
                return false;
            };
            if state.secret.text.chars().count() < 8 {
                return false;
            }
            let Some(target) = state
                .data
                .networks
                .iter()
                .find(|network| network.ap == ap)
                .cloned()
            else {
                return false;
            };
            let secret = state.secret.text.clone();
            state.secret.clear();
            begin_connect(state, &target, Some(secret));
            true
        }
        _ => false,
    }
}

/// A press outside the card and the trigger dismisses the panel.
pub fn outside_press(state: &mut State, button: PointerButton, tx: &mut Tx) {
    if button == PointerButton::Primary {
        close(state, tx);
    }
}

/// Closes once, releasing the provider interest and hiding the overlay.
pub fn close(state: &mut State, tx: &mut Tx) {
    if !shut(state) {
        tx.close_window();
    }
}

/// Sends the connect command and remembers which row and whether it carried a secret.
pub fn begin_connect(state: &mut State, target: &Network, secret: Option<String>) {
    if state.pending.is_some() || !state.data.wireless {
        return;
    }
    state.pending = Some(Pending {
        ap: target.ap.clone(),
        ssid: target.ssid.clone(),
        typed: secret.is_some(),
        saved: false,
        secured: target.secured,
    });
    state.confirm_forget = None;
    state.expanded = None;
    state.error = None;
    state.secret.clear();
    state.commands.command(provider::Command::Connect {
        target: target.clone(),
        secret,
    });
}

/// Starts a saved profile that has no access point in range.
pub fn begin_connect_saved(state: &mut State, target: &Known) {
    if state.pending.is_some() || !state.data.wireless {
        return;
    }
    state.pending = Some(Pending {
        ap: target.profile.clone(),
        ssid: target.ssid.clone(),
        typed: false,
        saved: true,
        secured: target.secured,
    });
    state.confirm_forget = None;
    state.expanded = None;
    state.error = None;
    state.secret.clear();
    state.commands.command(provider::Command::ConnectSaved(target.clone()));
}

/// Arms the forget confirmation on the first press and deletes the profile on the second.
pub fn forget_press(state: &mut State, saved: &Known) {
    if state.confirm_forget.as_ref() == Some(&saved.profile) {
        state.confirm_forget = None;
        // The forgotten SSID may still own the open field or a visible error; drop both so the
        // row does not come back expanded from the available list.
        let ap = state
            .data
            .networks
            .iter()
            .find(|network| network.ssid == saved.ssid)
            .map(|network| network.ap.clone());
        if ap.as_ref() == state.expanded.as_ref() {
            state.expanded = None;
            state.secret.clear();
        }
        if state
            .error
            .as_ref()
            .is_some_and(|(path, _)| ap.as_ref() == Some(path))
        {
            state.error = None;
        }
        state.commands.command(provider::Command::Forget {
            profile: saved.profile.clone(),
        });
    } else {
        state.confirm_forget = Some(saved.profile.clone());
    }
}

/// The footer's old action: run the external advanced command. The footer now opens the
/// details view, but this stays for a future "Advanced…" link.
#[allow(dead_code)]
pub fn launch(config: &crate::network::config::Config) -> bool {
    let Some(argv) = config.command() else {
        return false;
    };
    let Some((program, args)) = argv.split_first() else {
        return false;
    };
    match std::process::Command::new(program).args(args).spawn() {
        Ok(mut child) => {
            // Reap it on a thread so a long-lived bar does not collect zombies.
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            true
        }
        Err(err) => {
            eprintln!("omn-bar: network settings: {err}");
            false
        }
    }
}

/// The panel's view; the headless `omn-bar-panel` window uses the same one.
pub fn view(state: &State, cx: &mut Cx<State>) -> El {
    let dark = cx.system_dark();
    let t = tok::theme(dark);
    let colors = state.palette.colors(dark);
    let blur = cx.window_backdrop_supported(WindowBackdrop::Blur);
    let card = col()
        .w(PANEL_W)
        .padding(12.0)
        .gap(6.0)
        .on_layout(|state: &mut State, rect| state.card_layout(rect))
        .fill(state.palette.tint(dark, blur))
        .system_material(SystemMaterial::Glass)
        .radius(6.0)
        .border(state.borders.width(), colors.divider);

    match state.view {
        PanelView::Main => main_view(card, state, &colors, &t, cx.is_reduced_motion()),
        PanelView::Details => details_view(card, state, &colors, &t, dark, cx.is_reduced_motion()),
    }
}

fn main_view(
    mut card: El,
    state: &State,
    colors: &palette::Colors,
    t: &tok::Theme,
    reduced_motion: bool,
) -> El {
    card = card.child(header(state, colors, t, reduced_motion));
    if let Some(current) = &state.data.current {
        card = card.child(current_row(current, colors, t, reduced_motion));
    }
    // The settings action belongs with the connected signal, not under every available network.
    card = card.child(footer(colors, t));
    card = card.child(el().w_full().h(1.0).fill(colors.divider));
    card = card.child(list(state, colors, t, reduced_motion));
    card
}

fn details_view(
    mut card: El,
    state: &State,
    colors: &palette::Colors,
    t: &tok::Theme,
    dark: bool,
    reduced_motion: bool,
) -> El {
    card = card.child(details_header(state, colors, t, dark, reduced_motion));
    if let Some(block) = portal_box(state, colors, dark) {
        card = card.child(block);
    }
    card = card.child(details_grid(state, colors));
    card = card.child(el().w_full().h(1.0).fill(colors.divider));
    card = card.child(dns_section(state, colors, t));
    card
}

fn details_header(
    state: &State,
    colors: &palette::Colors,
    t: &tok::Theme,
    dark: bool,
    reduced_motion: bool,
) -> El {
    let (status, status_color) = details_status(state.details, dark);
    let bars = state.data.current.as_ref().map_or(3, |current| current.bars);
    row()
        .w_full()
        .gap(4.0)
        .items_center()
        .child(back_button(colors, t))
        .child(fan(Pose::Wifi(bars), colors, reduced_motion))
        .child(
            col()
                .grow(1.0)
                .gap(1.0)
                .child(
                    text(details_ssid(&state.data))
                        .font(DETAILS_TITLE)
                        .color(colors.heading)
                        .single_line()
                        .truncate(),
                )
                .child(
                    text(status)
                        .font(DETAILS_STATUS)
                        .color(status_color)
                        .single_line()
                        .truncate(),
                ),
        )
        .child(qr_placeholder(colors))
}

fn portal_box(state: &State, colors: &palette::Colors, dark: bool) -> Option<El> {
    if state.details != DetailsState::Portal {
        return None;
    }
    let ink = portal_ink(dark);
    Some(
        col()
            .w_full()
            .gap(6.0)
            .padding(8.0)
            .radius(8.0)
            .fill(ink.alpha(0.08))
            .border(1.0, ink.alpha(0.35))
            .child(
                row()
                    .w_full()
                    .h(28.0)
                    .center()
                    .gap(6.0)
                    .radius(6.0)
                    .fill(ink.alpha(0.12))
                    .hit()
                    .role("button")
                    .label(i18n::t(Msg::WifiOpenPortal))
                    .child(text("↗").font(DETAILS_BUTTON).color(ink))
                    .child(
                        text(i18n::t(Msg::WifiOpenPortal))
                            .font(DETAILS_BUTTON)
                            .color(ink),
                    ),
            )
            .child(
                text(i18n::t(Msg::WifiPortalNote))
                    .font(DETAILS_NOTE)
                    .color(colors.variant)
                    .w_full()
                    .wrap(),
            ),
    )
}

fn details_grid(state: &State, colors: &palette::Colors) -> El {
    let dns = if state.data.dns.servers.is_empty() {
        i18n::t(Msg::WifiAutomatic)
    } else {
        state.data.dns.servers.join(", ")
    };
    col()
        .w_full()
        .gap(4.0)
        .child(detail_pair(
            &i18n::t(Msg::WifiSignal),
            "-52 dBm",
            &i18n::t(Msg::WifiFrequency),
            "5 GHz",
            colors,
        ))
        .child(detail_pair("IP", "192.168.1.34", "Gateway", "192.168.1.1", colors))
        .child(detail_pair("Ping", "12 ms", "", "", colors))
        .child(detail_full(&i18n::t(Msg::WifiDnsInUse), &dns, colors))
}

fn detail_pair(
    left_label: &str,
    left_value: &str,
    right_label: &str,
    right_value: &str,
    colors: &palette::Colors,
) -> El {
    row()
        .w_full()
        .gap(12.0)
        .child(detail_cell(left_label, left_value, colors).grow(1.0))
        .child(detail_cell(right_label, right_value, colors).grow(1.0))
}

fn detail_cell(label: &str, value: &str, colors: &palette::Colors) -> El {
    if label.is_empty() {
        return el();
    }
    row()
        .gap(4.0)
        .items_center()
        .child(text(label).font(DETAILS_LABEL).color(colors.variant))
        .child(el().grow(1.0))
        .child(
            text(value)
                .font(DETAILS_VALUE)
                .color(colors.base)
                .align(Align::End)
                .single_line()
                .truncate(),
        )
}

fn detail_full(label: &str, value: &str, colors: &palette::Colors) -> El {
    row()
        .w_full()
        .items_center()
        .child(text(label).font(DETAILS_LABEL).color(colors.variant))
        .child(el().grow(1.0))
        .child(text(value).font(DETAILS_VALUE).color(colors.base))
}

fn dns_section(state: &State, colors: &palette::Colors, t: &tok::Theme) -> El {
    let choice = dns_choice(state);
    let enabled = state.data.dns.editable && !state.data.dns.pending;
    let mut section = col()
        .w_full()
        .gap(6.0)
        .child(
            text(i18n::t(Msg::WifiDnsServer))
                .font(DETAILS_SECTION)
                .color(colors.variant)
                .single_line()
                .truncate(),
        )
        .child(
            row()
                .w_full()
                .gap(2.0)
                .child(dns_button(
                    DnsChoice::Dhcp,
                    choice,
                    &i18n::t(Msg::WifiDhcp),
                    enabled,
                    colors,
                    t,
                ))
                .child(dns_button(
                    DnsChoice::Cloudflare,
                    choice,
                    "Cloudflare",
                    enabled,
                    colors,
                    t,
                ))
                .child(dns_button(
                    DnsChoice::Google,
                    choice,
                    "Google",
                    enabled,
                    colors,
                    t,
                ))
                .child(dns_button(
                    DnsChoice::Custom,
                    choice,
                    &i18n::t(Msg::WifiCustom),
                    enabled,
                    colors,
                    t,
                )),
        );
    if state.dns_editing {
        section = section.child(dns_editor(state, colors, t));
    }
    if let Some(error) = &state.data.dns.error {
        section = section.child(
            text(error)
                .font(DETAILS_NOTE)
                .color(colors.accent)
                .w_full()
                .wrap(),
        );
    }
    if let Some(notice) = &state.data.dns.notice {
        section = section.child(
            text(notice)
                .font(DETAILS_NOTE)
                .color(colors.variant)
                .w_full()
                .wrap(),
        );
    }
    if !state.data.dns.editable {
        section = section.child(
            text(i18n::t(Msg::WifiNoSavedProfile))
                .font(DETAILS_NOTE)
                .color(colors.variant.alpha(0.7))
                .w_full()
                .wrap(),
        );
    }
    section.child(
        text(i18n::t(Msg::WifiVpnDns))
            .font(DETAILS_NOTE)
            .color(colors.variant.alpha(0.7))
            .w_full()
            .wrap(),
    )
}

fn dns_editor(state: &State, colors: &palette::Colors, t: &tok::Theme) -> El {
    let valid = parse_dns(&state.dns_custom.text).is_some() && !state.data.dns.pending;
    let mut apply = text(i18n::t(Msg::WifiApply))
        .font(DETAILS_DNS)
        .color(if valid { colors.base } else { colors.variant.alpha(0.5) })
        .h(26.0)
        .px(8.0)
        .align_y(Align::Center)
        .radius(4.0)
        .hit()
        .role("button")
        .label(i18n::t(Msg::WifiApply));
    if valid {
        apply = apply
            .on_press(|state: &mut State| apply_dns(state))
            .hover(t.hover);
    } else {
        apply = apply.disabled(true);
    }
    row()
        .w_full()
        .gap(4.0)
        .items_center()
        .child(
            text_input(&state.dns_custom, type_::LABEL)
                .key("network-dns")
                .grow(1.0)
                .h(26.0)
                .px(8.0)
                .radius(4.0)
                .fill(t.control_track)
                .placeholder("1.1.1.1, 1.0.0.1", colors.variant.alpha(0.6))
                .single_line(),
        )
        .child(apply)
}

fn dns_button(
    choice: DnsChoice,
    selected: DnsChoice,
    label: &str,
    enabled: bool,
    colors: &palette::Colors,
    t: &tok::Theme,
) -> El {
    let active = selected == choice;
    let mut button = text(label)
        .font(DETAILS_DNS)
        .color(if active { colors.base } else { colors.variant })
        .h(26.0)
        .align(Align::Center)
        .align_y(Align::Center)
        .grow(1.0)
        .radius(4.0)
        .hit()
        .role("radio")
        .checked(active)
        .label(label);
    if enabled {
        button = button
            .on_press(move |state: &mut State| select_dns(state, choice))
            .hover(t.hover);
    } else {
        button = button.disabled(true);
    }
    if active {
        button = button.fill(t.control_off);
    } else {
        button = button.border(1.0, colors.divider);
    }
    button
}

fn back_button(colors: &palette::Colors, t: &tok::Theme) -> El {
    row()
        .w(20.0)
        .h(22.0)
        .center()
        .radius(6.0)
        .hover(t.hover)
        .hit()
        .role("button")
        .label(i18n::t(Msg::WifiBack))
        .on_press(|state: &mut State| go_back(state))
        .child(
            canvas(
                Shape::new().stroke_with(
                    vec![[7.0, 2.0], [2.0, 7.0], [7.0, 12.0]],
                    false,
                    1.6,
                    LineCap::Round,
                    colors.base,
                ),
            )
            .size(9.0, 14.0),
        )
}

fn qr_placeholder(colors: &palette::Colors) -> El {
    let ink = colors.variant.alpha(0.5);
    let finder = |x: f32, y: f32| {
        vec![
            [x, y],
            [x + 4.0, y],
            [x + 4.0, y + 4.0],
            [x, y + 4.0],
        ]
    };
    let shape = Shape::new()
        .stroke_with(finder(0.5, 0.5), true, 1.0, LineCap::Round, ink)
        .stroke_with(finder(9.5, 0.5), true, 1.0, LineCap::Round, ink)
        .stroke_with(finder(0.5, 9.5), true, 1.0, LineCap::Round, ink)
        .rect([6.5, 6.5, 1.5, 1.5], ink)
        .rect([10.5, 6.5, 1.5, 1.5], ink)
        .rect([6.5, 10.5, 1.5, 1.5], ink)
        .rect([11.5, 11.5, 1.5, 1.5], ink);
    canvas(shape).size(14.0, 14.0)
}

/// The SSID from the current network, or the demo name in a headless scene.
fn details_ssid(data: &PanelData) -> &str {
    data.current
        .as_ref()
        .map_or(DEMO_SSID, |current| current.ssid.as_str())
}

/// The state line and its ink: soft green when connected, muted red at a captive portal.
fn details_status(details: DetailsState, dark: bool) -> (String, Color) {
    match details {
        DetailsState::Connected => (i18n::t(Msg::WifiConnected), connected_ink(dark)),
        DetailsState::Portal => (i18n::t(Msg::WifiSignInRequired), portal_ink(dark)),
    }
}

fn connected_ink(dark: bool) -> Color {
    if dark {
        oklch(0.78, 0.09, 150.0)
    } else {
        oklch(0.50, 0.10, 150.0)
    }
}

fn portal_ink(dark: bool) -> Color {
    if dark {
        oklch(0.72, 0.12, 25.0)
    } else {
        oklch(0.52, 0.15, 25.0)
    }
}

fn header(
    state: &State,
    colors: &palette::Colors,
    t: &tok::Theme,
    reduced_motion: bool,
) -> El {
    let mut header = row()
        .h(28.0)
        .items_center()
        .child(
            text(i18n::t(Msg::WifiTitle))
                .font(HEADING)
                .color(colors.heading),
        );
    if state.data.scanning {
        let hint = text(i18n::t(Msg::WifiScanning))
            .font(type_::LABEL)
            .color(colors.variant)
            .ml(8.0);
        header = header.child(if reduced_motion {
            hint
        } else {
            hint.looping(LoopSpec::opacity(1.3, 0.0, 0.3, 1.0))
        });
    }
    header
        .child(el().grow(1.0))
        .child(switch(state, colors, t))
}

fn switch(state: &State, colors: &palette::Colors, t: &tok::Theme) -> El {
    let on = state.data.wireless;
    let disabled = state.data.unavailable;
    let track = if disabled {
        colors.variant.alpha(0.18)
    } else if on {
        colors.accent
    } else {
        colors.variant.alpha(0.35)
    };
    let knob_x = if on { 18.0 } else { 2.0 };
    let knob = if disabled {
        t.knob.alpha(0.55)
    } else {
        t.knob
    };
    row()
        .w(34.0)
        .h(18.0)
        .radius(9.0)
        .fill(track)
        .hit()
        .role("switch")
        .label(i18n::t(Msg::WifiTitle))
        .on_press(|state: &mut State| {
            if !state.data.unavailable {
                state
                    .commands
                    .command(provider::Command::SetWireless(!state.data.wireless));
            }
        })
        .child(
            el()
                .w(14.0)
                .h(14.0)
                .radius(7.0)
                .fill(knob)
                .absolute(knob_x, 2.0),
        )
}

fn current_row(
    current: &Current,
    colors: &palette::Colors,
    t: &tok::Theme,
    reduced_motion: bool,
) -> El {
    let active = current.active.clone();
    let device = current.device.clone();
    row()
        .h(30.0)
        .px(4.0)
        .gap(8.0)
        .items_center()
        .child(fan(
            Pose::Wifi(current.bars),
            colors,
            reduced_motion,
        ))
        .child(
            text(current.ssid.clone())
                .font(type_::LABEL)
                .color(colors.base)
                .grow(1.0)
                .single_line()
                .truncate(),
        )
        .child(check(colors))
        .child(
            row()
                .h(22.0)
                .px(6.0)
                .items_center()
                .radius(6.0)
                .hover(t.hover)
                .hit()
                .role("button")
                .label(i18n::t(Msg::WifiDisconnect))
                .on_press(move |state: &mut State| {
                    state.commands.command(provider::Command::Disconnect {
                        active: active.clone(),
                        device: device.clone(),
                    });
                })
                .child(
                    text(i18n::t(Msg::WifiDisconnect))
                        .font(type_::LABEL)
                        .color(colors.variant),
                ),
        )
}

/// The two list sections; a saved profile pairs with its AP when one is in range.
pub struct Sections<'a> {
    pub known: Vec<(&'a Known, Option<&'a Network>)>,
    pub available: Vec<&'a Network>,
}

/// Splits the panel data into saved profiles and the rest of the scan.
pub fn sections(data: &PanelData) -> Sections<'_> {
    let current = data
        .current
        .as_ref()
        .map(|current| current.ssid.as_str());
    let known_ssids: Vec<&str> = data
        .known
        .iter()
        .map(|saved| saved.ssid.as_str())
        .collect();
    let mut seen = std::collections::HashSet::new();
    let mut known: Vec<(&Known, Option<&Network>)> = data
        .known
        .iter()
        .filter(|saved| !saved.ssid.is_empty())
        .filter(|saved| seen.insert(saved.ssid.as_str()))
        .filter(|saved| current != Some(saved.ssid.as_str()))
        .map(|saved| {
            let network = data
                .networks
                .iter()
                .find(|network| network.ssid == saved.ssid);
            (saved, network)
        })
        .collect();
    known.sort_by(|(a_saved, a_net), (b_saved, b_net)| {
        b_net
            .is_some()
            .cmp(&a_net.is_some())
            .then_with(|| match (a_net, b_net) {
                (Some(a), Some(b)) => b.bars.cmp(&a.bars).then(b.strength.cmp(&a.strength)),
                _ => std::cmp::Ordering::Equal,
            })
            .then_with(|| {
                a_saved
                    .ssid
                    .to_lowercase()
                    .cmp(&b_saved.ssid.to_lowercase())
            })
    });
    let mut available: Vec<&Network> = data
        .networks
        .iter()
        .filter(|network| {
            current != Some(network.ssid.as_str())
                && !known_ssids.contains(&network.ssid.as_str())
        })
        .collect();
    available.sort_by(|a, b| {
        b.bars
            .cmp(&a.bars)
            .then(b.strength.cmp(&a.strength))
            .then_with(|| a.ssid.to_lowercase().cmp(&b.ssid.to_lowercase()))
    });
    Sections { known, available }
}

fn list(
    state: &State,
    colors: &palette::Colors,
    t: &tok::Theme,
    reduced_motion: bool,
) -> El {
    let mut list = col()
        .key("network-list")
        .w_full()
        .gap(1.0)
        // Only the signal list scrolls: the header, the current row and the footer stay put.
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .focus_group();
    let sections = sections(&state.data);
    // Wi-Fi off or NetworkManager gone: the saved rows would not activate, so say why instead
    // of offering them.
    let notice = if state.data.unavailable {
        Some(i18n::t(Msg::NetworkUnavailable))
    } else if !state.data.wireless {
        Some(i18n::t(Msg::NetworkWifiOff))
    } else {
        None
    };
    if let Some(notice) = notice {
        return list.child(
            text(notice)
                .font(type_::LABEL)
                .color(colors.variant)
                .padding(8.0),
        );
    }
    if !sections.known.is_empty() {
        list = list.child(section_title(&i18n::t(Msg::WifiKnownNetworks), colors));
        for (saved, network) in &sections.known {
            list = list.child(match network {
                Some(network) => {
                    network_row(state, network, colors, t, reduced_motion, Some(saved))
                }
                None => saved_row(state, saved, colors, t, reduced_motion),
            });
        }
    }
    if !sections.available.is_empty() {
        list = list.child(section_title(&i18n::t(Msg::WifiAvailableNetworks), colors));
        for network in &sections.available {
            list = list.child(network_row(state, network, colors, t, reduced_motion, None));
        }
    }
    if sections.known.is_empty() && sections.available.is_empty() {
        list = list.child(
            text(i18n::t(Msg::WifiNoNetworks))
                .font(type_::LABEL)
                .color(colors.variant)
                .padding(8.0),
        );
    }
    list
}

fn section_title(label: &str, colors: &palette::Colors) -> El {
    text(label)
        .font(SECTION)
        .color(colors.variant)
        .px(6.0)
        .pt(4.0)
        .pb(2.0)
        .single_line()
        .truncate()
}

fn saved_row(
    state: &State,
    saved: &Known,
    colors: &palette::Colors,
    t: &tok::Theme,
    reduced_motion: bool,
) -> El {
    let connecting = state
        .data
        .attempt
        .as_ref()
        .is_some_and(|attempt| attempt.ssid.as_deref() == Some(saved.ssid.as_str()))
        || state
            .pending
            .as_ref()
            .is_some_and(|pending| pending.ssid == saved.ssid);
    let error = state
        .error
        .as_ref()
        .filter(|(profile, _)| profile == &saved.profile)
        .map(|(_, message)| message.clone());
    let target = saved.clone();

    let row = row()
        .key(format!("saved-{}", saved.profile.as_str()))
        .h(24.0)
        .px(6.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .hover(t.hover)
        .hit()
        .role("button")
        .label(i18n::t(Msg::WifiConnectTo {
            ssid: saved.ssid.clone(),
        }))
        .on_press(move |state: &mut State| begin_connect_saved(state, &target))
        .child(if connecting {
            fan(Pose::Connecting, colors, reduced_motion)
        } else {
            el().w(16.0).h(13.0)
        })
        .child(
            text(saved.ssid.clone())
                .font(type_::LABEL)
                .color(colors.variant)
                .grow(1.0)
                .single_line()
                .truncate(),
        )
        .child(if saved.secured {
            lock(colors)
        } else {
            el().w(9.0)
        })
        .child(forget_button(state, saved, colors, t));

    let mut wrapper = col().w_full().child(row);
    if let Some(message) = error {
        wrapper = wrapper.child(
            text(message)
                .font(type_::LABEL)
                .color(colors.accent)
                .px(12.0)
                .pt(4.0)
                .pb(4.0)
                .single_line()
                .truncate(),
        );
    }
    wrapper
}

fn forget_button(
    state: &State,
    saved: &Known,
    colors: &palette::Colors,
    t: &tok::Theme,
) -> El {
    let confirming = state.confirm_forget.as_ref() == Some(&saved.profile);
    let target = saved.clone();
    text(if confirming {
        i18n::t(Msg::WifiForgetConfirm)
    } else {
        i18n::t(Msg::WifiForget)
    })
        .font(ACTION)
        .color(if confirming {
            colors.accent
        } else {
            colors.variant
        })
        .h(24.0)
        .align_y(Align::Center)
        .px(6.0)
        .radius(6.0)
        .hover(t.hover)
        .hit()
        .role("button")
        .label(i18n::t(Msg::WifiForgetSsid {
            ssid: saved.ssid.clone(),
        }))
        .on_press(move |state: &mut State| forget_press(state, &target))
}

fn network_row(
    state: &State,
    network: &Network,
    colors: &palette::Colors,
    t: &tok::Theme,
    reduced_motion: bool,
    forget: Option<&Known>,
) -> El {
    let expanded = state.expanded.as_ref() == Some(&network.ap);
    let error = state
        .error
        .as_ref()
        .filter(|(ap, _)| ap == &network.ap)
        .map(|(_, message)| message.clone());
    let connecting = state
        .data
        .attempt
        .as_ref()
        .is_some_and(|attempt| attempt.ssid.as_deref() == Some(network.ssid.as_str()))
        || state
            .pending
            .as_ref()
            .is_some_and(|pending| pending.ssid == network.ssid);
    let target = network.clone();
    let secured = network.secured;

    let row = row()
        .key(format!("network-{}", network.ap.as_str()))
        .h(24.0)
        .px(6.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .hover(t.hover)
        .hit()
        .role("button")
        .label(network.ssid.clone())
        .on_press(move |state: &mut State| match row_action(&target, &state.data.current) {
            RowAction::Expand => toggle_expanded(state, &target.ap),
            RowAction::Connect { .. } => begin_connect(state, &target, None),
            RowAction::Current | RowAction::Ignore => {}
        })
        .child(if connecting {
            fan(Pose::Connecting, colors, reduced_motion)
        } else {
            fan(Pose::Wifi(network.bars), colors, reduced_motion)
        })
        .child(
            text(network.ssid.clone())
                .font(type_::LABEL)
                .color(colors.base)
                .grow(1.0)
                .single_line()
                .truncate(),
        )
        .child(if secured {
            lock(colors)
        } else {
            el().w(9.0)
        });
    let row = match forget {
        Some(saved) => row.child(forget_button(state, saved, colors, t)),
        None => row,
    };

    let mut wrapper = col().w_full().child(row);
    if expanded {
        wrapper = wrapper.child(secret_editor(state, network, colors, t));
    }
    if let Some(message) = error {
        wrapper = wrapper.child(
            text(message)
                .font(type_::LABEL)
                .color(colors.accent)
                .px(12.0)
                .pt(4.0)
                .pb(4.0)
                .single_line()
                .truncate(),
        );
    }
    wrapper
}

fn secret_editor(
    state: &State,
    network: &Network,
    colors: &palette::Colors,
    t: &tok::Theme,
) -> El {
    let target = network.clone();
    let enabled = state.secret.text.chars().count() >= 8;
    let submit = target.clone();
    let mut button = text(i18n::t(Msg::WifiConnect))
        .font(type_::LABEL)
        .color(if enabled { colors.base } else { colors.variant.alpha(0.5) })
        .h(24.0)
        .align_y(Align::Center)
        .px(8.0)
        .radius(6.0)
        .hit()
        .role("button")
        .label(i18n::t(Msg::WifiConnect))
        .on_press(move |state: &mut State| {
            if state.secret.text.chars().count() >= 8 {
                let secret = state.secret.text.clone();
                state.secret.clear();
                begin_connect(state, &target, Some(secret));
            }
        });
    if enabled {
        button = button.default_button().hover(t.hover);
    }

    row()
        .px(6.0)
        .pb(6.0)
        .offset(0.0, -4.0)
        .gap(6.0)
        .items_center()
        .child(
            text_input(&state.secret, type_::LABEL)
                .key("network-secret")
                .grow(1.0)
                .h(28.0)
                .px(8.0)
                .radius(7.0)
                .fill(t.control_track)
                .placeholder(i18n::t(Msg::WifiPassword), colors.variant.alpha(0.6))
                .single_line()
                .secure()
                .autofocus()
                .align_y(Align::Center)
                .on_edit(|state: &mut State| &mut state.secret)
                .on_submit(move |state: &mut State, _tx: &mut Tx| {
                    if state.secret.text.chars().count() >= 8 {
                        let secret = state.secret.text.clone();
                        state.secret.clear();
                        begin_connect(state, &submit, Some(secret));
                    }
                }),
        )
        .child(button)
}

fn footer(colors: &palette::Colors, t: &tok::Theme) -> El {
    row()
        .w_full()
        .h(28.0)
        .center()
        .radius(8.0)
        .hover(t.hover)
        .hit()
        .role("button")
        .label(i18n::t(Msg::WifiSettings))
        .on_press(|state: &mut State| open_details(state))
        .child(
            text(i18n::t(Msg::WifiSettings))
                .font(type_::LABEL)
                .color(colors.variant),
        )
}

pub fn check(colors: &palette::Colors) -> El {
    canvas(
        Shape::new().stroke_with(CHECK.to_vec(), false, 1.6, LineCap::Round, colors.accent),
    )
    .size(8.0, 8.0)
}

fn lock(colors: &palette::Colors) -> El {
    el()
        .size(9.0, 10.0)
        .child(
            canvas(
                Shape::new().stroke_with(
                    arc_points([4.5, 4.5], 2.5, -180.0, 180.0, 8),
                    false,
                    1.2,
                    LineCap::Round,
                    colors.variant,
                ),
            )
            .size(9.0, 10.0),
        )
        .child(
            el()
                .w(7.0)
                .h(5.0)
                .radius(1.2)
                .fill(colors.variant)
                .absolute(1.0, 4.5),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::config;
    use rune::Mods;

    fn state() -> State {
        State::for_display(
            palette::Palette::default(),
            config::Config::default(),
            provider::Commands::test_sender(),
            provider::Interest::default(),
            None,
            settings::Borders::detached(true),
        )
    }

    fn dns_info(automatic: bool, servers: &[&str]) -> crate::network::DnsInfo {
        crate::network::DnsInfo {
            servers: servers.iter().map(|server| (*server).to_owned()).collect(),
            automatic,
            editable: true,
            ..crate::network::DnsInfo::default()
        }
    }

    fn sent_dns(
        rx: &std::sync::mpsc::Receiver<provider::Message>,
    ) -> Option<Option<Vec<String>>> {
        match rx.try_recv() {
            Ok(provider::Message::Command(provider::Command::SetDns { servers })) => Some(servers),
            _ => None,
        }
    }

    fn row(ssid: &str, secured: bool, profile: Option<&str>) -> Network {
        Network {
            ssid: ssid.to_owned(),
            ap: Path::try_from(
                format!("/org/freedesktop/NetworkManager/AccessPoint/{}", ssid.len()).as_str(),
            )
            .unwrap(),
            strength: 80,
            bars: 3,
            mhz: 5180,
            secured,
            profile: profile.map(|p| Path::try_from(p).unwrap()),
        }
    }

    fn saved(ssid: &str, path: &str, secured: bool) -> Known {
        Known {
            ssid: ssid.to_owned(),
            profile: Path::try_from(path).unwrap(),
            secured,
        }
    }

    #[test]
    fn sections_put_known_profiles_first_and_never_duplicate_a_network() {
        let current = row("Current", true, Some("/org/freedesktop/NetworkManager/Settings/1"));
        let in_range = row("Casa", true, Some("/org/freedesktop/NetworkManager/Settings/2"));
        let weak = Network {
            strength: 30,
            ..row("Cafe", false, None)
        };
        let strong = row("Plaza", false, None);
        let data = PanelData {
            networks: vec![current.clone(), in_range.clone(), weak, strong],
            known: vec![
                saved("Current", "/org/freedesktop/NetworkManager/Settings/1", true),
                saved("Oficina", "/org/freedesktop/NetworkManager/Settings/3", true),
                saved("Casa", "/org/freedesktop/NetworkManager/Settings/2", true),
            ],
            current: Some(Current {
                ssid: "Current".to_owned(),
                mhz: 5180,
                bars: 3,
                secured: true,
                active: Path::try_from("/org/freedesktop/NetworkManager/ActiveConnection/1")
                    .unwrap(),
                device: Path::try_from("/org/freedesktop/NetworkManager/Devices/1").unwrap(),
            }),
            ..PanelData::default()
        };
        let sections = sections(&data);
        let known: Vec<&str> = sections
            .known
            .iter()
            .map(|(saved, _)| saved.ssid.as_str())
            .collect();
        assert_eq!(
            known,
            ["Casa", "Oficina"],
            "in range first, out of range by name, current out"
        );
        let available: Vec<&str> = sections
            .available
            .iter()
            .map(|network| network.ssid.as_str())
            .collect();
        assert_eq!(
            available,
            ["Plaza", "Cafe"],
            "by signal, current and known removed"
        );
        assert_eq!(
            sections.known[0].1.map(|network| network.ssid.as_str()),
            Some("Casa")
        );
        assert!(sections.known[1].1.is_none());
    }

    #[test]
    fn forgetting_a_profile_needs_a_second_press() {
        let (commands, rx) = provider::channel();
        let mut state = state();
        state.commands = commands;
        let target = saved("Oficina", "/org/freedesktop/NetworkManager/Settings/3", true);
        forget_press(&mut state, &target);
        assert_eq!(state.confirm_forget, Some(target.profile.clone()));
        assert!(
            rx.try_recv().is_err(),
            "the first press only arms the confirmation"
        );
        forget_press(&mut state, &target);
        assert_eq!(state.confirm_forget, None);
        match rx.try_recv() {
            Ok(provider::Message::Command(provider::Command::Forget { profile })) => {
                assert_eq!(profile, target.profile);
            }
            _ => panic!("expected a Forget command"),
        }
    }

    #[test]
    fn a_forgotten_profile_clears_the_confirmation() {
        let mut state = state();
        let target = saved("Oficina", "/org/freedesktop/NetworkManager/Settings/3", true);
        state.confirm_forget = Some(target.profile.clone());
        state.apply(PanelData::default());
        assert_eq!(state.confirm_forget, None);
    }

    #[test]
    fn data_updates_keep_the_typed_secret_for_the_same_row() {
        let mut state = state();
        let target = row("Home", true, None);
        state.expanded = Some(target.ap.clone());
        state.secret.insert("hunter2!");
        state.apply(PanelData {
            networks: vec![target.clone()],
            ..PanelData::default()
        });
        assert_eq!(state.expanded, Some(target.ap.clone()));
        assert_eq!(state.secret.text, "hunter2!");
    }

    #[test]
    fn a_vanished_row_collapses_and_wipes_the_secret() {
        let mut state = state();
        let target = row("Home", true, None);
        state.expanded = Some(target.ap.clone());
        state.secret.insert("hunter2!");
        state.apply(PanelData::default());
        assert_eq!(state.expanded, None);
        assert!(state.secret.text.is_empty());
    }

    #[test]
    fn a_failed_typed_attempt_reopens_the_password_field() {
        let mut state = state();
        let target = row("Home", true, None);
        state.pending = Some(Pending {
            ap: target.ap.clone(),
            ssid: target.ssid.clone(),
            typed: true,
            saved: false,
            secured: true,
        });
        state.apply(PanelData {
            networks: vec![target.clone()],
            outcome: Some(Outcome {
                seq: 1,
                ssid: "Home".to_owned(),
                ok: false,
                no_secrets: false,
                typed: true,
            }),
            ..PanelData::default()
        });
        assert_eq!(state.expanded, Some(target.ap));
        assert_eq!(
            state.error.as_ref().map(|(_, why)| why.as_str()),
            Some("Couldn't connect; check the password")
        );
        assert!(state.secret.text.is_empty());
        assert!(state.pending.is_none());
    }

    #[test]
    fn a_successful_attempt_clears_the_pending_state_and_secret() {
        let mut state = state();
        let target = row("Home", true, None);
        state.pending = Some(Pending {
            ap: target.ap.clone(),
            ssid: target.ssid.clone(),
            typed: true,
            saved: false,
            secured: true,
        });
        state.expanded = Some(target.ap.clone());
        state.secret.insert("hunter2!");
        state.apply(PanelData {
            networks: vec![target.clone()],
            outcome: Some(Outcome {
                seq: 1,
                ssid: "Home".to_owned(),
                ok: true,
                no_secrets: false,
                typed: true,
            }),
            ..PanelData::default()
        });
        assert!(state.pending.is_none());
        assert_eq!(state.expanded, None);
        assert!(state.secret.text.is_empty());
    }

    #[test]
    fn an_old_outcome_is_ignored() {
        let mut state = state();
        state.last_outcome = 4;
        state.pending = Some(Pending {
            ap: row("Home", false, None).ap,
            ssid: "Home".to_owned(),
            typed: false,
            saved: false,
            secured: false,
        });
        state.apply(PanelData {
            outcome: Some(Outcome {
                seq: 3,
                ssid: "Home".to_owned(),
                ok: false,
                no_secrets: false,
                typed: false,
            }),
            ..PanelData::default()
        });
        assert!(state.pending.is_some());
    }

    #[test]
    fn toggling_twice_closes_the_panel() {
        let mut state = state();
        state.trigger = [120.0, 0.0, 20.0, 33.0];
        assert!(state.toggle(1280.0));
        assert!(state.open);
        assert!(!state.toggle(1280.0));
        assert!(!state.open);
    }

    #[test]
    fn escape_collapses_before_it_closes() {
        let mut state = state();
        state.open = true;
        state.expanded = Some(
            Path::try_from("/org/freedesktop/NetworkManager/AccessPoint/1").unwrap(),
        );
        assert!(escape(&mut state));
        assert!(state.expanded.is_none());
        assert!(state.open);
        assert!(escape(&mut state));
        assert!(!state.open);
    }

    #[test]
    fn a_saved_or_open_network_connects_without_a_field() {
        let open = row("Cafe", false, None);
        assert_eq!(
            row_action(&open, &None),
            RowAction::Connect { secret: false }
        );
        let saved = row("Home", true, Some("/org/freedesktop/NetworkManager/Settings/1"));
        assert_eq!(
            row_action(&saved, &None),
            RowAction::Connect { secret: false }
        );
    }

    #[test]
    fn a_new_secured_network_expands_the_field() {
        let secured = row("Hotel", true, None);
        assert_eq!(row_action(&secured, &None), RowAction::Expand);
    }

    #[test]
    fn pressing_the_expanded_row_again_folds_its_field() {
        let mut state = state();
        let target = row("Hotel", true, None);
        toggle_expanded(&mut state, &target.ap);
        assert_eq!(state.expanded, Some(target.ap.clone()));
        state.secret.insert("hunter2!");
        toggle_expanded(&mut state, &target.ap);
        assert_eq!(state.expanded, None);
        assert!(state.secret.text.is_empty());
    }

    #[test]
    fn pressing_another_row_moves_the_field_to_it() {
        let mut state = state();
        let first = row("Hotel", true, None);
        let second = row("Cafe", true, None);
        toggle_expanded(&mut state, &first.ap);
        toggle_expanded(&mut state, &second.ap);
        assert_eq!(state.expanded, Some(second.ap));
    }

    #[test]
    fn the_current_network_is_not_reconnected() {
        let target = row("Home", true, None);
        let current = Current {
            ssid: "Home".to_owned(),
            mhz: 5180,
            bars: 3,
            secured: true,
            active: Path::try_from("/org/freedesktop/NetworkManager/ActiveConnection/1")
                .unwrap(),
            device: Path::try_from("/org/freedesktop/NetworkManager/Devices/2").unwrap(),
        };
        assert_eq!(row_action(&target, &Some(current)), RowAction::Current);
    }

    #[test]
    fn placement_sits_six_points_inside_the_right_edge() {
        let trigger = [900.0, 0.0, 24.0, 33.0];
        assert_eq!(
            placement(trigger, 1280.0),
            OverlayPlacement::Rect {
                x: 1004.0,
                y: 39.0,
                width: PANEL_W,
                height: MIN_H
            }
        );
        assert_eq!(
            placement([10.0, 0.0, 20.0, 33.0], 200.0),
            OverlayPlacement::Rect {
                x: 6.0,
                y: 39.0,
                width: PANEL_W,
                height: MIN_H
            }
        );
    }

    #[test]
    fn outside_area_leaves_the_trigger_and_card_clickable() {
        let area = outside_area(
            (100.0, 39.0),
            [0.0, 0.0, 320.0, 240.0],
            &[[120.0, 0.0, 20.0, 33.0]],
        );
        assert_eq!(area.holes.len(), 2);
        assert_eq!(area.holes[0], [120.0, 0.0, 20.0, 33.0]);
        assert_eq!(area.holes[1], [100.0, 39.0, 320.0, 240.0]);
    }

    #[test]
    fn the_hole_keeps_a_pass_through_icon_clickable() {
        let mut state = state();
        state.trigger = [900.0, 0.0, 24.0, 26.0];
        state.pass_through = vec![[1250.0, 0.0, 26.0, 24.0]];
        state.open = true;
        let holes = state.panel_hole().holes;
        assert_eq!(holes.len(), 3, "trigger, sibling icon, then card");
        assert_eq!(holes[0], [900.0, 0.0, 24.0, 26.0]);
        assert_eq!(holes[1], [1250.0, 0.0, 26.0, 24.0]);
        assert_eq!(holes[2], [0.0, 0.0, PANEL_W, MAX_H]);
    }

    #[test]
    fn reopening_keeps_the_last_measured_card_hole() {
        let mut state = state();
        state.origin = (1041.3, 35.0);
        state.card = [0.0, 0.0, PANEL_W, MAX_H];

        // A layout while open records the real card height.
        state.open = true;
        state.card_layout([0.0, 0.0, PANEL_W, 360.0]);
        assert_eq!(state.card, [0.0, 0.0, PANEL_W, 360.0]);
        assert_eq!(
            state.panel_hole().holes[1],
            [1041.3, 35.0, PANEL_W, 360.0],
            "the hole follows the laid-out card, not the minimum"
        );

        // Reopening starts from the measured height instead of falling back to `MIN_H`.
        state.open = false;
        state.trigger = [1292.2, 3.0, 24.0, 26.0];
        state.toggle(1366.0);
        let hole = state.panel_hole().holes[1];
        assert!((hole[0] - 1090.0).abs() < 0.01);
        assert_eq!(hole[1], 35.0);
        assert_eq!(hole[2], PANEL_W);
        assert_eq!(
            hole[3], 360.0,
            "a reopen keeps the measured card so the lower half stays clickable"
        );
    }

    #[test]
    fn forgetting_a_row_drops_its_open_field_and_error() {
        let mut state = state();
        let network = row("Casa", true, Some("/org/freedesktop/NetworkManager/Settings/2"));
        state.data = PanelData {
            networks: vec![network.clone()],
            ..PanelData::default()
        };
        state.expanded = Some(network.ap.clone());
        state.secret.insert("hunter2!");
        state.error = Some((
            network.ap.clone(),
            "Couldn't connect; check the password".to_owned(),
        ));
        let known = saved("Casa", "/org/freedesktop/NetworkManager/Settings/2", true);
        state.confirm_forget = Some(known.profile.clone());

        forget_press(&mut state, &known);

        assert!(state.expanded.is_none(), "the field closes with the profile");
        assert!(state.secret.text.is_empty());
        assert!(state.error.is_none(), "the error goes with the profile");
    }

    #[test]
    fn a_failed_saved_secured_row_reopens_the_field_without_typing() {
        let mut state = state();
        let target = row("Casa", true, Some("/org/freedesktop/NetworkManager/Settings/2"));
        state.pending = Some(Pending {
            ap: target.ap.clone(),
            ssid: target.ssid.clone(),
            typed: false,
            saved: false,
            secured: true,
        });
        state.apply(PanelData {
            networks: vec![target.clone()],
            outcome: Some(Outcome {
                seq: 1,
                ssid: "Casa".to_owned(),
                ok: false,
                no_secrets: false,
                typed: false,
            }),
            ..PanelData::default()
        });
        assert_eq!(state.expanded, Some(target.ap), "the saved key may have changed");
        assert_eq!(
            state.error.as_ref().map(|(_, why)| why.as_str()),
            Some("Couldn't connect; check the password")
        );
    }

    #[test]
    fn an_open_row_failure_does_not_ask_for_a_password() {
        let mut state = state();
        let target = row("Cafe", false, None);
        state.pending = Some(Pending {
            ap: target.ap.clone(),
            ssid: target.ssid.clone(),
            typed: false,
            saved: false,
            secured: false,
        });
        state.apply(PanelData {
            networks: vec![target.clone()],
            outcome: Some(Outcome {
                seq: 1,
                ssid: "Cafe".to_owned(),
                ok: false,
                no_secrets: false,
                typed: false,
            }),
            ..PanelData::default()
        });
        assert!(state.expanded.is_none());
        assert_eq!(
            state.error.as_ref().map(|(_, why)| why.as_str()),
            Some("Couldn't connect")
        );
    }

    #[test]
    fn an_out_of_range_failure_keeps_its_error_under_the_profile() {
        let mut state = state();
        let profile = "/org/freedesktop/NetworkManager/Settings/2";
        let target = saved("Oficina", profile, true);
        begin_connect_saved(&mut state, &target);
        state.apply(PanelData {
            known: vec![target.clone()],
            outcome: Some(Outcome {
                seq: 1,
                ssid: "Oficina".to_owned(),
                ok: false,
                no_secrets: false,
                typed: false,
            }),
            ..PanelData::default()
        });
        assert!(state.expanded.is_none(), "there is no AP to type into");
        assert_eq!(
            state.error.as_ref().map(|(path, _)| path.as_str()),
            Some(profile),
            "the error stays with the saved row"
        );
    }

    #[test]
    fn a_profile_error_disappears_when_the_profile_does() {
        let mut state = state();
        let profile = Path::try_from("/org/freedesktop/NetworkManager/Settings/2").unwrap();
        state.error = Some((profile, "Couldn't connect".to_owned()));
        state.apply(PanelData::default());
        assert!(
            state.error.is_none(),
            "an error must not outlive the row it belongs to"
        );
    }

    #[test]
    fn a_row_that_becomes_current_loses_its_forget_confirmation() {
        let mut state = state();
        let target = saved("Casa", "/org/freedesktop/NetworkManager/Settings/2", true);
        state.confirm_forget = Some(target.profile.clone());
        state.apply(PanelData {
            known: vec![target],
            current: Some(Current {
                ssid: "Casa".to_owned(),
                mhz: 5180,
                bars: 3,
                secured: true,
                active: Path::try_from("/org/freedesktop/NetworkManager/ActiveConnection/1")
                    .unwrap(),
                device: Path::try_from("/org/freedesktop/NetworkManager/Devices/1").unwrap(),
            }),
            ..PanelData::default()
        });
        assert!(state.confirm_forget.is_none());
    }

    #[test]
    fn sections_drop_empty_and_duplicate_known_ssids() {
        let data = PanelData {
            known: vec![
                saved("", "/org/freedesktop/NetworkManager/Settings/1", false),
                saved("Casa", "/org/freedesktop/NetworkManager/Settings/2", true),
                saved("Casa", "/org/freedesktop/NetworkManager/Settings/3", true),
            ],
            ..PanelData::default()
        };
        let sections = sections(&data);
        assert_eq!(sections.known.len(), 1);
        assert_eq!(sections.known[0].0.ssid, "Casa");
    }

    #[test]
    fn known_rows_sort_in_range_by_signal_then_out_of_range_by_name() {
        let weak = Network {
            strength: 20,
            bars: 1,
            ..row("Debil", true, Some("/org/freedesktop/NetworkManager/Settings/2"))
        };
        let strong = Network {
            strength: 90,
            bars: 4,
            ..row("Fuerte", true, Some("/org/freedesktop/NetworkManager/Settings/3"))
        };
        let data = PanelData {
            networks: vec![weak, strong],
            known: vec![
                saved("Zulu", "/org/freedesktop/NetworkManager/Settings/4", true),
                saved("Debil", "/org/freedesktop/NetworkManager/Settings/2", true),
                saved("Alfa", "/org/freedesktop/NetworkManager/Settings/5", true),
                saved("Fuerte", "/org/freedesktop/NetworkManager/Settings/3", true),
            ],
            ..PanelData::default()
        };
        let known: Vec<&str> = sections(&data)
            .known
            .iter()
            .map(|(saved, _)| saved.ssid.as_str())
            .collect();
        assert_eq!(
            known,
            ["Fuerte", "Debil", "Alfa", "Zulu"],
            "in range by signal, then out of range by name"
        );
    }

    #[test]
    fn a_section_with_no_rows_is_empty() {
        let data = PanelData {
            networks: vec![row("Cafe", false, None)],
            ..PanelData::default()
        };
        let split = sections(&data);
        assert!(split.known.is_empty(), "no saved profile means no title");
        assert_eq!(split.available.len(), 1);

        let no_data = PanelData::default();
        let empty = sections(&no_data);
        assert!(empty.known.is_empty() && empty.available.is_empty());
    }

    #[test]
    fn the_first_open_starts_with_a_maximum_size_hole() {
        let mut state = state();
        state.trigger = [1292.2, 3.0, 24.0, 26.0];
        state.toggle(1366.0);
        let hole = state.panel_hole().holes[1];
        assert_eq!(
            hole[3], MAX_H,
            "over-covering is safer until the card reports its height"
        );
    }

    #[test]
    fn a_reopened_hole_is_clamped_to_the_display_cap() {
        let mut state = state();
        state.max_height = 300.0;
        state.card = [0.0, 0.0, PANEL_W, 900.0];
        state.toggle(1366.0);
        assert_eq!(
            state.card[3], 300.0,
            "a taller card remembered from another layout must not over-cover past the cap"
        );
    }

    #[test]
    fn a_press_while_an_attempt_is_pending_is_ignored() {
        let (commands, rx) = provider::channel();
        let mut state = state();
        state.commands = commands;
        let first = row("Casa", true, None);
        let second = row("Cafe", false, None);
        begin_connect(&mut state, &first, None);
        assert!(rx.try_recv().is_ok(), "the first press starts an attempt");
        begin_connect(&mut state, &second, None);
        assert_eq!(
            state.pending.as_ref().map(|pending| pending.ssid.as_str()),
            Some("Casa")
        );
        assert!(
            rx.try_recv().is_err(),
            "a second command must not be sent while one is in flight"
        );
    }

    #[test]
    fn a_press_does_nothing_while_wireless_is_off() {
        let (commands, rx) = provider::channel();
        let mut state = state();
        state.commands = commands;
        state.data.wireless = false;
        let target = row("Casa", true, None);
        begin_connect(&mut state, &target, Some("password1".to_owned()));
        assert!(state.pending.is_none(), "no attempt starts with the radio off");
        assert!(rx.try_recv().is_err(), "no command goes out with the radio off");
    }

    #[test]
    fn a_saved_press_does_nothing_while_wireless_is_off() {
        let (commands, rx) = provider::channel();
        let mut state = state();
        state.commands = commands;
        state.data.wireless = false;
        let target = saved("Casa", "/org/freedesktop/NetworkManager/Settings/2", true);
        begin_connect_saved(&mut state, &target);
        assert!(state.pending.is_none(), "no attempt starts with the radio off");
        assert!(rx.try_recv().is_err(), "no command goes out with the radio off");
    }

    #[test]
    fn a_new_press_disarms_the_forget_confirmation() {
        let mut state = state();
        let target = saved("Casa", "/org/freedesktop/NetworkManager/Settings/2", true);
        state.confirm_forget = Some(target.profile.clone());
        begin_connect_saved(&mut state, &target);
        assert!(
            state.confirm_forget.is_none(),
            "starting a connection cancels an armed Forget"
        );
    }

    #[test]
    fn reopening_disarms_the_forget_confirmation() {
        let mut state = state();
        state.confirm_forget = Some(
            Path::try_from("/org/freedesktop/NetworkManager/Settings/2").unwrap(),
        );
        state.toggle(1366.0);
        assert!(
            state.confirm_forget.is_none(),
            "the question must not survive a close/open"
        );
    }

    #[test]
    fn the_panel_opens_on_the_main_view() {
        let mut state = state();
        open_details(&mut state);
        assert_eq!(state.view, PanelView::Details);
        state.open = false;
        assert!(state.toggle(1366.0));
        assert_eq!(state.view, PanelView::Main);
    }

    #[test]
    fn the_back_arrow_returns_to_the_main_view() {
        let mut state = state();
        state.open = true;
        open_details(&mut state);
        go_back(&mut state);
        assert_eq!(state.view, PanelView::Main);
        assert!(state.open, "going back does not close the panel");
    }

    #[test]
    fn escape_returns_from_details_instead_of_closing() {
        let mut state = state();
        state.open = true;
        open_details(&mut state);
        assert!(escape(&mut state));
        assert_eq!(state.view, PanelView::Main);
        assert!(state.open, "Escape only goes back from details");
    }

    #[test]
    fn opening_details_sends_no_provider_command() {
        let (commands, rx) = provider::channel();
        let mut state = state();
        state.commands = commands;
        open_details(&mut state);
        go_back(&mut state);
        assert!(rx.try_recv().is_err(), "phase 1 only changes the view");
    }

    #[test]
    fn closing_from_details_clears_the_view() {
        let mut state = state();
        state.open = true;
        open_details(&mut state);
        // Without an overlay handle `shut` still clears the state and returns `false`.
        shut(&mut state);
        assert_eq!(state.view, PanelView::Main);
        assert!(!state.open, "the next open must start on the main view");
    }

    #[test]
    fn details_use_the_current_ssid_or_the_demo_name() {
        let mut data = PanelData::default();
        assert_eq!(details_ssid(&data), DEMO_SSID);
        data.current = Some(Current {
            ssid: "Casa".to_owned(),
            mhz: 5180,
            bars: 3,
            secured: true,
            active: Path::try_from("/org/freedesktop/NetworkManager/ActiveConnection/1").unwrap(),
            device: Path::try_from("/org/freedesktop/NetworkManager/Devices/1").unwrap(),
        });
        assert_eq!(details_ssid(&data), "Casa");
    }

    #[test]
    fn details_status_names_the_two_states() {
        assert_eq!(details_status(DetailsState::Connected, true).0, "CONNECTED");
        assert_eq!(
            details_status(DetailsState::Portal, true).0,
            "SIGN-IN REQUIRED"
        );
        assert_ne!(
            details_status(DetailsState::Connected, true).1,
            details_status(DetailsState::Portal, true).1
        );
    }

    #[test]
    fn a_dns_preset_sends_its_servers_and_closes_the_editor() {
        let (commands, rx) = provider::channel();
        let mut state = state();
        state.commands = commands;
        state.data.dns = dns_info(true, &["192.168.1.1"]);
        state.dns_editing = true;

        select_dns(&mut state, DnsChoice::Cloudflare);
        assert!(!state.dns_editing, "a preset press closes the custom editor");
        assert_eq!(
            sent_dns(&rx),
            Some(Some(vec!["1.1.1.1".to_owned(), "1.0.0.1".to_owned()]))
        );

        select_dns(&mut state, DnsChoice::Google);
        assert_eq!(
            sent_dns(&rx),
            Some(Some(vec!["8.8.8.8".to_owned(), "8.8.4.4".to_owned()]))
        );

        select_dns(&mut state, DnsChoice::Dhcp);
        assert_eq!(sent_dns(&rx), Some(None));
    }

    #[test]
    fn custom_opens_the_editor_without_sending() {
        let (commands, rx) = provider::channel();
        let mut state = state();
        state.commands = commands;
        state.data.dns = dns_info(false, &["9.9.9.9", "149.112.112.112"]);

        select_dns(&mut state, DnsChoice::Custom);
        assert!(state.dns_editing);
        assert_eq!(state.dns_custom.text, "9.9.9.9, 149.112.112.112");
        assert!(rx.try_recv().is_err(), "opening the editor writes nothing");
    }

    #[test]
    fn apply_dns_rejects_invalid_input_and_sends_a_valid_list() {
        let (commands, rx) = provider::channel();
        let mut state = state();
        state.commands = commands;
        state.data.dns = dns_info(true, &["192.168.1.1"]);
        state.dns_editing = true;

        state.dns_custom.text = "1.1.1.1 junk".to_owned();
        apply_dns(&mut state);
        assert!(rx.try_recv().is_err(), "junk must not reach the provider");
        assert!(state.dns_editing, "an invalid list keeps the editor open");

        state.dns_custom.text = "9.9.9.9, 149.112.112.112".to_owned();
        apply_dns(&mut state);
        assert_eq!(
            sent_dns(&rx),
            Some(Some(vec!["9.9.9.9".to_owned(), "149.112.112.112".to_owned()]))
        );
        assert!(
            !state.dns_editing,
            "a sent write collapses the editor so the highlight follows the profile"
        );
    }

    #[test]
    fn custom_clears_a_stale_dns_error() {
        let mut state = state();
        state.data.dns = crate::network::DnsInfo {
            servers: vec!["192.168.1.1".to_owned()],
            automatic: true,
            editable: true,
            error: Some("Couldn't apply the DNS".to_owned()),
            ..crate::network::DnsInfo::default()
        };
        select_dns(&mut state, DnsChoice::Custom);
        assert!(state.data.dns.error.is_none());
    }

    #[test]
    fn dns_controls_do_nothing_without_a_profile_or_while_pending() {
        for (editable, pending) in [(false, false), (true, true)] {
            let (commands, rx) = provider::channel();
            let mut state = state();
            state.commands = commands;
            state.data.dns = crate::network::DnsInfo {
                servers: vec!["192.168.1.1".to_owned()],
                automatic: true,
                editable,
                pending,
                ..crate::network::DnsInfo::default()
            };

            select_dns(&mut state, DnsChoice::Cloudflare);
            select_dns(&mut state, DnsChoice::Custom);
            state.dns_custom.text = "9.9.9.9".to_owned();
            apply_dns(&mut state);

            assert!(
                rx.try_recv().is_err(),
                "editable={editable} pending={pending} must not write"
            );
            assert!(!state.dns_editing, "the editor stays closed");
        }
    }

    #[test]
    fn the_highlight_follows_the_profile_not_a_stored_choice() {
        let mut state = state();
        state.data.dns = dns_info(true, &["192.168.1.1"]);
        assert_eq!(dns_choice(&state), DnsChoice::Dhcp);

        state.data.dns = dns_info(false, &["1.1.1.1", "1.0.0.1"]);
        assert_eq!(dns_choice(&state), DnsChoice::Cloudflare);

        state.data.dns = dns_info(false, &["8.8.8.8", "8.8.4.4"]);
        assert_eq!(dns_choice(&state), DnsChoice::Google);

        state.data.dns = dns_info(false, &["9.9.9.9"]);
        assert_eq!(dns_choice(&state), DnsChoice::Custom);

        state.dns_editing = true;
        assert_eq!(
            dns_choice(&state),
            DnsChoice::Custom,
            "an open editor is always the custom choice"
        );
    }

    #[test]
    fn the_portal_block_only_exists_in_the_portal_state() {
        let colors = palette::Palette::default().colors(true);
        let mut state = state();
        assert!(portal_box(&state, &colors, true).is_none());
        state.details = DetailsState::Portal;
        assert!(portal_box(&state, &colors, true).is_some());
    }

    #[test]
    fn enter_in_details_sends_no_provider_command() {
        let (commands, rx) = provider::channel();
        let mut state = state();
        state.commands = commands;
        let target = row("Casa", true, None);
        state.data.networks = vec![target.clone()];
        state.expanded = Some(target.ap.clone());
        state.secret.text = "password1".to_owned();
        open_details(&mut state);
        let event = KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        };
        let mut tx = Tx::default();
        assert!(!on_key(&mut state, &event, &mut tx), "details ignores Enter");
        assert!(
            rx.try_recv().is_err(),
            "the details view must not start a connection"
        );
        assert!(state.expanded.is_none(), "the hidden row is cleared");
        assert!(state.secret.text.is_empty(), "the hidden secret is cleared");
    }
}
