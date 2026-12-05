# Network Indicator and Wi-Fi Panel Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace waybar's `network` module and the `wifitui` TUI with a drawn macOS-style Wi-Fi indicator in the bar's right region and a native, event-driven Wi-Fi panel opened by clicking it.

**Architecture:** `src/network.rs` owns the snapshot model, the indicator drawing and the repaint rule. `src/network/backend.rs` is the small backend trait and the pure settings/ordering helpers; `src/network/nm.rs` implements it with blocking `zbus`. `src/network/provider.rs` is one provider thread plus one signal thread and one bus-name thread. `src/network/panel.rs` owns each display's panel state and view, created as a Rune layer-shell overlay. `src/network/config.rs` owns `network.jsonc`.

**Tech Stack:** Rust 2024, Rune (`efdfd97`), `zbus` 5 (already in the lockfile through Rune), `serde_json`, the existing JSONC normalizer. No new system packages, no unsafe, no async runtime.

**Spec:** [`design/2026-12-04-network-panel.md`](../../../design/2026-12-04-network-panel.md)

## Global Constraints

- Rust edition 2024. Do not add any dependency beyond `zbus = "5"`; do not introduce unsafe code.
- Do not run `cargo fmt`; preserve the surrounding formatting by hand.
- Committed code, comments, docs and commit messages are English. No absolute home paths and no machine names in committed files.
- Build and test through the nix shell beside the checkout. From the repository root:
  `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test'`
  (replace `cargo test` with the command named in a step).
- Every NetworkManager read and call goes through D-Bus with blocking `zbus`; never call `nmcli` or any other binary for network state.
- All UI work happens in Rune on the event thread. No D-Bus call runs in a view; the provider thread owns every call.
- The indicator is inserted immediately before the battery in the right region; the battery remains flush with the right edge.
- A password is typed only in the panel's `TextEdit`, moved into one command, and passed to NetworkManager once. It is never logged, never stored in panel state after the command is built, never put in a snapshot, and the editor uses `TextEdit::replace_text`/`clear` (which wipe the old allocation and the undo history).
- `Snapshot` equality compares the drawn state only: `kind` and the visual fields of `attempt`. `bandwidth` never changes the committed state; a sample repaints only a bar whose tooltip is open.
- Store `bars: u8` (0..=3), never the raw strength, in anything compared.
- Reduced motion is honoured: the connecting sweep becomes a still, fully lit fan and the scanning shimmer becomes a static label.
- Colours come only from `palette::Colors`: `base`, `accent`, `variant`, `heading`, `divider`, and the panel tint from `Palette::tint`.
- If NetworkManager is missing, stopped or restarted, the bar keeps drawing; the indicator shows `Unavailable` and the panel shows a short message with the radio switch disabled.
- The working tree already contains formatting-only edits to `src/main.rs` and two lines in `TODO.md` that this plan did not make. Preserve them; stage only the files a task names, and when `src/main.rs` is committed its existing formatting diff rides along unchanged.

## Review Focus

- `signal_bars` boundaries: 33 -> 1, 34 -> 2, 66 -> 2, 67 -> 3.
- An SSID of only invalid bytes becomes replacement characters and an empty SSID is hidden from the panel.
- Duplicate SSIDs keep the strongest AP and its path; rows with a saved profile sort first, then by bars, then case-insensitive SSID.
- A raw signal change that stays inside the same bars value does not repaint a resting bar; an SSID, status, connectivity, bars or `attempt` change does. A bandwidth sample never changes the committed snapshot.
- A typed password is gone from the panel state the moment the connect command is built, and a failed typed-secret attempt re-expands the same row with an error and an empty field.
- A known profile on `NO_SECRETS` re-expands the password field; a wrong password on a typed attempt re-expands it; other failures leave the row retryable.
- Closing one display's panel leaves another display's panel open and stops bandwidth sampling only when the last panel closes.
- Escape collapses an expanded row first and closes the panel second. A press outside closes only that display's panel.
- NetworkManager absent or restarted never panics a thread or freezes the bar.

---

### Task 1: The pure network model

**Files:**
- Create: `src/network.rs`
- Create: `src/network/provider.rs` (the channel types only; the loop arrives in Task 5)
- Modify: `src/main.rs` (add `mod network;` beside the other modules)
- Modify: `Cargo.toml` (add `zbus = "5"`)
- Test: `#[cfg(test)] mod tests` inside `src/network.rs` and `src/network/provider.rs`

**Interfaces:**
- Consumes: `rune::Color`, `rune::tok`, `zbus::zvariant::OwnedObjectPath`, `crate::palette::Colors`, `std::sync::mpsc`.
- Produces (all public unless noted):
  - `pub type Path = zbus::zvariant::OwnedObjectPath;`
  - `pub fn signal_bars(strength: u8) -> u8`
  - `pub fn frequency_ghz(mhz: u32) -> String`
  - `pub fn decode_ssid(bytes: &[u8]) -> String`
  - `pub fn is_secured(flags: u32, wpa: u32, rsn: u32) -> bool`
  - `pub fn format_rate(bytes_per_second: f64) -> String`
  - `pub struct Bandwidth { pub rx: f64, pub tx: f64, pub known: bool }` with `Default`, `line() -> Option<String>`.
  - `pub enum Connectivity { None, Portal, Limited, Full, Unknown }` with `from_nm(u32) -> Connectivity` and `warning(self) -> bool`.
  - `pub struct Snapshot { pub kind: Kind, pub attempt: Option<Attempt>, pub bandwidth: Bandwidth }` with `Default` and `repaints(&self, next: &Snapshot) -> bool`.
  - `pub enum Kind { Wifi { ssid: String, iface: String, mhz: u32, bars: u8, secured: bool, connectivity: Connectivity }, Ethernet { iface: Option<String> }, Disconnected { wireless: bool }, Unavailable }`.
  - `pub struct Attempt { pub active: Path, pub ssid: Option<String>, pub mhz: Option<u32>, pub bars: Option<u8>, pub secured: bool }`.
  - `pub struct Network { pub ssid: String, pub ap: Path, pub strength: u8, pub bars: u8, pub mhz: u32, pub secured: bool, pub profile: Option<Path> }`.
  - `pub struct Current { pub ssid: String, pub mhz: u32, pub bars: u8, pub secured: bool, pub active: Path, pub device: Path }`.
  - `pub struct PanelData { pub networks: Vec<Network>, pub current: Option<Current>, pub scanning: bool, pub unavailable: bool, pub wireless: bool, pub attempt: Option<Attempt>, pub outcome: Option<Outcome> }`, `Default`.
  - `pub struct Outcome { pub seq: u64, pub ssid: String, pub ok: bool, pub no_secrets: bool, pub typed: bool }`.
  - `pub fn dedupe_networks(networks: Vec<Network>) -> Vec<Network>`
  - `pub fn sort_networks(networks: &mut [Network])`
  - `pub enum Pose { Wifi(u8), Connecting, Disconnected, RadioOff, Ethernet, Limited, Unavailable }`
  - `pub fn pose(snapshot: &Snapshot) -> Pose`
  - `pub fn headline(snapshot: &Snapshot) -> String`
  - `pub fn tooltip_row(snapshot: &Snapshot) -> Option<String>`
  - `pub struct State { pub snapshot: Snapshot, pub hovered: bool }` (`Default`) for the bar module.
  - In `src/network/provider.rs`:
    - `pub enum Command { Wake, Interest, PanelOpened, PanelClosed, Scan, Connect { target: Network, secret: Option<String> }, Disconnect { active: Path, device: Path }, SetWireless(bool), Refresh }`.
    - `pub enum Event { Changed { path: Path, changed: Vec<String> }, AccessPointAdded(Path), AccessPointRemoved(Path), NamePresent(bool) }`.
    - `pub enum Message { Command(Command), Event(Event) }`.
    - `#[derive(Clone)] pub struct Commands(std::sync::mpsc::Sender<Message>)` with `command(&self, command: Command)` and `#[cfg(test)] pub fn test_sender() -> Commands`.
    - `#[derive(Clone, Default)] pub struct Interest(std::sync::Arc<std::sync::atomic::AtomicUsize>)` with `enter()`, `leave()`, `active() -> bool`.
    - `pub fn channel() -> (Commands, std::sync::mpsc::Receiver<Message>)`.

- [ ] **Step 1: Add the dependency and write the failing tests**

Add `zbus = "5"` to `[dependencies]` in `Cargo.toml`. Leave the lockfile alone; `cargo test` will record the now-direct dependency without changing versions.

