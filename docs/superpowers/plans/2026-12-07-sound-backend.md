# Sound Phase 2: Real PipeWire Backend Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Drive the approved sound panel and bar icon from the real default sink (volume, mute, outputs, live events) through `wpctl`/`pactl`, with a fake backend for every test.

**Architecture:** A new `audio` module mirrors `network`: pure parsers, a `Backend` trait with a PipeWire implementation, and one provider thread that owns the backend, a throttled command queue and a debounced refresh. The provider publishes a `Level` to every bar and a `Snapshot` to every sound panel through their `OverlayHandle`s, so the UI never runs a command on the frame thread. A single `pactl subscribe` child feeds the provider through an mpsc channel and reconnects with 1/2/4/8/10 s backoff.

**Tech Stack:** Rust 2024, `std::process::Command`, `serde_json`, rune elements/overlays; no new dependencies.

**Spec:** the user's Phase 2 message (sound panel integration, branch `audio-dev`).

## Global Constraints

- Do not change Phase 1 layout, geometry, styles, slider math, or device-icon glyphs.
- Confirm tools first: `wpctl` and `pactl` exist here; `pactl -f json list sinks` is available. `pavucontrol` is **not** installed on this machine, so the footer must hide.
- No commits until the user approves after live verification.
- No raw error text in the UI: fixed short messages only; details go to `eprintln!`.
- Every system call sits behind `audio::Backend`; tests use a fake and never touch real audio.
- `wpctl get-volume` may report over `1.0`: display it as-is (e.g. `120%`), clamp only the slider knob/geometry to 0–100.
- Keep the panel height stable for 5+ sinks: the list scrolls, the card does not grow.

## File Structure

- Create `src/audio.rs` — public types (`Level`, `Snapshot`, `Sink`, `Status`), pure parsers, `ParseError`.
- Create `src/audio/backend.rs` — `Backend` trait, `Pipewire` implementation, command runner, `find_in_path`.
- Create `src/audio/provider.rs` — `Command`, `Commands`, `channel`, `Throttle`, `Debounce`, `Subscriber`, provider loop and tests.
- Create `src/sound/config.rs` — `sound.jsonc` (`settings_command`, default `["pavucontrol"]`), PATH availability, tests.
- Modify `src/slider.rs` — report drag phases alongside the value.
- Modify `src/sound.rs` — real state fields, `apply`, dynamic sink list (icons/check/scroll/empty), error row, unavailable view, footer launch.
- Modify `src/main.rs` — channel/spawn wiring, config load, bar `Level`, dynamic arcs, wheel/middle click, previews/scenes.
- Modify `README.md` — Sound behaviour + `sound.jsonc`.

## Review Focus

- A sink at 120% with the slider at the visual cap: dragging must send 0–100, `%` must read 120, arcs 3.
- Changing sinks while a drag is active: the knob must stay on the dragged value and resync after release.
- A failing `wpctl` mid-drag: the knob must snap back to the real value with the fixed message, never the command's stderr.
- `pactl subscribe` dying (PipeWire restart): fixed backoff, no UI block, reconnect.
- HDMI sinks often report `device.form_factor = internal`; the name (`hdmi`/`displayport`) must win over that weak speaker hint.

---

### Task 1: Pure audio parsing and types

**Files:**
- Create: `src/audio.rs`
- Test: inline `#[cfg(test)]` in `src/audio.rs`

**Interfaces:**
- Produces:
  - `pub struct Level { pub volume: f32, pub muted: bool, pub available: bool }` with `Default` = `{ 100.0, false, false }` (3 arcs while unknown).
  - `pub struct Sink { pub index: u32, pub name: String, pub description: String, pub icon: crate::device_icon::DeviceIcon }`
  - `pub struct Status { pub volume: f32, pub muted: bool, pub sinks: Vec<Sink>, pub default_sink: String }`
  - `pub struct Snapshot { pub level: Level, pub sinks: Vec<Sink>, pub default_sink: String, pub available: bool, pub error: Option<&'static str> }`
  - `pub fn parse_volume(text: &str) -> Result<(f32, bool), ParseError>`
  - `pub fn parse_sinks(json: &str) -> Result<Vec<Sink>, ParseError>`
  - `pub fn sink_icon(properties: Option<&serde_json::Map<String, serde_json::Value>>, name: &str) -> DeviceIcon`
  - `pub fn parse_subscription(line: &str) -> bool`
  - `pub fn backoff(attempt: u32) -> std::time::Duration`
  - `pub struct ParseError(pub String)` with `Display`.

