//! `omn-bar`: a frosted top bar for the niri compositor.
//!
//! Workspaces come from `niri msg --json event-stream` and are clickable, the bar's left corner
//! holds the desktop menu and Walker (`omynix-menu` and `walker`) beside them, the middle shows
//! the date and a pill with the local time and the focused app, and the wall clock and the
//! battery are on the right. Apart from the battery's own five-second reader, nothing polls:
//! niri's events wake the bar through its `OverlayHandle`, and the clock wakes itself at the next
//! minute.
//!
//! Wayland: one `wlr-layer-shell` overlay per display, anchored to the top edge, taking clicks
//! only where a workspace line or an icon is (`.hit()`), never keyboard focus. The bar is flush
//! with the edge and full width, sits on `WaylandLayer::Top`, and reserves its height
//! (`exclusive_zone(ExclusiveZone::Reserve(SURFACE))`), so maximized windows stop below it. It
//! asks the compositor to blur what is behind it
//! (`SystemMaterial::Glass` over `ext_background_effect_manager_v1`) under a translucent tint,
//! the same frosted glass as `frosted-bar`. Compositors without behind-window blur draw the
//! tint alone, a little denser so content stays readable.
//!
//! niri turns on xray as soon as a surface blurs (it blurs the wallpaper instead of the windows
//! underneath) and adds grain over the blur (`noise 0.02` by default), which reads as static on
//! a bar. A layer rule matching the surface namespace fixes both; `blur true` stays out so the
//! bar keeps deciding whether to ask for the effect:
//!
//! ```kdl
//! layer-rule {
//!     match namespace="^omn-bar$"
//!
//!     background-effect {
//!         xray false
//!         noise 0.0
//!     }
//! }
//! ```
//!
//! ```sh
//! cargo run
//! RUNE_SYSTEM_MATERIAL=off cargo run   # tint without compositor blur
//! ```
//!
//! The same binary hides and shows the bar over a socket of its own
//! (`$XDG_RUNTIME_DIR/omn-bar.sock`, or `$OMN_BAR_SOCKET`), so a compositor binding is one line
//! and no second process: `omn-bar toggle` reaches the bar that is already running (also `show`,
//! `hide` and `status`) and moves every display together. Hiding first fades and lifts the bar as
//! one block, then unmaps each surface, which is what makes the compositor drop the reserved
//! height; showing it again reserves the same height and brings it back the same way, drawing the
//! current palette, items and workspaces. The fade is a quick ease-out ([`motion`]); the reserved
//! height returns when it ends, about a tenth of a second after the key. The binary has to be on
//! the `PATH` the compositor gives its children:
//!
//! ```kdl
//! Mod+Shift+ArrowUp { spawn "omn-bar" "toggle"; }   // Ctrl+Shift+ArrowUp where waybar's key is
//! ```
//!
//! Every command prints the state it left (`shown` or `hidden`), so a script can read it; no bar
//! listening is exit `1` with a line on stderr, and an unknown command exit `2`, so a binding
//! that changes nothing fails visibly rather than in silence. See [`control`].
//!
//! Colours come from `~/.config/omynix/apps/omn-bar/colors.jsonc` (or `$OMN_BAR_COLORS`), written
//! on the first run and followed while the bar runs: `background`, `base`, `accent`, `variant`
//! and an optional `heading`, plus the centre pill's `clock_*` and `app_*` keys (fill, border and
//! ink, with `_alone` and `_empty` states for the title half), each in `#rgb`, `#rrggbb` or
//! `#rrggbbaa`, so matugen can generate them from the desktop's theme. Anything the file leaves
//! out keeps the theme's own colour; see [`palette`].
//!
//! The title's names come from `~/.config/omynix/apps/omn-bar/apps.jsonc` (or `$OMN_BAR_APPS`):
//! an ordered list of globs over the window's `app_id`, the first match winning, each rule
//! optionally asking for `italic` and an `icon` from the `icons/` folder beside the file; an id
//! with no rule is tidied into a readable name. See [`apps`].
//!
//! The items each region draws beyond the bar's own content come from
//! `~/.config/omynix/apps/omn-bar/items.jsonc` (or `$OMN_BAR_ITEMS`), also written on the first
//! run and followed while the bar runs: a `left`, `center` and `right` list of drawings, each
//! naming a `builtin` compiled into the bar or an `svg` of your own, with the palette colour it
//! takes (`ink`), the command a click runs (`on_click`) and an optional `tooltip`; see
//! [`items_json`].
//!
//! It runs windowless, so quit it with Ctrl+C. niri resolves a workspace *index* on the focused
//! output (a named workspace resolves anywhere), so clicking a line on the bar of an unfocused
//! display only works for named workspaces.