Add `mod network;` to `src/main.rs`, create `src/network.rs`, add `pub mod provider;` and create `src/network/provider.rs` with the channel types. Append the model tests to `src/network.rs` and this test to `src/network/provider.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    fn path(text: &str) -> Path {
        Path::try_from(text).expect("a valid object path")
    }

    #[test]
    fn bars_follow_the_three_thresholds() {
        assert_eq!(signal_bars(0), 0);
        for strength in [1, 33] {
            assert_eq!(signal_bars(strength), 1);
        }
        for strength in [34, 66] {
            assert_eq!(signal_bars(strength), 2);
        }
        for strength in [67, 100] {
            assert_eq!(signal_bars(strength), 3);
        }
    }

    #[test]
    fn frequency_always_has_one_decimal() {
        assert_eq!(frequency_ghz(2412), "2.4");
        assert_eq!(frequency_ghz(2437), "2.4");
        assert_eq!(frequency_ghz(5180), "5.2");
        assert_eq!(frequency_ghz(6000), "6.0");
    }

    #[test]
    fn ssids_decode_lossily_and_keep_empty() {
        assert_eq!(decode_ssid(b"HOME-2.4"), "HOME-2.4");
        assert_eq!(decode_ssid(&[0xff, 0xfe]), "\u{fffd}\u{fffd}");
        assert_eq!(decode_ssid(&[]), "");
    }

    #[test]
    fn rates_switch_units_at_a_thousand_and_a_million() {
        assert_eq!(format_rate(0.0), "0 B/s");
        assert_eq!(format_rate(999.0), "999 B/s");
        assert_eq!(format_rate(1_000.0), "1 kB/s");
        assert_eq!(format_rate(1_500.0), "2 kB/s");
        assert_eq!(format_rate(1_000_000.0), "1.0 MB/s");
        assert_eq!(format_rate(1_250_000.0), "1.3 MB/s");
    }

    #[test]
    fn bandwidth_line_has_both_directions() {
        let bandwidth = Bandwidth { rx: 1_200_000.0, tx: 34_000.0, known: true };
        assert_eq!(bandwidth.line().as_deref(), Some("⇣1.2 MB/s  ⇡34 kB/s"));
        assert!(Bandwidth::default().line().is_none());
    }

    #[test]
    fn connectivity_flags_limited_and_portal() {
        assert!(Connectivity::from_nm(2).warning());
        assert!(Connectivity::from_nm(3).warning());
        assert!(!Connectivity::from_nm(4).warning());
        assert!(!Connectivity::from_nm(5).warning());
        assert!(!Connectivity::from_nm(1).warning());
    }

    #[test]
    fn dedupe_keeps_the_strongest_ap_and_drops_empty() {
        let row = |ssid: &str, strength: u8, ap: &str| Network {
            ssid: ssid.to_owned(),
            ap: path(ap),
            strength,
            bars: signal_bars(strength),
            mhz: 5180,
            secured: true,
            profile: None,
        };
        let deduped = dedupe_networks(vec![
            row("", 99, "/org/freedesktop/NetworkManager/AccessPoint/1"),
            row("Cafe", 20, "/org/freedesktop/NetworkManager/AccessPoint/2"),
            row("Cafe", 80, "/org/freedesktop/NetworkManager/AccessPoint/3"),
        ]);
        assert_eq!(deduped.len(), 1);
        assert_eq!(deduped[0].strength, 80);
        assert_eq!(deduped[0].ap, path("/org/freedesktop/NetworkManager/AccessPoint/3"));
    }

    #[test]
    fn sorting_puts_known_then_signal_then_name() {
        let row = |ssid: &str, strength: u8, profile: Option<&str>| Network {
            ssid: ssid.to_owned(),
            ap: path("/org/freedesktop/NetworkManager/AccessPoint/1"),
            strength,
            bars: signal_bars(strength),
            mhz: 2412,
            secured: false,
            profile: profile.map(path),
        };
        let mut rows = vec![
            row("zeta", 80, None),
            row("Alpha", 40, None),
            row("beta", 40, None),
            row("known", 10, Some("/org/freedesktop/NetworkManager/Settings/1")),
            row("Zulu", 90, None),
        ];
        sort_networks(&mut rows);
        let names: Vec<&str> = rows.iter().map(|row| row.ssid.as_str()).collect();
        assert_eq!(names, ["known", "Zulu", "zeta", "Alpha", "beta"]);
    }

    #[test]
    fn snapshot_repaints_on_visual_fields_only() {
        let base = Snapshot::default();
        let mut same = base.clone();
        same.bandwidth = Bandwidth { rx: 10.0, tx: 5.0, known: true };
        assert!(!base.repaints(&same));

        let mut bars = base.clone();
        bars.kind = Kind::Wifi {
            ssid: "HOME".to_owned(),
            iface: "wlo1".to_owned(),
            mhz: 5180,
            bars: 2,
            secured: true,
            connectivity: Connectivity::Full,
        };
        assert!(base.repaints(&bars));

        let mut same_bars = bars.clone();
        same_bars.kind = Kind::Wifi {
            ssid: "HOME".to_owned(),
            iface: "wlo1".to_owned(),
            mhz: 5180,
            bars: 2,
            secured: true,
            connectivity: Connectivity::Limited,
        };
        assert!(bars.repaints(&same_bars));

        let attempt = |active: &str, bars: u8| Attempt {
            active: path(active),
            ssid: Some("HOME".to_owned()),
            mhz: Some(5180),
            bars: Some(bars),
            secured: true,
        };
        let mut first = base.clone();
        first.attempt = Some(attempt("/org/freedesktop/NetworkManager/ActiveConnection/1", 2));
        let mut second = first.clone();
        second.attempt = Some(attempt("/org/freedesktop/NetworkManager/ActiveConnection/2", 2));
        assert!(!first.repaints(&second));
        second.attempt = Some(attempt("/org/freedesktop/NetworkManager/ActiveConnection/2", 3));
        assert!(first.repaints(&second));
    }

    #[test]
    fn a_snapshot_pose_prefers_a_live_attempt() {
        assert_eq!(pose(&Snapshot::default()), Pose::Disconnected);
        let mut snapshot = Snapshot::default();
        snapshot.attempt = Some(Attempt {
            active: path("/org/freedesktop/NetworkManager/ActiveConnection/1"),
            ssid: Some("HOME".to_owned()),
            mhz: Some(5180),
            bars: Some(2),
            secured: true,
        });
        assert_eq!(pose(&snapshot), Pose::Connecting);
    }
}
```

In `src/network/provider.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interest_counts_balance() {
        let interest = Interest::default();
        assert!(!interest.active());
        interest.enter();
        interest.enter();
        assert!(interest.active());
        interest.leave();
        assert!(interest.active());
        interest.leave();
        assert!(!interest.active());
    }
}
```

- [ ] **Step 2: Run the tests and confirm they fail**

Run: `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test network::'`
Expected: compile errors for the missing types/functions.

- [ ] **Step 3: Implement the model**

Implement with these exact choices:

- `Snapshot::default()` is `Kind::Disconnected { wireless: true }`, no attempt, `Bandwidth::default()`.
- `Kind` derives `Clone, Debug, Eq, PartialEq`; `Connectivity` derives `Clone, Copy, Debug, Eq, PartialEq`; `Attempt`, `Network`, `Current`, `Outcome`, `PanelData` derive `Clone, Debug, PartialEq` (`Network` and `Current` also `Eq`; `Path` is `Eq`).
- `impl PartialEq for Snapshot` compares `kind` and `attempt` only; `repaints` returns `self != next`.
- `impl PartialEq for Attempt` compares `ssid`, `mhz`, `bars` and `secured`, not `active`.
- `impl Default for PanelData` is empty networks, no current, `scanning = false`, `unavailable = false`, `wireless = true`, no attempt/outcome.
- `Connectivity::from_nm`: `1 -> None`, `2 -> Portal`, `3 -> Limited`, `4 -> Full`, everything else `Unknown`.
- `is_secured`: `flags & 1 != 0 || wpa != 0 || rsn != 0`.
- `frequency_ghz`: `format!("{:.1}", mhz as f64 / 1000.0)`.
- `format_rate`: below 1000 -> `"{:.0} B/s"`, below 1_000_000 -> `"{:.0} kB/s"` using 1000, else `"{:.1} MB/s"` using 1_000_000.
- `Bandwidth::line`: `None` unless `known`; otherwise `format!("⇣{}  ⇡{}", format_rate(rx), format_rate(tx))`.
- `dedupe_networks`: drop empty SSIDs; keep the first row per SSID unless a later row has strictly greater `strength`, in which case replace it.
- `sort_networks`: stable `sort_by` comparing `profile.is_some()` descending, then `bars` descending, then `ssid.to_lowercase()` ascending.
- `pose`: `attempt.is_some()` -> `Connecting`; `Wifi` with `connectivity.warning()` -> `Limited`; `Wifi(bars)` otherwise; `Disconnected { wireless: false }` -> `RadioOff`; Ethernet; Unavailable.
- `headline`: Wi-Fi `"{ssid} ({frequency_ghz(mhz)} GHz)"`, Ethernet `iface` or `"Ethernet"`, `"Disconnected"`, `"Wi-Fi off"`, `"NetworkManager unavailable"`.
- `tooltip_row`: `bandwidth.line()` for Wi-Fi and Ethernet only.
- `State` derives `Clone, Debug, Default, PartialEq`.

- [ ] **Step 4: Run the tests**

Run: `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test network::tests'`
Expected: all model tests pass.

- [ ] **Step 5: Commit**

```sh
git add Cargo.toml Cargo.lock src/network.rs src/main.rs
git commit -m "feat(network): add the snapshot model and pure helpers"
```

---

### Task 2: The `network.jsonc` configuration

**Files:**
- Create: `src/network/config.rs`
- Modify: `src/network.rs` (add `pub mod config;`)
- Test: `#[cfg(test)] mod tests` inside `src/network/config.rs`

**Interfaces:**
- Consumes: `crate::jsonc::normalize`, `serde_json::Value`, `std::path::{Path, PathBuf}`, `std::time::SystemTime`.
- Produces:
  - `pub struct Config { pub advanced_command: Vec<String> }`, `Clone, Debug, PartialEq`, `Default`.
  - `pub fn path() -> Option<PathBuf>` (`$OMN_BAR_NETWORK`, else the suite config folder + `network.jsonc`).
  - `pub fn load() -> (Config, Vec<String>)`, `pub fn read() -> std::io::Result<(Config, Vec<String>)>`, `pub fn from_json(&str) -> Result<(Config, Vec<String>), String>`, `pub fn stamp(Option<&Path>) -> Option<(SystemTime, u64)>`.
  - `impl Config { pub fn command(&self) -> Option<Vec<String>> }`.
  - The default command is `["rio", "-e", "wifitui", "--theme=$HOME/.config/wifitui/theme.toml"]`.