- [ ] **Step 1: Write the failing parser tests**

```rust
#[test]
fn wpctl_volume_reads_percent_and_mute() {
    assert_eq!(parse_volume("Volume: 0.65").unwrap(), (65.0, false));
    assert_eq!(parse_volume("Volume: 0.65 [MUTED]").unwrap(), (65.0, true));
    assert_eq!(parse_volume("Volume: 1.20").unwrap(), (120.0, false));
    assert_eq!(parse_volume("Volume: 0.00").unwrap(), (0.0, false));
    assert!(parse_volume("garbage").is_err());
}

#[test]
fn sink_json_carries_name_description_and_icon() {
    let json = r#"[
      {"index": 1, "name": "alsa_output.pci", "description": "Altavoces internos",
       "properties": {"device.form_factor": "internal", "device.icon_name": "audio-card-analog"}},
      {"index": 2, "name": "bluez_output.AC_12", "description": "Auriculares Bluetooth",
       "properties": {"device.form_factor": "headset", "device.icon_name": "audio-card"}},
      {"index": 3, "name": "alsa_output.pci.hdmi-stereo", "description": "HDMI / DisplayPort",
       "properties": {"device.form_factor": "internal", "device.icon_name": "audio-card-analog"}}
    ]"#;
    let sinks = parse_sinks(json).unwrap();
    assert_eq!(sinks.iter().map(|s| s.icon).collect::<Vec<_>>(), [
        DeviceIcon::Speaker, DeviceIcon::Headphones, DeviceIcon::Monitor
    ]);
    assert_eq!(sinks[1].description, "Auriculares Bluetooth");
    assert_eq!(sinks[2].name, "alsa_output.pci.hdmi-stereo");
}

#[test]
fn an_hdmi_name_beats_the_internal_form_factor() {
    // Real machines label optical/HDMI outputs `internal` and `audio-card-analog`.
    assert_eq!(sink_icon(None, "alsa_output.pci.hdmi-stereo"), DeviceIcon::Monitor);
    assert_eq!(sink_icon(None, "bluez_output.xx"), DeviceIcon::Headphones);
    assert_eq!(sink_icon(None, "alsa_output.usb"), DeviceIcon::Speaker);
}

#[test]
fn broken_json_is_an_error_not_a_panic() {
    assert!(parse_sinks("{not json").is_err());
    assert!(parse_sinks("{}").is_err());
}

#[test]
fn subscription_lines_that_matter_are_sink_and_server_changes() {
    assert!(parse_subscription("Event 'change' on sink #54"));
    assert!(parse_subscription("Event 'new' on sink #55"));
    assert!(parse_subscription("Event 'change' on server"));
    assert!(!parse_subscription("Event 'new' on client #9"));
    assert!(!parse_subscription("Got SIGINT, exiting."));
}

#[test]
fn the_backoff_doubles_up_to_ten_seconds() {
    assert_eq!(backoff(0).as_secs(), 1);
    assert_eq!(backoff(1).as_secs(), 2);
    assert_eq!(backoff(2).as_secs(), 4);
    assert_eq!(backoff(3).as_secs(), 8);
    assert_eq!(backoff(4).as_secs(), 10);
    assert_eq!(backoff(9).as_secs(), 10);
}
```

- [ ] **Step 2: Run `cargo test audio::` and confirm the tests fail (types missing)**

- [ ] **Step 3: Implement the types and parsers**

`parse_volume`: split after `"Volume:"`, parse the first token as `f32`, `muted = text.contains("[MUTED]")`, `percent = (v * 100.0).round()`.
`sink_icon` order: properties keywords (`headphone`/`headset` → Headphones; `hdmi`/`monitor`/`display` → Monitor), then name (`bluez` → Headphones; `hdmi`/`displayport` → Monitor), then properties `speaker`/`internal`, else Speaker. Document that names win over the weak `internal` hint.
`parse_sinks`: `serde_json::from_str::<Vec<Value>>`, read `index` (u32), `name`, `description`, properties; return `ParseError` with the JSON error text.
`parse_subscription`: `line.contains("on sink") || line.contains("on server")`.
`backoff`: `1 << attempt.min(4)` seconds, capped 10 (2^4 = 16 → cap; write explicit `[1,2,4,8,10][attempt.min(4) as usize]`).

