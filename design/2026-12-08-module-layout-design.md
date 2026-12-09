# Splitting `main.rs` into modules

Date: 2026-12-08
Status: proposed

## Problem

`src/main.rs` is 2,995 lines and carries six responsibilities at once:

| Range | Content | Lines |
|---|---|---:|
| 1–121 | Crate docs, imports, `mod` declarations | 121 |
| 125–180 | Layout constants and text styles | 56 |
| 182–421 | `Bar`, `init`, popup toggles, `wheel_step`, `bar_arcs` | 240 |
| 422–657 | `view()`: left, centre, right and the bar chrome | 236 |
| 658–857 | Widgets: buttons, configured items, workspace pills | 200 |
| 858–879 | `poll` | 22 |
| 880–1394 | `main()`: overlays, providers, socket, headless windows | 515 |
| 1395–1660 | `client_mode` and the configuration watchers | 266 |
| 1661–1734 | `target`, `epoch_ms`, `Clock`, `weekday` | 74 |
| 1735–2419 | Preview scenes for the snapshots | 685 |
| 2420–2995 | Render and layout tests | 576 |

Two functions alone are 515 and 236 lines, and the render tests sit 500 lines away from the
`view` they exercise. Every new bar feature edits the same file, so review and blame get noisier
as the bar grows.

## Intent and why

Make the layout state what the code does: one file for the entry point, folders for the bar's
state and drawing, the runtime wiring, and the snapshot previews. The bar should be as easy to
extend as its feature modules already are, and each piece should sit next to the tests that
cover it.

## Goals

- `main.rs` keeps only the crate documentation, the `mod` declarations and `fn main()`.
- The bar's state, layout constants, view, widgets, previews and render tests each get a file of
  their own, grouped under `src/bar/`.
- The runtime's display/overlay construction, providers, socket, config watchers, client mode
  and headless windows are grouped under `src/runtime/`.
- `view()` is split into its three visual regions plus the chrome wrapper, so adding a module
  touches one region.
- Every phase compiles, passes the whole suite, and changes no pixels.

## Non-goals

