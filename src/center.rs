//! The centre group: the date, and a pill with the local time and the focused app.
//!
//! The date is two texts that share one baseline row (`Tuesday` in the secondary ink, `01` a
//! size up in the primary one), and the pill stacks a heavy time beside the app's name, split by
//! the seam the title half's left border draws. The halves only meet at that seam, never with a
//! gap, and each carries its own fill and ring so the two can read with different weight.
//! Everything here is set in the face waybar uses for its own bar (`FAMILY`), so the group reads
//! as part of the same desktop.

use rune::text::advance;
use rune::{El, Family, TextStyle, el, row, text};

use crate::palette;

/// Waybar's own face (`font-family` in its stylesheet), so the centre group sits in the same
/// family as the bar above it instead of the theme's sans.
const FAMILY: Family = Family::Named("CaskaydiaMono Nerd Font Propo");

/// `Tuesday`: the smallest text in the group.
const WEEKDAY: TextStyle = TextStyle::new(9.2, 500.0).family(FAMILY);
/// `01`: a size up, digits of one width.
const DAY: TextStyle = TextStyle::new(14.0, 600.0)
    .family(FAMILY)
    .features("'tnum' 1");
/// `23:18`: heavy, the anchor of the pill.
const TIME: TextStyle = TextStyle::new(18.3, 600.0)
    .family(FAMILY)
    .features("'tnum' 1")
    .tracking(0.7);
/// The app whose window has the focus: italic, quieter than the time.
const APP: TextStyle = TextStyle::new(11.3, 400.0).family(FAMILY).italic();
/// The empty workspace's greeting: the app's face with a touch more weight, so the placeholder
/// reads as a message rather than a missing name.
const HELLO: TextStyle = TextStyle { weight: 600.0, ..APP };

/// The pill's height, and the room each half keeps from its edge.
pub const PILL_H: f32 = 26.0;
const PILL_RADIUS: f32 = 6.0;
const HALF_PX: f32 = 10.0;
/// The app's dot and the distance from it to the name.
const APP_DOT: f32 = 12.0;
const APP_GAP: f32 = 8.0;
/// The distance between the weekday and the day, and from the date to the pill.
const DAY_GAP: f32 = 10.0;
const DATE_ROOM: f32 = 12.0;

/// The pill's outline width, left half: one point lands on a single device pixel at 1x and
/// snaps away at fractional scales, so it takes a point and a half to read as a real line.
const PILL_BORDER_W: f32 = 1.5;
/// The app half's outline, thicker than the clock half's and closing its left side too, so the
/// title side reads as the weightier piece.
const APP_BORDER_W: f32 = 2.5;

/// Which face the title half wears, from what its workspace holds. Colours for each one come from
/// the palette, so a theme can light the lone app or the empty workspace differently.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppState {
    /// Another window shares the workspace: the ordinary raised half.
    Normal,
    /// The focused window is the workspace's only one, so the half stands out.
    Alone,
    /// No window sits on the workspace: white with black ink by default.
    Empty,
}