- [ ] **Step 1: Write the failing tests**

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_runs_the_advanced_tui() {
        let config = Config::default();
        assert_eq!(config.advanced_command, [
            "rio",
            "-e",
            "wifitui",
            "--theme=$HOME/.config/wifitui/theme.toml",
        ]);
    }

    #[test]
    fn a_partial_file_keeps_the_default_command() {
        let (config, warnings) = from_json("{}").expect("valid JSONC");
        assert!(warnings.is_empty());
        assert_eq!(config, Config::default());
    }

    #[test]
    fn a_full_file_replaces_the_command_and_unknown_keys_are_ignored() {
        let (config, warnings) =
            from_json(r#"{"advanced_command":["kitty","wifitui"],"other":true}"#)
                .expect("valid JSONC");
        assert!(warnings.is_empty());
        assert_eq!(config.advanced_command, ["kitty", "wifitui"]);
    }

    #[test]
    fn an_empty_array_disables_the_footer() {
        let (config, warnings) = from_json(r#"{"advanced_command":[]}"#).expect("valid JSONC");
        assert!(warnings.is_empty());
        assert!(config.command().is_none());
    }

    #[test]
    fn a_bad_shape_warns_and_keeps_the_default() {
        for text in [
            r#"{"advanced_command":"rio"}"#,
            r#"{"advanced_command":["rio",2]}"#,
            r#"{"advanced_command":[""]}"#,
        ] {
            let (config, warnings) = from_json(text).expect("valid JSONC");
            assert_eq!(config, Config::default());
            assert_eq!(warnings.len(), 1, "{text}");
        }
    }

    #[test]
    fn a_malformed_file_is_an_error() {
        assert!(from_json("[").is_err());
        assert!(from_json("[]").is_err());
    }

    #[test]
    fn home_expands_in_each_argument() {
        let expanded = expand(
            "--theme=$HOME/.config/wifitui/theme.toml",
            Some("/home/person"),
        );
        assert_eq!(expanded, "--theme=/home/person/.config/wifitui/theme.toml");
        assert_eq!(expand("literal", None), "literal");
        assert_eq!(expand("$HOME/bin", None), "$HOME/bin");
    }
}
```

- [ ] **Step 2: Run the tests and confirm they fail**

Run: `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test network::config'`

- [ ] **Step 3: Implement the module**

Copy the shape of `src/battery/config.rs`:

- `FIRST_RUN` file contains comments and the default `advanced_command` array.
- `path()` checks `OMN_BAR_NETWORK`; otherwise `rune::dirs::AppDirs::new("omynix")` + `apps/omn-bar/network.jsonc`.
- `load()` writes `FIRST_RUN` on `NotFound` and returns one warning that it did.
- `read()` reads the file and calls `from_json`.
- `from_json` normalizes JSONC; a parse error or non-object is `Err` with a message saying the last settings are kept. `advanced_command` must be an array of non-empty strings; otherwise warn once and keep the default. Unknown keys are ignored.
- `expand(arg, home)` replaces every `"$HOME"` when `home` is `Some`; otherwise returns the argument unchanged.
- `Config::command()` returns `None` for an empty list; otherwise expands each argument with `std::env::var("HOME").ok().as_deref()` and returns `Some`.

- [ ] **Step 4: Run the tests**

Run: `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test network::config'`
Expected: all pass.

- [ ] **Step 5: Commit**

```sh
git add src/network/config.rs src/network.rs
git commit -m "feat(network): add the network.jsonc settings"
```

---

### Task 3: The drawn indicator, its bar slot and the headless scenes

**Files:**
- Modify: `src/network.rs` (drawing helpers and `view`)
- Modify: `src/main.rs` (`Bar` fields, `init`, right region, scenes)
- Test: `src/network.rs` tests plus headless snapshots

**Interfaces:**
- Consumes: `rune::{canvas, el, row, Shape, LineCap, LoopSpec, Spring, Color, El, tok}`, `crate::palette::Colors`.
- Produces:
  - `pub fn arc_points(center: [f32; 2], radius: f32, start_deg: f32, sweep_deg: f32, steps: usize) -> Vec<[f32; 2]>`.
  - `pub fn fan(pose: Pose, colors: &palette::Colors, reduced_motion: bool) -> El`.
  - `pub fn view(snapshot: &Snapshot, colors: &palette::Colors, reduced_motion: bool, t: &tok::Theme) -> El`.
  - `Bar` fields: `pub network: network::State`, `pub network_rect: [f32; 4]`.
  - Scenes: `network-3`, `network-2`, `network-1`, `network-0`, `network-connecting`, `network-off`, `network-ethernet`, `network-limited`, `network-unavailable`.

- [ ] **Step 1: Write the failing geometry tests**

Add to `src/network.rs`:

```rust
#[test]
fn an_arc_starts_and_ends_on_its_angles() {
    let points = arc_points([0.0, 0.0], 10.0, -90.0, 90.0, 8);
    assert_eq!(points.len(), 9);
    assert!((points[0][0]).abs() < 1e-4 && (points[0][1] + 10.0).abs() < 1e-4);
    assert!((points[8][0] - 10.0).abs() < 1e-4 && points[8][1].abs() < 1e-4);
}

#[test]
fn a_dot_is_a_closed_ring_of_points() {
    let points = circle_points([4.0, 5.0], 1.5, 12);
    assert_eq!(points.len(), 12);
    assert!(points.iter().all(|[x, y]| ((x - 4.0).powi(2) + (y - 5.0).powi(2) - 2.25).abs() < 1e-3));
}
```

- [ ] **Step 2: Run the tests and confirm they fail**

Run: `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test network::tests'`

- [ ] **Step 3: Implement the drawing**

Geometry, fixed as the starting point (the builder may tune by eye but keeps the shape and tests):

- Module `MODULE_W = 20.0`, `HIT_H = 26.0`, art `ART_W = 16.0`, `ART_H = 13.0`.
- Fan centre `[3.0, 11.0]`, radii `[4.6, 8.2, 11.4]`, sweep `-90.0` to `0.0` (90 degrees), 8 steps per arc, stroke `1.4`, round caps.
- Solid dot radius `1.3` at the centre, built with `circle_points`.
- Active arcs and the dot use `colors.base`; inactive arcs use `colors.base.alpha(0.25)`.
- `Pose::Wifi(bars)` draws `bars` full arcs and the rest dim.
- `Pose::Connecting` draws a dim fan behind and three absolute canvases, each one arc with `LoopSpec::opacity(1.2, 0.0 / 0.2 / 0.4, 0.2, 1.0)`. Reduced motion draws the fully lit fan with no loop.
- `Pose::Disconnected`, `Pose::RadioOff`, `Pose::Unavailable` draw the dim fan plus a diagonal `colors.variant` slash from the lower left to the upper right.
- `Pose::Ethernet` draws a cable: plug body `6.5 x 5.5` rounded, a `2.0 x 3.0` strain relief, two `0.8` contact lines above it, and a tail from the plug to the lower right.
- `Pose::Limited` draws the full fan plus a small `colors.accent` warning triangle at the lower right.
- The bar module is a row `.key("network")`, `.role("image")`, `.label(text)`, `.h(HIT_H)`, `.px(4.0)`, `.center()`, `.hover(t.hover)`, `.hit()`, `.help(headline)`, optionally `.help_row(bandwidth line)`, with `fan(...)` inside.
- `label`: `"Wi-Fi {ssid}, {bars} bars"`, `"Connecting to {ssid}"` (or `"Connecting"`), `"Disconnected"`, `"Wi-Fi off"`, `"Ethernet"`, `"Wi-Fi limited"`, `"NetworkManager unavailable"`.

In `src/main.rs`:

- Add `network: network::State` and `network_rect: [0.0; 4]` to `Bar` and `init`.
- In `view`, insert the network module immediately after the right-right divider and before the battery:

```rust
let right = right
    .child(network::view(
        &s.network.snapshot,
        &colors,
        cx.is_reduced_motion(),
        &t,
    )
    .on_layout(|s: &mut Bar, rect| s.network_rect = rect)
    .on_hover_change(|s: &mut Bar, inside, _| s.network.hovered = inside));
```

Keep the existing battery `match` after it, so a machine with no battery still draws the network module and a machine with a battery keeps it flush right.

- Rename `BATTERY_SCENES` to `SCENES`, keep every battery scene, and append the network scenes. Add helpers that set `s.network.snapshot`:
  - `network-3`: Wi-Fi, SSID `AGUIBAL-5.8Ghz`, `wlo1`, 5180 MHz, 3 bars, secured, Full.
  - `network-2` / `network-1` / `network-0`: same SSID, the given bars, Full.
  - `network-connecting`: the 2-bar Wi-Fi snapshot plus `attempt` with SSID `AGUIBAL-5.8Ghz`, 5180 MHz, 2 bars, secured, active path `/org/freedesktop/NetworkManager/ActiveConnection/1`.
  - `network-off`: `Disconnected { wireless: false }`.
  - `network-ethernet`: `Ethernet { iface: Some("enp1s0".to_owned()) }`.
  - `network-limited`: the 3-bar Wi-Fi snapshot with `Connectivity::Limited`.
  - `network-unavailable`: `Kind::Unavailable`.

- [ ] **Step 4: Run tests and render the indicator snapshots**

Run: `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test'`
Then:

```sh
for s in 3 2 1 0 connecting off ethernet limited unavailable; do
  cargo run -- --scene "network-$s" --snap "snapshots/network-$s.png" \
    --crop network --scale 2 --at 1.0
done
```

Inspect each PNG: the fan opens to the upper right, inactive arcs are visibly dimmer, the slash crosses the fan, the cable reads horizontally, and the warning sits inside the module crop. Fix geometry values, not the tests.

- [ ] **Step 5: Commit**

```sh
git add src/network.rs src/main.rs snapshots/network-*.png
git commit -m "feat(network): draw the Wi-Fi indicator beside the battery"
```

---

### Task 4: The backend trait and the NetworkManager implementation

**Files:**
- Create: `src/network/backend.rs`
- Create: `src/network/nm.rs`
- Modify: `src/network.rs` (add `pub mod backend; pub mod nm;`)
- Test: `#[cfg(test)] mod tests` inside `src/network/backend.rs` and `src/network/nm.rs`

**Interfaces:**
- Consumes: `zbus::blocking::{Connection, Proxy}`, `zbus::zvariant::{OwnedObjectPath, OwnedValue, Value}`, `zbus::fdo`, `std::collections::{HashMap, HashSet}`.
- Produces:
  - `#[derive(Debug)] pub struct Error(pub String)` implementing `Display`, `std::error::Error`, and `From<zbus::Error>`.
  - `pub trait Backend: Send` with exactly the design's methods (`snapshot`, `networks`, `scan`, `connect`, `progress`, `disconnect`, `set_wireless`, `tracked`).
  - `pub enum Progress { Connecting, Activated, Failed { no_secrets: bool } }`.
  - `pub type Settings = HashMap<String, HashMap<String, Value<'static>>>`.
  - `pub fn settings_for(ssid: &str, secret: Option<&str>) -> Settings`.
  - `pub fn profile_ssid(settings: &HashMap<String, HashMap<String, OwnedValue>>) -> Option<String>`.
  - `pub fn profile_is_wifi(settings: &HashMap<String, HashMap<String, OwnedValue>>) -> bool`.
  - `pub const NM_NAME: &str = "org.freedesktop.NetworkManager";`
  - `pub const NM_PATH: &str = "/org/freedesktop/NetworkManager";`
  - `pub const SETTINGS_PATH: &str = "/org/freedesktop/NetworkManager/Settings";`
  - `pub struct Tracked { pub manager: bool, pub device: Option<Path>, pub access_point: Option<Path>, pub active: Option<Path>, pub settings: Vec<Path>, pub panel: bool }`, `Clone, Debug, Default, PartialEq`, with `wants(&self, path: &ObjectPath<'_>) -> bool`.
  - `pub struct Nm` implementing `Backend`, with `pub fn open() -> Result<Nm, Error>`.

- [ ] **Step 1: Write the failing pure tests**

In `src/network/backend.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn value<'a>(map: &'a Settings, section: &str, key: &str) -> &'a Value<'static> {
        &map[section][key]
    }

    #[test]
    fn an_open_network_has_no_security_section() {
        let settings = settings_for("Cafe", None);
        assert_eq!(
            value(&settings, "802-11-wireless", "ssid").downcast_ref::<Vec<u8>>(),
            Some(&b"Cafe".to_vec())
        );
        assert_eq!(
            value(&settings, "802-11-wireless", "mode").downcast_ref::<&str>(),
            Some(&"infrastructure")
        );
        assert!(!settings.contains_key("802-11-wireless-security"));
        assert_eq!(
            value(&settings, "connection", "type").downcast_ref::<&str>(),
            Some(&"802-11-wireless")
        );
    }

    #[test]
    fn a_psk_network_carries_key_mgmt_and_the_secret() {
        let settings = settings_for("Home", Some("correct horse"));
        let security = &settings["802-11-wireless-security"];
        assert_eq!(
            security["key-mgmt"].downcast_ref::<&str>(),
            Some(&"wpa-psk")
        );
        assert_eq!(
            security["psk"].downcast_ref::<&str>(),
            Some(&"correct horse")
        );
    }

    #[test]
    fn a_profile_without_wifi_settings_is_not_wifi() {
        let mut settings = HashMap::new();
        settings.insert("connection".to_owned(), HashMap::new());
        assert!(!profile_is_wifi(&settings));
        assert_eq!(profile_ssid(&settings), None);
    }

    #[test]
    fn tracked_paths_are_the_manager_the_device_the_ap_and_its_profiles() {
        let mut tracked = Tracked { manager: true, panel: false, ..Tracked::default() };
        assert!(tracked.wants(ObjectPath::from_static_str(NM_PATH).unwrap()));
        assert!(!tracked.wants(ObjectPath::from_static_str(SETTINGS_PATH).unwrap()));
        tracked.device = Some(Path::try_from("/org/freedesktop/NetworkManager/Devices/2").unwrap());
        assert!(tracked.wants(ObjectPath::from_static_str("/org/freedesktop/NetworkManager/Devices/2").unwrap()));
        assert!(!tracked.wants(ObjectPath::from_static_str("/org/freedesktop/NetworkManager/Devices/3").unwrap()));
    }
}
```

In `src/network/nm.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_volatile_and_grouped() {
        let settings = backend::settings_for("Home", Some("password1"));
        assert!(settings.contains_key("connection"));
        assert!(settings.contains_key("802-11-wireless"));
        assert!(settings.contains_key("802-11-wireless-security"));
    }

    #[test]
    fn a_profile_ssid_is_decoded_lossily() {
        let mut settings = HashMap::new();
        let mut wifi = HashMap::new();
        wifi.insert("ssid".to_owned(), OwnedValue::from(Value::from(vec![0xffu8, 0xfe])));
        settings.insert("802-11-wireless".to_owned(), wifi);
        assert_eq!(backend::profile_ssid(&settings).as_deref(), Some("\u{fffd}\u{fffd}"));
        assert!(backend::profile_is_wifi(&settings));
    }

    #[test]
    fn a_hidden_ap_is_secured_only_when_a_flag_is_set() {
        assert!(is_secured(1, 0, 0));
        assert!(is_secured(0, 0x1, 0));
        assert!(is_secured(0, 0, 0x2));
        assert!(!is_secured(0, 0, 0));
    }
}
```

- [ ] **Step 2: Run the tests and confirm they fail**

Run: `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test network::backend network::nm'`

- [ ] **Step 3: Implement `backend.rs`**

- `settings_for(ssid, secret)` builds `HashMap<String, HashMap<String, Value<'static>>>`:
  - `connection`: `id` = SSID, `type` = `"802-11-wireless"`.
  - `802-11-wireless`: `ssid` = `ssid.as_bytes().to_vec()`, `mode` = `"infrastructure"`.
  - when `secret` is `Some`: `802-11-wireless-security` with `key-mgmt` = `"wpa-psk"` and `psk` = the secret.
- `profile_is_wifi`: the settings contain `802-11-wireless`.
- `profile_ssid`: read `802-11-wireless.ssid`, downcast to `Vec<u8>` (or `Array<u8>`), run the model's `decode_ssid`.
- `Tracked::wants`: manager path always; `device`/`access_point`/`active` equality; any path in `settings`; `SETTINGS_PATH` always (the provider needs NewConnection/ConnectionRemoved). AP list events are not path-filtered here; the signal thread checks `panel` for those.
- `Error` uses the message as its `Display` body.

- [ ] **Step 4: Implement `nm.rs`**

Constants: manager interface `org.freedesktop.NetworkManager`, properties `org.freedesktop.DBus.Properties`, device `org.freedesktop.NetworkManager.Device`, wireless device `org.freedesktop.NetworkManager.Device.Wireless`, access point `org.freedesktop.NetworkManager.AccessPoint`, settings `org.freedesktop.NetworkManager.Settings`, settings connection `org.freedesktop.NetworkManager.Settings.Connection`, active connection `org.freedesktop.NetworkManager.Connection.Active`.

Use blocking proxies created with owned names so they store as `Proxy<'static>`.

- `open()`: `Connection::system()`, manager and settings proxies, `GetDevices()` (or `Devices` property), then the first device whose `DeviceType == 2`; create its wireless proxy. A machine without Wi-Fi still opens (Ethernet works); a machine without NetworkManager returns `Err`.
- `get_property<T>` helper mapping `zbus::Error` into `backend::Error`.
- `snapshot()`: read manager `State`, `Connectivity`, `PrimaryConnection`, `WirelessEnabled`, `ActivatingConnection`.
  - No primary: `Disconnected { wireless: wireless_enabled }` (`wireless: false` means radio off), plus an attempt from `ActivatingConnection` when it is not `/`.
  - Primary active connection `Type`: `"802-11-wireless"` -> read its `SpecificObject` (the AP) or the device's `ActiveAccessPoint`; build `Kind::Wifi` with `iface` from the Wi-Fi device's `Interface`, `bars = signal_bars(strength)`, `secured` from `Flags/WpaFlags/RsnFlags`, `connectivity` from the manager value.
  - `"802-3-ethernet"`: `Kind::Ethernet { iface }` from the active connection's first device `Interface`/`IpInterface`.
  - Other primary types: treat as Ethernet if a primary connection exists, with `iface` if readable.
- `networks()`: `ListConnections`, `GetSettings` each, keep Wi-Fi profiles in `ssid -> profile path`; `GetAllAccessPoints` on the wireless proxy; read each AP's `Ssid`, `Strength`, `Frequency`, `Flags`, `WpaFlags`, `RsnFlags`; build `Network` rows with `profile` from the map; `dedupe_networks` + `sort_networks`. `current` is the active Wi-Fi row when the primary connection is Wi-Fi.
- `scan()`: `RequestScan(&HashMap::<String, Value>::new())` on the wireless proxy, then `networks()`. No wireless device -> `networks()`.
- `connect(target, secret)`:
  - `profile.is_some() && secret.is_none()`: manager `ActivateConnection(profile, device, target.ap)`; parse one `OwnedObjectPath` as the active path.
  - otherwise: `settings_for(&target.ssid, secret)`; manager `AddAndActivateConnection2(settings, device, target.ap, options)` with options `{"persist": Value::from("volatile")}`; parse `(profile, active, result)` and ignore `profile`/`result`.
  - return `Attempt { active, ssid: Some(target.ssid.clone()), mhz: Some(target.mhz), bars: Some(target.bars), secured: target.secured }`.
- `progress(active)`: active connection `State`; `2 -> Activated`; `4 -> Failed { no_secrets }` where `no_secrets` is the Wi-Fi device `StateReason == 7`; everything else `Connecting`.
- `disconnect(active, _device)`: manager `DeactivateConnection(active)`.
- `set_wireless(on)`: manager proxy `set_property("WirelessEnabled", on)`.
- `tracked()`: fill from the cached primary/active/device/settings values and set `panel` to `false` (the provider ORs the real flag).

- [ ] **Step 5: Run the tests and a manual read-only check**

Run: `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test network::backend network::nm'`
Expected: pure tests pass. The D-Bus structs compile but no bus is touched in tests.

- [ ] **Step 6: Commit**

```sh
git add src/network/backend.rs src/network/nm.rs src/network.rs
git commit -m "feat(network): add the backend trait and the NetworkManager implementation"
```

---

### Task 5: Signals, the provider thread and bandwidth

**Files:**
- Create: `src/network/provider.rs`
- Modify: `src/network.rs` (add `pub mod provider;`)
- Modify: `src/main.rs` (channel, `Interest`, bar fields, provider start, hover commands)
- Test: `#[cfg(test)] mod tests` inside `src/network/provider.rs`

**Interfaces:**
- Consumes: `std::sync::mpsc`, `std::sync::{Arc, RwLock, atomic::{AtomicUsize, Ordering}}`, `zbus::blocking::{Connection, MessageIterator}`, `zbus::{MatchRule, message::Type}`, `crate::network::{backend, nm, panel}`.
- Produces:
  - `pub fn channel() -> (Commands, std::sync::mpsc::Receiver<Message>)`.
  - `#[derive(Clone)] pub struct Commands(std::sync::mpsc::Sender<Message>)` with `command(&self, command: Command)`.
  - `pub enum Command { Wake, Interest, PanelOpened, PanelClosed, Scan, Connect { target: Network, secret: Option<String> }, Disconnect { active: Path, device: Path }, SetWireless(bool), Refresh }`.
  - `pub enum Message { Command(Command), Event(Event) }` (public enough for the signal thread).
  - `pub enum Event { Changed { path: Path, changed: Vec<String> }, AccessPointAdded(Path), AccessPointRemoved(Path), NamePresent(bool) }`.
  - `#[derive(Clone, Default)] pub struct Interest(Arc<AtomicUsize>)` with `enter()`, `leave()`, `active() -> bool`.
  - `pub fn spawn(bars: Vec<OverlayHandle<Bar>>, panels: Vec<OverlayHandle<panel::State>>, commands: Commands, rx: Receiver<Message>, interest: Interest)`.
  - `pub fn tracked_wants(tracked: &Tracked, path: &ObjectPath<'_>, member: &str, panel: bool) -> bool` helper (tested).
  - `pub fn rate(previous: (u64, u64, std::time::Instant), now: (u64, u64), at: std::time::Instant) -> Bandwidth`.
  - `fn read_counters(base: &std::path::Path, iface: &str) -> Option<(u64, u64)>` (tests use a temp tree).

- [ ] **Step 1: Write the failing tests**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;
    use std::time::{Duration, Instant};

    fn path(text: &str) -> Path { Path::try_from(text).expect("a valid path") }

    #[test]
    fn tracked_filters_manager_device_ap_and_settings_paths() {
        let tracked = Tracked {
            manager: true,
            device: Some(path("/org/freedesktop/NetworkManager/Devices/2")),
            access_point: Some(path("/org/freedesktop/NetworkManager/AccessPoint/10")),
            active: Some(path("/org/freedesktop/NetworkManager/ActiveConnection/2")),
            settings: vec![path("/org/freedesktop/NetworkManager/Settings/1")],
            panel: false,
        };
        assert!(tracked_wants(&tracked, &ObjectPath::from_static_str(backend::NM_PATH).unwrap(), "PropertiesChanged", false));
        assert!(tracked_wants(&tracked, &ObjectPath::from_static_str("/org/freedesktop/NetworkManager/Devices/2").unwrap(), "PropertiesChanged", false));
        assert!(tracked_wants(&tracked, &ObjectPath::from_static_str("/org/freedesktop/NetworkManager/AccessPoint/10").unwrap(), "PropertiesChanged", false));
        assert!(tracked_wants(&tracked, &ObjectPath::from_static_str("/org/freedesktop/NetworkManager/Settings/1").unwrap(), "PropertiesChanged", false));
        assert!(!tracked_wants(&tracked, &ObjectPath::from_static_str("/org/freedesktop/NetworkManager/Settings/2").unwrap(), "PropertiesChanged", false));
        assert!(!tracked_wants(&tracked, &ObjectPath::from_static_str("/org/freedesktop/NetworkManager/Devices/2").unwrap(), "AccessPointAdded", false));
        assert!(tracked_wants(&tracked, &ObjectPath::from_static_str("/org/freedesktop/NetworkManager/Devices/2").unwrap(), "AccessPointAdded", true));
    }

    #[test]
    fn a_rate_uses_the_real_elapsed_time() {
        let start = Instant::now();
        let bandwidth = rate((0, 1000, start), (1_500_000, 1_001_000), start + Duration::from_secs(2));
        assert!(bandwidth.known);
        assert!((bandwidth.rx - 750_000.0).abs() < 1e-6);
        assert!((bandwidth.tx - 500.0).abs() < 1e-6);
    }

    #[test]
    fn counters_read_the_sysfs_interface() {
        let root = std::env::temp_dir().join(format!("omn-bar-network-{}", std::process::id()));
        let stats = root.join("wlo1").join("statistics");
        std::fs::create_dir_all(&stats).unwrap();
        std::fs::write(stats.join("rx_bytes"), "1200\n").unwrap();
        std::fs::write(stats.join("tx_bytes"), "34\n").unwrap();
        assert_eq!(read_counters(&root, "wlo1"), Some((1200, 34)));
        assert_eq!(read_counters(&root, "missing"), None);
        drop(std::fs::remove_dir_all(root));
    }
}
```

- [ ] **Step 2: Run the tests and confirm they fail**

Run: `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test network::provider'`

