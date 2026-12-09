# Module Layout Refactor Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Split the 2,995-line `src/main.rs` into a thin entry point plus `src/bar/` and `src/runtime/` modules, with no behavior, visual, configuration or accessibility change.

**Architecture:** One binary crate, no workspace. `main.rs` keeps the crate docs, the `mod` declarations, `fn main()` and the `Bar`/`SURFACE` re-exports. The bar's state, layout constants, view, widgets, previews and render tests move under `src/bar/`; the startup wiring, overlays, providers, socket, watchers, client mode and headless windows move under `src/runtime/`; the wall clock moves to `src/clock.rs`.

**Tech Stack:** Rust 2024, pinned `rune` (git rev `efdfd97e11b2c22120014f495cb4ef3c198f9719`), `serde_json`, `zbus`.

**Spec:** `design/2026-12-08-module-layout-design.md`

This is a behavior-preserving refactor: **do not add or change tests, and do not change any drawing, string or layout value.** Each task's test cycle is the existing suite plus the checks named in the task. Every move is verbatim: the only permitted edits are `use` lines, `mod` declarations, visibility (`pub(crate)` where needed) and the references listed as interfaces.

## Global Constraints

- Single binary crate. No Cargo workspace, no new crate, no new dependency.
- Keep the Rune pin `efdfd97e11b2c22120014f495cb4ef3c198f9719` and the eight `[patch.crates-io]` entries exactly as they are.
- The suite is 494 tests; every task ends with all 494 passing.
- The build has exactly 5 known warnings: unused `CLOCK`, unused `GRID_INK_HEIGHT`, never-constructed `Command::Wake`/`Scan`, and the unread fields of `AccessPointAdded`/`AccessPointRemoved`. Do not add a sixth.
- No global `cargo fmt`. Match the surrounding style in touched files.
- Visibility only grows to `pub(crate)`, never `pub`.
- `AGENTS.md` is untracked local guidance; update it in Task 9 but never `git add` it.
- No commit or push until the user asks for that task's commit; the commit steps below are the proposed history.

## Review Focus

- A symbol that crosses a module boundary loses visibility and the crate stops compiling. Every task ends with `cargo build`, not only `cargo test`.
- A move leaves a stale copy or a stale path behind, so the same function exists twice or a call resolves to the wrong item. Each move task greps for the moved symbol before committing.
- Splitting the view or widgets changes rounding or flex order, so a snapshot drifts. Tasks 8 and 9 regenerate the snapshots and require `git status --short snapshots/` to be empty.
- The runtime split breaks the live bar's socket, polling or provider wakes even though headless tests pass. Tasks 5 to 8 restart `./target/debug/omn-bar` and check `status`.
- Warning growth hides a real mistake in a moved `use` block. Each task compares the build output to the 5 known warnings.

---

### Task 1: Move the preview scenes

**Files:**
- Create: `src/bar/mod.rs`
- Create: `src/bar/previews.rs`
- Modify: `src/main.rs` (remove lines 1735–2419; add `mod bar;`; update the scene references in `main()`)

**Interfaces:**
- Consumes: `Bar` (still at the crate root), the feature modules and `rune` types.
- Produces (all `pub(crate)`): `bar::previews::SCENES`, `TOGGLE_SCENES`, `CONTROL_SCENES`, `PANEL_SCENES`, `VOLUME_SCENES`, `SOUND_SCENES`, `SLIDER_SCENES`, `DEVICE_ICON_SCENES`, `WHEEL_SCENES`; the preview entry points `toggle_preview_init`, `toggle_preview`, `controls_preview_init`, `panel_init`, `volume_preview_init`, `volume_preview`, `device_icons_preview`, `sound_preview_init`, `sound_preview`, `slider_preview_init`, `slider_preview`, `wheel_preview_init`, `wheel_preview`.

- [ ] **Step 1: Confirm the baseline**

Run: `cargo test`
Expected: `test result: ok. 494 passed; 0 failed`.

- [ ] **Step 2: Create `src/bar/mod.rs`**

```rust
//! The bar's state and drawing.

pub(crate) mod previews;
```

- [ ] **Step 3: Move the scene block into `src/bar/previews.rs`**