/// The group the centre region draws: `weekday` and `day` as the date, then the pill with `time`
/// and the focused `app`. `app` is empty when no window has the focus, and the half then shows a
/// dash so the pill keeps its shape. `state` picks the title half's face, and with it the fill,
/// outline and ink the palette gives that state.
pub fn group(
    weekday: &str,
    day: &str,
    time: &str,
    app: &str,
    state: AppState,
    colors: &palette::Colors,
) -> El {
    // The whole date takes the app's ink, so the two read as one line beside the pill.
    let date = row()
        .items_center()
        .gap(DAY_GAP)
        .child(text(weekday.to_owned()).font(WEEKDAY).color(colors.heading))
        .child(text(day.to_owned()).font(DAY).color(colors.heading));
    // Each half carries its own ring: a box's border draws over its own fill, while the pill's
    // border draws *under* its children, which is what hid it behind this fill. The sides that
    // meet at the seam are left open, so no line doubles up there.
    let time = row()
        .h_full()
        .items_center()
        .px(HALF_PX)
        .fill(colors.clock_fill)
        .corners([PILL_RADIUS, 0.0, 0.0, PILL_RADIUS])
        .border_sides(
            [PILL_BORDER_W, 0.0, PILL_BORDER_W, PILL_BORDER_W],
            colors.clock_border,
        )
        .child(text(time.to_owned()).font(TIME).color(colors.base));
    // The title half picks its three colours from the state: the ordinary raised half, the light
    // slate when its window is alone, or the white empty workspace. Its ring keeps the pill's
    // right corners and, unlike the clock half, closes its left side: a thicker outline all round.
    let (app_fill, app_border, app_ink) = match state {
        AppState::Normal => (colors.app_fill, colors.app_border, colors.app_ink),
        AppState::Alone => (
            colors.app_fill_alone,
            colors.app_border_alone,
            colors.app_ink_alone,
        ),
        AppState::Empty => (
            colors.app_fill_empty,
            colors.app_border_empty,
            colors.app_ink_empty,
        ),
    };
    // With no window in the workspace there is no name to show: the half greets instead of
    // carrying the dash that `app_name` gives an empty focus.
    let (label, font) = match state {
        AppState::Empty => ("Hello", HELLO),
        AppState::Normal | AppState::Alone => (app, APP),
    };
    let app_half = row()
        .h_full()
        .items_center()
        .px(HALF_PX)
        .gap(APP_GAP)
        .fill(app_fill)
        .corners([0.0, PILL_RADIUS, PILL_RADIUS, 0.0])
        .border_sides([APP_BORDER_W; 4], app_border)
        .child(
            el()
                .w(APP_DOT)
                .h(APP_DOT)
                .radius(APP_DOT / 2.0)
                .border(1.0, app_ink),
        )
        .child(text(label.to_owned()).font(font).color(app_ink));
    row()
        .h(PILL_H)
        .items_center()
        .gap(DATE_ROOM)
        .child(date)
        .child(
            row()
                .h(PILL_H)
                .items_center()
                .child(time)
                .child(app_half),
        )
}

/// The distance from the group's left edge to the middle of the seam, in points: the date, the
/// room to the pill, the time half, and half the app half's left border, which draws that seam.
///
/// Placing the group at `bar_width / 2 - divider_left` puts that divider exactly on the bar's
/// midpoint, however wide the date or the app's name grow; the layout never centres the group
/// itself. The widths come from the same text system that draws them, so they match the cells
/// the view lays out.
pub fn divider_left(weekday: &str, day: &str, time: &str) -> f32 {
    let date = advance(weekday, WEEKDAY) + DAY_GAP + advance(day, DAY);
    let time_half = HALF_PX + advance(time, TIME) + HALF_PX;
    date + DATE_ROOM + time_half + APP_BORDER_W / 2.0
}

/// The app's name from its `app_id`: the first letter capitalised, the rest left alone, since
/// the id is the program's own spelling (`firefox` → `Firefox`, `ai.opencode.desktop` →
/// `Ai.opencode.desktop`). No focused window shows a dash instead of an empty half.
pub fn app_name(app_id: &str) -> String {
    let app_id = app_id.trim();
    if app_id.is_empty() {
        return "—".to_owned();
    }
    let mut chars = app_id.chars();
    match chars.next() {
        Some(first) => {
            let mut name = String::with_capacity(app_id.len());
            name.extend(first.to_uppercase());
            name.push_str(chars.as_str());
            name
        }
        None => "—".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_id_gets_its_first_letter_capitalised() {
        assert_eq!(app_name("firefox"), "Firefox");
        assert_eq!(app_name("rio"), "Rio");
        assert_eq!(app_name("ai.opencode.desktop"), "Ai.opencode.desktop");
        assert_eq!(app_name("  kitty  "), "Kitty");
    }

    #[test]
    fn no_focused_app_shows_a_dash() {
        assert_eq!(app_name(""), "—");
        assert_eq!(app_name("   "), "—");
    }
}