- [ ] **Step 3: Implement the signal thread**

- One blocking `Connection::system()` per thread. The signal thread builds one rule:
  `MatchRule::builder().msg_type(Type::Signal).sender(NM_NAME)?.path_namespace(NM_PATH)?.build()`.
  `MessageIterator::for_match_rule(rule, &connection, None)`.
- For each message:
  - `PropertiesChanged`: body `(String, HashMap<String, OwnedValue>, Vec<String>)`; path from the header; send `Changed { path, changed }`.
  - `AccessPointAdded` / `AccessPointRemoved`: body `(OwnedObjectPath,)`; send the event only when `tracked.panel` and the header path is the tracked device.
  - `NewConnection` / `ConnectionRemoved`: send `Changed { path: SETTINGS_PATH, changed: vec![] }`.
  - Other members ignored.
- Every message is filtered with `tracked_wants`. Take the flag from the guard itself rather than re-locking:
  `let guard = tracked.read(); let panel = guard.panel; if tracked_wants(&guard, path, member, panel) { ... }`.
  Never block holding the lock.

- A second thread uses a rule on sender `org.freedesktop.DBus`, member `NameOwnerChanged`, `.arg(0, NM_NAME)?`; body `(String, String, String)`; sends `NamePresent(!new.is_empty())`.