Cut `src/main.rs` lines 1735–2419 (`scene_battery_85` through the `SCENES` array) and paste them verbatim. Build the `use` header from what the moved code actually names: the `rune` types and helpers the previews call and the `crate::{...}` modules they touch (today that includes `Bar` and several feature modules). Include nothing the moved code does not use: an unused import becomes a sixth warning, which this plan forbids. Mark only the items listed under Produces `pub(crate)`; keep the `scene_*` and helper functions private.

- [ ] **Step 4: Remove the block from `main.rs` and declare the module**

Add `mod bar;` to the `mod` list in `src/main.rs`. Replace every moved reference in `main()`:

```rust
scenes: bar::previews::SCENES,
```

and the same for `TOGGLE_SCENES`, `CONTROL_SCENES`, `PANEL_SCENES`, `VOLUME_SCENES`, `SOUND_SCENES`, `SLIDER_SCENES`, `DEVICE_ICON_SCENES`, `WHEEL_SCENES`, `toggle_preview_init`, `toggle_preview`, `controls_preview_init`, `panel_init`, `volume_preview_init`, `volume_preview`, `device_icons_preview`, `sound_preview_init`, `sound_preview`, `slider_preview_init`, `slider_preview`, `wheel_preview_init`, `wheel_preview`.

- [ ] **Step 5: Check for a leftover copy**

Run: `grep -n "fn scene_battery_85\|fn panel_demo\|const SCENES" src/main.rs`
Expected: no output.

- [ ] **Step 6: Build and run the suite**

Run: `cargo build && cargo test`
Expected: build succeeds with the 5 known warnings; `494 passed; 0 failed`.

- [ ] **Step 7: Regenerate the preview snapshots**

Run the commands under **Battery**, **Network**, **Control centre**, **Sound**, **CPU and RAM** in `README.md` (battery loop, network loop, controls loop, sound and slider loops, device-icons, wheel loop, and the `bar-wheels-dark` command).
Expected: `git status --short snapshots/` prints nothing.

- [ ] **Step 8: Commit**

```bash
git add src/main.rs src/bar/mod.rs src/bar/previews.rs
git commit -m "refactor(previews): move the snapshot scenes out of main"
```

---

### Task 2: Move the render tests

**Files:**
- Create: `src/bar/tests.rs`
- Modify: `src/bar/mod.rs` (add `#[cfg(test)] mod tests;`)
- Modify: `src/main.rs` (remove the moved tests; keep five tests for now)

**Interfaces:**
- Consumes: everything at the crate root (`use crate::*;`), plus `bar`'s helpers if needed.
- Produces: nothing public.

- [ ] **Step 1: Move every test except five**

Create `src/bar/tests.rs` starting with `use crate::*;` and move all of `src/main.rs`'s `#[cfg(test)] mod tests` body except these five functions, which stay in `src/main.rs` until their code moves:

- `the_clock_reads_the_zone_offset_it_is_given`
- `the_weekday_is_a_three_letter_uppercase_abbreviation`
- `the_month_is_a_three_letter_uppercase_abbreviation`
- `weekday_matches_known_dates`
- `a_scene_keeps_its_own_state`

Move the helpers `accessibility_names` and `empty_model` with the render tests.

The test file's imports follow the code as it moves: `use crate::*;` alone while `init`, `poll`, `wheel_step` and `bar_arcs` still live at the crate root; Task 7 adds `use super::*;` for the ones that move into `bar` (a re-exported item imported by both globs is the same item, so `Bar` is not ambiguous); Task 8 adds `use super::view::view;`. Never leave a test importing a path that no longer exists.

- [ ] **Step 2: Wire the new module**

Add `#[cfg(test)] mod tests;` to `src/bar/mod.rs`. In `src/main.rs`, keep a `#[cfg(test)] mod tests { use super::*; ... }` with the five functions above.

- [ ] **Step 3: Check no test was lost**

Run: `grep -c "#\[test\]" src/bar/tests.rs src/main.rs`
Expected: the two counts sum to 494.

- [ ] **Step 4: Build and run the suite**

Run: `cargo build && cargo test`
Expected: build succeeds with the 5 known warnings; `494 passed; 0 failed`.

- [ ] **Step 5: Commit**

```bash
git add src/main.rs src/bar/mod.rs src/bar/tests.rs
git commit -m "test(bar): move the render tests beside the view"
```

---

### Task 3: Extract the wall clock

