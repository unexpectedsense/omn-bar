# Battery Signals Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the battery's traffic-light colours with palette tokens, draw a connected bolt over both the fill and the empty body, and blink only while discharging below a configurable threshold.

**Architecture:** A new `src/battery/config.rs` owns `battery.jsonc`: token names, ink alpha and blink rules. `battery.rs` resolves those tokens through the existing palette and decides the bolt and blink from a reading. `main.rs` loads and watches the file beside `colors.jsonc`, and the palette drops its five battery-specific keys.

**Tech Stack:** Rust 2024, Rune (`efdfd97`), `serde_json`, the existing JSONC normalizer. No new dependency, no unsafe.

**Spec:** [`design/2026-12-04-battery-signals.md`](../../../design/2026-12-04-battery-signals.md)

## Global Constraints

- Rust edition 2024, toolchain 1.99.1. Do not add dependencies and do not introduce unsafe code.
- Do not run `cargo fmt`; preserve the surrounding formatting by hand.
- Committed code, comments, docs and commit messages are English. No absolute home paths and no machine names in committed files.
- Build and test through the nix shell that sits beside this checkout: from the repository root, `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test'` (replace `cargo test` with the command named in a step). The shell may already be active; the PATH export is harmless either way.
- Battery colours come only from the palette tokens `base`, `accent`, `variant` and `heading`. Green, amber and red must not survive anywhere in the battery path.
- Configuration defaults: `ink = base`, `fill = accent`, `ink_alpha = 0.75`; blink `[{ at: 20, period: 2.0, opacity: 0.35 }, { at: 10, period: 1.0, opacity: 0.18 }]`.
- Clamps: `ink_alpha` 0.1..=1.0, period 0.3..=60 s, opacity 0.0..=1.0. The lowest matching blink threshold wins.
- The capacity fill stays proportional and solid. The bolt shows for `Charging`, `Plugged` and `Full`; only `Charging` pulses. Nothing blinks while connected.
- Reduced motion is honoured: a low discharging battery holds the matching opacity statically instead of looping.
- Existing `colors.jsonc` files that still contain the five removed battery keys must keep loading; unknown keys are ignored.

## Review Focus

- A blink threshold is inclusive and the lowest matching one wins: 21 % does not blink, 20 % uses the 2.0 s rule, 11 % still uses it, and 10 % switches to the 1.0 s rule.
- A broken or partial `battery.jsonc` never kills the bar: bad entries are skipped with one warning, values are clamped, and a parse error keeps the last good configuration.
- `ink` and `fill` that resolve to the same colour in either theme are reported even when the token names differ (`heading` falling back to `base`, or a generated `accent == base`).
- A missing `blink` key keeps the default rules while an explicit `[]` disables blinking.
- A charging battery at 5 % never blinks and still shows its pulsing bolt, while a discharging battery at 5 % blinks.

---

### Task 1: The battery configuration module

**Files:**
- Create: `src/battery/config.rs`
- Modify: `src/battery.rs` (declare `pub mod config;` beside the module docs)
- Test: the `#[cfg(test)] mod tests` inside `src/battery/config.rs`

**Interfaces:**
- Consumes: `crate::jsonc::normalize`, `crate::palette::{Palette, Colors}`, `rune::Color`, `serde_json::Value`.
- Produces:
  - `pub enum Token { Base, Accent, Variant, Heading }` (`Clone + Copy + Debug + Eq + PartialEq`) with `Token::parse(&str) -> Option<Token>` and `Token::color(self, &palette::Colors) -> Color`.
  - `pub struct Blink { pub at: u8, pub period: f32, pub opacity: f32 }`, `Clone + Copy + Debug + PartialEq`.
  - `pub struct Config { pub ink: Token, pub fill: Token, pub ink_alpha: f32, pub blink: Vec<Blink> }`, `Clone + Debug + PartialEq + Default`.
  - `pub fn path() -> Option<PathBuf>`, delegating to a private `path_from(Option<OsString>) -> Option<PathBuf>` so the override is testable without mutating the process environment.
  - `pub fn load() -> (Config, Vec<String>)`, `pub fn read() -> std::io::Result<(Config, Vec<String>)>`, `pub fn stamp(Option<&Path>) -> Option<(SystemTime, u64)>`.
  - `pub fn from_json(&str) -> Result<(Config, Vec<String>), String>`.
  - `pub fn blink_rule(capacity: u8, &Config) -> Option<Blink>`.
  - `pub fn contrast_warning(&Config, &palette::Palette) -> Option<String>`.

