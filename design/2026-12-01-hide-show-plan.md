# omn-bar: hiding the bar from a shortcut — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A niri binding hides every omn-bar, freeing the height it reserves, and the same binding shows it again.

**Architecture:** A unix socket in `$XDG_RUNTIME_DIR` carries four one-line commands. The bar serves it on its own thread and answers by calling the existing `OverlayHandle::hide`/`show`; the same binary with an argument is the client, so the binding is `spawn` of one command. Hiding unmaps the layer surface, which is what makes the compositor drop the exclusive zone.

**Tech Stack:** Rust, std only (`std::os::unix::net`, `std::thread`), `rune`'s `OverlayHandle`.

**Spec:** `examples/omn-bar/design/2026-12-01-hide-show.md`

## Global Constraints

- `examples/omn-bar/src/main.rs` is `#![forbid(unsafe_code)]`; the socket is `std` only, no new dependency in `examples/omn-bar/Cargo.toml`.
- `serde_json` is already a dependency; nothing else is added.
- `examples/omn-bar` is a workspace member, so `cargo check --workspace --all-targets` must keep building on macOS and Windows: socket functions are `#[cfg(unix)]` with a non-unix stub that returns an error.
- No I/O on the event thread. The accept loop runs on its own thread; the only things it calls are `OverlayHandle::hide`/`show`.
- Rust files stay under 800 non-test lines (`scripts/file-size.sh`).
- Tests live in the module they test (`#[cfg(test)] mod tests`), the pattern `palette.rs` and `items.rs` already use.
- Commands: `show`, `hide`, `toggle`, `status`. Replies: `shown` or `hidden`, one per line.
- Environment variables: `OMN_BAR_SOCKET` (the whole path), else `$XDG_RUNTIME_DIR/omn-bar.sock`.

## Review Focus

1. `omn-bar toggle` with no bar running: one line on stderr, exit `1`, no hang.
2. A stale socket file left by a killed bar: the next bar start takes the path over and serves it.
3. Neither `$XDG_RUNTIME_DIR` nor `$OMN_BAR_SOCKET`: the bar still draws, says so once, and no socket is created in a world-writable place.
4. Hidden across a configuration change: `items.jsonc` edited while hidden, then `show`, draws the new items, not the ones from before.
5. Two displays, one command: both bars move together, never one of them.

---

### Task 1: The command vocabulary, the socket's path and the client