#![forbid(unsafe_code)]

use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use rune::tok;
use rune::{
    Color, Cursor, Cx, El, Family, HelpLook, Live, OverlayHandle, SystemMaterial, TextStyle, Tx,
    Waker, WheelEvent, WindowBackdrop, col, el, oklcha, row, text,
};

use crate::i18n::Msg;

pub(crate) use clock::{Clock, epoch_ms};

mod apps;
mod audio;
mod bar;
mod battery;
mod bluetooth;
mod center;
mod clock;
mod control;
mod control_center;
mod device_icon;
mod i18n;
mod items;
mod items_json;
mod jsonc;
mod motion;
mod network;
mod niri;
mod palette;
mod runtime;
mod settings;
mod slider;
mod sound;
mod toggle;
mod usage;
mod volume;
mod wheel;

/// Bar height in points, a touch taller than waybar's own bar; the glass is exactly this tall,
/// flush with the display edge.
const SURFACE: f32 = 33.0;
/// Room under the bar for tooltips. A Wayland surface clips to its own box, so a tooltip can only
/// drop below the bar if the surface reaches below it; this tail is transparent and takes no
/// input (`OverlayInput::Regions`), and the exclusive zone stays [`SURFACE`].
const TIP_ROOM: f32 = 76.0;
/// The overlay surface: the bar plus the tooltip tail.
const WINDOW_H: f32 = SURFACE + TIP_ROOM;

const CLOCK: TextStyle = TextStyle::new(12.5, 600.0)
    .family(Family::Named("Inter"))
    .features("'tnum' 1");
/// The launcher's glyph (U+F108, a desktop) comes from a Nerd Font: name the families that carry
/// it, or Rune draws its missing-glyph box with the code point. The list is tried in order and
/// falls back to the sans slot when none is installed.
const ICON: TextStyle =
    TextStyle::new(13.5, 400.0).family(Family::Named("CaskaydiaMono Nerd Font, Symbols Nerd Font"));