- [ ] **Step 4: Run tests; all pass. Add `mod audio;` to `src/main.rs`.**

---

### Task 2: Backend trait and PipeWire implementation

**Files:**
- Create: `src/audio/backend.rs`
- Test: inline tests for pure argument builders and `find_in_path`

**Interfaces:**
- Produces:
  - `pub trait Backend: Send { fn available(&self) -> bool; fn read(&mut self) -> Result<Status, Error>; fn set_volume(&mut self, percent: f32) -> Result<(), Error>; fn set_mute(&mut self, muted: Option<bool>) -> Result<(), Error>; fn set_default_sink(&mut self, name: &str) -> Result<(), Error>; }`
  - `pub struct Pipewire` with `Pipewire::open() -> Pipewire` (resolves `wpctl`/`pactl` in `PATH` once).
  - `pub struct Error(pub String)` with `Display`.
  - `pub fn find_in_path(program: &str, path: Option<&str>) -> Option<PathBuf>` (reused by `sound::config`).
  - `pub fn volume_arg(percent: f32) -> String` → `format!("{:.2}", percent.clamp(0.0, 100.0) / 100.0)`.
  - `pub fn wheel_target(volume: f32, delta: f32) -> f32` → `(volume + delta).round().clamp(0.0, 100.0)`.

- [ ] **Step 1: Write failing tests**

```rust
#[test]
fn volume_arguments_are_fractions() {
    assert_eq!(volume_arg(65.0), "0.65");
    assert_eq!(volume_arg(100.0), "1.00");
    assert_eq!(volume_arg(0.0), "0.00");
    assert_eq!(volume_arg(120.0), "1.00", "never above the cap");
}

#[test]
fn a_wheel_step_clamps_to_the_visible_range() {
    assert_eq!(wheel_target(98.0, 5.0), 100.0);
    assert_eq!(wheel_target(2.0, -5.0), 0.0);
    assert_eq!(wheel_target(120.0, -5.0), 100.0);
    assert_eq!(wheel_target(40.0, 5.0), 45.0);
}

#[test]
fn find_in_path_walks_the_colon_list() {
    let dir = std::env::temp_dir().join(format!("omn-bar-path-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("pavucontrol"), b"#!/bin/sh\n").unwrap();
    #[cfg(unix)] {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir.join("pavucontrol"), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let found = find_in_path("pavucontrol", Some(dir.to_str().unwrap()));
    assert_eq!(found, Some(dir.join("pavucontrol")));
    assert_eq!(find_in_path("missing", Some(dir.to_str().unwrap())), None);
    drop(std::fs::remove_dir_all(dir));
}
```

- [ ] **Step 2: Confirm failure**

- [ ] **Step 3: Implement**

`Pipewire::open()`: `wpctl = find_in_path("wpctl", PATH)`, `pactl = find_in_path("pactl", PATH)`; log a warning when either is missing. `available()` = `wpctl.is_some()`.
`read`: when wpctl is absent return `Err("wpctl is not installed")`; run `wpctl get-volume @DEFAULT_AUDIO_SINK@`; when pactl is absent return sinks empty/default empty; else run `pactl -f json list sinks` and `pactl get-default-sink`.
`set_volume`: `wpctl set-volume -l 1.0 @DEFAULT_AUDIO_SINK@ <volume_arg>`.
`set_mute`: `wpctl set-mute @DEFAULT_AUDIO_SINK@ toggle|1|0`.
`set_default_sink`: `pactl set-default-sink <name>`, then `pactl list short sink-inputs`; for each first-column id run `pactl move-sink-input <id> <name>` so playing streams follow (PipeWire does not migrate them by itself); log the moved count. A failed move logs but does not fail the switch.
Runner: `Command::new(&path).args(...).output()`, map spawn errors and non-zero status (stderr in the message) to `Error`; stdout trimmed.

- [ ] **Step 4: Tests pass.**

---

### Task 3: Provider, throttle, debounce and subscription

**Files:**
- Create: `src/audio/provider.rs`
- Test: inline tests with a local `Fake` backend

