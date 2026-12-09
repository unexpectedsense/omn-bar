//! The bar's measurements and the text styles it draws with.

use rune::{Family, TextStyle};

/// Bar height in points, a touch taller than waybar's own bar; the glass is exactly this tall,
/// flush with the display edge.
pub(crate) const SURFACE: f32 = 33.0;
/// Room under the bar for tooltips. A Wayland surface clips to its own box, so a tooltip can only
/// drop below the bar if the surface reaches below it; this tail is transparent and takes no
/// input (`OverlayInput::Regions`), and the exclusive zone stays [`SURFACE`].
pub(crate) const TIP_ROOM: f32 = 76.0;
/// The overlay surface: the bar plus the tooltip tail.
pub(crate) const WINDOW_H: f32 = SURFACE + TIP_ROOM;

pub(crate) const CLOCK: TextStyle = TextStyle::new(12.5, 600.0)
    .family(Family::Named("Inter"))
    .features("'tnum' 1");
/// The launcher's glyph (U+F108, a desktop) comes from a Nerd Font: name the families that carry
/// it, or Rune draws its missing-glyph box with the code point. The list is tried in order and
/// falls back to the sans slot when none is installed.
pub(crate) const ICON: TextStyle =
    TextStyle::new(13.5, 400.0).family(Family::Named("CaskaydiaMono Nerd Font, Symbols Nerd Font"));
/// The desktop glyph covers its square more than the others do, so the first icon sets it a touch
/// smaller to match their weight, while Walker's mark carries less ink and can run a touch larger.
pub(crate) const ICON_FIRST: TextStyle = TextStyle { size: 12.0, ..ICON };
pub(crate) const ICON_WALKER: TextStyle = TextStyle { size: 16.0, ..ICON };
/// The control centre's icon: two toggles, off over on, like the reference glyph. The pair is
/// static, stands as tall as the Wi-Fi fan (13.4 pt) and is a touch narrower than a strict
/// proportional shrink, so the pills read slightly flatter.
pub(crate) const CONTROL_W: f32 = 16.5;
pub(crate) const CONTROL_H: f32 = 6.03;
pub(crate) const CONTROL_STACK_GAP: f32 = 1.34;
/// Temporary text button at the start of the status row: it stands in for waybar's Bluetooth
/// module until the bar's own Bluetooth arrives, then this button goes with it.
/// The button's small type: a step under the date label's 12 pt.
pub(crate) const BLUETOOTH_FONT: TextStyle = TextStyle::new(10.0, 500.0);
pub(crate) const BLUETOOTH_COMMAND: [&str; 5] = ["alacritty", "--class", "bluetui-float", "-e", "bluetuith"];
/// The bar's horizontal inset, shared by the first icon and the clock so both edges line up.
pub(crate) const EDGE_X: f32 = 12.0;
/// Workspaces are waybar's thin rounded lines: one per workspace, next to each other, narrow
/// when idle and about four times wider when that workspace holds the focus. The number is only
/// in the accessible name; a workspace line never shows one.
pub(crate) const WS_LINE_H: f32 = 4.5;
pub(crate) const WS_LINE_W: f32 = 12.0;
pub(crate) const WS_LINE_W_FOCUSED: f32 = 46.0;
/// Idle lines are the focused line's accent at a quieter alpha: one for workspaces with windows,
/// one for empty ones.
pub(crate) const WS_ALPHA_ACTIVE: f32 = 0.6;
pub(crate) const WS_ALPHA_EMPTY: f32 = 0.35;
/// Extra room on either side of the workspaces, on top of the row's own gap. The right side runs
/// wider on purpose: the group sits closer to the first icon than to Walker.
pub(crate) const WS_ROOM_L: f32 = 3.0;
pub(crate) const WS_ROOM_R: f32 = 13.5;
/// The invisible click area around a line, so a line a few points thin is still easy to hit.
pub(crate) const WS_HIT_H: f32 = 23.0;
/// Distance between two drawn items: about a quarter of the 21 pt the font icons keep from
/// drawing to drawing (6 pt of padding each side plus the row's 9 pt gap), so the three read as
/// one cluster while each keeps a comfortable target of its own.
pub(crate) const ITEM_GAP: f32 = 7.75;
/// What keeps Walker's drawing 21 pt from the first item's now that the items carry no padding of
/// their own: the row's 9 pt gap plus Walker's 6 pt padding, and this 6 pt on the cluster's side.
pub(crate) const ITEM_INSET: f32 = 6.0;
