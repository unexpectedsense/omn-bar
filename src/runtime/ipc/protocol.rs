//! The bar's control socket: one line in, one line out, so a shortcut or a script can hide and
//! show the bar that is already running.
//!
//! The same binary is both ends. Started with an argument it is the client (`omn-bar toggle`);
//! started without one it is the bar, and it serves the socket on its own thread. `show`, `hide`,
//! `toggle` and `status` go in, `shown` or `hidden` comes back — the state after the command.
//!
//! The socket is `$OMN_BAR_SOCKET` when that is set, else `$XDG_RUNTIME_DIR/omn-bar.sock`. Without
//! a runtime folder there is no socket and the bar runs anyway: a control channel that cannot be
//! made costs a line on stderr, never a bar that refuses to start.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

#[cfg(unix)]
use std::io::{BufRead, BufReader, Write};

/// The socket's path: `$OMN_BAR_SOCKET`, else `$XDG_RUNTIME_DIR/omn-bar.sock`. `None` when neither
/// is set, so the bar runs without a socket rather than writing to a world-writable folder.
pub fn path() -> Option<PathBuf> {
    path_from(
        std::env::var_os("OMN_BAR_SOCKET").as_deref(),
        std::env::var_os("XDG_RUNTIME_DIR").as_deref(),
    )
}

/// [`path`] over the two values it reads, so a test decides them instead of the environment. Both
/// are a whole path or a folder, never the other, and an empty value counts as unset.
fn path_from(explicit: Option<&OsStr>, runtime: Option<&OsStr>) -> Option<PathBuf> {
    if let Some(path) = explicit.filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(path));
    }
    let runtime = runtime.filter(|folder| !folder.is_empty())?;
    Some(PathBuf::from(runtime).join("omn-bar.sock"))
}

/// The commands the socket carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Show every bar.
    Show,
    /// Hide every bar, freeing the height it reserves.
    Hide,
    /// Show a hidden bar and hide a shown one.
    Toggle,
    /// Ask which it is.
    Status,
}

impl Command {
    /// Every command, in the order the client lists them.
    pub const NAMES: [&'static str; 4] = ["show", "hide", "toggle", "status"];

    /// The command a line asks for, or `None` when nothing is called that.
    pub fn from_name(name: &str) -> Option<Command> {
        match name {
            "show" => Some(Command::Show),
            "hide" => Some(Command::Hide),
            "toggle" => Some(Command::Toggle),
            "status" => Some(Command::Status),
            _ => None,
        }
    }

    /// The name the line carries.
    pub fn name(self) -> &'static str {
        match self {
            Command::Show => "show",
            Command::Hide => "hide",
            Command::Toggle => "toggle",
            Command::Status => "status",
        }
    }
}

/// Sends `command` to the bar listening on `path` and returns its reply, one line without the
/// newline. A connection that closes without a reply is an error: a shortcut that changes nothing
/// and says nothing is worse than one that fails out loud.
#[cfg(unix)]
pub fn client(path: &Path, command: Command) -> std::io::Result<String> {
    let mut stream = std::os::unix::net::UnixStream::connect(path)?;
    stream.write_all(command.name().as_bytes())?;
    stream.write_all(b"\n")?;
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply)?;
    let reply = reply.trim_end();
    if reply.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "the socket is there but the bar did not answer",
        ));
    }
    Ok(reply.to_owned())
}

/// A platform without unix sockets has no control socket; the bar says so once and draws anyway.
#[cfg(not(unix))]
pub fn client(_path: &Path, _command: Command) -> std::io::Result<String> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "the control socket is unix only",
    ))
}

/// Listens on `path` and calls `apply` for every command that arrives, on a thread of its own, so
/// the frame loop never touches the socket. `Toggle` is resolved here, against the shown or hidden
/// state this owns, so `apply` sees only [`Command::Show`] and [`Command::Hide`].
///
/// The bind happens on the calling thread, so a path that cannot be taken is returned rather than
/// lost in the thread. A bar already answering on `path` keeps its socket and this returns an
/// error naming it; a file left behind by a bar that died is removed and taken over. Every
/// connection is one line in, one line out, and the reply is the state after the command.
#[cfg(unix)]
pub fn serve(path: &Path, mut apply: impl FnMut(Command) + Send + 'static) -> std::io::Result<()> {
    use std::io::{BufRead, BufReader};
    use std::os::unix::net::{UnixListener, UnixStream};

    // A bar already listening here keeps the socket: a second instance must not steal it.
    if UnixStream::connect(path).is_ok() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AddrInUse,
            format!("a bar is already listening at {}", path.display()),
        ));
    }
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    // Nothing is listening, so whatever file is at the path is a corpse; clear it before binding.
    if let Err(err) = std::fs::remove_file(path)
        && err.kind() != std::io::ErrorKind::NotFound
    {
        return Err(err);
    }
    let listener = UnixListener::bind(path)?;
    std::thread::spawn(move || {
        let mut shown = true;
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut line = String::new();
            if BufReader::new(&stream).read_line(&mut line).is_err() {
                continue;
            }
            let reply = match Command::from_name(line.trim()) {
                Some(Command::Show) => {
                    apply(Command::Show);
                    shown = true;
                    "shown"
                }
                Some(Command::Hide) => {
                    apply(Command::Hide);
                    shown = false;
                    "hidden"
                }
                Some(Command::Toggle) => {
                    shown = !shown;
                    apply(if shown { Command::Show } else { Command::Hide });
                    if shown { "shown" } else { "hidden" }
                }
                // The state is all `Status` asks for; it changes nothing.
                Some(Command::Status) => {
                    if shown {
                        "shown"
                    } else {
                        "hidden"
                    }
                }
                None => "unknown",
            };
            if answer(&mut stream, reply).is_err() {
                // The client hung up before reading; the loop serves the next connection.
            }
        }
    });
    Ok(())
}

