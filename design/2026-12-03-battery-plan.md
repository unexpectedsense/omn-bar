# Battery Module Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a drawn battery at the far right of the bar, fed by a five-second sysfs reader and covered by tests and headless snapshots.

**Architecture:** One background thread reads every battery under `/sys/class/power_supply`, aggregates them into a `Reading`, and publishes it to every overlay through `update_if`; the view is a pure function that draws the body, its proportional fill, the state colour, and the charging bolt. A battery that changes only its wattage does not rebuild the bar unless its tooltip is open.

**Tech Stack:** Rust 2024, `rune` (pinned git revision), `std` only. No new dependency, no `unsafe`.

**Spec:** `design/2026-12-03-battery.md`

## Global Constraints

- `src/main.rs` keeps `#![forbid(unsafe_code)]`; every new file follows the same standard.
- No new dependency, no `unsafe`, no `SystemTime::now`/`Instant::now` (use `rune::time` if a clock is needed).
- All sysfs and file I/O runs on the provider thread, never in `view` or `poll`.
- The battery reads every supply by `type`, not by a fixed `BAT0`/`AC` name; `scope == Device` is ignored.
- The poll interval is exactly five seconds; the first read happens immediately.
- A watt-only change must not repaint the bar at rest; it may repaint while the battery tooltip is open.
- The battery is the last child of the right row. Future right-block modules go before it.
- Palette keys are optional; a missing key falls back to the documented colour, and a bad value warns once.
- Code, comments, commits and design docs are English. Do not run `cargo fmt` on the repository.
- No absolute home paths or machine names in committed files.
- Tests live in the module they test (`#[cfg(test)] mod tests`).

## Review Focus

1. A machine with no battery must draw no module at all, not an empty or zeroed battery.
2. A peripheral battery (`scope == Device`, such as a mouse) must not be shown as the system battery.
3. `Not charging` or `Unknown` with mains online must read as plugged, and without mains as discharging.
4. A laptop with two batteries must not show only the first one or a meaningless average; capacity is weighted and power is summed.
5. A watts-only update must leave the bar alone while the pointer is elsewhere, and must refresh the open tooltip.

---

### Task 1: Palette keys for the battery

**Files:**
- Modify: `src/palette.rs`
- Test: `src/palette.rs` (its `#[cfg(test)] mod tests`)

**Interfaces:**
- Consumes: the existing `Palette::colors(dark) -> Colors`.
- Produces: `Palette::{battery, battery_warning, battery_critical, battery_charging, battery_bolt}: Option<Color>` and the same five fields as non-optional `Color` on `Colors`.

- [ ] **Step 1: Write the failing test**

Add to `src/palette.rs` tests:

```rust
#[test]
fn the_battery_colours_are_read_and_defaulted() {
    let (palette, warnings) = from_json(
        r##"{
            "battery":"#112233","battery_warning":"#445566",
            "battery_critical":"#778899","battery_charging":"#aabbcc",
            "battery_bolt":"#ddeeff"
        }"##,
    )
    .expect("valid JSON");
    assert!(warnings.is_empty());
    let colors = palette.colors(true);
    assert_eq!(colors.battery, rune::color::hex("#112233").unwrap());
    assert_eq!(colors.battery_warning, rune::color::hex("#445566").unwrap());
    assert_eq!(colors.battery_critical, rune::color::hex("#778899").unwrap());
    assert_eq!(colors.battery_charging, rune::color::hex("#aabbcc").unwrap());
    assert_eq!(colors.battery_bolt, rune::color::hex("#ddeeff").unwrap());

    let defaults = Palette::default().colors(true);
    assert_eq!(defaults.battery, defaults.base);
    assert_eq!(defaults.battery_bolt, defaults.clock_fill);
}
```

- [ ] **Step 2: Run the test to verify it fails**

Run: `cargo test palette::tests::the_battery_colours_are_read_and_defaulted`
Expected: FAIL, because `Palette` and `Colors` have no battery fields.

- [ ] **Step 3: Add the fields, the defaults and the file keys**

In `src/palette.rs`:

- Add the five `Option<Color>` fields to `Palette`, grouped after `heading`, with one doc comment for the group.
- Add the five `Color` fields to `Colors`.
- Add the constants:

```rust
const BATTERY_WARNING: &str = "#e5a000";
const BATTERY_CRITICAL: &str = "#f53c3c";
const BATTERY_CHARGING: &str = "#26a65b";
```