- [ ] **Step 4: Implement the provider loop**

State: `Option<Box<dyn backend::Backend>>`, last `Snapshot`, last `PanelData`, `Option<InFlight>`, `outcome_seq: u64`, `Option<(u64, u64, Instant)>` counters, `Option<Instant>` scan deadline, `Arc<RwLock<Tracked>>`.

- On start, try `nm::Nm::open()`, wrap it in `Box::new`; on failure publish `Unavailable` and an unavailable panel.
- `refresh(commands)` reads `backend.snapshot()`, `backend.networks()` when a panel is open, then writes `tracked` from `backend.tracked()` with `panel = panel_open`.
- `publish_snapshot`: for each bar `update_if` sets `s.network.snapshot` when `old.repaints(&next)`; a bandwidth-only update sets it and returns `s.network.hovered`.
- `publish_panels`: for each panel `update`/`update_if` sets `s.data = next.clone()` through `panel::State::apply`, which owns the row/secret reconciliation.
- `Command::Wake`: no state change.
- `Command::Interest`: no state change; the loop's timeout reads `interest.active()`.
- `Command::PanelOpened`: set panel open, refresh the panel data with `scanning = true`, publish it, then call `backend.scan()` and publish the returned list; set a 3 s deadline.
- `Command::PanelClosed`: clear panel open and stop publishing list data. Keep any `PanelData.attempt`: an activation can outlive the panel.
- `Command::Scan`: same scan as PanelOpened.
- `Command::SetWireless(on)`: call, then refresh.
- `Command::Disconnect`: call, then refresh.
- `Command::Refresh`: refresh.
- `Command::Connect`: handled fully in Task 8; for now call `backend.connect`, store the attempt in the snapshot and panel data, and set a 30 s deadline.
- Timeout policy: `recv_timeout(3s)` while bandwidth is wanted or a scan is pending; otherwise `recv()`.
  On a bandwidth timeout: read counters for the active `iface`; compute `rate`; store in the snapshot; repaint hovered bars only; reset the deadline.
  On a scan timeout: clear `scanning`.
- On `Changed`: if the path is the manager, the device, the AP, an active connection or a settings profile, refresh. If the changed keys contain `LastScan`, finish a pending scan. If the path is the tracked active attempt, call `progress`.
- On `AccessPointAdded/Removed`: if a panel is open, refresh panel data.
- On `NamePresent(false)`: publish `Unavailable` and unavailable panel; drop the backend.
- On `NamePresent(true)`: try `nm::Nm::open()` again, wrap it in `Box::new`, and refresh.
- No thread may panic on a missing property or a dropped proxy: every backend error becomes `Unavailable` or is ignored after logging once.

- [ ] **Step 5: Wire the bar and start the provider**

In `src/main.rs`:

- Before the display loop: `let (commands, provider_rx) = network::provider::channel();`, `let interest = network::provider::Interest::default();`, `let mut panels = Vec::new();`.
- Give every `Bar` `network_commands: commands.clone()`, `network_interest: interest.clone()`, and `network_panel: None` (until Task 7).
- Expand the hover handler:

```rust
.on_hover_change(|s: &mut Bar, inside, _| {
    if s.network.hovered != inside {
        s.network.hovered = inside;
        if inside { s.network_interest.enter() } else { s.network_interest.leave() }
        s.network_commands.command(network::provider::Command::Interest);
    }
})
```

- After both vectors exist and before `watch_config`, start the provider when the same condition as the battery reader allows it:

```rust
if starts_battery_provider(rune::is_headless(), std::env::args()) {
    battery::watch(bars.clone());
    network::provider::spawn(
        bars.clone(),
        panels.clone(),
        commands.clone(),
        provider_rx,
        interest.clone(),
    );
}
```

Rename `starts_battery_provider` to `starts_providers` and update its test/doc, since it now gates both.

- [ ] **Step 6: Run the tests and a live smoke test**

Run: `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test'`
Then run the bar with the dev binary and check:
- The indicator matches the live SSID and bars.
- Hovering shows `SSID (band GHz)` and a bandwidth row that updates about every 3 s.
- `nmcli` is never needed; `journalctl` shows no password or D-Bus error spam.

- [ ] **Step 7: Commit**

```sh
git add src/network/provider.rs src/network.rs src/main.rs
git commit -m "feat(network): follow NetworkManager signals without polling"
```

---

### Task 6: The panel state, view and headless snapshots

**Files:**
- Create: `src/network/panel.rs`
- Modify: `src/network.rs` (add `pub mod panel;`)
- Modify: `src/main.rs` (headless-only `omn-bar-panel` window, panel scenes)
- Test: `#[cfg(test)] mod tests` inside `src/network/panel.rs`

**Interfaces:**
- Consumes: `rune::{Cx, El, TextEdit, TextStyle, tok, text_input, el, col, row, text}`, `crate::palette`, `crate::network::{PanelData, Network, Current, Outcome, Attempt, fan}`.
- Produces:
  - `pub const PANEL_W: f32 = 320.0`, `pub const MIN_H: f32 = 220.0`, `pub const MAX_H: f32 = 560.0`, `pub const PANEL_GAP: f32 = 6.0`.
  - `pub struct State` with `data: PanelData`, `palette: palette::Palette`, `config: crate::network::config::Config`, `commands: provider::Commands`, `interest: provider::Interest`, `open: bool`, `handle: Option<OverlayHandle<State>>`, `trigger: [f32; 4]`, `origin: (f32, f32)`, `expanded: Option<Path>`, `secret: TextEdit`, `pending: Option<Pending>`, `error: Option<(Path, String)>`, `last_outcome: u64`.
  - `pub struct Pending { pub ap: Path, pub ssid: String, pub typed: bool }`.
  - `impl State { pub fn for_display(palette, config, commands, interest, output: Option<String>) -> State; pub fn apply(&mut self, next: PanelData); }`
  - `pub fn view(state: &State, cx: &mut Cx<State>) -> El`.
  - `pub fn placement(trigger: [f32; 4], display_width: f32) -> OverlayPlacement`.
  - `pub fn outside_area(origin: (f32, f32), card: [f32; 4], trigger: [f32; 4]) -> OutsideArea`.
  - `pub fn on_key(state: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool`.
  - `pub fn escape(state: &mut State) -> bool` (the pure reducer `on_key` delegates to).
  - `pub fn outside_press(state: &mut State, button: PointerButton, tx: &mut Tx)`.
  - `pub fn close(state: &mut State, tx: &mut Tx)`.
  - `pub fn begin_connect(state: &mut State, target: &Network, secret: Option<String>)`.
  - `pub fn finish(&mut self, outcome: &Outcome)`.
  - `pub fn launch(config: &config::Config) -> bool`.