**Files:**
- Create: `src/clock.rs`
- Modify: `src/main.rs` (remove `epoch_ms`, `Clock`, `weekday`; add `mod clock;` and `pub(crate) use clock::Clock;`)
- Modify: `src/bar/tests.rs` (no edit unless `Clock` stops resolving; `crate::Clock` must keep working)

**Interfaces:**
- Produces: `pub(crate) struct Clock` with `pub(crate)` fields `minute`, `time`, `weekday`, `month`, `day`; `pub(crate) fn Clock::now`, `at`, `from`, `relabel`; `pub(crate) fn weekday(&LocalTime) -> i64`; `pub(crate) fn epoch_ms() -> i64`.
- Consumers: `Bar::poll` and `Bar::init` (`crate::epoch_ms`, `Clock`), the runtime i18n hook (`relabel`), `bar/tests.rs`.

- [ ] **Step 1: Create `src/clock.rs`**

Move `epoch_ms` (current main.rs 1674–1680), `Clock` (1682–1721), `impl Clock` and `weekday` (1723–1734) verbatim, with the `use` header (`rune::time::LocalTime`, `std::time::UNIX_EPOCH`, `crate::i18n`). Make the type, fields and functions `pub(crate)` as listed.

- [ ] **Step 2: Move the clock tests**

Move the four clock tests from `src/main.rs`'s inline test module into a `#[cfg(test)] mod tests` at the bottom of `src/clock.rs`, with `use super::*;` and `rune::time::LocalTime`.

- [ ] **Step 3: Wire the module**

Add `mod clock;` and `pub(crate) use clock::Clock;` to `src/main.rs`. Qualify or import `epoch_ms` where `poll` uses it. Update `Clock::now()` / `Clock::from` call sites only if a path changed; the re-export keeps `crate::Clock` valid.

- [ ] **Step 4: Check for a leftover copy**

Run: `grep -n "fn weekday\|fn epoch_ms\|struct Clock" src/main.rs`
Expected: no output.

- [ ] **Step 5: Build and run the suite**

Run: `cargo build && cargo test`
Expected: build succeeds with the 5 known warnings; `494 passed; 0 failed`.

- [ ] **Step 6: Commit**

```bash
git add src/main.rs src/clock.rs
git commit -m "refactor(clock): extract the wall clock"
```

---

### Task 4: Extract client mode and the configuration watchers

**Files:**
- Create: `src/runtime/mod.rs` (only `pub(crate) mod client;` and `pub(crate) mod config_watch;` for now)
- Create: `src/runtime/client.rs`
- Create: `src/runtime/config_watch.rs`
- Modify: `src/main.rs` (remove `client_mode`, `target`, `starts_providers`, `watch_config`, `reload_*`; add `mod runtime;`; qualify the calls)
- Modify: `src/main.rs` (the `a_scene_keeps_its_own_state` test moves to `runtime/client.rs`)

**Interfaces:**
- Produces: `pub(crate) fn runtime::client::client_mode(&str) -> i32`, `pub(crate) fn runtime::client::target(&Display) -> DisplayTarget`, `pub(crate) fn runtime::client::starts_providers(bool, impl IntoIterator<Item = String>) -> bool`, `pub(crate) fn runtime::config_watch::watch_config(Vec<OverlayHandle<Bar>>, Vec<OverlayHandle<network::panel::State>>, Vec<OverlayHandle<control_center::State>>, Vec<OverlayHandle<sound::State>>, settings::Language)`.
- The `reload_*` functions stay private to `config_watch`.

- [ ] **Step 1: Move the code verbatim**

Move `client_mode` (main.rs 1395–1422), `target` (1661–1669), `starts_providers` (1670–1673) into `src/runtime/client.rs`. Move `watch_config` and `reload_colours`, `reload_battery_config`, `reload_network_config`, `reload_names`, `reload_items` (1423–1660) into `src/runtime/config_watch.rs`. Add each file's `use` header from the identifiers it uses. Make the four public entry points `pub(crate)`.

- [ ] **Step 2: Move the client test**

Move `a_scene_keeps_its_own_state` into `src/runtime/client.rs` as `#[cfg(test)] mod tests` with `use super::*;`, and delete `src/main.rs`'s now-empty inline test module.

- [ ] **Step 3: Wire the module**

Add `mod runtime;` to `src/main.rs`. Replace the call sites with `runtime::client::client_mode`, `runtime::client::target`, `runtime::client::starts_providers` and `runtime::config_watch::watch_config`.

