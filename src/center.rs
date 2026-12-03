//! The centre group: the date, and a pill with the local time and the focused app.
//!
//! The date is two texts that share one baseline row (`Tuesday` in the secondary ink, `01` a
//! size up in the primary one), and the pill stacks a heavy time beside the app's name, split by
//! the same hairline the bar uses elsewhere. The pill is a single surface with its own border:
//! the halves only meet at the divider, never with a gap. Everything here is set in the face
//! waybar uses for its own bar (`FAMILY`), so the group reads as part of the same desktop.

use rune::text::advance;
use rune::{Color, El, Family, TextStyle, el, row, text};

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

/// The app half's fill when its workspace holds only that window: a light slate the black ink
/// reads on, so the bar marks a lone app at a glance.
const ALONE_FILL: &str = "#909da3";
/// The clock half's fill, fixed for now; it will become a high-contrast palette entry.
const CLOCK_FILL: &str = "#1c1d1f";
/// The pill's outline width, left half: one point lands on a single device pixel at 1x and
/// snaps away at fractional scales, so it takes a point and a half to read as a real line.
const PILL_BORDER_W: f32 = 1.5;
/// The app half's outline, thicker than the clock half's and closing its left side too, so the
/// title side reads as the weightier piece.
const APP_BORDER_W: f32 = 2.5;
/// The pill's border, in the same slate as the lone-window mark so the outline reads against
/// the bar's glass.
const PILL_BORDER: &str = "#909da3";

/// [`ALONE_FILL`] as a colour; a bad literal keeps the white default rather than panicking.
fn alone_fill() -> Color {
    rune::color::hex(ALONE_FILL).unwrap_or(Color::WHITE)
}

/// [`CLOCK_FILL`] as a colour; a bad literal keeps the black default rather than panicking.
fn clock_fill() -> Color {
    rune::color::hex(CLOCK_FILL).unwrap_or(Color::BLACK)
}

/// [`PILL_BORDER`] as a colour; a bad literal keeps the palette's divider rather than panicking.
fn pill_border(colors: &palette::Colors) -> Color {
    rune::color::hex(PILL_BORDER).unwrap_or(colors.divider)
}

/// The group the centre region draws: `weekday` and `day` as the date, then the pill with `time`
/// and the focused `app`. `app` is empty when no window has the focus, and the half then shows a
/// dash so the pill keeps its shape. `alone` paints the app's half when that window is the only
/// one on its workspace.
pub fn group(
    weekday: &str,
    day: &str,
    time: &str,
    app: &str,
    alone: bool,
    colors: &palette::Colors,
    dark: bool,
) -> El {
    // A touch lighter than the bar's own fill, so the pill reads as a raised surface without a
    // second material; the border is the bar's hairline, one step stronger.
    let fill = if dark {
        Color::WHITE.alpha(0.05)
    } else {
        Color::BLACK.alpha(0.05)
    };
    let ring = pill_border(colors);
    // The whole date takes the app's ink, so the two read as one line beside the pill.
    let date = row()
        .items_center()
        .gap(DAY_GAP)
        .child(text(weekday.to_owned()).font(WEEKDAY).color(colors.heading))
        .child(text(day.to_owned()).font(DAY).color(colors.heading));
    // Each half carries its own ring: a box's border draws over its own fill, while the pill's
    // border draws *under* its children, which is what hid it behind this fill. The sides that
    // meet at the divider are left open, so no line doubles up there.
    let time = row()
        .h_full()
        .items_center()
        .px(HALF_PX)
        .fill(clock_fill())
        .corners([PILL_RADIUS, 0.0, 0.0, PILL_RADIUS])
        .border_sides([PILL_BORDER_W, 0.0, PILL_BORDER_W, PILL_BORDER_W], ring)
        .child(text(time.to_owned()).font(TIME).color(colors.base));
    // The app half carries its own ink, and, when the window is alone on its workspace, the light
    // slate with black ink. Its ring keeps the pill's right corners and, unlike the clock half,
    // closes its left side: a thicker outline all round the title.
    let app_ink = if alone { Color::BLACK } else { colors.heading };
    let mut app_half = row()
        .h_full()
        .items_center()
        .px(HALF_PX)
        .gap(APP_GAP)
        .corners([0.0, PILL_RADIUS, PILL_RADIUS, 0.0])
        .border_sides([APP_BORDER_W; 4], ring);
    if alone {
        app_half = app_half.fill(alone_fill());
    }
    let app_half = app_half
        .child(
            el()
                .w(APP_DOT)
                .h(APP_DOT)
                .radius(APP_DOT / 2.0)
                .border(1.0, app_ink),
        )
        .child(text(app.to_owned()).font(APP).color(app_ink));
    row()
        .h(PILL_H)
        .items_center()
        .gap(DATE_ROOM)
        .child(date)
        .child(
            row()
                .h(PILL_H)
                .items_center()
                .radius(PILL_RADIUS)
                .fill(fill)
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