- [ ] **Step 1: Write the failing panel reducer tests**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::{Connectivity, Kind, Snapshot};

    fn state() -> State {
        State::for_display(
            palette::Palette::default(),
            config::Config::default(),
            provider::Commands::test_sender(),
            provider::Interest::default(),
            None,
        )
    }

    fn row(ssid: &str, secured: bool, profile: Option<&str>) -> Network {
        Network {
            ssid: ssid.to_owned(),
            ap: Path::try_from(format!("/org/freedesktop/NetworkManager/AccessPoint/{}", ssid.len()).as_str()).unwrap(),
            strength: 80,
            bars: 3,
            mhz: 5180,
            secured,
            profile: profile.map(|p| Path::try_from(p).unwrap()),
        }
    }

    #[test]
    fn data_updates_keep_the_typed_secret_for_the_same_row() {
        let mut state = state();
        let target = row("Home", true, None);
        state.expanded = Some(target.ap.clone());
        state.secret.insert("hunter2!");
        state.apply(PanelData { networks: vec![target.clone()], ..PanelData::default() });
        assert_eq!(state.expanded, Some(target.ap.clone()));
        assert_eq!(state.secret.text, "hunter2!");
    }

    #[test]
    fn a_vanished_row_collapses_and_wipes_the_secret() {
        let mut state = state();
        let target = row("Home", true, None);
        state.expanded = Some(target.ap.clone());
        state.secret.insert("hunter2!");
        state.apply(PanelData::default());
        assert_eq!(state.expanded, None);
        assert!(state.secret.text.is_empty());
    }

    #[test]
    fn a_failed_typed_attempt_reopens_the_password_field() {
        let mut state = state();
        let target = row("Home", true, None);
        state.pending = Some(Pending { ap: target.ap.clone(), ssid: target.ssid.clone(), typed: true });
        state.apply(PanelData {
            networks: vec![target.clone()],
            outcome: Some(Outcome { seq: 1, ssid: "Home".to_owned(), ok: false, no_secrets: false, typed: true }),
            ..PanelData::default()
        });
        assert_eq!(state.expanded, Some(target.ap));
        assert_eq!(state.error.as_ref().map(|(_, why)| why.as_str()), Some("No se pudo conectar; revisa la contraseña"));
        assert!(state.secret.text.is_empty());
        assert!(state.pending.is_none());
    }

    #[test]
    fn a_successful_attempt_clears_the_pending_state_and_secret() {
        let mut state = state();
        let target = row("Home", true, None);
        state.pending = Some(Pending { ap: target.ap.clone(), ssid: target.ssid.clone(), typed: true });
        state.expanded = Some(target.ap.clone());
        state.secret.insert("hunter2!");
        state.apply(PanelData {
            networks: vec![target.clone()],
            outcome: Some(Outcome { seq: 1, ssid: "Home".to_owned(), ok: true, no_secrets: false, typed: true }),
            ..PanelData::default()
        });
        assert!(state.pending.is_none());
        assert_eq!(state.expanded, None);
        assert!(state.secret.text.is_empty());
    }

    #[test]
    fn an_old_outcome_is_ignored() {
        let mut state = state();
        state.last_outcome = 4;
        state.pending = Some(Pending { ap: row("Home", false, None).ap, ssid: "Home".to_owned(), typed: false });
        state.apply(PanelData {
            outcome: Some(Outcome { seq: 3, ssid: "Home".to_owned(), ok: false, no_secrets: false, typed: false }),
            ..PanelData::default()
        });
        assert!(state.pending.is_some());
    }

    #[test]
    fn placement_centres_under_the_trigger_and_clamps_to_the_display() {
        let left = placement([10.0, 0.0, 20.0, 33.0], 1280.0);
        let OverlayPlacement::Rect { x, y, width, .. } = left else { panic!("a rect") };
        assert_eq!(width, PANEL_W);
        assert!(x >= 8.0);
        assert_eq!(y, 39.0);

        let right = placement([1260.0, 0.0, 20.0, 33.0], 1280.0);
        let OverlayPlacement::Rect { x, .. } = right else { panic!("a rect") };
        assert!(x + PANEL_W <= 1272.0);
    }

    #[test]
    fn outside_area_leaves_the_trigger_and_card_clickable() {
        let area = outside_area((100.0, 39.0), [0.0, 0.0, 320.0, 240.0], [120.0, 0.0, 20.0, 33.0]);
        assert_eq!(area.holes.len(), 2);
        assert_eq!(area.holes[0], [120.0, 0.0, 20.0, 33.0]);
        assert_eq!(area.holes[1], [100.0, 39.0, 320.0, 240.0]);
    }
}
```

`provider::Commands::test_sender()` can be a `#[cfg(test)]` helper that builds a channel and leaks the receiver (or returns a real sender and stores the receiver in the test). Prefer:

```rust
#[cfg(test)]
impl Commands {
    pub fn test_sender() -> Commands {
        let (tx, rx) = std::sync::mpsc::channel();
        std::mem::forget(rx);
        Commands(tx)
    }
}
```

- [ ] **Step 2: Run the tests and confirm they fail**

Run: `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test network::panel'`

- [ ] **Step 3: Implement the state reducers**

- `State::for_display` initializes empty data, the given palette/config/commands/interest, `open = false`, `secret = TextEdit::new("")`, no handle/expanded/pending/error, `last_outcome = 0`, `trigger = [0.0; 4]`, `origin = (0.0, 0.0)`.
- `State::apply(next)`:
  - If `next.outcome.seq > last_outcome`, call `finish` and record the sequence.
  - If the expanded AP is not in `next.networks`, clear `expanded`, wipe `secret`, clear `error`.
  - If `pending` exists and `next.attempt` no longer matches the pending AP/SSID while no outcome arrived, keep it (the provider times out).
  - Store `next` with `outcome = None` after consuming it.
- `finish(outcome)`: only act when `pending` matches `outcome.ssid`; clear pending. `ok` -> clear expanded, error and secret. Failure -> if `typed || no_secrets` expand the pending AP and set the message `"No se pudo conectar; revisa la contraseña"`, else set `"No se pudo conectar"`; always wipe the secret.
- `begin_connect`: clone the target, set `pending = Some(Pending { ap, ssid, typed: secret.is_some() })`, `error = None`, wipe the editor, and send `Command::Connect { target, secret }`.
- `close`: `if !state.open { return; } state.open = false;` so only one close releases interest; send `PanelClosed`; wipe secret; clear expanded/error/pending; `handle.set_outside(None)`; hide the handle. If there is no handle, `tx.close_window()`.
- `placement`: x = `trigger.x + trigger.width / 2 - PANEL_W / 2`, clamped to `8.0 ..= display_width - PANEL_W - 8.0`; y = `trigger.y + trigger.height + PANEL_GAP`; width `PANEL_W`, height `MIN_H`.
- `outside_area`: holes are the trigger exactly and `[origin.0 + card.0, origin.1 + card.1, card.2, card.3]`.
- `on_key`: Escape -> collapse an expanded row and wipe the secret, else `close`; return true. All other keys false.
- `outside_press`: primary button -> `close`; others ignored.
- `launch`: `config.command()`; if `None` return false; spawn `std::process::Command` with argv, return whether it spawned; print one warning on failure, never the command's output.

- [ ] **Step 4: Implement the view**

Take `let dark = cx.system_dark();`, `let t = tok::theme(dark);` and `let colors = state.palette.colors(dark);` at the top.

Card: root `col().w(PANEL_W).p(12.0).gap(6.0)` with `.fill(state.palette.tint(dark, cx.window_backdrop_supported(WindowBackdrop::Blur)))`, `.system_material(SystemMaterial::Glass)`, `.radius(12.0)`, `.border(1.0, colors.divider)`; `cx.help_look` is not needed. The overlay surface is exactly `PANEL_W` wide, so `.w_full()` and `.w(PANEL_W)` agree; the fixed width also keeps the headless snapshot card the same size. `--scene` uses the same view.

Header: `row().h(28.0).items_center()` with `text("Wi-Fi").font(type_::HEADING or a 13 pt semibold).color(colors.heading)`, a growing spacer, a drawn switch, and a scanning shimmer when `data.scanning`.

Switch: 34x18 rounded track filled `accent` when on, `variant.alpha(0.35)` when off, and a 14 pt knob at the corresponding end; `.role("switch")`, `.label("Wi-Fi")`, `.hit()`, `.on_press` sends `SetWireless(!enabled)`; if `data.unavailable`, draw it dimmed and do not send.

Current row when `data.current` is `Some`: fan, SSID in `base`, a drawn check in `accent`, a small `Desconectar` text button in `variant` with `.on_press` sending `Disconnect { active, device }`.

Divider: `el().w_full().h(1.0).fill(colors.divider)`.

List: `col().key("network-list").focus_group()` containing rows.

Row: `row().h(34.0).px(6.0).radius(8.0).hover(t.hover).role("button").label(ssid).hit().on_press(...)`, children: fan, SSID (up to one line, clipped), lock shape when `secured`, and a spinner fan when this row is `data.attempt`'s SSID or `pending`'s SSID. When expanded, wrap the row and the editor in a `col().gap(4.0)`.

Secret editor: `text_input(&s.secret, type_::LABEL).single_line().secure().autofocus().on_edit(|s: &mut State| &mut s.secret).on_submit(...)`; a `Conectar` button whose press does nothing until `s.secret.text.chars().count() >= 8`, with `default_button()` when enabled. Error text under the row in `accent` when `error` matches the row's AP.

Footer: a full-width `Configuración de red…` button in `variant`, hidden when `config.command().is_none()`, `.on_press` calling `launch`.

