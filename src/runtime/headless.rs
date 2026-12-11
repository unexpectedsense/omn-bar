//! The extra windows a headless snapshot run hosts, one per preview.

use rune::{AnyWindowSpec, AppSpec, WindowSpec};

use crate::{bar, bar::control_center, modules::{audio, icons, network, usage}, ui};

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
                scenes: ui::previews::TOGGLE_SCENES,
                ..AppSpec::new(
                    "omn-bar-toggle",
                    (120.0, 80.0),
                    ui::previews::toggle_preview_init,
                    ui::previews::toggle_preview,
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
                scenes: network::previews::PANEL_SCENES,
                ..AppSpec::new(
                    "omn-bar-panel",
                    (320.0, 540.0),
                    network::previews::panel_init,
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
                scenes: icons::previews::VOLUME_SCENES,
                ..AppSpec::new(
                    "omn-bar-volume",
                    (120.0, 80.0),
                    icons::previews::volume_preview_init,
                    icons::previews::volume_preview,
                )
            },
        )
        .into(),
    );
    windows.push(
        WindowSpec::new(
            "omn-bar-sound",
            AppSpec {
                scenes: audio::previews::SOUND_SCENES,
                ..AppSpec::new(
                    "omn-bar-sound",
                    (320.0, 540.0),
                    audio::previews::sound_preview_init,
                    audio::previews::sound_preview,
                )
            },
        )
        .into(),
    );
    windows.push(
        WindowSpec::new(
            "omn-bar-slider",
            AppSpec {
                scenes: ui::previews::SLIDER_SCENES,
                ..AppSpec::new(
                    "omn-bar-slider",
                    (272.0, 60.0),
                    ui::previews::slider_preview_init,
                    ui::previews::slider_preview,
                )
            },
        )
        .into(),
    );
    windows.push(
        WindowSpec::new(
            "omn-bar-device-icons",
            AppSpec {
                scenes: icons::previews::DEVICE_ICON_SCENES,
                ..AppSpec::new(
                    "omn-bar-device-icons",
                    (112.0, 48.0),
                    icons::previews::volume_preview_init,
                    icons::previews::device_icons_preview,
                )
            },
        )
        .into(),
    );
    windows.push(
        WindowSpec::new(
            "omn-bar-wheel",
            AppSpec {
                scenes: usage::previews::WHEEL_SCENES,
                ..AppSpec::new(
                    "omn-bar-wheel",
                    (56.0, 45.0),
                    usage::previews::wheel_preview_init,
                    usage::previews::wheel_preview,
                )
            },
        )
        .into(),
    );
    windows
}

/// Whether this process owns the battery and network providers. A headless snapshot, or a
/// `--scene` that pins the state even without one, must keep the scene it was given.
pub(crate) fn starts_providers(headless: bool, args: impl IntoIterator<Item = String>) -> bool {
    !headless && !args.into_iter().any(|arg| arg == "--scene")
}

#[cfg(test)]
mod tests {
    use super::starts_providers;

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
    fn a_scene_starts_no_compositor_watcher() {
        // `run` gates the niri watcher on the same predicate as the providers, so the real
        // workspaces never reach a bar whose state a scene pinned.
        let no_args = || std::iter::empty::<String>();
        assert!(!starts_providers(
            false,
            ["--scene".to_owned(), "bar-dark".to_owned()]
        ));
        assert!(!starts_providers(true, no_args()));
    }
}