- [ ] **Step 4: Check for leftovers**

Run: `grep -n "fn client_mode\|fn starts_providers\|fn watch_config\|fn reload_" src/main.rs`
Expected: no output.

- [ ] **Step 5: Build and run the suite**

Run: `cargo build && cargo test`
Expected: build succeeds with the 5 known warnings; `494 passed; 0 failed`.

- [ ] **Step 6: Commit**

```bash
git add src/main.rs src/runtime/mod.rs src/runtime/client.rs src/runtime/config_watch.rs
git commit -m "refactor(runtime): extract client mode and the config watchers"
```

---

### Task 5: Extract the runtime wiring

**Files:**
- Create: `src/runtime/overlays.rs` (`wifi`, `controls`, `sound` for now; the bar overlay stays inline)
- Create: `src/runtime/providers.rs`
- Create: `src/runtime/socket.rs`
- Create: `src/runtime/headless.rs`
- Modify: `src/runtime/mod.rs` (add the modules and `pub(crate) fn run()`)
- Modify: `src/main.rs` (`fn main()` becomes `runtime::run()`; the old body moves into `run`)

**Interfaces:**
- Produces: `pub(crate) fn runtime::run()`. The private helper signatures are the implementer's call; later tasks only rely on `run` existing and on the files named here.
- `runtime/mod.rs` keeps the per-display bar overlay construction inline until Task 7.

- [ ] **Step 1: Create `runtime::run`**

Move the body of `src/main.rs`'s `main()` (880–1394) into `pub(crate) fn run()` in `src/runtime/mod.rs`, including the config loads, i18n install, `run_windows_with`, the display loop, the language hook, provider start, socket, `watch_config`, the niri watcher, the headless windows and the shutdown. `src/main.rs` becomes `fn main() { runtime::run(); }`.

- [ ] **Step 2: Extract the three panel overlays**

Move the Wi-Fi, control-card and sound overlay blocks into `src/runtime/overlays.rs` as private-to-runtime helpers named `wifi`, `controls` and `sound`, each taking `&mut App`, `&Display` and the config/commands/handles the block already uses. Keep the `OverlaySpec`/`OverlayOptions` builders verbatim. Leave the `omn-bar` bar overlay block inline in `runtime/mod.rs`.

- [ ] **Step 3: Extract the providers, socket and headless windows**

Move the provider spawn block and the `audio_handle`/`usage_handle` shutdown into `src/runtime/providers.rs`; the socket `apply` closure and its ticket thread into `src/runtime/socket.rs`; the `rune::is_headless()` `WindowSpec` block into `src/runtime/headless.rs` as `fn windows() -> Vec<AnyWindowSpec>`. Call them from `run` in the same order.

- [ ] **Step 4: Check for leftovers**

Run: `grep -n "fn main\|fn client_mode\|rune::run_windows_with" src/main.rs`
Expected: only `fn main` remains.

- [ ] **Step 5: Build and run the suite**

Run: `cargo build && cargo test`
Expected: build succeeds with the 5 known warnings; `494 passed; 0 failed`.

- [ ] **Step 6: Restart the live bar**

Run: `pkill -x omn-bar; sleep 1; setsid ./target/debug/omn-bar >/tmp/opencode/omn-bar-live.log 2>&1 < /dev/null & disown; sleep 2; ./target/debug/omn-bar status`
Expected: `shown`.

- [ ] **Step 7: Commit**

```bash
git add src/main.rs src/runtime/mod.rs src/runtime/overlays.rs src/runtime/providers.rs src/runtime/socket.rs src/runtime/headless.rs
git commit -m "refactor(runtime): split the startup wiring into modules"
```

---

### Task 6: Move the layout constants

**Files:**
- Create: `src/bar/layout.rs`
- Modify: `src/bar/mod.rs` (add `pub(crate) mod layout;`)
- Modify: `src/main.rs` (remove lines 125–180; add `pub(crate) use bar::layout::SURFACE;`)
- Modify: `src/runtime/mod.rs` (import `WINDOW_H` from `bar::layout`)