Use the row lock only for secured rows; never draw a lock for an open network.

- [ ] **Step 5: Add the headless panel window and scenes**

In `src/main.rs`:

- Add `fn panel_init() -> panel::State` that builds a state with default palette/config, a dead-end command sender, no handle, and a demo `PanelData`.
- Add `PANEL_SCENES: &[(&str, fn(&mut panel::State))]` with:
  - `panel-list`: current `AGUIBAL-5.8Ghz`, three known/open rows, one secured row.
  - `panel-secret`: the secured row expanded and the editor holding a demo secret.
  - `panel-connecting`: `data.attempt` set to the current row's SSID.
  - `panel-error`: `error` set on a row with the retry message, no pending.
  - `panel-scanning`: `data.scanning = true` (used by the list snapshot if needed).
- In `main`, build the panel window only when `rune::is_headless()`. A `Vec` cannot hold `WindowSpec<Bar>` and `WindowSpec<panel::State>` side by side, so collect `rune::AnyWindowSpec`:

```rust
let mut windows = vec![WindowSpec::from_app("omn-bar", app).into()];
if rune::is_headless() {
    windows.push(
        WindowSpec::new(
            "omn-bar-panel",
            AppSpec {
                scenes: PANEL_SCENES,
                ..AppSpec::new("omn-bar-panel", (320.0, 540.0), panel_init, panel::view)
            },
        )
        .into(),
    );
}
windows
```

`AnyWindowSpec` goes in the `rune::{...}` import list. Return `windows`; the live bar never creates the panel window.

- [ ] **Step 6: Run tests and render panel snapshots**

```sh
nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test network::panel'
for s in list secret connecting error; do
  cargo run -- --window omn-bar-panel --scene "panel-$s" --snap "snapshots/panel-$s.png" \
    --size 320x540 --scale 2 --at 1.0
done
```

Inspect: a frosted rounded card, a header switch, the current row, a divider, readable rows with locks, an expanded password row, and the footer. The connecting row's fan sweeps; the error row shows its message without overlapping the next row.

- [ ] **Step 7: Commit**

```sh
git add src/network/panel.rs src/network.rs src/main.rs snapshots/panel-*.png
git commit -m "feat(network): add the native Wi-Fi panel"
```

---

### Task 7: The panel overlay, dismissal and external actions

**Files:**
- Modify: `src/main.rs` (create one panel overlay per display, wire the bar)
- Modify: `src/network/panel.rs` (handle installation, card layout holes)
- Modify: `src/network/provider.rs` (PanelOpened/PanelClosed/Scan/SetWireless/Disconnect)
- Test: `src/network/panel.rs` tests

**Interfaces:**
- Consumes: Rune overlay builders verified in Phase 0.
- Produces:
  - `Bar` gains `network_panel: Option<OverlayHandle<panel::State>>`, `network_commands: provider::Commands`, `network_interest: provider::Interest`.
  - `impl State { pub fn toggle(&mut self, display_width: f32) -> bool; }` which places, shows, requests keys, sets the origin and the outside area, and returns whether the panel is now open; a second call hides it and returns `false`.
  - `panel::State::set_handle(&mut self, handle: OverlayHandle<State>)`.
  - `pub fn card_layout(s: &mut State, rect: [f32; 4])` writes `origin`/card size and refreshes the outside area through the handle.

- [ ] **Step 1: Write the failing toggle/placement tests**

Add to `src/network/panel.rs`:

```rust
#[test]
fn toggling_twice_closes_the_panel() {
    let mut state = State::for_display(
        palette::Palette::default(),
        config::Config::default(),
        provider::Commands::test_sender(),
        provider::Interest::default(),
        None,
    );
    state.trigger = [120.0, 0.0, 20.0, 33.0];
    assert!(state.toggle(1280.0));
    assert!(state.open);
    assert!(!state.toggle(1280.0));
    assert!(!state.open);
}

#[test]
fn escape_collapses_before_it_closes() {
    let mut state = State::for_display(
        palette::Palette::default(),
        config::Config::default(),
        provider::Commands::test_sender(),
        provider::Interest::default(),
        None,
    );
    state.open = true;
    state.expanded = Some(Path::try_from("/org/freedesktop/NetworkManager/AccessPoint/1").unwrap());
    assert!(escape(&mut state));
    assert!(state.expanded.is_none());
    assert!(state.open);
    assert!(escape(&mut state));
    assert!(!state.open);
}
```

`escape` is the pure reducer; `on_key` is a thin wrapper that calls it for `Escape` and returns `true`, and does nothing else. `Tx` has no usable public constructor, so tests never build one.

- [ ] **Step 2: Run the tests and confirm they fail**

Run: `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test network::panel'`

- [ ] **Step 3: Create the panel overlay per display**

In `src/main.rs`, inside the display loop and before the bar overlay:

```rust
let panel_handle = app.overlay(
    OverlaySpec {
        name: "omn-bar-wifi",
        size: (panel::PANEL_W, panel::MIN_H),
        edge: ScreenEdge::Top,
        margin: 0.0,
        align: Align::Start,
        inset: 0.0,
        interactive: true,
        view: panel::view,
    }
    .options(OverlayOptions {
        display: target(display),
        input: OverlayInput::All,
        keys: KeyPolicy::OnDemand,
        prewarm: true,
        ..Default::default()
    })
    .sizing(ContentSizing::FitHeight)
    .min_size((panel::PANEL_W, panel::MIN_H))
    .max_size((panel::PANEL_W, panel::MAX_H))
    .wayland_layer(WaylandLayer::Overlay)
    .exclusive_zone(ExclusiveZone::Ignore)
    .outside(
        match &display.name {
            Some(name) => format!("omn-bar-wifi-{name}"),
            None => "omn-bar-wifi".to_owned(),
        },
        panel::outside_press,
    )
    .on_key(panel::on_key),
    panel::State::for_display(
        palette,
        network_config.clone(),
        commands.clone(),
        interest.clone(),
        display.name.clone(),
    ),
);
```

- Before the display loop: `let (network_config, network_warnings) = network::config::load();` and print each warning once. Task 9 loads it beside the other config files and adds the live watcher; this step only needs a value to clone into each panel.

- Install the handle into the state after creation: `let installed = panel_handle.clone(); panel_handle.update(move |s, _| s.set_handle(installed.clone()));`.
- Push it into `panels`, and pass a clone, the command sender and the interest into that display's `Bar`.
- In `Bar::init`, keep `network_panel: None`, `network_commands` from a throwaway `provider::channel()` (drop the receiver; sends fail silently until a live bar replaces it), and a default interest.

- [ ] **Step 4: Implement open/close on the indicator**

In `main.rs`, the network module call gains `.on_press(|s: &mut Bar, _| s.toggle_panel())`; `network::view` stays free of `Bar` and only draws and hits.

`Bar::toggle_panel` copies `network_rect` and `width`, then queues the panel state change (the update closure owns the values, not `self`):

```rust
fn toggle_panel(&mut self) {
    let (Some(panel), rect, width) = (self.network_panel.clone(), self.network_rect, self.width) else { return };
    panel.update(move |state, _| { state.trigger = rect; state.toggle(width); });
}
```

`State::toggle(display_width)`:

- If `self.open` is already true: set it false, `interest.leave()`, send `PanelClosed`, `handle.hide()`, `handle.set_outside(None)`, wipe any secret and expanded row. Return `false`.
- Otherwise: set `self.open = true`, compute `placement(trigger, display_width)`, `handle.set_placement(Some(...))`, `interest.enter()`, send `PanelOpened`, reset `expanded/error/pending` (a new session), store `origin` from the placement's x/y, `handle.show()`, `handle.request_keys()`, and `handle.set_outside(Some(outside_area(origin, [0.0, 0.0, PANEL_W, MIN_H], trigger)))` until the first layout corrects the card height. Return `true`.
- With no installed handle (headless/demo), still flip `open` and send the commands, so the reducer tests and scenes stay honest.

`panel::outside_press` closes only that display's panel. The outside catcher is registered per display with its own namespace.

- [ ] **Step 5: Update the outside holes as the card grows**

In the panel view root, add `.on_layout(|s: &mut State, rect| s.card_layout(rect))`. `card_layout` stores the card rect and, when a handle is installed, calls `handle.set_outside(Some(outside_area(origin, rect, trigger)))`. Do not call `set_outside` when the panel is closed.

- [ ] **Step 6: Handle the panel actions**

- Header switch: send `Command::SetWireless(!s.data.wireless)`; the state comes from `PanelData.wireless`, which `nm::networks` fills from the manager's `WirelessEnabled`. Do nothing while `data.unavailable`.
- Current row `Desconectar`: send `Command::Disconnect { active: current.active.clone(), device: current.device.clone() }`.
- Footer: `launch(&s.config)`.
- `on_key`: Escape path as tested; Enter on an expanded enabled row calls `begin_connect` with the typed secret; all other keys false.
- `outside_press`: primary -> `close`.

- [ ] **Step 7: Run tests and a live check**

Run: `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test'`
Then run the bar live:
- Click the fan: a card opens under it, no bar resize, the rest of the bar unchanged.
- Escape closes; a click outside closes; a click on the fan closes; a click on another display's fan opens that display's panel without closing the first.
- The header switch toggles the radio; the current row disconnects; the footer launches the configured command.
- Arrow keys move between rows; Enter activates; the password field takes text.

- [ ] **Step 8: Commit**

```sh
git add src/main.rs src/network/panel.rs src/network/provider.rs src/network.rs
git commit -m "feat(network): open the panel under the indicator"
```

---

### Task 8: Connecting, failures and the password flow

**Files:**
- Modify: `src/network/provider.rs` (Connect handling, progress, outcomes, deadlines)
- Modify: `src/network/panel.rs` (row action, begin/finish, retry)
- Modify: `src/network/backend.rs` / `nm.rs` (only if a signature needs the active path)
- Test: `src/network/panel.rs` and `src/network/provider.rs` tests

**Interfaces:**
- Consumes: `Command::Connect`, `Attempt`, `Progress`, `Outcome`, `panel::Pending`.
- Produces:
  - `pub enum RowAction { Connect { secret: bool }, Expand, Current, Ignore }`.
  - `pub fn row_action(row: &Network, current: &Option<Current>) -> RowAction`.
  - `State::begin_connect`, `State::finish` as in Task 6 (now fully wired).
  - Provider outcome publishing and attempt deadline.

- [ ] **Step 1: Write the failing row-action tests**

