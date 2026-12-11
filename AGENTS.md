# AGENTS.md

Working notes for agents in this repository. `README.md` is the user-facing reference; this file
covers how to build, test and change the bar safely.

## What this is

This repository is `omn-shell`, and today it hosts one component, `omn-bar`, a frosted top bar for
the niri Wayland compositor, drawn with Rune: one `wlr-layer-shell` surface per display, anchored
to the top edge and reserving its height. It owns the workspace line, window title, clock, network,
sound, battery and control centre, plus the items `items.jsonc` adds.

- Rust 2024; `rust-toolchain.toml` pins 1.99.1.
- Runtime dependencies are only `rune`, `serde_json` and `zbus`.
- `rune` is pinned in `Cargo.toml`; the eight `[patch.crates-io]` entries must move with it. The
  next upstream commit (`8fd139591`) does not compile (duplicate `Gradient` re-export).

## Build, run and test

```sh
nix develop       # runtime libraries (Wayland, GL/EGL, Vulkan, fontconfig) + toolchain
cargo build -p omn-bar   # ./target/debug/omn-bar
cargo test --workspace   # fast once built; the whole suite must pass
nix build .#omn-bar
```

- A plain `cargo` build needs the `nix develop` environment for its runtime libraries.
- The bar runs windowless: start it, stop it with `Ctrl+C` or `pkill -x omn-bar`.
- Launch the binary you just built (`./target/debug/omn-bar`) directly. A packaged copy from the
  Nix store or the desktop shell may be a different build, and two bars stack.
- `./target/debug/omn-bar status|show|hide|toggle` talks to the running bar over its socket and
  prints `shown`/`hidden`; use `status` to confirm a restart.

## Layout

The repository is a Cargo workspace: the root manifest holds the shared dependencies and one
`[patch]` table, and `crates/omn-bar` is its only member. The layer rule and its allowlist live in
`docs/architecture.md`; `crates/omn-bar/tests/architecture.rs` enforces them. In short:
`runtime -> bar -> modules -> (ui, desktop) -> (theme, i18n)`.

- `crates/omn-bar/src/main.rs` — the entry point: crate docs, the module list, `fn main` and the
  crate-root re-exports (`Bar`, `SURFACE`, `WINDOW_H`, `Clock`, `epoch_ms`).
- `crates/omn-bar/src/bar/` — the bar itself: `mod.rs` (state, `Setup`, `init`, popups, `poll`),
  `view.rs` (the left/centre/right regions and the frame), `widgets.rs` (buttons, items, workspace
  lines, `items_setup`), `layout.rs` (measurements and text styles), `clock.rs` (the wall clock),
  `center_group.rs` and `control_center.rs` (the centre pill and the control popup),
  `motion.rs` (the fade/lift), `previews.rs` and `tests.rs`.
- `crates/omn-bar/src/runtime/` — the wiring: `mod.rs` (`run`, configuration, overlays, providers),
  `overlays.rs`, `providers.rs`, `headless.rs`, `config_watch.rs`, and `ipc/` (`mod.rs`,
  `protocol.rs`, `server.rs`, `client.rs`) for the control socket.
- `crates/omn-bar/src/modules/` — one entry per feature (`audio.rs`, `battery.rs`, `bluetooth.rs`,
  `icons.rs`, `items.rs`, `network.rs`, `usage.rs`), each with its own files beside it:
  - `network/` — `backend.rs`, `nm.rs`, `panel.rs`, `provider.rs`, `config.rs`, `previews.rs`;
  - `audio/` — `backend.rs`, `panel.rs`, `provider.rs`, `config.rs`, `previews.rs`;
  - `battery/` — `config.rs`, `previews.rs`; `icons/` — `device_icon.rs`, `volume_icon.rs`,
    `previews.rs`; `items/` — `config.rs`, `drawing.rs`;
  - `usage/service/` — `backend.rs`, `provider.rs`; `usage/view/` — `mod.rs`, `wheel/`
    (`mod.rs`, `state.rs`, `view.rs`, `colors.rs`, `tests.rs`); plus `previews.rs`.
- `crates/omn-bar/src/desktop/` — `niri.rs` (event stream and `Model`), `apps.rs` (launcher and
  icon lookup).
- `crates/omn-bar/src/ui/` — `panel.rs`, `slider.rs`, `toggle.rs`, `previews.rs`: component-neutral
  widgets.
- `crates/omn-bar/src/theme/` — `palette.rs`, `jsonc.rs`, `settings.rs`;
  `crates/omn-bar/src/i18n.rs` — message keys and catalogs.
- `docs/superpowers/plans/` — plans; `design/` — design notes; `docs/architecture.md` — the layer
  rule; `crates/omn-bar/snapshots/` — committed reference captures;
  `crates/omn-bar/tests/fixtures/` — real tool output for parsers.
- The remaining giants to split next: `network/panel.rs`, `audio/panel.rs` and
  `network/provider.rs`, with `audio/provider.rs` next.
- `unx-annotations/` is gitignored: local notes, never committed.

## Tests

- Tests are inline `#[cfg(test)]` modules; parser fixtures live in `crates/omn-bar/tests/fixtures/`.
- `crates/omn-bar/tests/architecture.rs` is the layer check; its `EXCEPTIONS` list can only shrink.
- Every system call sits behind a trait (`audio::Backend`, `network::Backend`), so provider tests
  drive a fake and never run `wpctl`/`pactl` or reach NetworkManager.
- Render tests read the accessibility tree; keep names and ordering when changing the UI.
- Never run state-changing commands (`pactl set-card-profile`, `set-default-sink`, `wpctl
  set-volume`, `nmcli` writes) against the real system in tests. Live checks need explicit
  approval.
- `cargo clippy --all-targets` has pre-existing errors in `crates/omn-bar/src/modules/network/` and
  `crates/omn-bar/src/theme/settings.rs`. Do not add new ones in the files you touch.

## Drawing and snapshots

- Icons are Rune `Shape`/`canvas` drawings, not images. Strokes are in points; a glyph's slot is
  its real ink box, not a padded square.
- After a visual change, regenerate the affected snapshot with the `--scene ... --snap ...`
  command documented for that feature in `README.md`.

## Configuration

`~/.config/omynix/apps/omn-bar/*.jsonc`, overridable with `OMN_BAR_*`: colours, battery, network,
sound, apps, items. JSONC; the first run writes defaults; most files reload while the bar runs
(`sound.jsonc` is read at start-up). Invalid values warn and keep the default.

## Working style

- Do not commit or push unless asked; leave changes in the working tree.
- If a commit is requested, use Conventional Commits scoped to the area: `feat(bar): ...`,
  `fix(network): ...`, `test(sound): ...`.
- Audio decisions live in local notes (ignored).