/// The desktop glyph covers its square more than the others do, so the first icon sets it a touch
/// smaller to match their weight, while Walker's mark carries less ink and can run a touch larger.
const ICON_FIRST: TextStyle = TextStyle { size: 12.0, ..ICON };
const ICON_WALKER: TextStyle = TextStyle { size: 16.0, ..ICON };
/// The control centre's icon: two toggles, off over on, like the reference glyph. The pair is
/// static, stands as tall as the Wi-Fi fan (13.4 pt) and is a touch narrower than a strict
/// proportional shrink, so the pills read slightly flatter.
const CONTROL_W: f32 = 16.5;
const CONTROL_H: f32 = 6.03;
const CONTROL_STACK_GAP: f32 = 1.34;
/// Temporary text button at the start of the status row: it stands in for waybar's Bluetooth
/// module until the bar's own Bluetooth arrives, then this button goes with it.
/// The button's small type: a step under the date label's 12 pt.
const BLUETOOTH_FONT: TextStyle = TextStyle::new(10.0, 500.0);
const BLUETOOTH_COMMAND: [&str; 5] = ["alacritty", "--class", "bluetui-float", "-e", "bluetuith"];
/// The bar's horizontal inset, shared by the first icon and the clock so both edges line up.
const EDGE_X: f32 = 12.0;
/// Workspaces are waybar's thin rounded lines: one per workspace, next to each other, narrow
/// when idle and about four times wider when that workspace holds the focus. The number is only
/// in the accessible name; a workspace line never shows one.
const WS_LINE_H: f32 = 4.5;
const WS_LINE_W: f32 = 12.0;
const WS_LINE_W_FOCUSED: f32 = 46.0;
/// Idle lines are the focused line's accent at a quieter alpha: one for workspaces with windows,
/// one for empty ones.
const WS_ALPHA_ACTIVE: f32 = 0.6;
const WS_ALPHA_EMPTY: f32 = 0.35;
/// Extra room on either side of the workspaces, on top of the row's own gap. The right side runs
/// wider on purpose: the group sits closer to the first icon than to Walker.
const WS_ROOM_L: f32 = 3.0;
const WS_ROOM_R: f32 = 13.5;
/// The invisible click area around a line, so a line a few points thin is still easy to hit.
const WS_HIT_H: f32 = 23.0;
/// Distance between two drawn items: about a quarter of the 21 pt the font icons keep from
/// drawing to drawing (6 pt of padding each side plus the row's 9 pt gap), so the three read as
/// one cluster while each keeps a comfortable target of its own.
const ITEM_GAP: f32 = 7.75;
/// What keeps Walker's drawing 21 pt from the first item's now that the items carry no padding of
/// their own: the row's 9 pt gap plus Walker's 6 pt padding, and this 6 pt on the cluster's side.
const ITEM_INSET: f32 = 6.0;

struct Bar {
    model: Arc<niri::Model>,
    /// The display's output name; `None` shows every workspace.
    output: Option<String>,
    clock: Clock,
    palette: palette::Palette,
    /// The rules that translate window ids into title names, as `apps.jsonc` describes them.
    names: Arc<apps::Names>,
    /// The rules' icons, decoded once per display in [`apps::Icons::load`].
    icons: apps::Icons,
    /// The items each region draws, as `items.jsonc` describes them; shared across displays.
    specs: Arc<items::Specs>,
    /// The configured drawings, rasterized once per display in [`items::Items::load`].
    items: items::Items,
    /// Which item the pointer is over, so its tint turns to `accent` on the next view.
    hovered: Option<usize>,
    /// The system battery: the last reading and whether its tooltip is open.
    battery: battery::State,
    /// The battery's signal settings: which tokens colour it and when it blinks, from
    /// `battery.jsonc`.
    battery_config: battery::config::Config,
    /// The network indicator: the last snapshot and whether its tooltip is open.
    network: network::State,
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
    sound_panel: Option<OverlayHandle<sound::State>>,
    /// The default sink's volume and mute as last published by the audio provider.
    audio: audio::Level,
    /// The audio provider's inbox, shared with the sound panel.
    audio_commands: audio::provider::Commands,
    /// The provider inbox shared by every display and the panel.
    network_commands: network::provider::Commands,
    /// The count of observers that keep the bandwidth sample alive.
    network_interest: network::provider::Interest,
    /// This display's device pixels per point, for rasterizing the drawings.
    scale: f32,
    /// The bar's width in points, as the display sees it: the centre group is placed from it.
    width: f32,
    /// The overlay's waker, kept so a configuration change can rasterize the new drawings
    /// without waiting for a restart.
    waker: Option<Waker>,
    /// The CPU and RAM wheels: their targets and the positions spinning towards them.
    wheels: wheel::Deck,
    /// The latest CPU/RAM reading: `None` until the sampler publishes, which the wheel paints
    /// as `--`.
    usage: usage::Reading,
    /// Where the bar sits: `[0, 0]` shown, lifted by `motion::LIFT` when hidden.
    slide: Live<[f32; 2]>,
    /// The bar's alpha: `1.0` shown, `0.0` hidden.
    fade: Live<f32>,
}

