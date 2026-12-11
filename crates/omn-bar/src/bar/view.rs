//! The bar's drawing: the left, centre and right regions and the frame they sit in.

use rune::tok;
use rune::{
    Color, Cursor, Cx, El, HelpLook, SystemMaterial, WheelEvent, WindowBackdrop, col, el, row,
};

use crate::i18n::Msg;
use crate::{
    Bar, modules::audio, modules::battery, modules::bluetooth, bar::center_group, i18n, bar::motion, modules::network, theme::palette, modules::icons::volume_icon, modules::usage::wheel,
};

use super::layout::{EDGE_X, ICON_FIRST, ICON_WALKER, ITEM_INSET, SURFACE, WS_ROOM_L, WS_ROOM_R};
use super::{bar_arcs, wheel_step};
use super::widgets::{bluetooth_button, control_button, icon_button, item_cluster, pill};

/// The bar as this display draws it.
pub(crate) fn view(s: &Bar, cx: &mut Cx<Bar>) -> El {
    let dark = cx.system_dark();
    let t = tok::theme(dark);
    let colors = s.palette.colors(dark);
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

    let left = left(s, &colors, &t, dark);
    let (center, group) = centre(s, &colors, &t);
    let right = right(s, &colors, &t, dark, cx);
    chrome(s, left, center, group, right, tint, hairline)
}

/// The menu, the workspace lines, Walker and the configured left items.
fn left(s: &Bar, colors: &palette::Colors, t: &tok::Theme, dark: bool) -> El {
    let accent = colors.accent;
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
        left = left.child(item_cluster(&s.items.left, s.hovered, colors, t).ml(ITEM_INSET));
    }
    left
}

/// The date and the clock/app pill, pinned over the centre row, plus the configured centre items.
/// The pill returns alongside the row because it is placed absolutely, as the column's child.
fn centre(s: &Bar, colors: &palette::Colors, t: &tok::Theme) -> (El, El) {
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
        center_group::AppState::Empty
    } else if alone {
        center_group::AppState::Alone
    } else {
        center_group::AppState::Normal
    };
    let divider = center_group::divider_left(
        &s.clock.month,
        &s.clock.weekday,
        &s.clock.day,
        &s.clock.time,
    );
    // The date and pill stay pinned over the centre row.
    let group_left = s.width / 2.0 - divider;
    let group = center_group::group(
        &s.clock.month,
        &s.clock.weekday,
        &s.clock.day,
        &s.clock.time,
        &app,
        icon,
        state,
        colors,
    )
    .absolute(group_left, (SURFACE - center_group::PILL_H) / 2.0);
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
        center = center.child(item_cluster(&s.items.center, s.hovered, colors, t));
    }
    (center, group)
}

/// Bluetooth, the divider, the wheels, sound, network, battery and the control button, with their
/// handlers.
fn right(
    s: &Bar,
    colors: &palette::Colors,
    t: &tok::Theme,
    dark: bool,
    cx: &mut Cx<Bar>,
) -> El {
    // The CPU/RAM pair joins the status row, immediately left of the sound icon.
    let wheels = wheel::block(
        s.wheels.cpu.meter(),
        s.wheels.ram.meter(),
        &wheel::wheel_colors(dark),
    );
    let mut right = row().h_full().items_center().gap(8.0);
    if !s.items.right.is_empty() {
        right = right.child(item_cluster(&s.items.right, s.hovered, colors, t));
    }
    let right = right
        .child(bluetooth_button(colors, t))
        .child(
            el()
                .key("status-divider")
                .w(1.0)
                .h(13.0)
                .fill(colors.divider),
        )
        .child(wheels);
    let right = right.child(
        volume_icon::view(colors, bar_arcs(s.audio))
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
        bluetooth::view(colors)
            .role("image")
            .label(i18n::t(Msg::BarBluetoothAccessible))
            .key("bluetooth-icon"),
    )
    .child(
        network::view(&s.network.snapshot, colors, cx.is_reduced_motion(), t)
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
                colors,
                &s.battery_config,
                cx.is_reduced_motion(),
                t,
            )
            .on_hover_change(|s: &mut Bar, inside, _tx| s.battery.hovered = inside),
        ),
        None => right,
    };
    right.child(
        control_button(colors, t, dark)
            .key("controls")
            .on_layout(|s: &mut Bar, rect| s.controls_rect = rect)
            .on_press(|s: &mut Bar| s.toggle_controls()),
    )
}

/// The whole bar as one block: it fades and lifts when it hides or shows, the tint and glass are
/// the surface, and the hairline closes its bottom edge.
fn chrome(
    s: &Bar,
    left: El,
    center: El,
    group: El,
    right: El,
    tint: Color,
    hairline: Color,
) -> El {
    // The tooltip tail below rides along, invisible, and the glass fades with the tint (a fully
    // transparent material is not drawn), so no blur patch is left behind.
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
