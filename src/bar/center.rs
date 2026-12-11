//! The centre group: the date, and a pill with the local time and the focused app.
//!
//! The date stacks the month over the weekday (`DEC` above `TUE`, two small caps in the
//! secondary ink) and sets `01` a size up in the primary ink beside them. The pill stacks a
//! heavy time beside the app's name, split by the seam the title half's left border draws. The
//! halves only meet at that seam, never with a gap, and each carries its own fill and ring so
//! the two can read with different weight.
//! Everything here is set in Inter (`FAMILY`), the bar's one text face, so the group reads as
//! part of the same bar. Icons keep their glyph faces through the fallback chain.

use rune::text::advance;
use rune::{El, Family, Image, Span, SurfaceFit, TextStyle, col, el, rich, row, text};

use crate::desktop::apps;
use crate::theme::palette;

/// The bar's one text face: Inter.
const FAMILY: Family = Family::Named("Inter");

/// `TUE`/`DEC`: the smallest text in the group, on a compact line box so the stacked month and
/// weekday sit close together.
const WEEKDAY: TextStyle = TextStyle::new(9.2, 500.0)
    .family(FAMILY)
    .lh(10.0);
/// `01`: a size up, digits of one width.
const DAY: TextStyle = TextStyle::new(14.0, 600.0)
    .family(FAMILY)
    .features("'tnum' 1");
/// `23:18`: heavy, the anchor of the pill.
const TIME: TextStyle = TextStyle::new(18.3, 600.0)
    .family(FAMILY)
    .features("'tnum' 1")
    .tracking(0.7);
/// The app whose window has the focus: upright by default, quieter than the time. A rule in
/// `apps.jsonc` can ask for the italic face, and [`group`] then draws the name with it.
const APP: TextStyle = TextStyle::new(11.3, 400.0).family(FAMILY);
/// The empty workspace's greeting: Inter at a size up, black and upright, so it reads as a
/// message rather than as an app name. The variable family comes first because the static
/// Inter collection only resolves regular, medium and bold, clamping 900 to bold; the greeting
/// needs a real black so the lighter half can contrast with it.
const HELLO: TextStyle = TextStyle::new(16.0, 900.0).family(Family::Named("Inter Variable, Inter"));
/// The empty workspace's greeting: one word, no spaces. It has no descenders, so its cap height
/// sits half a point below the line box's centre; [`GREETING_LIFT`] raises it back to the middle.
const GREETING: &str = "HelloWorld";
const GREETING_LIFT: f32 = 0.5;
/// The byte where the greeting's second half starts, set in a lighter face so the two parts
/// still tell apart without a space between them.
const GREETING_SPLIT: usize = 5;
/// The lighter face for the greeting's second half.
const GREETING_WEIGHT: f32 = 300.0;

/// The pill's height, and the room each half keeps from its edge.
pub const PILL_H: f32 = 26.0;
const PILL_RADIUS: f32 = 6.0;
const HALF_PX: f32 = 10.0;
/// A little room above the title half's text, so the name sits a touch low in the pill.
const APP_TOP_ROOM: f32 = 2.0;
/// The room between a rule's icon and the name it introduces.
const ICON_GAP: f32 = 5.0;
/// The distance between the date labels and the day, and from the date to the pill.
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

/// The group the centre region draws: `month` stacked over `weekday` in the date, `day` a size
/// up beside them, then the pill with `time` and the focused `app`. `state` picks the title
/// half's face, and with it the fill, outline and ink the palette gives that state; an empty
/// workspace shows [`HELLO`] instead of a name. The
/// label carries whether its rule asked for the italic face, and `icon` is that rule's SVG, if
/// it loaded: the half paints it in its ink before the name.
pub fn group(
    month: &str,
    weekday: &str,
    day: &str,
    time: &str,
    app: &apps::Label,
    icon: Option<&Image>,
    state: AppState,
    colors: &palette::Colors,
) -> El {
    // The weekday and day share the heading ink; the month takes the status row's secondary ink,
    // one step quieter. The day sits a size up to the left of the labels, which stack in a
    // column with their left edges flush.
    let date = row()
        .items_center()
        .gap(DAY_GAP)
        .child(
            text(day.to_owned())
                .key("date-day")
                .font(DAY)
                .color(colors.heading),
        )
        .child(
            col()
                .items_start()
                .child(
                    text(month.to_owned())
                        .key("date-month")
                        .font(WEEKDAY)
                        .color(colors.variant),
                )
                .child(
                    text(weekday.to_owned())
                        .key("date-weekday")
                        .font(WEEKDAY)
                        .color(colors.heading),
                ),
        );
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
    // carrying the dash that an empty focus gives. Only a name with a matching rule can ask
    // for italic; every other name, and the greeting, stays upright.
    let (label, font) = match state {
        AppState::Empty => (GREETING, HELLO),
        AppState::Normal | AppState::Alone => (
            app.text.as_str(),
            if app.italic { APP.italic() } else { APP },
        ),
    };
    let mut app_half = row()
        .h_full()
        .items_center()
        .gap(ICON_GAP)
        .px(HALF_PX)
        .pt(APP_TOP_ROOM)
        .fill(app_fill)
        .corners([0.0, PILL_RADIUS, PILL_RADIUS, 0.0])
        .border_sides([APP_BORDER_W; 4], app_border);
    // The icon is an alpha mask like the items', tinted with the half's ink. Its square is
    // laid out even before the decode lands, so the name does not jump when it does.
    if let Some(icon) = icon.filter(|_| state != AppState::Empty) {
        let mut drawing = el().size(apps::ICON_SIZE, apps::ICON_SIZE);
        if icon.is_ready() {
            drawing = drawing
                .pixels_fit(icon.pixels(), SurfaceFit::Fit)
                .pixels_tint(app_ink);
        }
        app_half = app_half.child(drawing);
    }
    let mut label = match state {
        AppState::Empty => rich(
            GREETING,
            vec![Span::new(GREETING_SPLIT, GREETING.len()).weight(GREETING_WEIGHT)],
        )
        .no_wrap_range(0..GREETING.len()),
        AppState::Normal | AppState::Alone => text(label.to_owned()),
    }
    .font(font)
    .color(app_ink);
    if state == AppState::Empty {
        label = label.offset(0.0, -GREETING_LIFT);
    }
    let app_half = app_half.child(label);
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
pub fn divider_left(month: &str, weekday: &str, day: &str, time: &str) -> f32 {
    let labels = advance(month, WEEKDAY).max(advance(weekday, WEEKDAY));
    let date = labels + DAY_GAP + advance(day, DAY);
    let time_half = HALF_PX + advance(time, TIME) + HALF_PX;
    date + DATE_ROOM + time_half + APP_BORDER_W / 2.0
}