fn init() -> Bar {
    Bar {
        model: Arc::new(niri::Model::default()),
        output: None,
        clock: Clock::now(),
        palette: palette::Palette::default(),
        names: Arc::new(apps::Names::default()),
        icons: apps::Icons::default(),
        specs: Arc::new(items::Specs::shipped()),
        items: items::Items::default(),
        hovered: None,
        battery: battery::State::default(),
        battery_config: battery::config::Config::default(),
        network: network::State::default(),
        network_rect: [0.0; 4],
        network_panel: None,
        controls_rect: [0.0; 4],
        controls_panel: None,
        sound_rect: [0.0; 4],
        sound_panel: None,
        audio: audio::Level::default(),
        audio_commands: audio::provider::Commands::detached(),
        network_commands: network::provider::Commands::detached(),
        network_interest: network::provider::Interest::default(),
        scale: 1.0,
        width: 1280.0,
        waker: None,
        wheels: wheel::Deck::new(wheel::CPU_VALUE, wheel::RAM_VALUE),
        usage: usage::Reading::default(),
        slide: Live::new([0.0, 0.0]),
        fade: Live::new(1.0),
    }
}

impl Bar {
    /// Hides this display's Wi-Fi panel if it is open.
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
            panel.update(sound::close);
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
        sound::visible_arcs(level.volume, level.muted)
    } else {
        3
    }
}