**Interfaces:**
- Produces:
  - `pub enum Command { PanelOpened, PanelClosed, DragStarted, DragMoved(f32), DragReleased(f32), ToggleMute, WheelUp, WheelDown, SetDefaultSink(String), Refresh }`
  - `pub enum Message { Command(Command), Changed }`
  - `pub struct Commands(Sender<Message>)` with `command`, `detached`, `clone`.
  - `pub fn channel() -> (Commands, Receiver<Message>)`
  - `pub fn spawn(bars: Vec<OverlayHandle<crate::Bar>>, panels: Vec<OverlayHandle<crate::sound::State>>, commands: Commands, rx: Receiver<Message>)`
  - `pub struct Throttle { ... }` with `interval()`, `reset()`, `offer(value, now) -> Option<f32>`, `flush(value) -> Option<f32>`, `due() -> Option<Instant>`.
  - `pub struct Debounce { ... }` with `bump(now)`, `due()`, `take(now) -> bool`.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn a_burst_is_throttled_and_the_release_is_final() {
    let start = Instant::now();
    let mut throttle = Throttle::default();
    let mut sent = Vec::new();
    for i in 0..20 {
        if let Some(v) = throttle.offer(i as f32, start + Duration::from_millis(i * 5)) {
            sent.push(v);
        }
    }
    if let Some(v) = throttle.flush(19.0) { sent.push(v); }
    assert!(sent.len() <= 3, "{sent:?}");
    assert_eq!(sent.last().copied(), Some(19.0));
}

#[test]
fn events_are_ignored_while_dragging_and_resync_on_release() {
    let fake = Rc::new(RefCell::new(Fake::with_volume(40.0)));
    let mut p = provider(fake.clone());
    p.command(Command::DragStarted);
    p.command(Command::DragMoved(70.0));
    fake.borrow_mut().volume = 55.0;
    p.event(Message::Changed);
    assert_eq!(p.snapshot.level.volume, 40.0, "the knob did not jump");
    p.command(Command::DragReleased(70.0));
    assert_eq!(p.snapshot.level.volume, 70.0, "release sends and re-reads");
}

#[test]
fn wheel_up_unmutes_and_wheel_down_stops_at_zero() {
    let fake = Rc::new(RefCell::new(Fake::with(54.0, true)));
    let mut p = provider(fake.clone());
    p.command(Command::WheelUp);
    assert_eq!(fake.borrow().volume, 59.0);
    assert!(!fake.borrow().muted);
    fake.borrow_mut().volume = 2.0;
    p.command(Command::WheelDown);
    assert_eq!(fake.borrow().volume, 0.0);
}

#[test]
fn choosing_a_sink_moves_the_default_and_the_check() {
    let fake = Rc::new(RefCell::new(Fake::with_sinks()));
    let mut p = provider(fake.clone());
    p.command(Command::SetDefaultSink("bluez".to_owned()));
    assert_eq!(p.snapshot.default_sink, "bluez");
    let mut state = demo_state();
    state.apply(p.snapshot.clone());
    assert_eq!(state.default_sink, "bluez");
}

