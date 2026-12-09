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
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, UNIX_EPOCH};

use rune::time::LocalTime;
use rune::tok;
use rune::{
    Align, AnyWindowSpec, App, AppSpec, Color, ContentSizing, Cursor, Cx, Display, DisplayTarget,
    El, ExclusiveZone, Family, HelpLook, KeyPolicy, Live, OverlayHandle, OverlayInput,
    OverlayOptions, OverlaySpec, RunOptions, ScreenEdge, SystemMaterial, TextStyle, Tx, Waker,
    WaylandLayer, WheelEvent, WindowBackdrop, WindowSpec, col, el, oklcha, row, text,
};

use crate::i18n::Msg;

mod apps;
mod audio;
mod battery;
mod bluetooth;
mod center;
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
    if let Some(command) = std::env::args().nth(1).filter(|arg| !arg.starts_with('-')) {
        std::process::exit(client_mode(&command));
    }
    let (palette, warnings) = palette::load();
    let (battery_config, battery_warnings) = battery::config::load();
    let (network_config, network_warnings) = network::config::load();
    let (sound_config, sound_warnings) = sound::config::load();
    let battery_contrast = battery::config::contrast_warning(&battery_config, &palette);
    let (specs, items_warnings) = items_json::load();
    let (names, names_warnings) = apps::load();
    let (borders, settings_warnings) = settings::load();
    let language = borders.language();
    let registry = i18n::Registry::load();
    for warning in registry.warnings() {
        eprintln!("omn-bar: language: {warning}");
    }
    let saved = language.setting();
    let mut resolved = i18n::resolve(&registry, &saved);
    if saved != settings::DEFAULT_LANGUAGE && registry.lang(&saved).is_none() {
        language.set(settings::DEFAULT_LANGUAGE);
        resolved = i18n::resolve(&registry, settings::DEFAULT_LANGUAGE);
    }
    i18n::install(registry, resolved);
    for warning in warnings
        .into_iter()
        .chain(items_warnings)
        .chain(names_warnings)
        .chain(battery_warnings)
        .chain(network_warnings)
        .chain(sound_warnings)
        .chain(settings_warnings)
        .chain(battery_contrast)
    {
        eprintln!("omn-bar: {warning}");
    }
    // The footer can only exist if the configured program is on this PATH; a missing
    // `pavucontrol` hides the row instead of offering a dead press.
    let sound_settings = if sound_config
        .settings_program(rune::env::var("PATH").as_deref())
        .is_some()
    {
        sound_config.command()
    } else {
        None
    };
    let specs = Arc::new(specs);
    let names = Arc::new(names);
    let audio_handle: Arc<Mutex<Option<audio::provider::Handle>>> = Arc::new(Mutex::new(None));
    let audio_slot = Arc::clone(&audio_handle);
    let usage_handle: Arc<Mutex<Option<usage::provider::Handle>>> = Arc::new(Mutex::new(None));
    let usage_slot = Arc::clone(&usage_handle);
    rune::run_windows_with(RunOptions { accessory: true }, move |displays| {
        let model = Arc::new(niri::Model::default());
        let mut app = App::new(AppSpec {
            poll: Some(poll),
            scenes: SCENES,
            ..AppSpec::new("omn-bar", (1280.0, WINDOW_H), init, view)
        })
        .windowless();
        let (network_commands, provider_rx) = network::provider::channel();
        let (audio_commands, audio_rx) = audio::provider::channel();
        let (usage_commands, usage_rx) = usage::provider::channel();
        let network_interest = network::provider::Interest::default();
        let mut bars: Vec<OverlayHandle<Bar>> = Vec::new();
        let mut panels: Vec<OverlayHandle<network::panel::State>> = Vec::new();
        let mut controls: Vec<OverlayHandle<control_center::State>> = Vec::new();
        let mut sounds: Vec<OverlayHandle<sound::State>> = Vec::new();
        for display in displays {
            let width = (display.size.0 as f32 / display.scale.max(0.1) as f32).max(64.0);
            let height = (display.size.1 as f32 / display.scale.max(0.1) as f32).max(64.0);
            // Never ask for a card taller than what is left below the bar on this display.
            let panel_max = network::panel::MAX_H
                .min((height - SURFACE - network::panel::PANEL_GAP).max(network::panel::MIN_H));
            let mut panel_state = network::panel::State::for_display(
                palette,
                network_config.clone(),
                network_commands.clone(),
                network_interest.clone(),
                display.name.clone(),
                borders.clone(),
            );
            panel_state.max_height = panel_max;
            let panel_handle = app.overlay(
                OverlaySpec {
                    name: "omn-bar-wifi",
                    size: (network::panel::PANEL_W, network::panel::MIN_H),
                    edge: ScreenEdge::Top,
                    margin: 0.0,
                    align: Align::Start,
                    inset: 0.0,
                    interactive: true,
                    view: network::panel::view,
                }
                .options(OverlayOptions {
                    display: target(display),
                    input: OverlayInput::All,
                    keys: KeyPolicy::OnDemand,
                    prewarm: true,
                    ..Default::default()
                })
                .sizing(ContentSizing::FitHeight)
                .min_size((network::panel::PANEL_W, network::panel::MIN_H))
                .max_size((network::panel::PANEL_W, panel_max))
                .wayland_layer(WaylandLayer::Overlay)
                .exclusive_zone(ExclusiveZone::Ignore)
                .outside(
                    match &display.name {
                        Some(name) => format!("omn-bar-wifi-{name}"),
                        None => "omn-bar-wifi".to_owned(),
                    },
                    network::panel::outside_press,
                )
                .on_key(network::panel::on_key),
                panel_state,
            );
            let installed = panel_handle.clone();
            panel_handle.update(move |state, _| state.set_handle(installed.clone()));
            panels.push(panel_handle.clone());
            // The control card never asks for more than what is left below the bar either.
            let control_max = control_center::MAX_H
                .min((height - SURFACE - control_center::PANEL_GAP).max(control_center::MIN_H));
            let mut control_state = control_center::State::for_display(
                palette,
                borders.clone(),
                language.clone(),
            );
            control_state.max_height = control_max;
            let control_handle = app.overlay(
                OverlaySpec {
                    name: "omn-bar-controls",
                    size: (control_center::PANEL_W, control_center::MIN_H),
                    edge: ScreenEdge::Top,
                    margin: 0.0,
                    align: Align::Start,
                    inset: 0.0,
                    interactive: true,
                    view: control_center::view,
                }
                .options(OverlayOptions {
                    display: target(display),
                    input: OverlayInput::All,
                    keys: KeyPolicy::OnDemand,
                    prewarm: true,
                    ..Default::default()
                })
                .sizing(ContentSizing::FitHeight)
                .min_size((control_center::PANEL_W, control_center::MIN_H))
                .max_size((control_center::PANEL_W, control_max))
                .wayland_layer(WaylandLayer::Overlay)
                .exclusive_zone(ExclusiveZone::Ignore)
                .outside(
                    match &display.name {
                        Some(name) => format!("omn-bar-controls-{name}"),
                        None => "omn-bar-controls".to_owned(),
                    },
                    control_center::outside_press,
                )
                .on_key(control_center::on_key),
                control_state,
            );
            let control_installed = control_handle.clone();
            control_handle.update(move |state, _| {
                state.set_handle(control_installed.clone())
            });
            controls.push(control_handle.clone());
            // The sound card never asks for more than what is left below the bar either, nor more
            // than the share of the display its body can fill before it scrolls.
            let sound_max = (height * sound::MAX_SCREEN_FRACTION)
                .min((height - SURFACE - sound::PANEL_GAP).max(sound::MIN_H));
            let mut sound_state = sound::State::for_display(
                palette,
                borders.clone(),
                audio_commands.clone(),
                sound_settings.clone(),
            );
            sound_state.max_height = sound_max;
            let sound_handle = app.overlay(
                OverlaySpec {
                    name: "omn-bar-sound",
                    size: (sound::PANEL_W, sound::MIN_H),
                    edge: ScreenEdge::Top,
                    margin: 0.0,
                    align: Align::Start,
                    inset: 0.0,
                    interactive: true,
                    view: sound::view,
                }
                .options(OverlayOptions {
                    display: target(display),
                    input: OverlayInput::All,
                    keys: KeyPolicy::OnDemand,
                    prewarm: true,
                    ..Default::default()
                })
                .sizing(ContentSizing::FitHeight)
                .min_size((sound::PANEL_W, sound::MIN_H))
                .max_size((sound::PANEL_W, sound_max))
                .wayland_layer(WaylandLayer::Overlay)
                .exclusive_zone(ExclusiveZone::Ignore)
                .outside(
                    match &display.name {
                        Some(name) => format!("omn-bar-sound-{name}"),
                        None => "omn-bar-sound".to_owned(),
                    },
                    sound::outside_press,
                )
                .on_key(sound::on_key),
                sound_state,
            );
            let sound_installed = sound_handle.clone();
            sound_handle.update(move |state, _| state.set_handle(sound_installed.clone()));
            sounds.push(sound_handle.clone());
            let handle = app.overlay(
                OverlaySpec {
                    name: "omn-bar",
                    size: (width, WINDOW_H),
                    edge: ScreenEdge::Top,
                    margin: 0.0,
                    align: Align::Start,
                    inset: 0.0,
                    interactive: true,
                    view,
                }
                .options(OverlayOptions {
                    display: target(display),
                    input: OverlayInput::Regions,
                    prewarm: true,
                    ..Default::default()
                })
                // Maximized windows start below the bar instead of under it.
                .wayland_layer(WaylandLayer::Top)
                .exclusive_zone(ExclusiveZone::Reserve(SURFACE as u32))
                .span_edge(true)
                // Rasterizes the configured drawings with this display's scale, before the first
                // frame, and hands the overlay's waker to the image cache so a late decode
                // redraws the bar.
                .setup(items_setup)
                .poll(poll),
                Bar {
                    model: model.clone(),
                    output: display.name.clone(),
                    clock: Clock::now(),
                    palette,
                    names: names.clone(),
                    icons: apps::Icons::default(),
                    specs: specs.clone(),
                    items: items::Items::default(),
                    hovered: None,
                    battery: battery::State::default(),
                    battery_config: battery_config.clone(),
                    network: network::State::default(),
                    network_rect: [0.0; 4],
                    network_panel: Some(panel_handle),
                    controls_rect: [0.0; 4],
                    controls_panel: Some(control_handle),
                    sound_rect: [0.0; 4],
                    sound_panel: Some(sound_handle),
                    audio: audio::Level::default(),
                    audio_commands: audio_commands.clone(),
                    network_commands: network_commands.clone(),
                    network_interest: network_interest.clone(),
                    scale: display.scale as f32,
                    width,
                    waker: None,
                    wheels: wheel::Deck::new(wheel::CPU_VALUE, wheel::RAM_VALUE),
                    usage: usage::Reading::default(),
                    slide: Live::new([0.0, 0.0]),
                    fade: Live::new(1.0),
                },
            );
            handle.show();
            bars.push(handle);
        }
        // A language change reaches every surface through this hook: the bar relabels its clock
        // and repaints, and the two panels plus the control card redraw with the new text.
        let bars_for_language = bars.clone();
        let panels_for_language = panels.clone();
        let controls_for_language = controls.clone();
        let sounds_for_language = sounds.clone();
        i18n::on_change(Arc::new(move || {
            for bar in &bars_for_language {
                bar.update(|state, _| state.clock.relabel());
            }
            for panel in &panels_for_language {
                panel.update(|_, _| {});
            }
            for control in &controls_for_language {
                control.update(|_, _| {});
            }
            for sound in &sounds_for_language {
                sound.update(|_, _| {});
            }
        }));
        // One provider for the whole process: the battery changes every five seconds and the
        // network follows the bus, both off the frame loop. A headless snapshot, or a `--scene`
        // even outside one, keeps the state the scene set.
        if starts_providers(rune::is_headless(), std::env::args()) {
            battery::watch(bars.clone());
            network::provider::spawn(
                bars.clone(),
                panels.clone(),
                network_commands.clone(),
                provider_rx,
                network_interest.clone(),
            );
            let handle = audio::provider::spawn(
                bars.clone(),
                sounds.clone(),
                audio_commands.clone(),
                audio_rx,
            );
            if let Ok(mut slot) = audio_slot.lock() {
                *slot = Some(handle);
            }
            let handle = usage::provider::spawn(bars.clone(), usage_commands.clone(), usage_rx);
            if let Ok(mut slot) = usage_slot.lock() {
                *slot = Some(handle);
            }
        }
        // One socket for every display: the binding hides and shows all of them together. Showing
        // remaps the surfaces at once and animates them back in; hiding fades first and unmaps only
        // when the fade ends, on a thread of its own so the socket keeps answering. A ticket
        // guards a stale unmap: showing again bumps it, so a fade still in flight leaves the bar
        // alone instead of unmapping the bar that just came back.
        if let Some(path) = control::path() {
            let bars = bars.clone();
            let tickets = Arc::new(AtomicU64::new(0));
            let usage_commands = usage_commands.clone();
            let apply = move |command: control::Command| match command {
                control::Command::Show => {
                    tickets.fetch_add(1, Ordering::SeqCst);
                    usage_commands.command(usage::provider::Command::Shown);
                    for bar in &bars {
                        bar.show();
                        bar.update(motion::show_target);
                    }
                }
                control::Command::Hide => {
                    let ticket = tickets.fetch_add(1, Ordering::SeqCst) + 1;
                    usage_commands.command(usage::provider::Command::Hidden);
                    for bar in &bars {
                        bar.update(motion::hide_target);
                    }
                    let bars = bars.clone();
                    let tickets = Arc::clone(&tickets);
                    std::thread::spawn(move || {
                        std::thread::sleep(motion::SETTLE);
                        if tickets.load(Ordering::SeqCst) != ticket {
                            return;
                        }
                        for bar in &bars {
                            bar.hide();
                        }
                    });
                }
                // `serve` resolves `Toggle` itself, so it never arrives here.
                control::Command::Toggle | control::Command::Status => {}
            };
            if let Err(err) = control::serve(&path, apply) {
                eprintln!("omn-bar: no control socket at {}: {err}", path.display());
            }
        }
        watch_config(bars.clone(), panels, controls, sounds, language);
        let feeds = bars;
        niri::watch(move |model| {
            for bar in &feeds {
                let model = model.clone();
                bar.update(move |s, _| s.model = model.clone());
            }
        });
        let mut windows: Vec<AnyWindowSpec> = vec![WindowSpec::from_app("omn-bar", app).into()];
        // The panel is an overlay in the live bar; headless runs host a plain window for its
        // snapshots, with the same view the overlay uses.
        if rune::is_headless() {
            windows.push(
                WindowSpec::new(
                    "omn-bar-toggle",
                    AppSpec {
                        scenes: TOGGLE_SCENES,
                        ..AppSpec::new(
                            "omn-bar-toggle",
                            (120.0, 80.0),
                            toggle_preview_init,
                            toggle_preview,
                        )
                    },
                )
                .into(),
            );
            windows.push(
                WindowSpec::new(
                    "omn-bar-controls",
                    AppSpec {
                        scenes: CONTROL_SCENES,
                        ..AppSpec::new(
                            "omn-bar-controls",
                            (220.0, 180.0),
                            controls_preview_init,
                            control_center::view,
                        )
                    },
                )
                .into(),
            );
            windows.push(
                WindowSpec::new(
                    "omn-bar-panel",
                    AppSpec {
                        scenes: PANEL_SCENES,
                        ..AppSpec::new(
                            "omn-bar-panel",
                            (320.0, 540.0),
                            panel_init,
                            network::panel::view,
                        )
                    },
                )
                .into(),
            );
            windows.push(
                WindowSpec::new(
                    "omn-bar-volume",
                    AppSpec {
                        scenes: VOLUME_SCENES,
                        ..AppSpec::new(
                            "omn-bar-volume",
                            (120.0, 80.0),
                            volume_preview_init,
                            volume_preview,
                        )
                    },
                )
                .into(),
            );
            windows.push(
                WindowSpec::new(
                    "omn-bar-sound",
                    AppSpec {
                        scenes: SOUND_SCENES,
                        ..AppSpec::new(
                            "omn-bar-sound",
                            (320.0, 540.0),
                            sound_preview_init,
                            sound_preview,
                        )
                    },
                )
                .into(),
            );
            windows.push(
                WindowSpec::new(
                    "omn-bar-slider",
                    AppSpec {
                        scenes: SLIDER_SCENES,
                        ..AppSpec::new(
                            "omn-bar-slider",
                            (272.0, 60.0),
                            slider_preview_init,
                            slider_preview,
                        )
                    },
                )
                .into(),
            );
            windows.push(
                WindowSpec::new(
                    "omn-bar-device-icons",
                    AppSpec {
                        scenes: DEVICE_ICON_SCENES,
                        ..AppSpec::new(
                            "omn-bar-device-icons",
                            (112.0, 48.0),
                            volume_preview_init,
                            device_icons_preview,
                        )
                    },
                )
                .into(),
            );
            windows.push(
                WindowSpec::new(
                    "omn-bar-wheel",
                    AppSpec {
                        scenes: WHEEL_SCENES,
                        ..AppSpec::new(
                            "omn-bar-wheel",
                            (56.0, 45.0),
                            wheel_preview_init,
                            wheel_preview,
                        )
                    },
                )
                .into(),
            );
        }
        windows
    });
    // The `pactl subscribe` child must not outlive the bar.
    if let Ok(mut slot) = audio_handle.lock() {
        if let Some(handle) = slot.take() {
            handle.stop();
        }
    }
    if let Ok(mut slot) = usage_handle.lock()
        && let Some(handle) = slot.take()
    {
        handle.stop();
    }
}