- [ ] **Step 1: Write the failing config tests**

Add the module declaration and append these tests (grouped, not one per assertion) to the new file:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::Palette;
    use rune::Color;

    #[test]
    fn the_defaults_are_base_accent_and_two_blink_rules() {
        let config = Config::default();
        assert_eq!(config.ink, Token::Base);
        assert_eq!(config.fill, Token::Accent);
        assert_eq!(config.ink_alpha, 0.75);
        assert_eq!(config.blink, vec![
            Blink { at: 20, period: 2.0, opacity: 0.35 },
            Blink { at: 10, period: 1.0, opacity: 0.18 },
        ]);
    }

    #[test]
    fn a_full_file_sets_every_field_and_tokens_ignore_case() {
        let (config, warnings) = from_json(r#"{
            "ink": "Heading", "fill": "variant", "ink_alpha": 0.5,
            "blink": [{ "at": 30, "period": 4.0, "opacity": 0.4 }]
        }"#).expect("valid JSONC");
        assert!(warnings.is_empty());
        assert_eq!(config.ink, Token::Heading);
        assert_eq!(config.fill, Token::Variant);
        assert_eq!(config.ink_alpha, 0.5);
        assert_eq!(config.blink, vec![Blink { at: 30, period: 4.0, opacity: 0.4 }]);
    }

    #[test]
    fn a_partial_file_keeps_its_defaults_and_empty_blink_disables_it() {
        let (config, warnings) = from_json(r#"{"fill":"variant"}"#).expect("valid JSONC");
        assert!(warnings.is_empty());
        assert_eq!(config.ink, Token::Base);
        assert_eq!(config.fill, Token::Variant);
        assert_eq!(config.blink, Config::default().blink);

        let (config, warnings) = from_json(r#"{"blink":[]}"#).expect("valid JSONC");
        assert!(warnings.is_empty());
        assert!(config.blink.is_empty());

        let (config, warnings) = from_json(r#"{"blink":"often"}"#).expect("valid JSONC");
        assert_eq!(config.blink, Config::default().blink);
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn ink_alpha_is_clamped() {
        let (config, warnings) = from_json(r#"{"ink_alpha":0.0}"#).expect("valid JSONC");
        assert_eq!(config.ink_alpha, 0.1);
        assert!(warnings.is_empty());

        let (config, warnings) = from_json(r#"{"ink_alpha":2.0}"#).expect("valid JSONC");
        assert_eq!(config.ink_alpha, 1.0);
        assert!(warnings.is_empty());
    }

    #[test]
    fn a_bad_token_or_alpha_warns_and_keeps_the_default() {
        let (config, warnings) =
            from_json(r#"{"ink":"teal","fill":3,"ink_alpha":"half"}"#).expect("valid JSONC");
        assert_eq!(config, Config::default());
        assert_eq!(warnings.len(), 3);
    }

    #[test]
    fn invalid_blink_entries_are_skipped_and_values_are_clamped() {
        let (config, warnings) = from_json(r#"{"blink":[
            {"at":101,"period":2.0},
            {"at":10},
            {"at":10,"period":-1},
            {"at":10,"period":0.1,"opacity":-1},
            {"at":20,"period":100,"opacity":2},
            {"at":30,"period":3.0,"opacity":"dim"},
            {"at":40,"period":3.0}
        ]}"#).expect("valid JSONC");
        assert_eq!(config.blink, vec![
            Blink { at: 10, period: 0.3, opacity: 0.0 },
            Blink { at: 20, period: 60.0, opacity: 1.0 },
            Blink { at: 30, period: 3.0, opacity: 0.35 },
            Blink { at: 40, period: 3.0, opacity: 0.35 },
        ]);
        assert_eq!(warnings.len(), 4);
    }

    #[test]
    fn the_lowest_matching_threshold_wins() {
        let config = Config::default();
        assert_eq!(blink_rule(21, &config), None);
        assert_eq!(blink_rule(20, &config), Some(Blink { at: 20, period: 2.0, opacity: 0.35 }));
        assert_eq!(blink_rule(11, &config), Some(Blink { at: 20, period: 2.0, opacity: 0.35 }));
        assert_eq!(blink_rule(10, &config), Some(Blink { at: 10, period: 1.0, opacity: 0.18 }));
        assert_eq!(blink_rule(0, &config), Some(Blink { at: 10, period: 1.0, opacity: 0.18 }));

        let tied = Config {
            blink: vec![
                Blink { at: 10, period: 1.0, opacity: 0.1 },
                Blink { at: 10, period: 2.0, opacity: 0.2 },
            ],
            ..Config::default()
        };
        assert_eq!(blink_rule(5, &tied), Some(Blink { at: 10, period: 1.0, opacity: 0.1 }));
    }

    #[test]
    fn each_token_resolves_to_its_palette_colour() {
        let mut palette = Palette::default();
        palette.base = Some(Color::WHITE);
        palette.accent = Some(Color::BLACK);
        palette.variant = Some(Color::WHITE.alpha(0.5));
        palette.heading = Some(Color::BLACK.alpha(0.5));
        let colors = palette.colors(true);
        assert_eq!(Token::Base.color(&colors), colors.base);
        assert_eq!(Token::Accent.color(&colors), colors.accent);
        assert_eq!(Token::Variant.color(&colors), colors.variant);
        assert_eq!(Token::Heading.color(&colors), colors.heading);
    }

    #[test]
    fn contrast_compares_resolved_colours_in_both_themes() {
        let mut palette = Palette::default();
        palette.base = Some(Color::WHITE);
        let heading = Config { ink: Token::Base, fill: Token::Heading, ..Config::default() };
        assert!(contrast_warning(&heading, &palette).is_some(), "heading falls back to base");

        let mut palette = Palette::default();
        palette.base = Some(Color::WHITE);
        palette.accent = Some(Color::WHITE);
        assert!(contrast_warning(&Config::default(), &palette).is_some());

        let mut palette = Palette::default();
        palette.base = Some(Color::WHITE);
        palette.accent = Some(Color::BLACK);
        assert!(contrast_warning(&Config::default(), &palette).is_none());
    }

    #[test]
    fn the_first_run_file_parses_cleanly() {
        let (config, warnings) = from_json(FIRST_RUN).expect("the default file is valid JSONC");
        assert!(warnings.is_empty());
        assert_eq!(config, Config::default());
    }

    #[test]
    fn the_env_override_wins_when_not_empty() {
        use std::ffi::OsString;

        assert_eq!(
            path_from(Some(OsString::from("/tmp/battery.jsonc"))),
            Some(PathBuf::from("/tmp/battery.jsonc"))
        );
        let fallback = path_from(Some(OsString::new())).expect("a config folder");
        assert!(fallback.ends_with("omynix/apps/omn-bar/battery.jsonc"), "{}", fallback.display());
    }

    #[test]
    fn the_path_sits_under_the_suite() {
        let path = path().expect("a config folder");
        assert!(path.ends_with("omynix/apps/omn-bar/battery.jsonc"), "{}", path.display());
    }

    #[test]
    fn broken_json_is_an_error() {
        let why = from_json("{").expect_err("not JSON");
        assert!(why.contains("not valid JSON"), "{why}");
    }
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test battery::config`
Expected: compile errors such as `cannot find type Config` and `cannot find function from_json`.

- [ ] **Step 3: Implement the module**

Copy the loading shape from `src/palette.rs`: `path()` passes `std::env::var_os("OMN_BAR_BATTERY")` to a private `path_from`, which uses a non-empty override and otherwise joins `apps/omn-bar/battery.jsonc` under `rune::dirs::AppDirs::new("omynix")`. `load()` writes `FIRST_RUN` on `NotFound` and otherwise falls back to `Config::default()` with one warning. `read()` and `stamp()` match `palette::read` and `palette::stamp`.

`FIRST_RUN` is the documented JSONC schema from the design's "Configuration" section, with the default values and a comment on each decision; it must parse to `Config::default()` with no warnings.

Parsing:
- `jsonc::normalize` then `serde_json::from_str`; a non-object top level is an error.
- `Token::parse` lowercases and accepts the four names.
- Unknown or non-string `ink`/`fill` push one warning and keep the field's default.
- `ink_alpha` must be a number; a non-number warns and keeps 0.75; a number clamps to 0.1..=1.0.
- A missing `blink` keeps `Config::default().blink`; a non-array warns and keeps it; `[]` is an empty list.
- A blink entry needs an integer `at` in 0..=100 and a positive number `period`; otherwise it warns and is skipped. Keep valid values, clamp period to 0.3..=60.
- `opacity` is optional; default 0.35. A non-number warns and keeps 0.35 but the entry still applies; a number clamps to 0.0..=1.0.
- `blink_rule` filters `capacity <= at` and returns the entry with the smallest `at`; on a tie the first listed entry wins.
- `contrast_warning` resolves `ink` and `fill` through `Palette::colors(false)` and `colors(true)` and returns a message naming the first theme in which the two `Color`s are equal. It never changes the configuration.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test battery::config`
Expected: all config tests pass, with no warnings from the first-run file.

- [ ] **Step 5: Commit**

```sh
git add src/battery.rs src/battery/config.rs
git commit -m "feat(battery): add the battery settings file"
```

---

### Task 2: Draw the palette signals and the blink

**Files:**
- Modify: `src/battery.rs`
- Modify: `src/main.rs` (`view`'s `battery::view` call only, temporarily with the default config)
- Test: the `#[cfg(test)] mod tests` inside `src/battery.rs`

**Interfaces:**
- Consumes: `config::{Config, Token, Blink, blink_rule}` from Task 1.
- Produces:
  - `pub fn view(reading: Reading, colors: &palette::Colors, config: &config::Config, tint: Color, reduced_motion: bool, t: &tok::Theme) -> El`.
  - `pub fn ink(&config::Config, &palette::Colors) -> Color` (token colour times `ink_alpha`).
  - `pub fn fill(&config::Config, &palette::Colors) -> Color` (token colour forced to alpha 1.0).
  - Private `BoltStyle { Hidden, Still, Pulse }` (`Clone + Copy + Debug + Eq + PartialEq`), `bolt_style(Status) -> BoltStyle`, `BlinkEffect { None, Static(f32), Loop { period: f32, low: f32 } }` (`Clone + Copy + Debug + PartialEq`), `blink_effect(Reading, &Config, bool) -> BlinkEffect`, and `repaints_or_hovered(Option<Reading>, Option<Reading>, bool) -> bool`.

- [ ] **Step 1: Write the failing tests**

Remove `warning_and_critical_override_the_normal_ink`, then add:

```rust
#[test]
fn ink_uses_the_configured_token_and_alpha_and_the_fill_is_solid() {
    let mut palette = palette::Palette::default();
    palette.base = Some(Color::WHITE.alpha(0.5));
    palette.accent = Some(Color::BLACK.alpha(0.25));
    let colors = palette.colors(true);
    let config = config::Config {
        ink: config::Token::Base,
        fill: config::Token::Accent,
        ink_alpha: 0.4,
        ..config::Config::default()
    };
    assert!((ink(&config, &colors).a - 0.2).abs() < 1e-6);
    assert_eq!(fill(&config, &colors).a, 1.0);
}

#[test]
fn the_bolt_shows_for_every_connected_status() {
    assert_eq!(bolt_style(Status::Discharging), BoltStyle::Hidden);
    assert_eq!(bolt_style(Status::Charging), BoltStyle::Pulse);
    assert_eq!(bolt_style(Status::Plugged), BoltStyle::Still);
    assert_eq!(bolt_style(Status::Full), BoltStyle::Still);
}

#[test]
fn only_a_discharging_battery_blinks_and_reduced_motion_holds_the_dim() {
    let config = config::Config::default();
    let at = |capacity, status| Reading { capacity, status, power: 1.0 };
    assert_eq!(blink_effect(at(21, Status::Discharging), &config, false), BlinkEffect::None);
    assert_eq!(
        blink_effect(at(20, Status::Discharging), &config, false),
        BlinkEffect::Loop { period: 2.0, low: 0.35 }
    );
    assert_eq!(
        blink_effect(at(10, Status::Discharging), &config, false),
        BlinkEffect::Loop { period: 1.0, low: 0.18 }
    );
    assert_eq!(blink_effect(at(5, Status::Charging), &config, false), BlinkEffect::None);
    assert_eq!(blink_effect(at(5, Status::Full), &config, false), BlinkEffect::None);
    assert_eq!(
        blink_effect(at(10, Status::Discharging), &config, true),
        BlinkEffect::Static(0.18)
    );
}

#[test]
fn a_watt_change_refreshes_an_open_tooltip_only() {
    let first = Reading { capacity: 50, status: Status::Discharging, power: 4.0 };
    let second = Reading { power: 7.5, ..first };
    assert!(!repaints_or_hovered(Some(first), Some(second), false));
    assert!(repaints_or_hovered(Some(first), Some(second), true));
    assert!(!repaints_or_hovered(None, None, true));
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test battery::`
Expected: compile errors for the missing `ink`/`fill` signatures, `BoltStyle`, `BlinkEffect` and `repaints_or_hovered`.

- [ ] **Step 3: Implement the signals**

Delete `WARNING_AT`, `CRITICAL_AT` and the old `ink(reading, colors)` function. Replace the drawing code as follows:

- `ink(config, colors)` reads `config.ink.color(colors)` and returns it with `.alpha((color.a * config.ink_alpha).clamp(0.0, 1.0))`.
- `fill(config, colors)` reads `config.fill.color(colors)` and returns `.alpha(1.0)`.
- The body border, the terminal and the bolt stroke use `ink`; the proportional interior uses `fill`. Keep the fill width proportional and keep `Spring::NONE` for `Full`.
- `bolt_style` maps `Charging -> Pulse`, `Plugged | Full -> Still`, `Discharging -> Hidden`.
- Build the closed bolt once as `Vec<[f32; 2]>` from `BOLT`; fill it with the `tint` argument and stroke it with `ink`, `closed = true`, width `0.7`, `LineCap::Round`. Add `const BOLT_STROKE: f32 = 0.7;` and import `LineCap` from `rune`.
- Only `BoltStyle::Pulse` keeps the existing `LoopSpec::opacity(1.6, 0.0, 0.65, 1.0)`.
- `blink_effect` returns `None` unless `reading.status == Status::Discharging`; otherwise it uses `config::blink_rule(reading.capacity, config)` and returns `Static(rule.opacity)` under reduced motion or `Loop { period: rule.period, low: rule.opacity }` otherwise.
- On the module row, apply `BlinkEffect::Static(o)` with `.opacity(o)` and `BlinkEffect::Loop { period, low }` with `.looping(LoopSpec::opacity(period as f64, 0.0, low, 1.0))`.
- In `watch`, replace `repaints(old, next) || s.battery.hovered` with `repaints_or_hovered(old, next, s.battery.hovered)`.
- Update the `view` doc comment (and any wording nearby) so the bolt means "connected", not only charging.
- Update `view`'s `main.rs` call for now: `battery::view(reading, &colors, &battery::config::Config::default(), tint, cx.is_reduced_motion(), &t)`. Task 4 passes the loaded configuration instead.

- [ ] **Step 4: Run the tests and clippy**

Run: `cargo test`
Expected: all tests pass.
Run: `cargo clippy --all-targets`
Expected: no warnings or errors.

- [ ] **Step 5: Commit**

```sh
git add src/battery.rs src/main.rs
git commit -m "feat(battery): draw palette signals and a low-charge blink"
```

---

### Task 3: Remove the battery keys from the palette

**Files:**
- Modify: `src/palette.rs`
- Test: the `#[cfg(test)] mod tests` inside `src/palette.rs`

**Interfaces:**
- Consumes: nothing new.
- Produces: `Palette` and `Colors` without `battery`, `battery_warning`, `battery_critical`, `battery_charging` or `battery_bolt`. Old files still parse because unknown keys are ignored.

- [ ] **Step 1: Update the palette tests**

- Remove the five battery keys and their assertions from `every_key_is_read`.
- Delete `the_battery_colours_are_read_and_defaulted`.
- Remove the five battery assertions at the end of `the_first_run_file_parses_cleanly`.
- Add:

```rust
#[test]
fn an_old_file_with_battery_keys_still_loads() {
    let (palette, warnings) = from_json(
        r##"{"base":"#e6edf3","battery_charging":"#26a65b","battery_bolt":"#eff0f2"}"##,
    )
    .expect("valid JSON");
    assert!(warnings.is_empty());
    assert_eq!(palette.base, rune::color::hex("#e6edf3"));
}
```

- [ ] **Step 2: Run the tests to verify the new file still parses**

Run: `cargo test palette::`
Expected: PASS. This documents the migration rule before the keys are removed.

- [ ] **Step 3: Remove the keys from the palette**

Delete the battery keys from:
- `FIRST_RUN` (the `battery`...`battery_bolt` block and its comment),
- the `BATTERY_WARNING`, `BATTERY_CRITICAL` and `BATTERY_CHARGING` constants,
- the `Palette` and `Colors` fields,
- the assignments in `Palette::colors`,
- the `read(...)` calls in `from_json`.

Leave `path`, `load`, `read`, `stamp`, `tint`, the theme fallbacks and all unrelated keys untouched. Verify `rg -n "battery" src/palette.rs` prints nothing.

- [ ] **Step 4: Run the full suite and grep**

Run: `cargo test`
Expected: all tests pass.
Run: `! rg -n "battery_(warning|critical|charging|bolt)|pub battery:" src`
Expected: exit 0 (no matches).

- [ ] **Step 5: Commit**

```sh
git add src/palette.rs
git commit -m "refactor(palette): drop the battery traffic-light keys"
```

---

### Task 4: Load and watch `battery.jsonc`

**Files:**
- Modify: `src/main.rs`
- Test: `src/main.rs` tests (the existing `starts_battery_provider` test must keep passing)

**Interfaces:**
- Consumes: `battery::config::{Config, load, read, path, stamp, contrast_warning}` from Task 1 and the new `battery::view` signature from Task 2.
- Produces: a `Bar::battery_config: battery::config::Config` field, loaded at start-up and reloaded by `watch_config`; the battery view uses that field.

- [ ] **Step 1: Add the field and pass the real config**

- Add `battery_config: battery::config::Config` to `Bar` with a doc comment.
- Initialise it with `battery::config::Config::default()` in both `init` and the per-display `Bar` literal.
- In `view`, replace the temporary default with `&s.battery_config`.

- [ ] **Step 2: Load it at start-up and print its warnings once**

After `palette::load()`, call `battery::config::load()`. Merge the config warnings and `battery::config::contrast_warning(&battery_config, &palette)` into the existing warning loop so every warning is printed once with the `omn-bar: ` prefix. Capture `battery_config` in the `run_windows_with` closure and clone it for each display.

- [ ] **Step 3: Watch and reload the file**

In `watch_config`:
- read `battery::config::path()` and include it in the early-return check;
- capture a `last_battery` stamp and compare it on the existing 2 s loop;
- call a new `reload_battery_config(&bars)` when it changes.

`reload_battery_config` mirrors `reload_colours`: on success print its warnings, re-run `contrast_warning` against the current palette (read `palette::read()`; on error use `Palette::default()`), then clone the new `Config` into every bar. On `NotFound`, set every bar back to `Config::default()` without recreating the file. On any other error, print one warning and keep the last good configuration.

Also re-run `contrast_warning` in `reload_colours` after a successful palette read, using `battery::config::read()` when it succeeds, so a new palette that collapses `ink` and `fill` is reported.

- [ ] **Step 4: Verify the build, tests and clippy**

Run: `cargo test`
Expected: all tests pass, including `a_scene_keeps_its_own_battery_state`.
Run: `cargo clippy --all-targets`
Expected: no warnings or errors.

- [ ] **Step 5: Commit**

```sh
git add src/main.rs
git commit -m "feat(battery): load and watch battery.jsonc"
```

---

### Task 5: Document the signals and refresh the snapshots

**Files:**
- Modify: `README.md`
- Modify: `design/2026-12-04-battery-signals.md` (`Status: proposed` -> `Status: approved`)
- Modify: `snapshots/battery-*.png`

**Interfaces:**
- Consumes: the shipped behaviour from Tasks 1-4.
- Produces: user-facing documentation of the new signal language and six regenerated snapshots.

- [ ] **Step 1: Rewrite the README battery section**

Replace the traffic-light sentences with:
- outline/terminal/bolt stroke come from the `ink` token at `ink_alpha`; the fill comes from the `fill` token and stays solid;
- the bolt is a dark knockout with a thin ink stroke and shows whenever connected: pulsing while charging, still for plugged and full;
- a low discharging battery blinks between the matching rule's opacity and 1.0; reduced motion holds that opacity instead; the lowest matching threshold wins;
- `battery.jsonc` lives beside `colors.jsonc` (`$OMN_BAR_BATTERY` overrides the path), documents its tokens, alpha and blink rules, and is reloaded while running;
- the tooltip arrow points up while connected and down while discharging;
- old `colors.jsonc` files with the five battery keys keep loading, and those keys are now ignored.

In the colours section, delete the sentence about the five battery keys and point to `battery.jsonc`.

Update the snapshot loop to use `--at 0.5` for `85`, `charging`, `plugged` and `full`, and `--at 2.0` for `15` and `5` so the fill is settled and the blink is at its dim point:

```sh
for s in 85 charging plugged full; do
  cargo run -- --scene "battery-$s" --snap "snapshots/battery-$s.png" \
    --crop battery --scale 2 --at 0.5
done
for s in 15 5; do
  cargo run -- --scene "battery-$s" --snap "snapshots/battery-$s.png" \
    --crop battery --scale 2 --at 2.0
done
```

If a low snapshot lands on the bright half of the loop, adjust only that scene's `--at` to the nearest dim phase and keep the README in sync.

- [ ] **Step 2: Regenerate and inspect the snapshots**

Run the two loops above from the repository root.
Expected: `git status` lists the six PNGs as modified and no extra snapshot.
Run: `file snapshots/battery-*.png`
Expected: six valid PNGs at scale 2 (the battery module, no full bar).

- [ ] **Step 3: Mark the design approved**

Change the status line in `design/2026-12-04-battery-signals.md` to `Status: approved`.

- [ ] **Step 4: Run the full verification**

Run: `cargo test`
Expected: all tests pass.
Run: `cargo clippy --all-targets`
Expected: no warnings or errors.
Run: `git diff --check`
Expected: no whitespace errors.
Run: `git status --short`
Expected: only `README.md`, the design note and the six snapshots (plus the plan file if it is being kept).

- [ ] **Step 5: Commit**

```sh
git add README.md design/2026-12-04-battery-signals.md snapshots/battery-*.png
git commit -m "docs(battery): document the signal language and refresh snapshots"
```