/// Writes `reply` and its newline to one connection. An error means the client went away before
/// reading its answer, which the loop drops rather than acting on.
#[cfg(unix)]
fn answer(stream: &mut std::os::unix::net::UnixStream, reply: &str) -> std::io::Result<()> {
    use std::io::Write;
    stream.write_all(reply.as_bytes())?;
    stream.write_all(b"\n")?;
    stream.flush()
}

/// A platform without unix sockets cannot serve one; the bar says so once and draws anyway.
#[cfg(not(unix))]
pub fn serve(_path: &Path, _apply: impl FnMut(Command) + Send + 'static) -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "the control socket is unix only",
    ))
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    /// A socket path in the temporary folder, unique to the test and the process.
    fn temp_socket(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("omn-bar-{name}-{}.sock", std::process::id()))
    }

    #[test]
    fn every_command_reads_back_from_its_name() {
        for command in [Command::Show, Command::Hide, Command::Toggle, Command::Status] {
            assert_eq!(Command::from_name(command.name()), Some(command));
        }
        assert_eq!(Command::from_name("hola"), None);
        assert_eq!(Command::from_name(""), None);
    }

    #[test]
    fn the_socket_sits_in_the_runtime_folder() {
        let runtime = OsStr::new("/run/user/1000");
        let path = path_from(None, Some(runtime)).expect("a runtime folder");
        assert!(path.ends_with("omn-bar.sock"), "{}", path.display());
        // The explicit variable is the whole path, not a folder.
        assert_eq!(
            path_from(Some(OsStr::new("/tmp/x.sock")), Some(runtime)),
            Some(PathBuf::from("/tmp/x.sock"))
        );
    }

    #[test]
    fn without_a_runtime_folder_there_is_no_socket() {
        assert_eq!(path_from(None, None), None);
        assert_eq!(path_from(Some(OsStr::new("")), None), None);
    }

    #[test]
    fn a_client_with_no_bar_says_so() {
        let path = temp_socket("no-bar");
        let err = client(&path, Command::Toggle).expect_err("nothing is listening");
        assert!(
            matches!(
                err.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
            ),
            "{err}"
        );
    }

    #[test]
    fn a_command_reaches_the_listener_and_toggle_alternates() {
        let path = temp_socket("toggle");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        serve(&path, move |command| log.lock().unwrap().push(command)).expect("the socket binds");

        assert_eq!(client(&path, Command::Toggle).unwrap(), "hidden");
        assert_eq!(client(&path, Command::Toggle).unwrap(), "shown");
        assert_eq!(client(&path, Command::Status).unwrap(), "shown");
        assert_eq!(*seen.lock().unwrap(), [Command::Hide, Command::Show]);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn a_stale_socket_file_is_taken_over() {
        let path = temp_socket("stale");
        std::fs::write(&path, b"").expect("a stale file");
        serve(&path, |_| {}).expect("the old file does not stop the bind");
        assert_eq!(client(&path, Command::Show).unwrap(), "shown");
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn a_live_bar_keeps_its_socket() {
        let path = temp_socket("taken");
        serve(&path, |_| {}).expect("the first bar binds");
        let err = serve(&path, |_| {}).expect_err("the second bar refuses");
        assert!(err.to_string().contains("listening"), "{err}");
        assert_eq!(client(&path, Command::Status).unwrap(), "shown");
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn an_unknown_line_answers_and_changes_nothing() {
        use std::io::{BufRead, BufReader, Write};

        let path = temp_socket("unknown");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        serve(&path, move |command| log.lock().unwrap().push(command)).expect("the socket binds");

        let mut stream = std::os::unix::net::UnixStream::connect(&path).expect("connect");
        stream.write_all(b"hola\n").expect("write");
        let mut reply = String::new();
        BufReader::new(stream).read_line(&mut reply).expect("read");
        assert_eq!(reply.trim(), "unknown");
        assert!(seen.lock().unwrap().is_empty());
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn a_client_that_hangs_up_does_not_stop_the_loop() {
        let path = temp_socket("hangup");
        serve(&path, |_| {}).expect("the socket binds");
        // Connect and drop without a line: the reply goes to a closed socket. The next command
        // still lands, so a hung-up client never takes the socket down with it.
        std::os::unix::net::UnixStream::connect(&path).expect("connect");
        assert_eq!(client(&path, Command::Status).unwrap(), "shown");
        std::fs::remove_file(&path).ok();
    }
}
