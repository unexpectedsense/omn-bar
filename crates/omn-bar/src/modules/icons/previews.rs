//! The glyphs' headless previews: the volume icon alone and the three device glyphs together.

use rune::{Cx, El, col, row};

use crate::theme::palette;

use super::{device_icon, volume_icon};

/// The volume icon's headless preview; `--window omn-bar-volume` renders it enlarged.
pub(crate) fn volume_preview_init() -> palette::Palette {
    palette::Palette::default()
}

pub(crate) fn volume_preview(state: &palette::Palette, _cx: &mut Cx<palette::Palette>) -> El {
    let colors = state.colors(true);
    col()
        .w_full()
        .h_full()
        .items_center()
        .justify_center()
        .fill(rune::color::hex("#0b1620").unwrap())
        .child(volume_icon::view(&colors, volume_icon::ARCS))
}

/// The volume icon's headless scenes; `--window omn-bar-volume --scene volume` renders one.
pub(crate) const VOLUME_SCENES: &[(&str, fn(&mut palette::Palette))] = &[("volume", |_| {})];

/// The device glyphs' headless preview: all three on the bar's ground, enlarged by `--scale`;
/// `--window omn-bar-device-icons` renders it.
pub(crate) fn device_icons_preview(state: &palette::Palette, _cx: &mut Cx<palette::Palette>) -> El {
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

pub(crate) const DEVICE_ICON_SCENES: &[(&str, fn(&mut palette::Palette))] = &[("device-icons", |_| {})];