#[test]
fn a_failed_command_returns_to_the_real_state_with_a_short_message() {
    let fake = Rc::new(RefCell::new(Fake::with_volume(42.0)));
    fake.borrow_mut().fail = Some("wpctl: boom");
    let mut p = provider(fake.clone());
    p.command(Command::DragReleased(80.0));
    assert_eq!(p.snapshot.level.volume, 42.0);
    assert_eq!(p.snapshot.error, Some("No se pudo cambiar el volumen"));
    assert!(!p.error_text().contains("wpctl"));
}
```

- [ ] **Step 2: Confirm failure**

- [ ] **Step 3: Implement `Throttle` and `Debounce`**

`Throttle`: `last: Option<Instant>`, `pending: Option<f32>`, 50 ms. `offer(v, now)`: if `last` is None or `now - last >= 50ms`, set `last = now`, clear pending, return `Some(v)`; else store pending, `None`. `flush(v)`: if `last == Some(v)` and pending is None return None; otherwise set last, clear pending, return Some(v). `due()` = `last + interval` when pending is Some. `reset()` clears both.
`Debounce`: `at: Option<Instant>`, `bump(now)` = `at = Some(now + 100ms)`; `take(now)` returns true and clears when due.

- [ ] **Step 4: Implement the provider**

`Provider { bars, panels, backend, snapshot: Snapshot, dragging: bool, throttle: Throttle, debounce: Debounce, panels_open: usize }`.
- `open`: `Pipewire::open()`, `available`, `refresh()`.
- `refresh`: `backend.read()`; on success copy volume/muted/sinks/default and `available`; clear error unless set by the current failure; publish. On failure call `fail("No se pudo leer el audio", err)`.
- `publish`: bars `update_if` comparing `snapshot.level`; panels `update(move |s,_| s.apply(snapshot.clone()))`.
- `command`:
  - `PanelOpened` → `panels_open += 1; error = None; refresh()`.
  - `PanelClosed` → `panels_open = panels_open.saturating_sub(1)`.
  - `DragStarted` → `dragging = true; throttle.reset(); error = None`.
  - `DragMoved(v)` → if not dragging, `DragStarted`; `if let Some(v) = throttle.offer(v, now) { set_volume(v) }` (no refresh, no publish).
  - `DragReleased(v)` → `dragging = false`; `if let Some(v) = throttle.flush(v) { set_volume(v) }`; `refresh()`.
  - `ToggleMute` → `set_mute(None)` then `refresh` on success; on error `fail`.
  - `WheelUp` → `wheel_target(level.volume, 5.0)` + `set_volume`; if muted `set_mute(Some(false))`; refresh. `WheelDown` → `-5.0`.
  - `SetDefaultSink(name)` → backend call; error message `"No se pudo cambiar la salida"`; refresh.
  - `Refresh` → refresh.
- `event(Message::Changed)` → if `dragging` mark stale (just return; release refreshes) else `debounce.bump(now)`.
- `tick()` → debounce take + refresh; throttle due (offer the pending value? implement `take_pending(now)`) → set_volume, no refresh.
- `timeout()` → min of debounce due and throttle due; `None` when both empty.
- loop in `spawn`: like network, `recv_timeout`, tick on timeout, break on disconnect; on exit call `subscriber.stop()`.
- `Subscriber`: reader thread spawning `pactl subscribe` with stdout piped; each line `parse_subscription` → send `Message::Changed`; on EOF `child.wait()`, clear the shared handle, if `stop` exit else sleep `backoff(attempt++)`; provider holds `Arc<Mutex<Option<Child>>>` and an `AtomicBool`; `stop()` sets it, kills and joins.

- [ ] **Step 5: All provider tests pass. The fake implements `Backend` and never spawns a process.**

---

### Task 4: Slider drag phases

**Files:**
- Modify: `src/slider.rs`
- Test: `slider` phase callback test (pure call is hard without a runtime; assert the component's geometry is unchanged and add a test that `slider` accepts the callback — compile-time)

**Interfaces:**
- Produces: `pub fn slider<S: 'static>(value, width, colors, muted, on_change: impl Fn(&mut S, f32) + 'static, on_phase: impl Fn(&mut S, Phase) + 'static) -> El`
- `on_change` runs first for every non-`Up` phase, then `on_phase`; `Phase::Up` calls only `on_phase`.

- [ ] **Step 1: Change the signature and wire it in `slider.rs`**
- [ ] **Step 2: Update `sound.rs` to pass the new callbacks (see Task 5).**
- [ ] **Step 3: `cargo test` compiles; slider tests still pass unchanged.**

---

### Task 5: Sound panel: real state, dynamic outputs, error/unavailable, footer

**Files:**
- Create: `src/sound/config.rs`
- Modify: `src/sound.rs`
- Test: inline tests in both

**Interfaces:**
- `sound::State` gains: `pub commands: audio::provider::Commands`, `pub available: bool`, `pub sinks: Vec<audio::Sink>`, `pub default_sink: String`, `pub error: Option<&'static str>`, `pub settings: Option<Vec<String>>`, `pub dragging: bool`; keep `volume`, `muted`, `palette`, `borders`, overlay fields.
- `pub fn apply(&mut self, snapshot: audio::Snapshot)`.
- `pub fn open_settings(&mut self) -> bool` (spawn + `shut`, fixed error on failure).
- `pub fn select_sink(&mut self, index: usize)` → sends `SetDefaultSink(sink.name)`.
- `sound::config::{Config, load, path, read}` mirroring `network::config`.