- In `Palette::colors`, compute `base` and `clock_fill` once and use them for the fallbacks:

```rust
battery: self.battery.unwrap_or(base),
battery_warning: self.battery_warning.unwrap_or_else(|| hex_or(BATTERY_WARNING, t.text)),
battery_critical: self.battery_critical.unwrap_or_else(|| hex_or(BATTERY_CRITICAL, t.text)),
battery_charging: self.battery_charging.unwrap_or_else(|| hex_or(BATTERY_CHARGING, t.text)),
battery_bolt: self.battery_bolt.unwrap_or(clock_fill),
```

- In `FIRST_RUN`, after the app keys, add the five keys with comments: normal ink, warning at 20% or less, critical at 10% or less, charging or healthy plugged, and the bolt. Values: `#eff0f2`, `#e5a000`, `#f53c3c`, `#26a65b`, `#1c1d1f`.
- In `from_json`, call `read(...)` for each key.
- Extend `every_key_is_read` and `the_first_run_file_parses_cleanly` with the new keys.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test palette`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/palette.rs
git commit -m "feat(palette): add battery colours"
```

---

### Task 2: Read batteries from sysfs

**Files:**
- Create: `src/battery.rs`
- Modify: `src/main.rs` (add `mod battery;`)
- Test: `src/battery.rs` (`#[cfg(test)] mod tests`)

**Interfaces:**
- Consumes: nothing.
- Produces:
  - `battery::Status { Discharging, Charging, Plugged, Full }`
  - `battery::Reading { capacity: u8, status: Status, power: f32 }` (`power` is absolute watts)
  - `battery::read() -> Option<Reading>`
  - `fn read_from(base: &Path) -> Option<Reading>` (private; the tests live in the module)
  - constants `battery::WARNING_AT: u8 = 20` and `battery::CRITICAL_AT: u8 = 10`

- [ ] **Step 1: Write the failing tests**

Create `src/battery.rs` with the public types and tests. The first implementation can leave `read_from` returning `None`.

Test helper:

```rust
fn fake_root() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "omn-bar-battery-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn supply(root: &Path, name: &str, files: &[(&str, &str)]) {
    let dir = root.join(name);
    std::fs::create_dir_all(&dir).unwrap();
    for (file, text) in files {
        std::fs::write(dir.join(file), text).unwrap();
    }
}
```

The tests:

```rust
#[test]
fn a_discharging_battery_reads_capacity_and_power() {
    let root = fake_root();
    supply(&root, "BAT0", &[
        ("type", "Battery\n"), ("status", "Discharging\n"),
        ("capacity", "85\n"), ("power_now", "6200000\n"),
    ]);
    let reading = read_from(&root).expect("a battery");
    assert_eq!(reading.capacity, 85);
    assert_eq!(reading.status, Status::Discharging);
    assert!((reading.power - 6.2).abs() < 1e-4);
    drop(std::fs::remove_dir_all(root));
}

#[test]
fn not_charging_with_mains_is_plugged() {
    let root = fake_root();
    supply(&root, "BAT0", &[
        ("type", "Battery\n"), ("status", "Not charging\n"), ("capacity", "80\n"),
    ]);
    supply(&root, "AC", &[("type", "Mains\n"), ("online", "1\n")]);
    assert_eq!(read_from(&root).expect("a battery").status, Status::Plugged);
    drop(std::fs::remove_dir_all(root));
}

#[test]
fn a_peripheral_battery_is_ignored() {
    let root = fake_root();
    supply(&root, "hidpp_battery_0", &[
        ("type", "Battery\n"), ("scope", "Device\n"), ("capacity", "90\n"),
    ]);
    assert_eq!(read_from(&root), None);
    drop(std::fs::remove_dir_all(root));
}

#[test]
fn power_falls_back_to_current_times_voltage() {
    let root = fake_root();
    supply(&root, "BAT0", &[
        ("type", "Battery\n"), ("status", "Discharging\n"), ("capacity", "50\n"),
        ("current_now", "1000000\n"), ("voltage_now", "12000000\n"),
    ]);
    let reading = read_from(&root).expect("a battery");
    assert!((reading.power - 12.0).abs() < 1e-4);
    drop(std::fs::remove_dir_all(root));
}

#[test]
fn capacity_falls_back_to_the_energy_ratio() {
    let root = fake_root();
    supply(&root, "BAT0", &[
        ("type", "Battery\n"), ("status", "Discharging\n"),
        ("energy_now", "50\n"), ("energy_full", "100\n"),
    ]);
    assert_eq!(read_from(&root).expect("a battery").capacity, 50);
    drop(std::fs::remove_dir_all(root));
}

#[test]
fn several_batteries_are_one_weighted_reading() {
    let root = fake_root();
    supply(&root, "BAT0", &[
        ("type", "Battery\n"), ("status", "Charging\n"), ("capacity", "80\n"),
        ("energy_full", "60\n"), ("power_now", "10000000\n"),
    ]);
    supply(&root, "BAT1", &[
        ("type", "Battery\n"), ("status", "Discharging\n"), ("capacity", "40\n"),
        ("energy_full", "20\n"), ("power_now", "5000000\n"),
    ]);
    let reading = read_from(&root).expect("batteries");
    assert_eq!(reading.capacity, 70);
    assert_eq!(reading.status, Status::Charging);
    assert!((reading.power - 15.0).abs() < 1e-4);
    drop(std::fs::remove_dir_all(root));
}

#[test]
fn an_empty_or_missing_folder_is_no_battery() {
    let root = fake_root();
    assert_eq!(read_from(&root), None);
    assert_eq!(read_from(&root.join("missing")), None);
    drop(std::fs::remove_dir_all(root));
}

#[test]
fn unknown_status_without_mains_is_discharging() {
    let root = fake_root();
    supply(&root, "BAT0", &[
        ("type", "Battery\n"), ("status", "Unknown\n"), ("capacity", "75\n"),
    ]);
    assert_eq!(read_from(&root).expect("a battery").status, Status::Discharging);
    drop(std::fs::remove_dir_all(root));
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test battery::tests`
Expected: FAIL, because `read_from` returns `None` or the module is absent.

