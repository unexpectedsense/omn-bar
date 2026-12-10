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

pub(crate) use clock::{Clock, epoch_ms};

pub(crate) use bar::layout::{SURFACE, WINDOW_H};
pub(crate) use bar::Bar;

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
mod ui;
mod usage;
mod volume;
mod wheel;


fn main() {
    runtime::run();
}