- No Cargo workspace and no new crate.
- No behavior, visual, configuration or accessibility change.
- No new dependencies and no change to the Rune pin or its patches.
- No split of `sound.rs` (1,674 lines) or `network/panel.rs` (2,570 lines) in this work; see
  [Later work](#later-work) for the follow-up.

## Anti-goals

- A long-lived "old and new" copy of any function: every phase moves code, never duplicates it.
- A `pub` surface: only what a sibling module needs becomes `pub(crate)`.
- A big-bang rewrite in one commit that mixes moves with edits.
- Any changed snapshot: the drawings and the layout must come out identical.

## Constraints

- The crate stays a single binary. Rune's eight `[patch.crates-io]` entries and its inlined lints
  live in the root `Cargo.toml` because the crate is not a workspace member; a workspace would
  move all of them and touch the Nix package and `default-run`.
- `AppSpec` takes function items: `bar::init`, `bar::view`, `bar::poll`, `bar::items_setup` and
  `bar::previews::SCENES` must remain plain functions with their current signatures.
- Only `Bar` and `SURFACE` are imported outside `main.rs` today (`motion`, `wheel`, the audio,
  usage and network providers). They stay reachable as `crate::Bar` and `crate::SURFACE` through
  a re-export, so those files do not change.
- The test suite is 494 tests. The snapshot scenes are the visual check; regenerating them must
  leave the PNGs unchanged.

## Approaches

1. **Modules and folders in the same crate.** Chosen. No manifest churn, private access stays
   inside the crate, every phase is mechanical and reviewable.
2. **A workspace with an `omn-bar-core` library and a thin binary.** The textbook structure, but
   it moves the Rune patches and lints to a workspace root, forces a `pub` API for everything
   that crosses the boundary, and changes the Nix build, for a crate nothing consumes.
3. **Only extract the previews and the tests.** The best first step, but it leaves the runtime
   and the view untouched; it is phase 1 of approach 1, not a destination.

## Design

### Target tree

```
src/
  main.rs              crate docs, mod declarations, fn main()
  clock.rs             Clock and weekday
  bar/
    mod.rs             Bar, init, popup toggles, poll
    layout.rs          layout constants and text styles
    view.rs            view() plus left(), centre(), right() and the chrome
    widgets.rs         icon buttons, configured items, workspace pills, status buttons
    previews.rs        preview scenes and SCENES
    tests.rs           render and layout tests
  runtime/
    mod.rs             run(): configs, i18n, App, displays, watchers, shutdown
    overlays.rs        the four per-display overlays
    providers.rs       provider spawn and shutdown
    socket.rs          the show/hide/toggle closure
    headless.rs        the preview windows
    config_watch.rs    watch_config and reload_*
    client.rs          client_mode, target, starts_providers
```

### Where each item goes

| Current item | New home |
|---|---|
| Crate docs, `mod`, `fn main` | `main.rs` |
| `SURFACE`, `WINDOW_H`, `EDGE_X`, `WS_*`, `ITEM_*`, `CONTROL_*`, `BLUETOOTH_*`, `CLOCK`, `ICON*` | `bar/layout.rs` |
| `Bar`, `init`, `impl Bar`, `under_bar`, `Popup`, `wheel_step`, `bar_arcs`, `poll` | `bar/mod.rs` |
| `view` | `bar/view.rs`, split into `left`, `centre`, `right` and the fade/chrome wrapper |
| `control_button`, `bluetooth_button`, `icon_button`, `item_cluster`, `item_button`, `launch`, `pill`, `items_setup` | `bar/widgets.rs` |
| `SCENES`, `scene_*`, `panel_demo`, `panel_init`, `TogglePreview`, `SliderPreview`, `WheelPreview`, `sound_preview_*` | `bar/previews.rs` |
| `tests`, `accessibility_names`, `empty_model` | `bar/tests.rs`; clock tests to `clock.rs`, scene and popup tests to their modules |
| The body of `main()` | `runtime/mod.rs` |
| The four overlay blocks | `runtime/overlays.rs` |
| The socket `apply` closure and its ticket thread | `runtime/socket.rs` |
| Provider spawn and the `Handle` shutdown | `runtime/providers.rs` |
| The `rune::is_headless()` windows | `runtime/headless.rs` |
| `watch_config` and `reload_*` | `runtime/config_watch.rs` |
| `client_mode`, `target`, `starts_providers` | `runtime/client.rs` |
| `Clock`, `weekday`, `epoch_ms` | `clock.rs` |

### Visibility

- `main.rs` declares `mod bar;` and adds `pub(crate) use bar::{Bar, SURFACE};`, so `crate::Bar`
  and `crate::SURFACE` keep working in `motion`, `wheel` and the providers.
- `bar` exposes `init`, `view`, `poll`, `items_setup` and `previews::SCENES` as `pub(crate)` for
  the `AppSpec`s and the overlay specs.
- `Bar` is `pub(crate)`. The fields other modules already write stay `pub(crate)`: `clock`,
  `model`, `palette`, `names`, `icons`, `specs`, `items`, `hovered`, `battery`, `battery_config`,
  `network`, `audio`, `usage`, `scale`, `waker`, `slide` and `fade`. The view's own fields
  (`output`, `width`, the three rects, the panel handles and the provider inboxes) stay private.
  This is the deliberate boundary: the providers and watchers publish state through these fields
  rather than through a second set of setters. A method surface would expose the same state and
  edit five working files for no gain in a single-binary crate.
- The runtime stops building `Bar` field by field. A `Bar::for_display` constructor takes the
  display name, scale, width and the shared handles, and `init()` delegates to it with the
  defaults.

### The bar's view as regions

`view()` keeps the theme, palette, tint and help look at the top, then composes:

- `left(&Bar, &Colors, &Theme, dark) -> El`: menu, workspaces, Walker, configured left items.
- `centre(&Bar, &Colors) -> El`: date, clock/app pill and the configured centre items.
- `right(&Bar, &Colors, &Theme, dark, cx) -> El`: Bluetooth, divider, wheels, volume, network,
  battery, control button, plus the click handlers those modules register.
- `chrome(...) -> El`: the fade/lift wrapper, the bar surface and the hairline.

Each region is a plain function; their shared arguments live in a small borrow passed down, not
in a new struct.

### Runtime

`runtime::run` keeps the startup sequence readable: load every config file and the i18n catalog,
install the language, build the `App`, and for each display call `overlays::wifi`, `overlays::sound`,
`overlays::controls` and `overlays::bar`, then spawn providers, open the socket, watch configs and
niri, append the headless windows and shut the provider handles down. The per-display helpers take
the loaded configuration and the shared handles as arguments; no new global state.

The configuration watchers keep their `reload_*` bodies beside `watch_config`. They write the
boundary fields directly, exactly as `main.rs` does today, so the move introduces no setters and
does not duplicate the icon and item reload logic.

## Phases

Each phase ends with `cargo test`, `cargo build`, the affected snapshots regenerated with no diff,
and the live bar restarted and answering `status` before the next phase starts.

1. **Previews and tests.** Move the scene block and the test module. `main.rs` drops to about
   1,730 lines. Clock tests move to `clock.rs` with the clock in phase 2 or to a `clock` test
   module here; the scene test and the popup test move with their code.
2. **Clock and configuration.** Extract `clock.rs`, `runtime/config_watch.rs` and
   `runtime/client.rs`. `main.rs` is about 1,390 lines.
3. **Runtime.** Replace the body of `main()` with `runtime::run`, moving overlays, providers,
   socket and headless windows. `main.rs` is about 150 lines.
4. **Bar.** Move the state, constants, view, widgets and previews into `bar/`, split the view into
   its regions and add `Bar::for_display`. `main.rs` is about 100 lines and no function there
   exceeds a screen.
5. **Close-out.** Update `AGENTS.md`'s Layout section and the module list, regenerate every
   snapshot, confirm `git status` shows no image change, run the suite and restart the live bar.

## Later work

After `main.rs`, the same rules apply to the remaining giants, one at a time and without behavior
changes. This is explicitly out of scope now, but it is the agreed next stage:

- `network/panel.rs` (2,570) → `network/panel/{mod,list,details,secret,scan}.rs`.
- `sound.rs` (1,674) → `sound/{mod,view,outputs,inputs,settings}.rs` (its `config` is already
  separate).
- `audio/provider.rs` (1,207) and `network/provider.rs` (1,457) → command handling, watch loops
  and backend calls.
- `wheel.rs` (1,439) → drawing separated from the deck's state machine.

## Verification

- `cargo test`: the whole suite, 494 tests, green after every phase.
- `cargo build`: no new warnings; the five current warnings stay where they are.
- `cargo run --quiet -- --scene <name> --snap <path>`: regenerate the affected snapshots and
  confirm `git diff` shows no PNG changes.
- Restart `./target/debug/omn-bar` and check `./target/debug/omn-bar status` prints `shown`.
- No global `cargo fmt`; touched files stay in the surrounding style.

## What is left to the builder

- The exact signatures of the region functions, the runtime helpers and `Bar::for_display`.
- How much of `main()`'s startup sequence becomes a helper versus staying inline in `run`.
- Whether `runtime/providers.rs` is worth its own file or folds into `runtime/mod.rs`; decide by
  the size it lands at, not up front.