/// `omn-bar <command>`: sends one command to the bar that is listening and returns the exit code —
/// `0` when it answered, `1` when nothing was listening or there is no socket to reach, `2` for a
/// command that does not exist. A niri binding sees the code, so a shortcut that changes nothing
/// fails out loud instead of in silence.
fn client_mode(name: &str) -> i32 {
    let Some(command) = control::Command::from_name(name) else {
        eprintln!(
            "omn-bar: unknown command `{name}`; try one of {}",
            control::Command::NAMES.join(", ")
        );
        return 2;
    };
    let Some(path) = control::path() else {
        eprintln!("omn-bar: no control socket: set $XDG_RUNTIME_DIR or $OMN_BAR_SOCKET");
        return 1;
    };
    match control::client(&path, command) {
        Ok(reply) => {
            println!("{reply}");
            0
        }
        Err(err) => {
            eprintln!("omn-bar: no bar listening at {}: {err}", path.display());
            1
        }
    }
}

/// Follows the bar's two configuration files and repaints every bar when either changes, so a
/// generator can retheme the desktop — or a developer add an item — while the bar runs. The stats
/// run on this thread, never in the frame loop, and a half-written or broken file keeps what is
/// already on screen.
fn watch_config(
    bars: Vec<OverlayHandle<Bar>>,
    panels: Vec<OverlayHandle<network::panel::State>>,
    controls: Vec<OverlayHandle<control_center::State>>,
    sounds: Vec<OverlayHandle<sound::State>>,
    language: settings::Language,
) {
    let colours = palette::path();
    let battery_path = battery::config::path();
    let network_path = network::config::path();
    let items_path = items_json::path();
    let names_path = apps::path();
    let settings_path = settings::path();
    if colours.is_none()
        && battery_path.is_none()
        && network_path.is_none()
        && items_path.is_none()
        && names_path.is_none()
        && settings_path.is_none()
    {
        return;
    }
    std::thread::spawn(move || {
        let mut last_colours = palette::stamp(colours.as_deref());
        let mut last_battery = battery::config::stamp(battery_path.as_deref());
        let mut last_network = network::config::stamp(network_path.as_deref());
        let mut last_items = palette::stamp(items_path.as_deref());
        let mut last_names = palette::stamp(names_path.as_deref());
        let mut last_settings = palette::stamp(settings_path.as_deref());
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let stamp = palette::stamp(colours.as_deref());
            if stamp != last_colours {
                last_colours = stamp;
                reload_colours(&bars, &panels, &controls, &sounds);
            }
            let stamp = battery::config::stamp(battery_path.as_deref());
            if stamp != last_battery {
                last_battery = stamp;
                reload_battery_config(&bars);
            }
            let stamp = network::config::stamp(network_path.as_deref());
            if stamp != last_network {
                last_network = stamp;
                reload_network_config(&bars, &panels);
            }
            let stamp = palette::stamp(items_path.as_deref());
            if stamp != last_items {
                last_items = stamp;
                reload_items(&bars);
            }
            let stamp = palette::stamp(names_path.as_deref());
            if stamp != last_names {
                last_names = stamp;
                reload_names(&bars);
            }
            let stamp = palette::stamp(settings_path.as_deref());
            if stamp != last_settings {
                last_settings = stamp;
                if let Some(saved) = settings::read_language() {
                    language.remember(&saved);
                    let (_, warnings) = i18n::refresh(&saved);
                    for warning in warnings {
                        eprintln!("omn-bar: language: {warning}");
                    }
                    for control in &controls {
                        control.update(|_, _| {});
                    }
                }
            }
        }
    });
}