- [ ] **Step 3: Implement the reader**

In `src/battery.rs`:

- Define `Status` and `Reading` with `Clone, Copy, Debug, PartialEq` (`Status` also `Eq`).
- Define a private `Sample { capacity: u8, status: Status, power: f32, weight: Option<u64> }`.
- `read()` calls `read_from(Path::new("/sys/class/power_supply"))`.
- `read_from` iterates `read_dir(base).ok()?` (flatten entries), reads `type`, and:
  - for `Mains`, sets `plugged = true` when `online` parses to `1`;
  - for `Battery`, skips `scope` equal to `Device` (case-insensitive) and pushes `battery_at(&path, plugged)` when it returns a sample.
- `battery_at` reads `status` with `eq_ignore_ascii_case` for the four known values; `Not charging` and `Unknown`/missing use `plugged` to choose `Plugged` or `Discharging`.
- Capacity is `capacity` clamped to 0..=100, else `energy_now / energy_full`, else `charge_now / charge_full`; return `None` when no source parses.
- Power is `power_now / 1e6`, else `current_now * voltage_now / 1e12`, else `0.0`; store `.abs() as f32`.
- Weight is `energy_full`, else `charge_full`, as `u64`.
- `aggregate` uses the weighted mean (rounded), the status precedence from the design (`Full`, then `Charging`, then `Plugged`/`Full`, else `Discharging`), and the sum of powers.
- Helpers `read_text(path, name) -> Option<String>` (trimmed, non-empty) and `read_int(path, name) -> Option<i64>`.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test battery::tests`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/main.rs src/battery.rs
git commit -m "feat(battery): read batteries from sysfs"
```

---

### Task 3: Provider state and repaint predicate

**Files:**
- Modify: `src/battery.rs`
- Test: `src/battery.rs`

**Interfaces:**
- Consumes: `Reading`, `read()`, `crate::Bar`.
- Produces:
  - `battery::State { reading: Option<Reading>, hovered: bool }`, `Default`, `Clone, Copy, Debug, PartialEq`
  - `battery::repaints(old: Option<Reading>, new: Option<Reading>) -> bool`
  - `battery::watch(bars: Vec<OverlayHandle<Bar>>)`
  - `battery::POLL = Duration::from_secs(5)`

- [ ] **Step 1: Write the failing tests**

Add to `src/battery.rs` tests:

```rust
#[test]
fn a_watt_change_alone_does_not_repaint() {
    let first = Reading { capacity: 50, status: Status::Discharging, power: 4.0 };
    let second = Reading { power: 7.5, ..first };
    assert!(!repaints(Some(first), Some(second)));
}

#[test]
fn capacity_or_status_changes_repaint() {
    let first = Reading { capacity: 50, status: Status::Discharging, power: 4.0 };
    assert!(repaints(Some(first), Some(Reading { capacity: 49, ..first })));
    assert!(repaints(Some(first), Some(Reading { status: Status::Charging, ..first })));
}

#[test]
fn a_battery_appearing_or_leaving_repaints() {
    let reading = Reading { capacity: 50, status: Status::Discharging, power: 4.0 };
    assert!(repaints(None, Some(reading)));
    assert!(repaints(Some(reading), None));
    assert!(!repaints(None, None));
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test battery::tests::a_watt_change_alone_does_not_repaint`
Expected: FAIL, because `repaints` is missing.

- [ ] **Step 3: Implement the state, the predicate and the thread**

```rust
pub const POLL: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    pub reading: Option<Reading>,
    pub hovered: bool,
}

pub fn repaints(old: Option<Reading>, new: Option<Reading>) -> bool {
    match (old, new) {
        (None, None) => false,
        (Some(a), Some(b)) => a.capacity != b.capacity || a.status != b.status,
        _ => true,
    }
}

pub fn watch(bars: Vec<OverlayHandle<Bar>>) {
    std::thread::spawn(move || loop {
        let next = read();
        for bar in &bars {
            bar.update_if(move |s, _| {
                let old = s.battery.reading;
                s.battery.reading = next;
                repaints(old, next) || s.battery.hovered
            });
        }
        std::thread::sleep(POLL);
    });
}
```

`Bar` gains nothing yet in this task; the integration in Task 5 adds the field. If `Bar` does not have `battery` yet, use a local `State` in the test and keep `watch` gated behind Task 5. To keep this task compiling on its own, implement `Repaints` and `State` now and add `watch` in Task 5's integration.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test battery::tests`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/battery.rs
git commit -m "feat(battery): publish only view-relevant changes"
```

---

### Task 4: The drawn battery and its tooltip

**Files:**
- Modify: `src/battery.rs`
- Test: `src/battery.rs`

**Interfaces:**
- Consumes: `Reading`, `palette::Colors`, `tok::Theme`, `rune::{El, Shape, LoopSpec, Spring, canvas, el}`.
- Produces:
  - `battery::tooltip(reading: Reading) -> String`
  - `battery::ink(reading: Reading, colors: &Colors) -> Color`
  - `battery::fraction(reading: Reading) -> f32`
  - `battery::view(reading: Reading, colors: &Colors, t: &tok::Theme) -> El`

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn the_tooltip_shows_watts_and_capacity() {
    let discharging = Reading { capacity: 85, status: Status::Discharging, power: 5.04 };
    assert_eq!(tooltip(discharging), "5.0W↓ 85%");
    let charging = Reading { capacity: 42, status: Status::Charging, power: 18.4 };
    assert_eq!(tooltip(charging), "18.4W↑ 42%");
}

#[test]
fn warning_and_critical_override_the_normal_ink() {
    let colors = Palette::default().colors(true);
    let reading = |capacity, status| Reading { capacity, status, power: 1.0 };
    assert_eq!(ink(reading(21, Status::Discharging), &colors), colors.battery);
    assert_eq!(ink(reading(20, Status::Discharging), &colors), colors.battery_warning);
    assert_eq!(ink(reading(11, Status::Discharging), &colors), colors.battery_warning);
    assert_eq!(ink(reading(10, Status::Discharging), &colors), colors.battery_critical);
    assert_eq!(ink(reading(5, Status::Charging), &colors), colors.battery_charging);
    assert_eq!(ink(reading(80, Status::Plugged), &colors), colors.battery_charging);
    assert_eq!(ink(reading(20, Status::Plugged), &colors), colors.battery_warning);
    assert_eq!(ink(reading(100, Status::Full), &colors), colors.battery);
}

#[test]
fn a_full_battery_is_drawn_completely() {
    assert_eq!(fraction(Reading { capacity: 98, status: Status::Full, power: 0.0 }), 1.0);
    assert_eq!(fraction(Reading { capacity: 85, status: Status::Discharging, power: 1.0 }), 0.85);
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test battery::tests::the_tooltip_shows_watts_and_capacity`
Expected: FAIL, because these functions are missing.

- [ ] **Step 3: Implement the pure helpers and the view**