```rust
#[test]
fn a_saved_or_open_network_connects_without_a_field() {
    let open = row("Cafe", false, None);
    assert_eq!(row_action(&open, &None), RowAction::Connect { secret: false });
    let saved = row("Home", true, Some("/org/freedesktop/NetworkManager/Settings/1"));
    assert_eq!(row_action(&saved, &None), RowAction::Connect { secret: false });
}

#[test]
fn a_new_secured_network_expands_the_field() {
    let secured = row("Hotel", true, None);
    assert_eq!(row_action(&secured, &None), RowAction::Expand);
}

#[test]
fn the_current_network_is_not_reconnected() {
    let target = row("Home", true, None);
    let current = Current {
        ssid: "Home".to_owned(),
        mhz: 5180,
        bars: 3,
        secured: true,
        active: Path::try_from("/org/freedesktop/NetworkManager/ActiveConnection/1").unwrap(),
        device: Path::try_from("/org/freedesktop/NetworkManager/Devices/2").unwrap(),
    };
    assert_eq!(row_action(&target, &Some(current)), RowAction::Current);
}
```

Add a provider test that a typed-secret failure builds an outcome with `typed: true`, and an untyped known-profile `NO_SECRETS` failure has `no_secrets: true`. Factor the outcome construction into a pure helper:

```rust
pub fn outcome(seq: u64, attempt: &Attempt, progress: Progress, typed: bool) -> Option<Outcome> {
    match progress {
        Progress::Connecting => None,
        Progress::Activated => Some(Outcome { seq, ssid: attempt.ssid.clone().unwrap_or_default(), ok: true, no_secrets: false, typed }),
        Progress::Failed { no_secrets } => Some(Outcome { seq, ssid: attempt.ssid.clone().unwrap_or_default(), ok: false, no_secrets, typed }),
    }
}
```

- [ ] **Step 2: Run the tests and confirm they fail**

Run: `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test network::panel network::provider'`

- [ ] **Step 3: Implement the row action and editor**

- `row_action`: if the row's SSID equals `current.ssid` -> `Current`; if `profile.is_some()` or `!secured` -> `Connect { secret: false }`; otherwise `Expand`.
- Row press: `Expand` sets `expanded = Some(ap)`, clears the editor and error; `Connect` calls `begin_connect(row, None)`; `Current` does nothing.
- Expanded `Conectar`/Enter: require at least 8 characters; take `let secret = s.secret.text.clone();` then `s.secret.clear()` (wipes the allocation and history), then `begin_connect(row, Some(secret))`.
- `begin_connect` sets `pending` with `typed = secret.is_some()` and sends the command; the row's spinner comes from `pending`/`data.attempt`, so `expanded` is left as it is (a typed attempt keeps its field until the outcome arrives).
- On `NO_SECRETS` for a saved profile (`typed == false`), `finish` expands the row and shows the password message; the saved profile is untouched.
- On any failure with `typed == true`, expand again with an empty field and the password message.
- On other failures, show `"No se pudo conectar"` and leave the row retryable.
- On success, clear pending/expanded/error.

- [ ] **Step 4: Implement the provider's connect flow**

- On `Command::Connect { target, secret }`:
  - Call `backend.connect(&target, secret.as_deref())`; drop `secret` immediately after the call (do not store it).
  - Store `InFlight { attempt, typed: secret.is_some(), deadline: now + 30s }`; put the attempt in `Snapshot.attempt` and `PanelData.attempt`; publish. Recompute `tracked` with `active = Some(attempt.active.clone())` so a `PropertiesChanged` on the activation is delivered.
  - If `connect` itself returns an error, publish an outcome failure with `typed` as above and no attempt.
- On an event targeting the active attempt, call `backend.progress(active)`:
  - `Connecting` -> republish the attempt (spinner).
  - `Activated` / `Failed` -> build the outcome with `outcome(...)`, clear the attempt, increment `outcome_seq`, refresh snapshot and panel data, publish once, and clear `InFlight`.
- The outcome is delivered exactly once: after the publish that carries it, the provider sets `PanelData.outcome = None` again, so the next refresh (or a panel opened later) never sees a stale result.
- On the 30 s deadline: treat it as a failure with `no_secrets = false`, clear the attempt, publish one outcome, log one line.
- While `InFlight` is set, the loop's timeout is at most 1 s; no busy loop and no UI-thread work.
- A remote activation seen on the bus (for example started by another app) still appears as `Snapshot.attempt` through `nm::snapshot`, but the provider only builds outcomes for attempts it started.

- [ ] **Step 5: Run tests and the manual failure matrix**

Run: `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test'`

Live checks:
- Connect to an open network: the row spins, then the current row moves to it.
- Connect to a new secured network with the wrong password: the field reopens empty with the message; retry works.
- Disconnect from a saved profile: the row remains, retry activates it.
- Unplug Ethernet: the indicator returns to Wi-Fi or disconnected without a stale cable.
- Stop NetworkManager: the indicator dims, the panel says it is unavailable, and starting it again recovers.

- [ ] **Step 6: Commit**

```sh
git add src/network/panel.rs src/network/provider.rs src/network/backend.rs src/network/nm.rs src/network.rs
git commit -m "feat(network): connect, retry and keep the secret out of state"
```

---

### Task 9: Live config reload, resilience, docs and the merge

**Files:**
- Modify: `src/main.rs` (`watch_config` panels, network config load/reload, provider condition, docs)
- Modify: `README.md` (right region, panel, config, snapshots, manual checks)
- Modify: `src/network/provider.rs` (reconnect edge cases, one-line logging)
- Test: `src/main.rs` tests; full suite

**Interfaces:**
- Consumes: everything above.
- Produces:
  - `watch_config(bars: Vec<OverlayHandle<Bar>>, panels: Vec<OverlayHandle<panel::State>>)`
  - `reload_network_config(bars, panels)`
  - `reload_colours(bars, panels)` updates open panels too.
  - `starts_providers(headless, args) -> bool` (renamed; both battery and network providers).

- [ ] **Step 1: Write the failing config tests**

Add to `src/main.rs` tests:

```rust
#[test]
fn a_scene_keeps_its_own_provider_state() {
    let no_args = || std::iter::empty::<String>();
    assert!(starts_providers(false, no_args()));
    assert!(!starts_providers(true, no_args()));
    assert!(!starts_providers(false, ["--scene".to_owned()]));
    assert!(!starts_providers(false, ["--scene".to_owned(), "network-3".to_owned()]));
}
```

Replace the old `starts_battery_provider` test.

- [ ] **Step 2: Run the test and confirm it fails**

Run: `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test main::tests'`

- [ ] **Step 3: Wire the watchers**

- In `main`, load `network::config::load()` next to the battery config, chain its warnings into the existing loop, and pass the config to every `Bar` and panel.
- `watch_config` takes `panels`; compute `network_path = network::config::path()`, include it in the early-return check, track its stamp every 2 s, and add `reload_network_config`.
- `reload_colours` updates every bar's palette and every panel's palette.
- `reload_network_config` reads the file; on success update bars and panels; on `NotFound` fall back to `Config::default()` without recreating it; on other errors print and keep the last good config.
- `main` logs one warning per malformed file, never one per frame.

- [ ] **Step 4: Check the absence and restart paths**

- Start the bar with `systemctl stop NetworkManager` (or the user service): the bar still draws, the indicator is dimmed with a slash, the panel opens with an unavailable message and a disabled switch, and no thread panics.
- Start NetworkManager again: the provider reconnects on `NamePresent(true)` and republishes.
- If `nm::Nm::open()` fails at start-up, the provider waits for the name event instead of exiting.
- If a signal message cannot be parsed, log once at most and continue.

- [ ] **Step 5: Update the README**

Add a short section:
- Right region order: clock, date, network fan, battery.
- The fan states, tooltip and click.
- The panel's rows, connect rules and `network.jsonc` with the default footer command.
- New snapshots and the commands that regenerate them.
- The limitations: no secret agent, volatile new profiles, no iwd backend yet, scan completion by `LastScan`, AP list events filtered while no panel is open.

- [ ] **Step 6: Regenerate every snapshot and run the full suite**

```sh
for s in 3 2 1 0 connecting off ethernet limited unavailable; do
  cargo run -- --scene "network-$s" --snap "snapshots/network-$s.png" \
    --crop network --scale 2 --at 1.0
done
for s in list secret connecting error; do
  cargo run -- --window omn-bar-panel --scene "panel-$s" --snap "snapshots/panel-$s.png" \
    --size 320x540 --scale 2 --at 1.0
done
nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test'
```

Expected: every test passes; the snapshots show the states in the spec; no snapshot contains a typed secret or an absolute home path.

- [ ] **Step 7: Review the diff for committed-path leaks**

```sh
git diff --cached --check
rg -n "/home/|nixunx|$(hostname)" src README.md design docs snapshots || true
```

Remove any accidental machine-specific string. Do not run `cargo fmt`.

- [ ] **Step 8: Commit and merge**

```sh
git add src/main.rs src/network/provider.rs README.md snapshots/
git commit -m "docs(network): document the indicator and panel"
git checkout main
git merge --no-ff feat/network-panel -m "Merge branch 'feat/network-panel'"
nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test'
```

If the merge conflicts only in `src/main.rs` formatting introduced by the pre-existing working-tree edits, keep the semantic additions and reapply the formatting by hand. Do not run `cargo fmt`.

---

## Verification Checklist

- [ ] `cargo test` passes from the nix shell.
- [ ] `cargo build --release` succeeds with no new warnings (warnings already present before this work stay as they were).
- [ ] The indicator is immediately left of the battery and stays there with no battery present.
- [ ] Hovering a resting bar does not sample sysfs; opening the tooltip starts 3 s samples and closing stops them.
- [ ] A same-bars signal change does not schedule a bar repaint.
- [ ] Clicking opens the panel under the module; Escape and outside clicks close only that display.
- [ ] The panel scans on open, dedupes by SSID, orders known first, and hides empty SSIDs.
- [ ] Connecting to a saved profile, an open network and a new WPA-PSK network all work; a wrong password reopens the field.
- [ ] No password appears in `ps`, logs, `git diff`, saved snapshots or the panel state after the command is sent.
- [ ] NetworkManager stopped: the bar survives and the panel explains it; started again: both recover.
- [ ] The five specified test groups exist: indicator mapping, rates/SSID/ordering, settings map, repaint rule, panel reducers.
- [ ] Committed files contain no absolute home paths or machine names.