**Interfaces:**
- Produces: `bar::layout::{SURFACE, WINDOW_H, EDGE_X, TIP_ROOM, CLOCK, ICON, ICON_FIRST, ICON_WALKER, CONTROL_W, CONTROL_H, CONTROL_STACK_GAP, BLUETOOTH_FONT, BLUETOOTH_COMMAND, WS_LINE_H, WS_LINE_W, WS_LINE_W_FOCUSED, WS_ALPHA_ACTIVE, WS_ALPHA_EMPTY, WS_ROOM_L, WS_ROOM_R, WS_HIT_H, ITEM_GAP, ITEM_INSET}`, `pub(crate)` where used outside `bar`: `SURFACE`, `WINDOW_H`.
- Root re-export `pub(crate) use bar::layout::SURFACE;` keeps `motion.rs` and `wheel.rs` untouched (`use crate::SURFACE;`).

- [ ] **Step 1: Move the constants verbatim**

Create `src/bar/layout.rs` with the constants from main.rs 125–180 and the `rune`/`tok` imports they need. Make `SURFACE` and `WINDOW_H` `pub(crate)`; the rest stay private to `bar`.

- [ ] **Step 2: Wire the module and the re-export**

Add `pub(crate) mod layout;` to `src/bar/mod.rs`. Add `pub(crate) use bar::layout::SURFACE;` at the crate root in `src/main.rs`. In `src/runtime/mod.rs`, import `WINDOW_H` from `crate::bar::layout`.

- [ ] **Step 3: Confirm the external users still resolve**

Run: `cargo build`
Expected: `motion.rs` and `wheel.rs` compile unchanged; the 5 warnings include the now-unused `CLOCK` moved with the constants.

- [ ] **Step 4: Run the suite**

Run: `cargo test`
Expected: `494 passed; 0 failed`.

- [ ] **Step 5: Commit**

```bash
git add src/main.rs src/bar/mod.rs src/bar/layout.rs src/runtime/mod.rs
git commit -m "refactor(bar): move the layout constants out of main"
```

---

### Task 7: Give the bar its own state module

**Files:**
- Modify: `src/bar/mod.rs` (move `Bar`, `init`, `impl Bar`, `under_bar`, `Popup`, `wheel_step`, `bar_arcs`, `poll`; add `Setup` and `for_display`)
- Modify: `src/main.rs` (remove the moved items; add `pub(crate) use bar::Bar;`)
- Modify: `src/runtime/mod.rs` (replace the bar literal with `bar::for_display`)
- Modify: `src/runtime/overlays.rs` (move the bar overlay block in as `bar`, taking `bar::Setup`)
- Modify: `src/bar/tests.rs` (imports only, if a path changed)

**Interfaces:**
- Produces: `pub(crate) struct bar::Bar`; `pub(crate) struct bar::Setup` with public crate fields `model: Arc<niri::Model>`, `output: Option<String>`, `width: f32`, `scale: f32`, `palette: palette::Palette`, `names: Arc<apps::Names>`, `specs: Arc<items::Specs>`, `battery_config: battery::config::Config`, `network_panel: Option<OverlayHandle<network::panel::State>>`, `controls_panel: Option<OverlayHandle<control_center::State>>`, `sound_panel: Option<OverlayHandle<sound::State>>`, `audio_commands: audio::provider::Commands`, `network_commands: network::provider::Commands`, `network_interest: network::provider::Interest`; `pub(crate) fn bar::Bar::for_display(Setup) -> Bar`; `pub(crate) fn bar::init() -> Bar`; `pub(crate) fn bar::poll(&mut Bar, f64, &mut Tx) -> bool`.
- Boundary fields stay `pub(crate)`: `clock`, `model`, `palette`, `names`, `icons`, `specs`, `items`, `hovered`, `battery`, `battery_config`, `network`, `audio`, `usage`, `scale`, `waker`, `slide`, `fade`. The view's own fields (`output`, `width`, `network_rect`, `controls_rect`, `sound_rect`, the panel handles, the provider inboxes) stay private to `bar`; `bar::tests` and `bar::previews` already see them as children.
- `pub(crate) use bar::Bar;` at the crate root keeps `crate::Bar` valid for `motion.rs` and the providers.

- [ ] **Step 1: Move the state code verbatim**

Move `Bar` (182–242), `init` (243–276), `impl Bar` (277–380), `under_bar` (381–385), `Popup` (387–401), `wheel_step` (402–413), `bar_arcs` (414–421) and `poll` (858–879) into `src/bar/mod.rs`. Add the `use` header they need (`rune` items, `crate::{apps, audio, battery, motion, network, niri, palette, sound, usage, wheel, Msg, i18n}` and `crate::clock::{Clock, epoch_ms}`).