- `tooltip`: `format!("{:.1}W{} {}%", reading.power, if reading.status == Status::Discharging { '↓' } else { '↑' }, reading.capacity)`.
- `ink`: `Charging` -> `battery_charging`; `Full` -> `battery`; capacity `<= CRITICAL_AT` -> `battery_critical`; `<= WARNING_AT` -> `battery_warning`; `Plugged` -> `battery_charging`; otherwise `battery`.
- `fraction`: `1.0` for `Full`, else `capacity / 100.0` clamped to `0.0..=1.0`.
- `view`: constants `BODY_W = 22.0`, `BODY_H = 12.0`, `BODY_RADIUS = 3.25`, `BORDER = 1.25`, `GAP = 1.75`, `NUB_W = 2.0`, `NUB_H = 5.0`, `BOLT_W = 8.0`, `BOLT_H = 9.5`, `HIT_H = 26.0`, `SPRING = Spring::new(0.35, 0.0)`.
  - Compute `inner_w = BODY_W - 2.0 * (BORDER + GAP)`, `inner_h = BODY_H - 2.0 * (BORDER + GAP)`.
  - Fill: `el().w(inner_w * fraction(reading)).h_full().radius(1.25).fill(ink).motion(motion)`.
  - Interior: `row().absolute(BORDER + GAP, BORDER + GAP).size(inner_w, inner_h).clip_rounded(1.25).child(fill)`.
  - Body: `el().size(BODY_W, BODY_H).radius(BODY_RADIUS).border(BORDER, ink).motion(motion).child(interior)`.
  - Bolt: `canvas(Shape::new().fill(BOLT_POINTS, colors.battery_bolt))` where the six points map `[x, y]` in 0..1 to `[x * BOLT_W, y * BOLT_H]`. Use `[[0.55, 0.0], [0.12, 0.58], [0.43, 0.58], [0.30, 1.0], [0.88, 0.38], [0.58, 0.38]]`. Add it absolute at `((BODY_W - BOLT_W) / 2.0, (BODY_H - BOLT_H) / 2.0)` only for `Charging` and `Plugged`; for `Charging` add `.looping(LoopSpec::opacity(1.6, 0.0, 0.65, 1.0))`.
  - `motion` is `Spring::NONE` for `Full`, else `SPRING`.
  - Nub: `el().w(NUB_W).h(NUB_H).radius(1.0).fill(ink).motion(motion)`.
  - Outer: `row().key("battery").role("image").label(label(reading)).h(HIT_H).px(4.0).center().hover(t.hover).hit().help(tooltip(reading)).child(body).child(nub)`.
- `label`: `format!("Battery {}%, {:.1} W, {}", capacity, power, status_word)`.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test battery::tests`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/battery.rs
git commit -m "feat(battery): draw the battery and its tooltip"
```

---

### Task 5: Integrate the module into the right region

**Files:**
- Modify: `src/main.rs`
- Test: manual (`cargo run --release` on the laptop, plus the headless task next)

**Interfaces:**
- Consumes: `battery::{State, view, watch}`.
- Produces: the battery as the last child of `right`; a `battery: battery::State` field on `Bar`; a provider thread; the six snapshot scenes.

- [ ] **Step 1: Add the field and the initial state**

In `src/main.rs`:

- Add `mod battery;` with the other modules.
- Add `battery: battery::State` to `Bar`.
- In `init`, set `battery: battery::State::default()`.

- [ ] **Step 2: Draw the battery last in the right row**

After the date child, before the closing `;` of `let right = ...`:

```rust
if let Some(reading) = s.battery.reading {
    right = right.child(
        battery::view(reading, &colors, &t)
            .on_hover_change(|s: &mut Bar, inside, _tx| s.battery.hovered = inside),
    );
}
```

Add a comment above it: future right-block modules belong before this call, so the battery stays
flush with the right edge.

- [ ] **Step 3: Start the provider and keep tooling arguments out of client mode**

- Change the first-argument guard to skip flags:

```rust
if let Some(command) = std::env::args().nth(1).filter(|arg| !arg.starts_with('-')) {
    std::process::exit(client_mode(&command));
}
```

- After all bars are built and before `bars` is moved into `niri::watch`, start the reader unless a
  headless scene or snapshot asked for fixed state:

```rust
let fixed_state = rune::extra_args()
    .iter()
    .any(|arg| arg == "--scene" || arg == "--snap");
if !fixed_state {
    battery::watch(bars.clone());
}
```

- Add `watch` to `src/battery.rs` exactly as in Task 3. The closure reads `s.battery.reading`,
  writes `next`, and returns `repaints(old, next) || s.battery.hovered`.

- [ ] **Step 4: Add the six scenes**