**Files:**
- Create: `examples/omn-bar/src/control.rs`
- Modify: `examples/omn-bar/src/main.rs` (module list; `main`'s argument handling)
- Test: `examples/omn-bar/src/control.rs` (its own `#[cfg(test)] mod tests`)

**Interfaces:**
- Consumes: nothing.
- Produces: `control::Command { Show, Hide, Toggle, Status }` with `Command::from_name(&str) -> Option<Command>` and `Command::name(self) -> &'static str`; `control::path() -> Option<std::path::PathBuf>`; `control::client(path: &std::path::Path, command: Command) -> std::io::Result<String>`.

- [ ] **Step 1: Write the failing tests**

In `examples/omn-bar/src/control.rs`:

```rust
#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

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
}
```

The tests use a helper they share with Task 2's, added in the same `mod tests`:

```rust
    /// A socket path in the temporary folder, unique to the test and the process.
    fn temp_socket(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("omn-bar-{name}-{}.sock", std::process::id()))
    }
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p omn-bar`
Expected: `error[E0433]`/`error[E0425]` — `Command`, `path_from`, `client` and `temp_socket` do not exist.

- [ ] **Step 3: Implement the vocabulary, the path and the client**

In `examples/omn-bar/src/control.rs`, above the tests:

```rust
/// The socket's path: `$OMN_BAR_SOCKET`, else `$XDG_RUNTIME_DIR/omn-bar.sock`. `None` when neither
/// is set, so the bar runs without a socket rather than writing to a world-writable folder.
pub fn path() -> Option<PathBuf>

/// [`path`] over the two values it reads: the explicit path and the runtime folder.
fn path_from(explicit: Option<&OsStr>, runtime: Option<&OsStr>) -> Option<PathBuf>

/// The commands the socket carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command { Show, Hide, Toggle, Status }

impl Command {
    /// The command a line asks for, or `None` when nothing is called that.
    pub fn from_name(name: &str) -> Option<Command>
    /// The name the line carries.
    pub fn name(self) -> &'static str
}

/// Sends `command` to the bar listening on `path` and returns its reply, one line.
#[cfg(unix)]
pub fn client(path: &Path, command: Command) -> std::io::Result<String>

#[cfg(not(unix))]
pub fn client(_path: &Path, _command: Command) -> std::io::Result<String> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "the control socket is unix only",
    ))
}
```

`path_from` treats an empty value as unset. `client` connects with `std::os::unix::net::UnixStream`, writes `command.name()` and a newline, reads one line back with `BufReader`, and returns it without the newline.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p omn-bar`
Expected: the four new tests pass; the 33 existing ones still pass.

- [ ] **Step 5: Wire the client into `main`, and use it**

In `examples/omn-bar/src/main.rs`: add `mod control;` to the module list (alphabetical), and at the top of `fn main()`, before `palette::load()`:

```rust
    if let Some(command) = std::env::args().nth(1) {
        std::process::exit(client_mode(&command));
    }
```

with, beside `main`:

```rust
/// `omn-bar <command>`: sends one command to the bar that is listening and returns the exit code.
/// `1` when nothing is listening, `2` for a command that does not exist.
fn client_mode(name: &str) -> i32
```

It resolves `control::path()`, prints the reply to stdout and returns `0`; prints one line to stderr and returns `1` when there is no path or the connection fails; prints the four names and returns `2` for an unknown command.

- [ ] **Step 6: Check the build and commit**

Run: `cargo check -p omn-bar --all-targets` then `cargo test -p omn-bar`
Expected: no warnings from `examples/omn-bar`, 37 tests pass.

```bash
git add examples/omn-bar/src/control.rs examples/omn-bar/src/main.rs examples/omn-bar/design
git commit -m "feat(examples): give omn-bar a control socket and a client for it"
```

---

### Task 2: The server, and the bind at start-up

**Files:**
- Modify: `examples/omn-bar/src/control.rs` (the server)
- Modify: `examples/omn-bar/src/main.rs` (start-up)
- Test: `examples/omn-bar/src/control.rs`

**Interfaces:**
- Consumes: `Command`, `path`, `client` and `path_from` from Task 1.
- Produces: `control::serve(path: &std::path::Path, apply: impl FnMut(Command) + Send + 'static) -> std::io::Result<()>`, where `apply` is called with `Command::Show` or `Command::Hide` only — `Toggle` is resolved inside `serve`, against the state it owns.

- [ ] **Step 1: Write the failing tests**

In `examples/omn-bar/src/control.rs`'s `mod tests`:

```rust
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
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p omn-bar`
Expected: `error[E0425]: cannot find function \`serve\``.

- [ ] **Step 3: Implement `serve`**

```rust
/// Binds `path` — removing a stale socket file first, so a killed bar never blocks the next start —
/// and serves `apply` on its own thread. `Toggle` is resolved here, against the state this owns, so
/// `apply` sees only `Show` and `Hide`. Every connection is one line in, one line out.
#[cfg(unix)]
pub fn serve(path: &Path, apply: impl FnMut(Command) + Send + 'static) -> std::io::Result<()>

#[cfg(not(unix))]
pub fn serve(_path: &Path, _apply: impl FnMut(Command) + Send + 'static) -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "the control socket is unix only",
    ))
}
```

`serve` creates the parent folder, then asks the path whether a bar is already there (a `Status` on `path` that answers): if one answers, it returns an error naming the path, and the new instance keeps running without a socket. Otherwise it removes whatever file is at `path` and binds a `UnixListener` on the calling thread (so a bind error is returned, not swallowed in the thread), and spawns the loop. The loop reads a line per connection, resolves `Toggle` against a local `shown: bool` that starts `true`, calls `apply` with `Show` or `Hide` for those two, and answers with `shown` or `hidden` — the state after the command, including for `Status`. A line that is not a command answers `unknown` and changes nothing. A connection whose read or write fails is dropped without ending the loop.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p omn-bar`
Expected: three new tests pass, 40 in total.

- [ ] **Step 5: Bind the socket over every bar at start-up**

In `examples/omn-bar/src/main.rs`'s `main`, after the bars are created and `handle.show()` has run for each (before the watchers):

```rust
        // One socket for every display: the binding hides and shows all of them together.
        if let Some(path) = control::path() {
            let bars = bars.clone();
            let apply = move |command: control::Command| {
                for bar in &bars {
                    match command {
                        control::Command::Show => bar.show(),
                        control::Command::Hide => bar.hide(),
                        // `serve` resolves `Toggle` itself, so it never arrives here.
                        control::Command::Toggle | control::Command::Status => {}
                    }
                }
            };
            if let Err(err) = control::serve(&path, apply) {
                eprintln!("omn-bar: no control socket at {}: {err}", path.display());
            }
        }
```

- [ ] **Step 6: Verify against the running bar**

Run the bar as usual, then, in another shell:

```sh
target/debug/omn-bar status      # shown
target/debug/omn-bar toggle      # hidden
niri msg layers                  # no omn-bar surface
target/debug/omn-bar toggle      # shown
niri msg layers                  # the surface is back, and the exclusive zone with it
target/debug/omn-bar toggle && <edit items.jsonc, adding one item> && target/debug/omn-bar toggle
```

Expected: the first toggle frees the top of the screen — a maximized window grows into it — and the second gives it back, with the item added while hidden already drawn.

- [ ] **Step 7: Commit**

```bash
git add examples/omn-bar/src/control.rs examples/omn-bar/src/main.rs
git commit -m "feat(examples): hide and show omn-bar from a niri binding"
```

---

### Task 3: Document the binding

**Files:**
- Modify: `examples/omn-bar/src/main.rs` (module doc)
- Modify: `examples/omn-bar/TODO.md` (the `Hide and show` bullet)

**Interfaces:**
- Consumes: the command names from Task 1.
- Produces: nothing code depends on.

- [ ] **Step 1: Document the binding**

In `main.rs`'s module doc, after the section that shows the `layer-rule`, add the shortcut:
`Ctrl+Shift+ArrowUp { spawn "omn-bar" "toggle"; }` in `binds.kdl` — with `Mod+Shift+ArrowUp` as the usual niri spelling, and `Ctrl` where the shortcut follows waybar's. Note that the binary has to be on the `PATH` the compositor gives its children, and that `omn-bar show` and `omn-bar hide` do one direction for scripts.

- [ ] **Step 2: Replace the `Hide and show` bullet in `TODO.md`**

It currently asks to check that a hidden bar gives the space back. Say what is true now (the toggle command, one socket per session, all displays together) and leave the fade, and hiding only the focused display's bar, as open items.

- [ ] **Step 3: Check and commit**

Run: `cargo check -p omn-bar --all-targets` and `bash scripts/file-size.sh`
Expected: no warnings from the example; no new file over 800 lines.

```bash
git add examples/omn-bar/src/main.rs examples/omn-bar/TODO.md
git commit -m "docs(examples): note omn-bar's hide-and-show binding"
```