- [ ] **Step 1: Write failing tests**

```rust
#[test]
fn apply_takes_the_real_volume_mute_and_sinks() {
    let mut state = state();
    state.apply(audio::Snapshot {
        level: audio::Level { volume: 120.0, muted: true, available: true },
        sinks: vec![sink("a"), sink("b")],
        default_sink: "b".into(),
        available: true,
        error: None,
    });
    assert_eq!(state.volume, 120.0);
    assert!(state.muted);
    assert_eq!(state.sinks.len(), 2);
    assert_eq!(active_index(&state), Some(1));
}

#[test]
fn the_check_follows_the_default_sink_not_the_index_order() {
    let mut state = state();
    state.sinks = vec![sink("a"), sink("b")];
    state.default_sink = "a".into();
    assert_eq!(active_index(&state), Some(0));
    state.default_sink = "b".into();
    assert_eq!(active_index(&state), Some(1));
}

#[test]
fn an_unknown_default_checks_nothing() {
    let mut state = state();
    state.sinks = vec![sink("a")];
    state.default_sink = "gone".into();
    assert_eq!(active_index(&state), None);
}

#[test]
fn the_percentage_shows_values_above_one_hundred() {
    assert_eq!(percent_digits(120.0), "120");
    assert_eq!(percent_digits(-3.0), "0");
}

#[test]
fn the_title_has_no_number_when_audio_is_unavailable() {
    let mut state = state();
    state.available = false;
    assert!(!title_shows_percent(&state));
}

#[test]
fn a_sink_press_sends_its_name() {
    let (commands, rx) = audio::provider::channel();
    let mut state = state_with(commands);
    state.sinks = vec![sink("bluez")];
    select_sink(&mut state, 0);
    assert!(matches!(rx.try_recv(), Ok(audio::provider::Message::Command(
        audio::provider::Command::SetDefaultSink(name)))) if name == "bluez");
}

#[test]
fn the_list_scrolls_at_five_rows() {
    assert_eq!(LIST_MAX_H, 5.0 * 24.0 + 4.0 * 1.0);
}

#[test]
fn sound_config_defaults_to_pavucontrol_and_hides_when_missing() {
    let config = Config::default();
    assert_eq!(config.settings_command, ["pavucontrol"]);
    assert!(config.settings_program(Some("/nope")).is_none());
}
```

- [ ] **Step 2: Implement**

State/apply; `percent_digits` stops clamping at 100; `icon_for(index)` is replaced by `sink.icon`; `output_row` takes a `&Sink` and `active = state.default_sink == sink.name`; on press `select_sink`.
`outputs` renders the section label plus a scrolling column (`LIST_MAX_H`, `.shrink().min_h(0.0).max_h(LIST_MAX_H).scroll(ScrollSpec::default())`), "Sin dispositivos de salida" in `colors.variant` when empty, and rows otherwise.
`title_row`: when `!available`, omit the digits/marker.
`view`: when `!available`, show the title and one muted "Audio no disponible" row; skip slider/outputs/footer.
Error row after the slider when `error` is Some: `type_::LABEL`, `colors.variant`, padding 6, short fixed text.
`slider_row`: mute press sends `ToggleMute`; slider receives `on_change` (set local `volume`, and when `dragging` send `DragMoved`), `on_phase` (`Down` → `dragging = true` + `DragStarted`; `Up` → `dragging = false` + `DragReleased(state.volume)`).
`toggle` sends `PanelOpened` when it opens; `shut` sends `PanelClosed` when it closes.
Footer: only when `state.settings.is_some()`; press → `open_settings`. Hide the divider with it.
`open_settings` spawns the configured argv, logs errors, sets `error = Some("No se pudo abrir Configuración de sonido")`, and shuts on success.

- [ ] **Step 3: Sound config**

`Config { settings_command: Vec<String> }`, default `["pavucontrol"]`, first-run file:
```jsonc
{
  // The command the "Configuración de sonido…" footer runs. Empty hides it.
  "settings_command": ["pavucontrol"]
}
```
Env `OMN_BAR_SOUND`; JSONC; invalid shape warns and keeps the default; empty list allowed. Resolve availability at load with `find_in_path` and expose `settings_program(path: Option<&str>) -> Option<PathBuf>` so tests can inject `PATH`.