At the bottom of `src/main.rs`:

```rust
fn scene_battery_85(s: &mut Bar) {
    s.battery.reading = Some(battery::Reading { capacity: 85, status: battery::Status::Discharging, power: 6.2 });
}
// … one function per scene: 15 warning, 5 critical, charging at 42, plugged at 80, full at 100.

const BATTERY_SCENES: &[(&str, fn(&mut Bar))] = &[
    ("battery-85", scene_battery_85),
    ("battery-15", scene_battery_15),
    ("battery-5", scene_battery_5),
    ("battery-charging", scene_battery_charging),
    ("battery-plugged", scene_battery_plugged),
    ("battery-full", scene_battery_full),
];
```

Pass `scenes: BATTERY_SCENES` to the `AppSpec` literal in `main`.

- [ ] **Step 5: Verify the bar builds and the scenes run**

Run: `cargo check --all-targets`
Expected: PASS.

Run: `cargo run -- --scene battery-85 --snap /tmp/battery-85.png --crop battery --scale 2 --at 0.5`
Expected: exit 0 and a PNG at `/tmp/battery-85.png`.

- [ ] **Step 6: Commit**

```bash
git add src/main.rs src/battery.rs
git commit -m "feat(battery): place the module at the right edge"
```

---

### Task 6: Snapshots and documentation

**Files:**
- Create: `snapshots/battery-85.png`, `battery-15.png`, `battery-5.png`, `battery-charging.png`, `battery-plugged.png`, `battery-full.png`
- Modify: `README.md`
- Modify: `design/2026-12-03-battery.md` only if the implementation differs from the approved note
- Test: `file snapshots/*.png`

**Interfaces:**
- Consumes: the scenes and `--snap` from Task 5.
- Produces: six committed crops and a documented regeneration command.

- [ ] **Step 1: Generate the six snapshots**

```bash
mkdir -p snapshots
cargo run -- --scene battery-85 --snap snapshots/battery-85.png --crop battery --scale 2 --at 0.5
cargo run -- --scene battery-15 --snap snapshots/battery-15.png --crop battery --scale 2 --at 0.5
cargo run -- --scene battery-5 --snap snapshots/battery-5.png --crop battery --scale 2 --at 0.5
cargo run -- --scene battery-charging --snap snapshots/battery-charging.png --crop battery --scale 2 --at 0.5
cargo run -- --scene battery-plugged --snap snapshots/battery-plugged.png --crop battery --scale 2 --at 0.5
cargo run -- --scene battery-full --snap snapshots/battery-full.png --crop battery --scale 2 --at 0.5
```

Expected: six PNGs, each a battery crop, with the fill at 85%, 15%, 5%, 42% plus a bolt, 80% plus
a static bolt, and a full body.

- [ ] **Step 2: Check the files**

Run: `file snapshots/battery-*.png`
Expected: six `PNG image data` lines, none zero bytes.

- [ ] **Step 3: Document the module in the README**

Add a short “Battery” section under the bar description: it appears only when a system battery
exists, sits at the far right, reads every `/sys/class/power_supply` battery (not a fixed name),
shows capacity and watts in its tooltip, warns at 20% and turns critical at 10%, and pulses its
bolt while charging. Add the five palette keys to the colours paragraph. Include the regeneration
command from Step 1.

- [ ] **Step 4: Run the full checks**

Run: `cargo test`
Expected: all tests pass.

Run: `cargo clippy --all-targets`
Expected: clean.

- [ ] **Step 5: Commit**

```bash
git add snapshots README.md design/2026-12-03-battery.md
git commit -m "docs(battery): add snapshots and describe the module"
```

---

## Self-Review

- **Spec coverage:** sysfs scan and `type`/`scope`, power fallback, mains status mapping, aggregation, five-second provider, `update_if` predicate, hover-only watt repaint, rightmost placement, drawn fill and bolt, warning/critical thresholds, full state, palette tokens, no-battery absence, tests and snapshots all have a task.
- **Placeholders:** every step names a file, a signature, the exact value or a command. The only intentionally open part is the body of the view, which the constants and tests pin.
- **Type consistency:** `Reading`, `Status`, `State`, `read`, `read_from`, `repaints`, `tooltip`, `ink`, `fraction`, `view`, `watch`, `WARNING_AT`, `CRITICAL_AT` are used with the same names across tasks.
- **Review focus:** each of the five failure modes has a test in Task 2, Task 3 or Task 4.
