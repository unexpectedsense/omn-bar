//! The bar's small parts: the icon and item buttons, the control-centre button, the Bluetooth
//! text button and the workspace lines.

use std::process::{Command, Stdio};

use rune::tok;
use rune::{Color, Cursor, El, TextStyle, Waker, col, el, oklcha, row, text};

use crate::i18n::Msg;
use crate::{Bar, i18n, modules::items, desktop::niri, theme::palette, ui::toggle};

use super::layout::{
    BLUETOOTH_COMMAND, BLUETOOTH_FONT, CONTROL_H, CONTROL_STACK_GAP, CONTROL_W, ITEM_GAP,
    WS_ALPHA_ACTIVE, WS_ALPHA_EMPTY, WS_HIT_H, WS_LINE_H, WS_LINE_W, WS_LINE_W_FOCUSED,
};

/// The control centre's button: the reference icon as two static toggles, off over on. Pressing
/// it opens the card below; pressing it again closes the card.
pub(super) fn control_button(colors: &palette::Colors, t: &tok::Theme, dark: bool) -> El {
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
pub(super) fn bluetooth_button(colors: &palette::Colors, t: &tok::Theme) -> El {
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
pub(super) fn icon_button(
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
pub(crate) fn items_setup(bar: &mut Bar, waker: Waker) {
    bar.items
        .load(waker.clone(), bar.scale, (*bar.specs).clone());
    bar.icons.load(waker.clone(), bar.scale, &bar.names);
    bar.waker = Some(waker);
}

/// One region's items, side by side at the cluster's own gap.
pub(super) fn item_cluster(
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

/// One workspace line: width by state, colour by state, and a click that focuses it.
pub(super) fn pill(w: &niri::Workspace, dark: bool, accent: Color) -> El {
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