- [ ] **Step 2: Add `Setup` and `for_display`**

Replace `init`'s struct literal with `Bar::for_display(Setup { model: Arc::new(niri::Model::default()), output: None, width: 1280.0, scale: 1.0, palette: palette::Palette::default(), names: Arc::new(apps::Names::default()), specs: Arc::new(items::Specs::shipped()), battery_config: battery::config::Config::default(), network_panel: None, controls_panel: None, sound_panel: None, audio_commands: audio::provider::Commands::detached(), network_commands: network::provider::Commands::detached(), network_interest: network::provider::Interest::default() })`. `for_display` sets the clock, icons, items, hovered, battery, network, audio, rects, wheels, usage, slide, fade and waker exactly as today's `init` body does (`clock: Clock::now()`, `wheels: wheel::Deck::new(wheel::CPU_VALUE, wheel::RAM_VALUE)`, `slide: Live::new([0.0, 0.0])`, `fade: Live::new(1.0)`); keep its values, do not invent new ones.

- [ ] **Step 3: Update the runtime**

In `src/runtime/mod.rs`, replace the `Bar { ... }` literal with `bar::for_display(bar::Setup { ... })` carrying the same values. Move the bar overlay block into `src/runtime/overlays.rs` as `fn bar(app: &mut App, display: &Display, setup: bar::Setup) -> OverlayHandle<Bar>`, keeping the `OverlaySpec`/`OverlayOptions` verbatim and still pointing `view` at the current crate-root `view` (Task 8 changes it to `bar::view::view`).

- [ ] **Step 4: Wire the re-export**

Add `pub(crate) use bar::Bar;` to `src/main.rs`. Update `src/runtime/mod.rs` to call `bar::init` and `bar::poll` instead of the crate-root items.

- [ ] **Step 5: Check for leftovers**

Run: `grep -n "^struct Bar\|^fn init\|^fn poll\|^fn wheel_step\|^fn under_bar" src/main.rs`
Expected: no output.

- [ ] **Step 6: Build and run the suite**

Run: `cargo build && cargo test`
Expected: build succeeds with the 5 known warnings; `494 passed; 0 failed`.

- [ ] **Step 7: Restart the live bar**

Run: `pkill -x omn-bar; sleep 1; setsid ./target/debug/omn-bar >/tmp/opencode/omn-bar-live.log 2>&1 < /dev/null & disown; sleep 2; ./target/debug/omn-bar status`
Expected: `shown`.

- [ ] **Step 8: Commit**

```bash
git add src/main.rs src/bar/mod.rs src/bar/tests.rs src/runtime/mod.rs src/runtime/overlays.rs
git commit -m "refactor(bar): give the bar its own state module"
```

---

### Task 8: Split the view into regions and move the widgets

**Files:**
- Create: `src/bar/view.rs`
- Create: `src/bar/widgets.rs`
- Modify: `src/bar/mod.rs` (add `pub(crate) mod view;` and `pub(crate) mod widgets;`)
- Modify: `src/bar/tests.rs` (`use super::view::view;` or `use crate::bar::view::view;`)
- Modify: `src/runtime/mod.rs` / `src/runtime/overlays.rs` (use `bar::view::view`, `bar::widgets::items_setup`)

**Interfaces:**
- Produces: `pub(crate) fn bar::view::view(&Bar, &mut Cx<Bar>) -> El`; the internal region functions `left`, `centre`, `right` and `chrome`; `pub(crate) fn bar::widgets::items_setup(&mut Bar, Waker)`.
- The widget helpers `control_button`, `bluetooth_button`, `icon_button`, `item_cluster`, `item_button`, `launch` and `pill` stay private to `bar::widgets`.

- [ ] **Step 1: Move the view**

Cut `view` (422–657) into `src/bar/view.rs` verbatim, then split it without changing arguments or call order:

- `left(s, colors, t, dark) -> El` holds the menu, workspaces, Walker and the configured left items.
- `centre(s, colors) -> El` holds the date, the clock/app pill and the configured centre items.
- `right(s, colors, t, dark, cx) -> El` holds Bluetooth, the divider, wheels, volume, network, battery and the control button, including their handlers.
- `chrome(s, ...) -> El` holds the fade/lift wrapper, the bar surface and the hairline.
- `view` computes the theme, palette, tint, help look and then composes the regions in the same order.