fn view(s: &Bar, cx: &mut Cx<Bar>) -> El {
    let dark = cx.system_dark();
    let t = tok::theme(dark);
    let colors = s.palette.colors(dark);
    let accent = colors.accent;
    // Without compositor blur the tint alone has to hold the text, so it goes denser.
    let blur = cx.window_backdrop_supported(WindowBackdrop::Blur);
    let tint = s.palette.tint(dark, blur);
    let hairline = if dark {
        Color::WHITE.alpha(0.10)
    } else {
        Color::BLACK.alpha(0.08)
    };
    // The tooltip is a speech bubble: its triangle points up at the icon, since it opens below.
    cx.help_look(HelpLook::system(dark).arrow(7.0));

    let workspaces = s.model.for_output(s.output.as_deref());
    let mut left = row().h_full().items_center().gap(9.0).child(icon_button(
        '\u{f108}',
        ICON_FIRST,
        Some("SUPER + ESCAPE"),
        "omynix-menu",
        colors.base,
        t.hover,
    ));
    if !workspaces.is_empty() {
        // The divider and the lines read as one region, so the extra room goes on its outside:
        // a little towards the first icon and a lot towards Walker.
        left = left.child(
            row()
                .h_full()
                .items_center()
                .gap(9.0)
                .pl(WS_ROOM_L)
                .pr(WS_ROOM_R)
                .child(el().w(1.0).h(15.0).fill(colors.divider))
                .child(
                    row()
                        .h_full()
                        .items_center()
                        .children(workspaces.into_iter().map(|w| pill(w, dark, accent))),
                ),
        );
    }
    // The shortcut that opens Walker, named the way waybar names the other one.
    left = left.child(icon_button(
        '\u{f035c}',
        ICON_WALKER,
        Some("CTRL + SPACE"),
        "walker",
        colors.base,
        t.hover,
    ));
    // The left region's configured items: drawn outlines, tinted from the palette rather than a
    // font, so they follow a theme change like everything else on the bar. They sit closer to
    // each other than the row's gap, so the group reads as one cluster; the inset on the outside
    // keeps the distance from Walker exactly as it was.
    if !s.items.left.is_empty() {
        left = left.child(item_cluster(&s.items.left, s.hovered, &colors, &t).ml(ITEM_INSET));
    }

    // The centre group is placed by calculation, not by flex: the divider inside the pill has
    // to land on the bar's midpoint however wide the date or the app's name grow. The group
    // starts half the bar minus the room from its left edge to that divider, and the middle
    // row keeps only the configured centre items.
    let focused = s.model.focused_window_on(s.output.as_deref());
    let app = s.names.label(focused.map_or("", |w| w.app_id.as_str()));
    let icon = s.icons.get(app.icon.as_deref());
    // The title half's face follows this display's workspace: white when it holds no window,
    // the lone-app slate when the focused window is its only one, the ordinary raised half
    // otherwise. A display with no workspace reported keeps the ordinary face.
    let empty = s
        .model
        .active_on(s.output.as_deref())
        .is_some_and(|w| s.model.windows_in(w.id) == 0);
    let alone = focused
        .and_then(|w| w.workspace_id)
        .is_some_and(|workspace| s.model.windows_in(workspace) == 1);
    let state = if empty {
        center::AppState::Empty
    } else if alone {
        center::AppState::Alone
    } else {
        center::AppState::Normal
    };
    let divider = center::divider_left(
        &s.clock.month,
        &s.clock.weekday,
        &s.clock.day,
        &s.clock.time,
    );
    // The date and pill stay pinned over the centre row.
    let group_left = s.width / 2.0 - divider;
    let group = center::group(
        &s.clock.month,
        &s.clock.weekday,
        &s.clock.day,
        &s.clock.time,
        &app,
        icon,
        state,
        &colors,
    )
    .absolute(group_left, (SURFACE - center::PILL_H) / 2.0);
    // The CPU/RAM pair joins the status row below, immediately left of the sound icon.
    let wheels = wheel::block(
        s.wheels.cpu.meter(),
        s.wheels.ram.meter(),
        &wheel::wheel_colors(dark),
    );
    let mut center = row()
        .grow(1.0)
        .h_full()
        .items_center()
        .justify_center()
        .gap(8.0)
        .px(14.0);
    if !s.items.center.is_empty() {
        // Waybar centres a region's modules as one group; the centre items stay in the row,
        // while the date and pill are pinned over it by `absolute`.
        center = center.child(item_cluster(&s.items.center, s.hovered, &colors, &t));
    }

    let mut right = row().h_full().items_center().gap(8.0);
    if !s.items.right.is_empty() {
        right = right.child(item_cluster(&s.items.right, s.hovered, &colors, &t));
    }
    let right = right
        .child(bluetooth_button(&colors, &t))
        // .child(text(s.clock.time.clone()).font(CLOCK).color(colors.base))
        .child(
            el()
                .key("status-divider")
                .w(1.0)
                .h(13.0)
                .fill(colors.divider),
        )
        .child(wheels);
    let right = right.child(
        volume::view(&colors, bar_arcs(s.audio))
            .key("sound")
            .ml(4.0)
            .mr(2.4)
            .hit()
            .cursor(Cursor::Pointer)
            .hover(t.hover)
            .role("button")
            .label(i18n::t(Msg::BarSound))
            .on_layout(|s: &mut Bar, rect| s.sound_rect = rect)
            .on_press(|s: &mut Bar| s.toggle_sound())
            .on_middle_press(|s: &mut Bar, _| {
                s.audio_commands
                    .command(audio::provider::Command::ToggleMute)
            })
            .on_wheel(|s: &mut Bar, event: WheelEvent, _| {
                if let Some(command) = wheel_step(event.dy) {
                    s.audio_commands.command(command);
                }
                true
            }),
    ).child(
        bluetooth::view(&colors)
            .role("image")
            .label(i18n::t(Msg::BarBluetoothAccessible))
            .key("bluetooth-icon"),
    )
    .child(
        network::view(&s.network.snapshot, &colors, cx.is_reduced_motion(), &t)
            .on_layout(|s: &mut Bar, rect| s.network_rect = rect)
            .on_press(|s: &mut Bar| s.toggle_panel())
            .on_hover_change(|s: &mut Bar, inside, _| {
                if s.network.hovered != inside {
                    s.network.hovered = inside;
                    if inside {
                        s.network_interest.enter();
                    } else {
                        s.network_interest.leave();
                    }
                    s.network_commands
                        .command(network::provider::Command::Interest);
                }
            }),
    );
    // Future right-block modules go before the battery; the control button then closes the row
    // at the right edge. A machine with no battery still ends on the control button.
    let right = match s.battery.reading {
        Some(reading) => right.child(
            battery::view(
                reading,
                &colors,
                &s.battery_config,
                cx.is_reduced_motion(),
                &t,
            )
            .on_hover_change(|s: &mut Bar, inside, _tx| s.battery.hovered = inside),
        ),
        None => right,
    };
    let right = right.child(
        control_button(&colors, &t, dark)
            .key("controls")
            .on_layout(|s: &mut Bar, rect| s.controls_rect = rect)
            .on_press(|s: &mut Bar| s.toggle_controls()),
    );

    // The whole bar fades and lifts as one block when it hides or shows. The tooltip tail below
    // rides along, invisible, and the glass fades with the tint (a fully transparent material is
    // not drawn), so no blur patch is left behind.
    el().w_full()
        .h_full()
        .live_offset(s.slide.smooth_with(motion::anim()))
        .live_opacity(s.fade.smooth_with(motion::anim()))
        .child(
            col()
                .key("bar")
                .w_full()
                .h(SURFACE)
                .fill(tint)
                .system_material(SystemMaterial::Glass)
                .child(
                    row()
                        .w_full()
                        .grow(1.0)
                        .px(EDGE_X)
                        .gap(10.0)
                        .child(left)
                        .child(center)
                        .child(right),
                )
                .child(group)
                .child(el().key("edge").w_full().h(1.0).fill(hairline)),
        )
}