- [ ] **Step 4: Tests pass; Phase 1 layout tests updated (OUTPUTS/select_output/icon_for tests replaced).**

---

### Task 6: Bar icon, wheel, middle click

**Files:**
- Modify: `src/main.rs`, `src/sound.rs` (reuse `visible_arcs`), `src/volume.rs` untouched.

**Interfaces:**
- `Bar` gains `pub audio: audio::Level` and `pub audio_commands: audio::provider::Commands`.
- Bar view: `volume::view(&colors, if s.audio.available { sound::visible_arcs(s.audio.volume, s.audio.muted) } else { 3 })`, `.on_wheel(...)` (dy > 0 → `WheelUp`, dy < 0 → `WheelDown`, return true) and `.on_any_press(...)` (Middle → `ToggleMute`).

- [ ] **Step 1: Write failing tests**

```rust
#[test]
fn the_icon_shows_three_arcs_when_audio_is_unavailable() {
    assert_eq!(bar_arcs(audio::Level { volume: 0.0, muted: true, available: false }), 3);
}

#[test]
fn the_icon_follows_the_same_ranges_as_the_panel() {
    for v in [0.0, 1.0, 33.0, 34.0, 66.0, 67.0, 100.0, 120.0] {
        assert_eq!(bar_arcs(audio::Level { volume: v, muted: false, available: true }),
                   sound::visible_arcs(v, false));
    }
    assert_eq!(bar_arcs(audio::Level { volume: 80.0, muted: true, available: true }), 0);
}
```

- [ ] **Step 2: Implement `bar_arcs`, wheel and middle-click handlers, publish `Level` on every bar.**

---

### Task 7: Wiring, previews, snapshots, docs

**Files:**
- Modify: `src/main.rs`, `README.md`

- [ ] **Step 1: Main wiring**

Load `sound::config::load()` with the other configs (warnings chained). Create `audio::provider::channel()`; pass `audio_commands.clone()` into each `sound::State::for_display(palette, borders, commands, settings)` and each `Bar`; spawn the provider after the bars/panels exist (inside `starts_providers`), with `bars.clone()` and `sounds.clone()`. The bar preview/init gets `Commands::detached()` and `Level::default()`.

- [ ] **Step 2: Previews and scenes**

`sound_preview_init`: available true, volume 65, three demo sinks (same Spanish descriptions and icons), default first, `settings: Some(["pavucontrol"])`, detached commands. `scene_sound_muted` keeps the same sinks. Regenerate:
```sh
./target/debug/omn-bar --window omn-bar-sound --scene panel-sound --size 320x300 --scale 2 --theme dark --at 1.0 --snap snapshots/panel-sound-dark.png
./target/debug/omn-bar --window omn-bar-sound --scene panel-sound-muted --size 320x300 --scale 2 --theme dark --at 1.0 --snap snapshots/panel-sound-dark-muted.png
./target/debug/omn-bar --window omn-bar-slider --scene slider-65 --size 272x60 --scale 2 --theme dark --at 1.0 --snap /tmp/opencode/slider-check.png
```

- [ ] **Step 3: README** — replace "visual only"; document `sound.jsonc`, dynamic `Salida`, live updates, wheel/middle click, stream migration, error handling, and that a missing `pavucontrol` hides the footer.

- [ ] **Step 4: Verify**

```sh
nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test'
nix-shell ../shell.nix --run '...; cargo clippy --all-targets'
```
Expect all tests green and no new warnings in the touched files.

- [ ] **Step 5: Live probe and report (no commit)**

- `wpctl get-volume @DEFAULT_AUDIO_SINK@`; `pactl get-default-sink`.
- Start the bar, open the panel, drag/keys/wheel/middle-click.
- Load a temporary null sink (`pactl load-module module-null-sink sink_name=omn-bar-test sink_properties=device.description="Test Output"`), switch to it, check whether the playing stream moved; move it if not; switch back; unload the module.
- Disconnect test: unload the null sink with the panel open and watch the list update (no Bluetooth hardware here).
- Report exact commands, whether streams had to be moved by hand, and the `wpctl`-vs-`5%+`/`5%-` wheel difference. Wait for approval; do not commit.