- [ ] **Step 2: Move the widgets**

Cut `control_button` (658), `bluetooth_button` (681), `icon_button` (707), `items_setup` (733), `item_cluster` (741), `item_button` (756), `launch` (791) and `pill` (808) into `src/bar/widgets.rs`, with their imports. Make `items_setup` `pub(crate)`; the rest stay private.

- [ ] **Step 3: Wire the module and the runtime**

Add `pub(crate) mod view;` and `pub(crate) mod widgets;` to `src/bar/mod.rs`. In `src/runtime/mod.rs`, use `bar::init`, `bar::poll`, `bar::view::view` and `bar::widgets::items_setup`; in `runtime/overlays.rs`, point the bar overlay's `view` at `bar::view::view`. Update `src/bar/tests.rs` so `view` resolves (`use super::view::view;`).

- [ ] **Step 4: Check for leftovers**

Run: `grep -n "^fn view\|^fn control_button\|^fn pill\|^fn items_setup" src/main.rs`
Expected: no output.

- [ ] **Step 5: Build and run the suite**

Run: `cargo build && cargo test`
Expected: build succeeds with the 5 known warnings; `494 passed; 0 failed`, including every render and layout test.

- [ ] **Step 6: Regenerate every snapshot**

Run every snapshot command in `README.md`: the battery loops, the network loop, the control-centre loop, the sound and slider loops, the device-icons command, the wheel loop and `bar-wheels-dark`.
Expected: `git status --short snapshots/` prints nothing.

- [ ] **Step 7: Restart the live bar**

Run: `pkill -x omn-bar; sleep 1; setsid ./target/debug/omn-bar >/tmp/opencode/omn-bar-live.log 2>&1 < /dev/null & disown; sleep 2; ./target/debug/omn-bar status`
Expected: `shown`; the bar looks identical to before the refactor.

- [ ] **Step 8: Commit**

```bash
git add src/main.rs src/bar/mod.rs src/bar/view.rs src/bar/widgets.rs src/bar/tests.rs src/runtime/mod.rs src/runtime/overlays.rs
git commit -m "refactor(bar): split the view into regions and widgets"
```

---

### Task 9: Close out

**Files:**
- Modify: `AGENTS.md` (Layout section; local file, never staged)
- Verify: `README.md` (only if it names `src/main.rs` as owning the wiring; otherwise leave it)

**Interfaces:** none.

- [ ] **Step 1: Update the local layout notes**

In `AGENTS.md`, replace the `src/main.rs — composition, wiring...` line with the new tree: `main.rs` as the entry and module list, `bar/` for state/view/widgets/previews/tests, `runtime/` for the wiring, `clock.rs` for the clock. Mention that `sound.rs`, `network/panel.rs`, the providers and `wheel.rs` are the remaining giants (the design's Later work).

- [ ] **Step 2: Confirm the final shape**

Run: `wc -l src/main.rs src/bar/*.rs src/runtime/*.rs src/clock.rs`
Expected: `src/main.rs` is about 120 lines (crate docs, mods, `fn main`, re-exports); no bar or runtime file is near 1,000 lines.

- [ ] **Step 3: Full verification**

Run: `cargo build && cargo test`
Expected: 5 known warnings; `494 passed; 0 failed`.

- [ ] **Step 4: Confirm no snapshot drifted**

Run: `git status --short snapshots/`
Expected: no output.

- [ ] **Step 5: Confirm the live bar**

Run: `./target/debug/omn-bar status`
Expected: `shown`.

- [ ] **Step 6: Report**

Do not commit `AGENTS.md` or the design/plan documents unless the user asks. Summarize the final file tree and the line counts.

---

## Later work

Out of scope for this plan; the agreed next stage after it lands:

- `network/panel.rs` (2,570 lines) → `network/panel/{mod,list,details,secret,scan}.rs`.
- `sound.rs` (1,674) → `sound/{mod,view,outputs,inputs,settings}.rs`.
- `audio/provider.rs` (1,207) and `network/provider.rs` (1,457) → command handling, watch loops and backend calls.
- `wheel.rs` (1,439) → drawing separated from the deck's state machine.

Same rules: one file at a time, no behavior change, suite and snapshots green.