/// Repaints every bar with the palette file's colours, or the theme's when the file is gone.
fn reload_colours(
    bars: &[OverlayHandle<Bar>],
    panels: &[OverlayHandle<network::panel::State>],
    controls: &[OverlayHandle<control_center::State>],
    sounds: &[OverlayHandle<sound::State>],
) {
    match palette::read() {
        Ok((next, warnings)) => {
            for warning in warnings {
                eprintln!("omn-bar: {warning}");
            }
            if let Ok((config, _)) = battery::config::read()
                && let Some(warning) = battery::config::contrast_warning(&config, &next)
            {
                eprintln!("omn-bar: {warning}");
            }
            for bar in bars {
                bar.update(move |s, _| s.palette = next);
            }
            for panel in panels {
                panel.update(move |s, _| s.palette = next);
            }
            for control in controls {
                control.update(move |s, _| s.palette = next);
            }
            for sound in sounds {
                sound.update(move |s, _| s.palette = next);
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            // Removed while running: fall back to the theme's colours, but do not write the file
            // again behind the user's back.
            for bar in bars {
                bar.update(move |s, _| s.palette = palette::Palette::default());
            }
            for panel in panels {
                panel.update(move |s, _| s.palette = palette::Palette::default());
            }
            for control in controls {
                control.update(move |s, _| s.palette = palette::Palette::default());
            }
            for sound in sounds {
                sound.update(move |s, _| s.palette = palette::Palette::default());
            }
        }
        Err(err) => eprintln!("omn-bar: {err}"),
    }
}

/// Repaints every bar with the battery file's settings, or the defaults when the file is gone.
fn reload_battery_config(bars: &[OverlayHandle<Bar>]) {
    match battery::config::read() {
        Ok((next, warnings)) => {
            for warning in warnings {
                eprintln!("omn-bar: {warning}");
            }
            let palette = palette::read()
                .map(|(palette, _)| palette)
                .unwrap_or_default();
            if let Some(warning) = battery::config::contrast_warning(&next, &palette) {
                eprintln!("omn-bar: {warning}");
            }
            for bar in bars {
                let next = next.clone();
                bar.update(move |s, _| s.battery_config = next.clone());
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            // Removed while running: fall back to the built-in settings without recreating it.
            for bar in bars {
                bar.update(move |s, _| s.battery_config = battery::config::Config::default());
            }
        }
        Err(err) => eprintln!("omn-bar: {err}"),
    }
}

/// Updates every panel with the configured advanced command (reserved for a future link), or
/// the default when the file is gone.
fn reload_network_config(
    _bars: &[OverlayHandle<Bar>],
    panels: &[OverlayHandle<network::panel::State>],
) {
    match network::config::read() {
        Ok((next, warnings)) => {
            for warning in warnings {
                eprintln!("omn-bar: {warning}");
            }
            for panel in panels {
                let next = next.clone();
                panel.update(move |s, _| s.config = next.clone());
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            // Removed while running: fall back to the built-in command without recreating it.
            for panel in panels {
                panel.update(|s, _| s.config = network::config::Config::default());
            }
        }
        Err(err) => eprintln!("omn-bar: {err}"),
    }
}

/// Repaints every bar with the names file's rules, or the derived names when the file is gone.
fn reload_names(bars: &[OverlayHandle<Bar>]) {
    match apps::read() {
        Ok((next, warnings)) => {
            for warning in warnings {
                eprintln!("omn-bar: {warning}");
            }
            let next = Arc::new(next);
            for bar in bars {
                let next = next.clone();
                bar.update(move |s, _| {
                    s.names = next.clone();
                    // The new rules may name new icons, so decode them before the next view.
                    if let Some(waker) = s.waker.clone() {
                        s.icons.load(waker, s.scale, &s.names);
                    }
                });
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            for bar in bars {
                bar.update(|s, _| {
                    s.names = Arc::new(apps::Names::default());
                    s.icons = apps::Icons::default();
                });
            }
        }
        Err(err) => eprintln!("omn-bar: {err}"),
    }
}

/// Re-rasterizes every bar's items from the file, or the shipped ones when the file is gone.
fn reload_items(bars: &[OverlayHandle<Bar>]) {
    let specs = match items_json::read() {
        Ok((specs, warnings)) => {
            for warning in warnings {
                eprintln!("omn-bar: {warning}");
            }
            specs
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => items::Specs::shipped(),
        Err(err) => {
            eprintln!("omn-bar: {err}");
            return;
        }
    };
    let specs = Arc::new(specs);
    for bar in bars {
        let specs = specs.clone();
        bar.update(move |s, _| {
            // The new list numbers its items from zero again, so the pointer state is stale.
            s.hovered = None;
            if let Some(waker) = s.waker.clone() {
                s.items.load(waker, s.scale, (*specs).clone());
            }
            s.specs = specs.clone();
        });
    }
}

fn target(display: &Display) -> DisplayTarget {
    match &display.id {
        Some(id) => DisplayTarget::Id(id.clone()),
        None => DisplayTarget::Primary,
    }
}

/// Whether this process owns the battery and network providers. A headless snapshot, or a
/// `--scene` that pins the state even without one, must keep the scene it was given.
fn starts_providers(headless: bool, args: impl IntoIterator<Item = String>) -> bool {
    !headless && !args.into_iter().any(|arg| arg == "--scene")
}

fn epoch_ms() -> i64 {
    rune::time::system_now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

/// The wall clock as the OS time zone reads it, kept as the strings the bar draws.
struct Clock {
    minute: i64,
    /// `11:41`, in the right region and in the centre pill.
    time: String,
    /// `TUE`, in the centre group: three uppercase letters, the usual short name.
    weekday: String,
    /// `DEC`, above the weekday in the centre group, in the same three-letter style.
    month: String,
    /// `01`, in the centre group.
    day: String,
}

impl Clock {
    fn now() -> Clock {
        Clock::at(epoch_ms().div_euclid(60_000))
    }

    fn at(minute: i64) -> Clock {
        Clock::from(minute, LocalTime::at(minute * 60_000))
    }

    fn from(minute: i64, local: LocalTime) -> Clock {
        let weekday_idx = weekday(&local);
        Clock {
            minute,
            time: format!("{:02}:{:02}", local.hour, local.minute),
            weekday: i18n::short_weekday(weekday_idx),
            month: i18n::short_month(local.month as usize - 1),
            day: format!("{:02}", local.day),
        }
    }

    /// Re-reads the date names in the active language, keeping the same minute.
    fn relabel(&mut self) {
        let local = LocalTime::at(self.minute * 60_000);
        self.weekday = i18n::short_weekday(weekday(&local));
        self.month = i18n::short_month(local.month as usize - 1);
    }
}

/// 0 = Sunday, from the date alone (1970-01-01 was a Thursday).
fn weekday(local: &LocalTime) -> i64 {
    let (mut year, month, day) = (local.year as i64, local.month as i64, local.day as i64);
    if month <= 2 {
        year -= 1;
    }
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146_097 + doe - 719_468 + 4).rem_euclid(7)
}

fn scene_battery_85(s: &mut Bar) {
    s.battery.reading = Some(battery::Reading {
        capacity: 85,
        status: battery::Status::Discharging,
        power: 6.2,
    });
}

fn scene_battery_15(s: &mut Bar) {
    s.battery.reading = Some(battery::Reading {
        capacity: 15,
        status: battery::Status::Discharging,
        power: 5.4,
    });
}

fn scene_battery_5(s: &mut Bar) {
    s.battery.reading = Some(battery::Reading {
        capacity: 5,
        status: battery::Status::Discharging,
        power: 4.8,
    });
}

fn scene_battery_charging(s: &mut Bar) {
    s.battery.reading = Some(battery::Reading {
        capacity: 42,
        status: battery::Status::Charging,
        power: 18.4,
    });
}

fn scene_battery_plugged(s: &mut Bar) {
    s.battery.reading = Some(battery::Reading {
        capacity: 80,
        status: battery::Status::Plugged,
        power: 0.0,
    });
}

fn scene_battery_full(s: &mut Bar) {
    s.battery.reading = Some(battery::Reading {
        capacity: 100,
        status: battery::Status::Full,
        power: 0.0,
    });
}

fn network_wifi(bars: u8, connectivity: network::Connectivity) -> network::Kind {
    network::Kind::Wifi {
        ssid: "AGUIBAL-5.8Ghz".to_owned(),
        iface: "wlo1".to_owned(),
        mhz: 5180,
        bars,
        secured: true,
        connectivity,
    }
}

fn scene_network_3(s: &mut Bar) {
    s.network.snapshot.kind = network_wifi(3, network::Connectivity::Full);
}

fn scene_network_2(s: &mut Bar) {
    s.network.snapshot.kind = network_wifi(2, network::Connectivity::Full);
}

fn scene_network_1(s: &mut Bar) {
    s.network.snapshot.kind = network_wifi(1, network::Connectivity::Full);
}

fn scene_network_0(s: &mut Bar) {
    s.network.snapshot.kind = network_wifi(0, network::Connectivity::Full);
}

fn scene_network_connecting(s: &mut Bar) {
    s.network.snapshot.kind = network_wifi(2, network::Connectivity::Full);
    s.network.snapshot.attempt = Some(network::Attempt {
        active: network::Path::try_from("/org/freedesktop/NetworkManager/ActiveConnection/1")
            .expect("a valid object path"),
        ssid: Some("AGUIBAL-5.8Ghz".to_owned()),
        mhz: Some(5180),
        bars: Some(2),
        secured: true,
        created: None,
    });
}

fn scene_network_off(s: &mut Bar) {
    s.network.snapshot.kind = network::Kind::Disconnected { wireless: false };
}

fn scene_network_ethernet(s: &mut Bar) {
    s.network.snapshot.kind = network::Kind::Ethernet {
        iface: Some("enp1s0".to_owned()),
    };
}

fn scene_network_limited(s: &mut Bar) {
    s.network.snapshot.kind = network_wifi(3, network::Connectivity::Limited);
}

fn scene_network_unavailable(s: &mut Bar) {
    s.network.snapshot.kind = network::Kind::Unavailable;
}

/// A demo access point path for the headless panel scenes.
fn ap(n: u8) -> network::Path {
    network::Path::try_from(format!("/org/freedesktop/NetworkManager/AccessPoint/{n}").as_str())
        .expect("a literal object path")
}

/// What the headless panel draws before a scene changes it: the connected network and three
/// others, one of them locked.
fn panel_demo() -> network::PanelData {
    let current = network::Network {
        ssid: "AGUIBAL-5.8Ghz".to_owned(),
        ap: ap(1),
        strength: 51,
        bars: 2,
        mhz: 5260,
        secured: true,
        profile: Some(
            network::Path::try_from("/org/freedesktop/NetworkManager/Settings/2")
                .expect("a literal object path"),
        ),
    };
    network::PanelData {
        networks: vec![
            current.clone(),
            network::Network {
                ssid: "Casa".to_owned(),
                ap: ap(2),
                strength: 88,
                bars: 3,
                mhz: 2437,
                secured: true,
                profile: Some(
                    network::Path::try_from("/org/freedesktop/NetworkManager/Settings/3")
                        .expect("a literal object path"),
                ),
            },
            network::Network {
                ssid: "Cafe-Guest".to_owned(),
                ap: ap(3),
                strength: 60,
                bars: 2,
                mhz: 5180,
                secured: true,
                profile: None,
            },
            network::Network {
                ssid: "Plaza".to_owned(),
                ap: ap(4),
                strength: 30,
                bars: 1,
                mhz: 2412,
                secured: false,
                profile: None,
            },
        ],
        known: vec![
            network::Known {
                ssid: current.ssid.clone(),
                profile: network::Path::try_from("/org/freedesktop/NetworkManager/Settings/2")
                    .expect("a literal object path"),
                secured: true,
            },
            network::Known {
                ssid: "Casa".to_owned(),
                profile: network::Path::try_from("/org/freedesktop/NetworkManager/Settings/3")
                    .expect("a literal object path"),
                secured: true,
            },
            network::Known {
                ssid: "Oficina".to_owned(),
                profile: network::Path::try_from("/org/freedesktop/NetworkManager/Settings/4")
                    .expect("a literal object path"),
                secured: true,
            },
        ],
        current: Some(network::Current {
            ssid: current.ssid.clone(),
            mhz: current.mhz,
            bars: current.bars,
            secured: current.secured,
            active: network::Path::try_from("/org/freedesktop/NetworkManager/ActiveConnection/2")
                .expect("a literal object path"),
            device: network::Path::try_from("/org/freedesktop/NetworkManager/Devices/3")
                .expect("a literal object path"),
        }),
        dns: network::DnsInfo {
            servers: vec!["192.168.1.1".to_owned()],
            automatic: true,
            editable: true,
            ..network::DnsInfo::default()
        },
        scanning: false,
        unavailable: false,
        wireless: true,
        attempt: None,
        outcome: None,
    }
}

/// The panel's demo state for `--window omn-bar-panel`; the live bar never creates it.
fn panel_init() -> network::panel::State {
    let mut state = network::panel::State::for_display(
        palette::Palette::default(),
        network::config::Config::default(),
        network::provider::Commands::detached(),
        network::provider::Interest::default(),
        None,
        settings::Borders::detached(true),
    );
    state.data = panel_demo();
    state
}

fn scene_panel_list(state: &mut network::panel::State) {
    state.data = panel_demo();
}

fn scene_panel_secret(state: &mut network::panel::State) {
    state.data = panel_demo();
    state.expanded = Some(ap(3));
    state.secret = rune::TextEdit::new("hunter2!");
}

fn scene_panel_connecting(state: &mut network::panel::State) {
    state.data = panel_demo();
    state.data.attempt = Some(network::Attempt {
        active: network::Path::try_from("/org/freedesktop/NetworkManager/ActiveConnection/9")
            .expect("a literal object path"),
        ssid: Some("Cafe-Guest".to_owned()),
        mhz: Some(5180),
        bars: Some(2),
        secured: true,
        created: None,
    });
}

fn scene_panel_error(state: &mut network::panel::State) {
    state.data = panel_demo();
    state.error = Some((
        ap(3),
        "Couldn't connect; check the password".to_owned(),
    ));
}

fn scene_panel_scanning(state: &mut network::panel::State) {
    state.data = panel_demo();
    state.data.scanning = true;
}

fn scene_panel_details(state: &mut network::panel::State) {
    state.data = panel_demo();
    state.view = network::panel::PanelView::Details;
    state.details = network::panel::DetailsState::Connected;
}

fn scene_panel_details_portal(state: &mut network::panel::State) {
    state.data = panel_demo();
    state.view = network::panel::PanelView::Details;
    state.details = network::panel::DetailsState::Portal;
}

fn scene_panel_details_custom(state: &mut network::panel::State) {
    state.data = panel_demo();
    state.view = network::panel::PanelView::Details;
    state.details = network::panel::DetailsState::Connected;
    state.dns_editing = true;
    state.dns_custom = rune::TextEdit::new("1.1.1.1, 1.0.0.1");
}

/// The toggle's headless preview, one state per scene; `--window omn-bar-toggle` renders it.
#[derive(Clone, Copy, Default)]
struct TogglePreview {
    on: bool,
    dark: bool,
}

fn toggle_preview_init() -> TogglePreview {
    TogglePreview::default()
}

fn toggle_preview(state: &TogglePreview, _cx: &mut Cx<TogglePreview>) -> El {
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
const TOGGLE_SCENES: &[(&str, fn(&mut TogglePreview))] = &[
    ("toggle-dark-off", scene_toggle_dark_off),
    ("toggle-dark-on", scene_toggle_dark_on),
    ("toggle-light-off", scene_toggle_light_off),
    ("toggle-light-on", scene_toggle_light_on),
];

/// The volume icon's headless preview; `--window omn-bar-volume` renders it enlarged.
fn volume_preview_init() -> palette::Palette {
    palette::Palette::default()
}

fn volume_preview(state: &palette::Palette, _cx: &mut Cx<palette::Palette>) -> El {
    let colors = state.colors(true);
    col()
        .w_full()
        .h_full()
        .items_center()
        .justify_center()
        .fill(rune::color::hex("#0b1620").unwrap())
        .child(volume::view(&colors, volume::ARCS))
}

/// The volume icon's headless scenes; `--window omn-bar-volume --scene volume` renders one.
const VOLUME_SCENES: &[(&str, fn(&mut palette::Palette))] = &[("volume", |_| {})];

/// The device glyphs' headless preview: all three on the bar's ground, enlarged by `--scale`;
/// `--window omn-bar-device-icons` renders it.
fn device_icons_preview(state: &palette::Palette, _cx: &mut Cx<palette::Palette>) -> El {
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

const DEVICE_ICON_SCENES: &[(&str, fn(&mut palette::Palette))] = &[("device-icons", |_| {})];

/// The control card's headless preview; `--window omn-bar-controls` renders it.
fn controls_preview_init() -> control_center::State {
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
const CONTROL_SCENES: &[(&str, fn(&mut control_center::State))] = &[
    ("controls-off", scene_controls_off),
    ("controls-on", scene_controls_on),
    ("controls-language", scene_controls_language),
];

/// The sound card's headless preview; `--window omn-bar-sound` renders it over the bar's ground.
fn sound_preview_init() -> sound::State {
    let mut state = sound::State::for_display(
        palette::Palette::default(),
        settings::Borders::detached(true),
        audio::provider::Commands::detached(),
        Some(vec!["pavucontrol".to_owned()]),
    );
    state.available = true;
    state.sinks = sound_preview_sinks();
    state.default_sink = "alsa_output.pci".to_owned();
    state.sources = sound_preview_sources();
    state.default_source = "alsa_input.pci".to_owned();
    state.input = Some(audio::InputLevel {
        volume: 62.0,
        muted: false,
    });
    state.input_volume = 62.0;
    state.input_muted = false;
    state
}

/// The three outputs the Phase 1 card drew, now as the server would report them.
fn sound_preview_sinks() -> Vec<audio::Sink> {
    [
        (
            "alsa_output.pci",
            "Built-in Speakers",
            device_icon::DeviceIcon::Speaker,
        ),
        (
            "bluez_output",
            "Bluetooth Headphones",
            device_icon::DeviceIcon::Headphones,
        ),
        (
            "alsa_output.pci.hdmi-stereo",
            "HDMI / DisplayPort",
            device_icon::DeviceIcon::Monitor,
        ),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (name, description, icon))| audio::Sink {
        index: index as u32,
        name: name.to_owned(),
        description: description.to_owned(),
        icon,
    })
    .collect()
}

fn scene_sound(state: &mut sound::State) {
    state.volume = sound::DEFAULT_VOLUME;
    state.muted = false;
}

fn scene_sound_muted(state: &mut sound::State) {
    state.volume = sound::DEFAULT_VOLUME;
    state.muted = true;
}

/// The input's muted snapshot: the slashed glyph, the dimmed fill and the same level, so the
/// two states can be compared side by side.
fn scene_sound_input_muted(state: &mut sound::State) {
    state.input_muted = true;
    state.input = Some(audio::InputLevel {
        volume: state.input_volume,
        muted: true,
    });
}

/// The two microphones the `Input` preview lists; the odd USB one checks the row is not
/// hard-coded to the real machine's built-in card.
fn sound_preview_sources() -> Vec<audio::Source> {
    [
        ("alsa_input.pci", "Internal Microphone"),
        ("alsa_input.usb", "USB Microphone"),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (name, description))| audio::Source {
        index: (index + 1) as u32,
        name: name.to_owned(),
        description: description.to_owned(),
    })
    .collect()
}

fn sound_preview(state: &sound::State, cx: &mut Cx<sound::State>) -> El {
    let dark = cx.system_dark();
    let bg = if dark { "#0b1620" } else { "#f2f2f4" };
    col()
        .w_full()
        .h_full()
        .items_center()
        .justify_center()
        .padding(16.0)
        .fill(rune::color::hex(bg).expect("a six-digit colour literal"))
        .child(sound::view(state, cx))
}

/// The sound card's headless scenes; `--window omn-bar-sound --scene panel-sound*`.
const SOUND_SCENES: &[(&str, fn(&mut sound::State))] = &[
    ("panel-sound", scene_sound),
    ("panel-sound-muted", scene_sound_muted),
    ("panel-sound-input-muted", scene_sound_input_muted),
];

/// The slider's headless preview: one value on the bar's ground, for the geometry snapshots.
#[derive(Clone, Copy)]
struct SliderPreview {
    value: f32,
}

fn slider_preview_init() -> SliderPreview {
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

fn slider_preview(state: &SliderPreview, cx: &mut Cx<SliderPreview>) -> El {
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
const SLIDER_SCENES: &[(&str, fn(&mut SliderPreview))] = &[
    ("slider-0", scene_slider_0),
    ("slider-18", scene_slider_18),
    ("slider-65", scene_slider_65),
    ("slider-100", scene_slider_100),
];

/// The wheel's headless preview: one meter over the bar's ground, enlarged by `--scale`.
#[derive(Clone)]
struct WheelPreview {
    meter: wheel::WheelMeter,
    dark: bool,
}

fn wheel_preview_init() -> WheelPreview {
    WheelPreview {
        meter: wheel::WheelMeter::rest(wheel::CPU_LABEL, wheel::CPU_VALUE),
        dark: true,
    }
}

fn wheel_preview(state: &WheelPreview, _cx: &mut Cx<WheelPreview>) -> El {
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
const WHEEL_SCENES: &[(&str, fn(&mut WheelPreview))] = &[
    ("wheel-dark-0", scene_wheel_dark_0),
    ("wheel-dark-7", scene_wheel_dark_7),
    ("wheel-dark-63", scene_wheel_dark_63),
    ("wheel-dark-63-5", scene_wheel_dark_63_5),
    ("wheel-dark-64", scene_wheel_dark_64),
    ("wheel-dark-100", scene_wheel_dark_100),
    ("wheel-light-63", scene_wheel_light_63),
];

/// The panel's headless scenes; `--window omn-bar-panel --scene panel-*` renders one.
const PANEL_SCENES: &[(&str, fn(&mut network::panel::State))] = &[
    ("panel-list", scene_panel_list),
    ("panel-secret", scene_panel_secret),
    ("panel-connecting", scene_panel_connecting),
    ("panel-error", scene_panel_error),
    ("panel-scanning", scene_panel_scanning),
    ("panel-details", scene_panel_details),
    ("panel-details-portal", scene_panel_details_portal),
    ("panel-details-custom", scene_panel_details_custom),
];

/// The headless states `--scene battery-*` and `--scene network-*` render; `--crop` keeps one
/// module alone.
#[allow(clippy::type_complexity)]
const SCENES: &[(&str, fn(&mut Bar))] = &[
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wheel_away_from_the_user_raises_the_volume_and_toward_it_lowers() {
        assert!(matches!(
            wheel_step(1.0),
            Some(audio::provider::Command::WheelUp)
        ));
        assert!(matches!(
            wheel_step(-1.0),
            Some(audio::provider::Command::WheelDown)
        ));
        assert!(wheel_step(0.0).is_none(), "no movement, no command");
    }

    #[test]
    fn the_icon_shows_three_arcs_when_audio_is_unavailable() {
        assert_eq!(
            bar_arcs(audio::Level {
                volume: 0.0,
                muted: true,
                available: false
            }),
            3
        );
    }

    #[test]
    fn the_icon_follows_the_same_ranges_as_the_panel() {
        for volume in [0.0, 1.0, 33.0, 34.0, 66.0, 67.0, 100.0, 120.0] {
            assert_eq!(
                bar_arcs(audio::Level {
                    volume,
                    muted: false,
                    available: true
                }),
                sound::visible_arcs(volume, false),
                "volume {volume}"
            );
        }
        assert_eq!(
            bar_arcs(audio::Level {
                volume: 80.0,
                muted: true,
                available: true
            }),
            0
        );
    }

    #[test]
    fn the_clock_reads_the_zone_offset_it_is_given() {
        // 2026-12-01T09:41:00Z read two hours east.
        let clock = Clock::from(29_935_301, LocalTime::at_offset(1_796_118_060_000, 7_200));
        assert_eq!(clock.time, "11:41");
        assert_eq!(clock.weekday, "TUE");
        assert_eq!(clock.month, "DEC");
        assert_eq!(clock.day, "01");
    }

    #[test]
    fn a_scene_keeps_its_own_state() {
        let no_args = || std::iter::empty::<String>();
        assert!(starts_providers(false, no_args()));
        assert!(!starts_providers(true, no_args()));
        assert!(!starts_providers(false, ["--scene".to_owned()]));
        assert!(!starts_providers(
            false,
            ["--scene".to_owned(), "battery-85".to_owned()]
        ));
    }

    #[test]
    fn the_weekday_is_a_three_letter_uppercase_abbreviation() {
        // 2026-11-29T00:00:00Z was a Sunday; walk one week from there.
        let sunday = 1_795_910_400_000_i64;
        let expected = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];
        for (index, name) in expected.iter().enumerate() {
            let ms = sunday + index as i64 * 86_400_000;
            let clock = Clock::from(ms / 60_000, LocalTime::at_offset(ms, 0));
            assert_eq!(&clock.weekday, name, "day {index}");
        }
    }

    #[test]
    fn the_month_is_a_three_letter_uppercase_abbreviation() {
        // The first of each month in 2026, at 00:00 UTC.
        let starts = [
            (1_767_225_600_000_i64, "JAN"),
            (1_769_904_000_000, "FEB"),
            (1_772_323_200_000, "MAR"),
            (1_775_001_600_000, "APR"),
            (1_777_593_600_000, "MAY"),
            (1_780_272_000_000, "JUN"),
            (1_782_864_000_000, "JUL"),
            (1_785_542_400_000, "AUG"),
            (1_788_220_800_000, "SEP"),
            (1_790_812_800_000, "OCT"),
            (1_793_491_200_000, "NOV"),
            (1_796_083_200_000, "DEC"),
        ];
        for (ms, month) in starts {
            let clock = Clock::from(ms / 60_000, LocalTime::at_offset(ms, 0));
            assert_eq!(clock.month, month, "{month}");
        }
    }

    #[test]
    fn weekday_matches_known_dates() {
        let weekday_of = |ms| weekday(&LocalTime::at_offset(ms, 0));
        assert_eq!(weekday_of(0), 4, "1970-01-01 was a Thursday");
        assert_eq!(weekday_of(1_796_083_200_000), 2, "2026-12-01 was a Tuesday");
        assert_eq!(weekday_of(951_782_400_000), 2, "2000-02-29 was a Tuesday");
        assert_eq!(weekday_of(1_709_251_200_000), 5, "2024-03-01 was a Friday");
    }

    #[test]
    fn every_card_hangs_the_same_gap_below_the_bar() {
        // An icon's rect sits inside the bar, shorter than the 33 pt glass; the strip spans it.
        let rect = [1292.2, 6.0, 24.0, 24.0];
        let strip = under_bar(rect);
        assert_eq!(strip, [rect[0], 0.0, rect[2], SURFACE]);

        let placed = [
            network::panel::placement(strip, 1920.0),
            control_center::placement(strip, 1920.0),
            sound::placement(strip, 1920.0),
        ]
        .map(|p| match p {
            rune::OverlayPlacement::Rect { x, y, width, .. } => (x.round(), y.round(), (x + width).round()),
            _ => panic!("the cards open as rects"),
        });
        for (_x, y, right) in placed {
            assert_eq!(y, (SURFACE + sound::PANEL_GAP).round(), "same gap");
            assert_eq!(right, placed[0].2, "same right inset");
            assert_eq!(right, (1920.0 - sound::PANEL_GAP).round());
        }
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
    fn the_wheels_are_inset_and_sit_just_left_of_the_sound_icon() {
        let mut rt = rune::Runtime::new(
            init(),
            view,
            (1280.0, WINDOW_H),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let cpu = rt
            .presented("wheel-cpu")
            .expect("the CPU wheel renders")
            .0;
        let ram = rt
            .presented("wheel-ram")
            .expect("the RAM wheel renders")
            .0;
        let cpu_label = rt
            .presented("label-cpu")
            .expect("the CPU label renders")
            .0;
        let ram_label = rt
            .presented("label-ram")
            .expect("the RAM label renders")
            .0;
        let sound = rt
            .presented("sound")
            .expect("the sound icon renders")
            .0;
        assert_eq!(
            cpu[1],
            wheel::WHEEL_V_MARGIN,
            "the CPU wheel leaves the top margin"
        );
        assert_eq!(
            cpu[1] + cpu[3],
            SURFACE - wheel::WHEEL_V_MARGIN,
            "the CPU wheel leaves the same margin below"
        );
        assert_eq!(cpu[3], wheel::WHEEL_H, "the CPU window is BAR_H less both margins");
        assert_eq!(
            ram[1],
            wheel::WHEEL_V_MARGIN,
            "the RAM wheel leaves the top margin"
        );
        assert_eq!(
            ram[1] + ram[3],
            SURFACE - wheel::WHEEL_V_MARGIN,
            "the RAM wheel leaves the same margin below"
        );
        assert_eq!(ram[3], wheel::WHEEL_H, "the RAM window is BAR_H less both margins");
        assert!(
            (ram[0] - (cpu[0] + cpu[2]) - wheel::WHEEL_WHEEL_GAP).abs() < 1e-3,
            "the two wheels meet at the centre with the hairline gap"
        );
        assert!(
            (cpu[0] - (cpu_label[0] + cpu_label[2]) - wheel::WHEEL_LABEL_GAP).abs() < 1e-2,
            "the CPU label sits left of its wheel at the label gap"
        );
        assert!(
            (ram_label[0] - (ram[0] + ram[2]) - wheel::WHEEL_LABEL_GAP).abs() < 1e-2,
            "the RAM label sits right of its wheel at the label gap"
        );
        assert!(
            cpu_label[0] > 640.0,
            "the block sits in the right status zone"
        );
        assert!(
            ram_label[0] + ram_label[2] < sound[0],
            "the wheels stay left of the sound icon"
        );
        assert!(
            sound[0] - (ram_label[0] + ram_label[2]) < 16.0,
            "the wheels sit immediately left of the sound icon"
        );
    }

    #[test]
    fn the_control_button_closes_the_status_row_right_of_the_battery() {
        let mut rt = rune::Runtime::new(
            init(),
            view,
            (1280.0, WINDOW_H),
            rune::Env::new(true, 1.0),
        );
        rt.state.battery.reading = Some(battery::Reading {
            capacity: 85,
            status: battery::Status::Discharging,
            power: 6.2,
        });
        rt.frame(0.0);
        let battery = rt.presented("battery").expect("the battery renders").0;
        let controls = rt.presented("controls").expect("the control button renders").0;
        assert!(
            controls[0] >= battery[0] + battery[2],
            "the control button sits right of the battery"
        );
        assert!(
            controls[0] + controls[2] > battery[0] + battery[2],
            "the control button is the rightmost status item"
        );
        assert!(
            (controls[0] + controls[2] - (1280.0 - EDGE_X)).abs() < 1.0,
            "the control button ends at the bar's right inset"
        );
    }

    #[test]
    fn the_day_sits_left_of_the_stacked_month_and_weekday() {
        let mut rt = rune::Runtime::new(
            init(),
            view,
            (1280.0, WINDOW_H),
            rune::Env::new(true, 1.0),
        );
        // 2026-12-01T09:41:00Z, so the group reads DEC / TUE / 01.
        let clock = Clock::from(
            1_796_118_060_000 / 60_000,
            LocalTime::at_offset(1_796_118_060_000, 0),
        );
        rt.state.clock = clock;
        rt.frame(0.0);
        let day = rt.presented("date-day").expect("the day renders").0;
        let month = rt.presented("date-month").expect("the month renders").0;
        let weekday = rt.presented("date-weekday").expect("the weekday renders").0;
        assert!(
            day[0] + day[2] < month[0],
            "the day sits left of the stacked labels"
        );
        assert!(
            month[1] + month[3] <= weekday[1],
            "the month sits above the weekday"
        );
        assert!(
            (month[0] - weekday[0]).abs() < 0.5,
            "the month and weekday share a left edge"
        );
    }

    #[test]
    fn the_month_is_quieter_and_tighter_than_the_weekday() {
        let mut rt = rune::Runtime::new(
            init(),
            view,
            (1280.0, WINDOW_H),
            rune::Env::new(true, 1.0),
        );
        rt.state.clock = Clock::from(
            1_796_118_060_000 / 60_000,
            LocalTime::at_offset(1_796_118_060_000, 0),
        );
        rt.frame(0.0);
        let month = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("date-month"))
            .expect("the month renders");
        let weekday = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("date-weekday"))
            .expect("the weekday renders");
        let month_ink = month.text_color.expect("the month has ink");
        let weekday_ink = weekday.text_color.expect("the weekday has ink");
        assert!(
            month_ink.luminance() < weekday_ink.luminance(),
            "the month ink is dimmer than the weekday's"
        );
        let month_h = month.text_size.expect("the month has a text box")[1];
        let weekday_h = weekday.text_size.expect("the weekday has a text box")[1];
        assert_eq!(month_h, weekday_h, "both labels share one line height");
        assert!(
            month_h < 11.0,
            "the two lines sit closer than the default leading"
        );
    }

    #[test]
    fn the_status_row_has_no_date_between_bluetooth_and_the_cpu() {
        let mut rt = rune::Runtime::new(
            init(),
            view,
            (1280.0, WINDOW_H),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let texts: Vec<String> = rt
            .elements()
            .into_iter()
            .filter(|element| element.role == "text")
            .filter_map(|element| element.text)
            .collect();
        let bluetooth = texts
            .iter()
            .position(|text| text == &i18n::t(Msg::BarBluetooth))
            .expect("the bluetooth button renders");
        assert_eq!(
            texts.get(bluetooth + 1).map(String::as_str),
            Some(wheel::CPU_LABEL),
            "the CPU label follows the bluetooth button, texts: {texts:?}"
        );
        assert!(
            rt.presented("status-divider").is_some(),
            "one divider still separates the button from the wheels"
        );
    }

    #[test]
    fn the_bar_starts_blank_until_the_sampler_publishes() {
        let mut rt = rune::Runtime::new(
            init(),
            view,
            (1280.0, WINDOW_H),
            rune::Env::new(true, 1.0),
        );
        rt.poll = Some(poll);
        rt.frame(0.0);
        assert_eq!(rt.state.usage, usage::Reading::default());
        assert!(rt.state.wheels.cpu.meter().blank, "the CPU starts on --");
        assert!(rt.state.wheels.ram.meter().blank, "the RAM starts on --");

        rt.state.usage = usage::Reading {
            cpu: Some(20),
            ram: Some(69),
        };
        rt.frame(0.1);
        let cpu = rt.state.wheels.cpu.meter();
        let ram = rt.state.wheels.ram.meter();
        assert!(!cpu.blank && !ram.blank);
        assert_eq!((cpu.value, ram.value), (20, 69));
    }

    #[test]
    fn a_resting_bar_does_not_redraw_for_the_wheels() {
        let mut rt = rune::Runtime::new(
            init(),
            view,
            (1280.0, WINDOW_H),
            rune::Env::new(true, 1.0),
        );
        rt.poll = Some(poll);
        for step in 0..10 {
            rt.frame(step as f64 / 60.0);
        }
        let commits = rt.stats.commits;
        for step in 10..40 {
            rt.frame(step as f64 / 60.0);
        }
        assert_eq!(rt.stats.commits, commits, "no wheel animates at rest");
    }

    /// The belt's rows are appended farthest-first, so their child order changes every frame of
    /// a spin. Each row must keep its own box: the value, top to bottom, has to stay increasing.
    #[test]
    fn the_rows_keep_their_places_while_the_belt_moves() {
        for (from, to) in [(99, 7), (24, 99), (75, 87), (63, 64)] {
            let mut bar = init();
            bar.wheels = wheel::Deck::new(from, from);
            assert!(bar.wheels.set(to, to, 0.0));
            let mut rt = rune::Runtime::new(
                bar,
                view,
                (1280.0, WINDOW_H),
                rune::Env::new(true, 1.0),
            );
            rt.poll = Some(poll);
            let mut now = 0.0;
            while now < 2.0 {
                rt.frame(now);
                // Read the rows from the element tree, not from keys, so the test also covers
                // the reconciler pairing each value with its own box.
                let mut rows: Vec<(f32, i32)> = rt
                    .elements()
                    .into_iter()
                    .filter(|element| {
                        !element.exiting
                            && element.opacity > 0.0
                            && element.path.starts_with("wheel-cpu/")
                    })
                    .filter_map(|element| {
                        let value = element.text.as_deref()?.parse::<i32>().ok()?;
                        Some((element.rect[1], value))
                    })
                    .collect();
                rows.sort_by(|a, b| a.0.total_cmp(&b.0));
                for pair in rows.windows(2) {
                    assert_eq!(
                        pair[1].1,
                        (pair[0].1 + 1) % wheel::WHEEL_VALUES,
                        "{from}->{to} at {now:.3}s: {} sits above {}",
                        pair[0].1,
                        pair[1].1
                    );
                }
                now += 1.0 / 60.0;
            }
        }
    }

    #[test]
    fn a_spin_redraws_until_it_lands_and_then_rests() {
        let mut bar = init();
        bar.wheels.cpu.set(64, 0.0);
        // The sampler is the source of truth the poll retargets from; keep it in step with the
        // wheel this test drives by hand.
        bar.usage.cpu = Some(64);
        let mut rt = rune::Runtime::new(bar, view, (1280.0, WINDOW_H), rune::Env::new(true, 1.0));
        rt.poll = Some(poll);
        rt.frame(0.0);
        let started = rt.stats.commits;
        let mut now = 0.1;
        rt.frame(now);
        assert!(rt.stats.commits > started, "the spin redraws while it runs");
        // The reel's own timing decides how long the spin takes; wait for it rather than assume.
        while rt.state.wheels.spinning() && now < 5.0 {
            now += 1.0 / 60.0;
            rt.frame(now);
        }
        assert!(!rt.state.wheels.spinning(), "the spin lands");
        let landed = rt.stats.commits;
        for step in 0..10 {
            rt.frame(now + 1.0 + step as f64 / 60.0);
        }
        assert_eq!(rt.stats.commits, landed, "once landed, the bar rests");
    }

    /// An active workspace with no windows: the title half draws the empty-state greeting.
    fn empty_model() -> niri::Model {
        niri::Model {
            workspaces: vec![niri::Workspace {
                id: 1,
                idx: 1,
                name: None,
                output: "eDP-1".to_owned(),
                active: true,
                focused: true,
                urgent: false,
            }],
            ..niri::Model::default()
        }
    }

    #[test]
    fn an_empty_workspace_greets_with_helloworld() {
        let mut rt = rune::Runtime::new(
            init(),
            view,
            (1280.0, WINDOW_H),
            rune::Env::new(true, 1.0),
        );
        rt.state.model = Arc::new(empty_model());
        rt.frame(0.0);
        let tree = rt.accessibility_json();
        let mut names = Vec::new();
        accessibility_names(&tree, &mut names);
        assert!(names.iter().any(|name| name == "HelloWorld"), "{names:?}");
    }

    #[test]
    fn the_bluetooth_icon_sits_immediately_before_the_wifi_fan() {
        let mut rt = rune::Runtime::new(
            init(),
            view,
            (1280.0, WINDOW_H),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let tree = rt.accessibility_json();
        let mut names = Vec::new();
        accessibility_names(&tree, &mut names);
        let bluetooth = names
            .iter()
            .position(|name| name == "Bluetooth")
            .expect("the Bluetooth icon renders");
        let fan = names
            .iter()
            .position(|name| {
                name.starts_with("Wi-Fi ")
                    || name == "Wi-Fi off"
                    || name == "Disconnected"
                    || name == "NetworkManager unavailable"
            })
            .expect("the Wi-Fi fan renders");
        assert_eq!(
            fan,
            bluetooth + 1,
            "immediately before the fan, names: {names:?}"
        );
    }

    #[test]
    fn the_temporary_bluetooth_button_launches_bluetuith_in_a_float() {
        assert_eq!(
            i18n::t(Msg::BarBluetooth),
            "bluetooth",
            "the English catalog keeps today's label"
        );
        assert_eq!(
            BLUETOOTH_COMMAND,
            [
                "alacritty",
                "--class",
                "bluetui-float",
                "-e",
                "bluetuith"
            ]
        );
    }

    #[test]
    fn opening_one_popup_closes_the_other_two() {
        for keep in [Popup::Wifi, Popup::Controls, Popup::Sound] {
            let closed: Vec<Popup> = [Popup::Wifi, Popup::Controls, Popup::Sound]
                .into_iter()
                .filter(|popup| popup.is_closed_by(keep))
                .collect();
            assert_eq!(closed.len(), 2, "opening {keep:?} closes the other two");
            assert!(!keep.is_closed_by(keep), "opening keeps its own popup");
        }
        // The pair that prompted the rule: the sound panel and the Wi-Fi panel never coexist.
        assert!(Popup::Wifi.is_closed_by(Popup::Sound));
        assert!(Popup::Sound.is_closed_by(Popup::Wifi));
    }
}