/// The control centre's button: the reference icon as two static toggles, off over on. Pressing
/// it opens the card below; pressing it again closes the card.
fn control_button(colors: &palette::Colors, t: &tok::Theme, dark: bool) -> El {
    let switches = toggle::toggle_colors(dark, colors.accent);
    row()
        .h(24.0)
        .px(5.0)
        .center()
        .radius(6.0)
        .hover(t.hover)
        .hit()
        .cursor(Cursor::Pointer)
        .role("button")
        .label(i18n::t(Msg::BarControlCenter))
        .help(i18n::t(Msg::BarControlCenter))
        .child(
            col()
                .gap(CONTROL_STACK_GAP)
                .child(toggle::icon(false, &switches, CONTROL_W, CONTROL_H))
                .child(toggle::icon(true, &switches, CONTROL_W, CONTROL_H)),
        )
}

/// The temporary Bluetooth text button: small muted text, no icon. A click launches bluetuith
/// in its floating Alacritty window, as waybar's module did.
fn bluetooth_button(colors: &palette::Colors, t: &tok::Theme) -> El {
    let label = i18n::t(Msg::BarBluetooth);
    row()
        .h(24.0)
        .px(5.0)
        .center()
        .radius(6.0)
        .hover(t.hover)
        .hit()
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label.clone())
        .help(label.clone())
        .on_press(|_: &mut Bar| {
            launch(
                BLUETOOTH_COMMAND
                    .iter()
                    .map(|part| (*part).to_owned())
                    .collect(),
            )
        })
        .child(text(label).font(BLUETOOTH_FONT).color(colors.variant))
}

/// An icon that runs a program: waybar's `custom/*` blocks. `help` is the tooltip naming its
/// shortcut, or `None` for the blocks that show none.
fn icon_button(
    glyph: char,
    font: TextStyle,
    help: Option<&'static str>,
    program: &'static str,
    ink: Color,
    hover: Color,
) -> El {
    let mut button = row()
        .role("button")
        .label(program)
        .h(26.0)
        .px(6.0)
        .center()
        .radius(6.0)
        .hover(hover)
        .hit()
        .on_press(move |_: &mut Bar| launch(vec![program.to_owned()]));
    if let Some(help) = help {
        button = button.help(help);
    }
    button.child(text(glyph).font(font).color(ink))
}

/// Rasterizes this display's configured drawings and keeps the overlay's waker, so a later change
/// to `items.jsonc` can rasterize the new drawings without a restart.
fn items_setup(bar: &mut Bar, waker: Waker) {
    bar.items
        .load(waker.clone(), bar.scale, (*bar.specs).clone());
    bar.icons.load(waker.clone(), bar.scale, &bar.names);
    bar.waker = Some(waker);
}

