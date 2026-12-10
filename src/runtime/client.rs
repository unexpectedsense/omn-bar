//! The command-line client the bar's shortcut bindings call, and the display target it maps.

use rune::{Display, DisplayTarget};

use crate::runtime::control;

/// `omn-bar <command>`: sends one command to the bar that is listening and returns the exit code —
/// `0` when it answered, `1` when nothing was listening or there is no socket to reach, `2` for a
/// command that does not exist. A niri binding sees the code, so a shortcut that changes nothing
/// fails out loud instead of in silence.
pub(crate) fn client_mode(name: &str) -> i32 {
    let Some(command) = control::Command::from_name(name) else {
        eprintln!(
            "omn-bar: unknown command `{name}`; try one of {}",
            control::Command::NAMES.join(", ")
        );
        return 2;
    };
    let Some(path) = control::path() else {
        eprintln!("omn-bar: no control socket: set $XDG_RUNTIME_DIR or $OMN_BAR_SOCKET");
        return 1;
    };
    match control::client(&path, command) {
        Ok(reply) => {
            println!("{reply}");
            0
        }
        Err(err) => {
            eprintln!("omn-bar: no bar listening at {}: {err}", path.display());
            1
        }
    }
}

/// Follows the bar's two configuration files and repaints every bar when either changes, so a
/// generator can retheme the desktop — or a developer add an item — while the bar runs. The stats
/// run on this thread, never in the frame loop, and a half-written or broken file keeps what is
/// already on screen.

pub(crate) fn target(display: &Display) -> DisplayTarget {
    match &display.id {
        Some(id) => DisplayTarget::Id(id.clone()),
        None => DisplayTarget::Primary,
    }
}

/// Whether this process owns the battery and network providers. A headless snapshot, or a
/// `--scene` that pins the state even without one, must keep the scene it was given.

pub(crate) fn starts_providers(headless: bool, args: impl IntoIterator<Item = String>) -> bool {
    !headless && !args.into_iter().any(|arg| arg == "--scene")
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
