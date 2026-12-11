//! The command-line client the bar's shortcut bindings call.

use crate::runtime::ipc::protocol;

/// `omn-bar <command>`: sends one command to the bar that is listening and returns the exit code —
/// `0` when it answered, `1` when nothing was listening or there is no socket to reach, `2` for a
/// command that does not exist. A niri binding sees the code, so a shortcut that changes nothing
/// fails out loud instead of in silence.
pub(crate) fn client_mode(name: &str) -> i32 {
    let Some(command) = protocol::Command::from_name(name) else {
        eprintln!(
            "omn-bar: unknown command `{name}`; try one of {}",
            protocol::Command::NAMES.join(", ")
        );
        return 2;
    };
    let Some(path) = protocol::path() else {
        eprintln!("omn-bar: no control socket: set $XDG_RUNTIME_DIR or $OMN_BAR_SOCKET");
        return 1;
    };
    match protocol::client(&path, command) {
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