/// One region's items, side by side at the cluster's own gap.
fn item_cluster(
    items: &[items::Item],
    hovered: Option<usize>,
    colors: &palette::Colors,
    t: &tok::Theme,
) -> El {
    let mut cluster = row().h_full().items_center().gap(ITEM_GAP);
    for item in items {
        cluster = cluster.child(item_button(item, hovered, colors, t));
    }
    cluster
}

/// One configured item as a button: its `ink` at rest and `accent` while the pointer is over it,
/// which also grows the drawing; a click runs the item's command on its own thread.
fn item_button(
    item: &items::Item,
    hovered: Option<usize>,
    colors: &palette::Colors,
    t: &tok::Theme,
) -> El {
    let id = item.id;
    let ink = if hovered == Some(id) {
        colors.accent
    } else {
        item.spec.ink.color(colors)
    };
    let command = item.spec.click.clone();
    let mut button = row()
        .key(format!("item-{id}"))
        .role("button")
        .label(item.spec.label())
        .h(26.0)
        .center()
        .radius(6.0)
        .hover(t.hover)
        .hit()
        .on_press(move |_: &mut Bar| launch(command.clone()))
        .on_hover_change(move |s: &mut Bar, inside, _tx| {
            s.hovered = inside.then_some(id);
            s.items.set_hovered(id, inside);
        });
    if let Some(tooltip) = &item.spec.tooltip {
        button = button.help(tooltip.clone());
    }
    button.child(item.el(ink))
}

/// Runs a command and reaps it on its own thread, so a click never forks on the UI thread and the
/// child leaves no zombie behind. The child sees the `PATH` the bar was started with.
fn launch(command: Vec<String>) {
    let Some((program, args)) = command.split_first() else {
        return;
    };
    let program = program.clone();
    let args = args.to_vec();
    std::thread::spawn(move || {
        drop(
            Command::new(program)
                .args(args)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status(),
        );
    });
}

fn pill(w: &niri::Workspace, dark: bool, accent: Color) -> El {
    let t = tok::theme(dark);
    // A workspace's name is a label the user gave it and is often an application's ("rio"), so
    // the line carries no text: the name stays in the announcement and in the click, since a
    // name resolves on any output while an index only does on the focused one.
    let announcement = match &w.name {
        Some(name) => i18n::t(Msg::BarWorkspaceNamed {
            index: w.idx as u32,
            name: name.clone(),
        }),
        None => i18n::t(Msg::BarWorkspace {
            index: w.idx as u32,
        }),
    };
    // Every state is the same accent blue; only how much of it shows changes, so the group reads
    // as one set. Urgent keeps its own red to stand out.
    let fill = if w.urgent {
        oklcha(0.62, 0.19, 25.0, 0.9)
    } else if w.focused {
        accent
    } else if w.active {
        accent.alpha(WS_ALPHA_ACTIVE)
    } else {
        accent.alpha(WS_ALPHA_EMPTY)
    };
    let width = if w.focused {
        WS_LINE_W_FOCUSED
    } else {
        WS_LINE_W
    };
    let (idx, name) = (w.idx, w.name.clone());
    row()
        .key(format!("ws-{}", w.id))
        .role("button")
        .label(announcement)
        .h(WS_HIT_H)
        .px(3.0)
        .center()
        .radius(7.0)
        .hover(t.hover)
        .hit()
        .on_press(move |_: &mut Bar| niri::focus_workspace(idx, name.clone()))
        .child(
            el().w(width)
                .h(WS_LINE_H)
                .radius(WS_LINE_H / 2.0)
                .fill(fill),
        )
}

fn poll(s: &mut Bar, now: f64, tx: &mut Tx) -> bool {
    let ms = epoch_ms();
    let minute = ms.div_euclid(60_000);
    let mut changed = minute != s.clock.minute;
    if changed {
        s.clock = Clock::at(minute);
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

fn main() {
    runtime::run();
}
