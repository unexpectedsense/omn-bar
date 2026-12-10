//! The extra windows a headless snapshot run hosts, one per preview.

use rune::{AnyWindowSpec, AppSpec, WindowSpec};

use crate::{bar, bar::control_center, modules::network};

/// The preview windows, empty unless this is a headless snapshot run.
pub(super) fn windows() -> Vec<AnyWindowSpec> {
    let mut windows: Vec<AnyWindowSpec> = Vec::new();
    // The panel is an overlay in the live bar; headless runs host a plain window for its
    // snapshots, with the same view the overlay uses.
    if !rune::is_headless() {
        return windows;
    }
    windows.push(
        WindowSpec::new(
            "omn-bar-toggle",
            AppSpec {
                scenes: bar::previews::TOGGLE_SCENES,
                ..AppSpec::new(
                    "omn-bar-toggle",
                    (120.0, 80.0),
                    bar::previews::toggle_preview_init,
                    bar::previews::toggle_preview,
                )
            },
        )
        .into(),
    );
    windows.push(
        WindowSpec::new(
            "omn-bar-controls",
            AppSpec {
                scenes: bar::previews::CONTROL_SCENES,
                ..AppSpec::new(
                    "omn-bar-controls",
                    (220.0, 180.0),
                    bar::previews::controls_preview_init,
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
                scenes: bar::previews::PANEL_SCENES,
                ..AppSpec::new(
                    "omn-bar-panel",
                    (320.0, 540.0),
                    bar::previews::panel_init,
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
                scenes: bar::previews::VOLUME_SCENES,
                ..AppSpec::new(
                    "omn-bar-volume",
                    (120.0, 80.0),
                    bar::previews::volume_preview_init,
                    bar::previews::volume_preview,
                )
            },
        )
        .into(),
    );
    windows.push(
        WindowSpec::new(
            "omn-bar-sound",
            AppSpec {
                scenes: bar::previews::SOUND_SCENES,
                ..AppSpec::new(
                    "omn-bar-sound",
                    (320.0, 540.0),
                    bar::previews::sound_preview_init,
                    bar::previews::sound_preview,
                )
            },
        )
        .into(),
    );
    windows.push(
        WindowSpec::new(
            "omn-bar-slider",
            AppSpec {
                scenes: bar::previews::SLIDER_SCENES,
                ..AppSpec::new(
                    "omn-bar-slider",
                    (272.0, 60.0),
                    bar::previews::slider_preview_init,
                    bar::previews::slider_preview,
                )
            },
        )
        .into(),
    );
    windows.push(
        WindowSpec::new(
            "omn-bar-device-icons",
            AppSpec {
                scenes: bar::previews::DEVICE_ICON_SCENES,
                ..AppSpec::new(
                    "omn-bar-device-icons",
                    (112.0, 48.0),
                    bar::previews::volume_preview_init,
                    bar::previews::device_icons_preview,
                )
            },
        )
        .into(),
    );
    windows.push(
        WindowSpec::new(
            "omn-bar-wheel",
            AppSpec {
                scenes: bar::previews::WHEEL_SCENES,
                ..AppSpec::new(
                    "omn-bar-wheel",
                    (56.0, 45.0),
                    bar::previews::wheel_preview_init,
                    bar::previews::wheel_preview,
                )
            },
        )
        .into(),
    );
    windows
}
