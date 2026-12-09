# Splitting `wheel.rs` Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Move the CPU/RAM wheel's palette, state machine, drawing and tests into `src/wheel/` without changing any behavior, path or pixel.

**Architecture:** `src/wheel.rs` becomes `src/wheel/mod.rs` holding the module docs, the shared dimension table and explicit re-exports; `colors.rs`, `state.rs`, `view.rs` and `tests.rs` take the rest. Every `crate::wheel::…` path outside the folder keeps resolving because `mod.rs` re-exports each moved item.

**Tech Stack:** Rust 2024 on the pinned 1.99.1 toolchain; `rune` for the UI, `cargo test` for the suite.

**Spec:** `design/2026-12-09-wheel-split-design.md`

## Global Constraints

- Rust 2024, `rust-toolchain.toml` pins 1.99.1. Runtime dependencies stay `rune`, `serde_json` and `zbus`; add none.
- No behavior, timing, drawing, accessibility or configuration change. This is a move.
- `cargo test` must report **495 passed** after every task; `cargo build` must keep the same **five** warnings (`grep -c '^warning:'` prints 6 because of rustc's summary line).
- No global `cargo fmt`. Keep the surrounding style in every touched file.
- Code and repo docs in English. Commits use Conventional Commits scoped to the area.
- Never stage `AGENTS.md` (untracked local guidance). Do not commit unrelated work.
- Never run state-changing system commands (`pactl`, `wpctl`, `nmcli` writes) against the real system in tests.
- `snapshots/bar-wheels-dark.png` is not reproducible (it draws the live clock/greeting). It is the only permitted snapshot diff and is restored after the check.
- The live bar runs from `./target/debug/omn-bar`; a packaged copy may differ and would stack.

## Review Focus

The spec is a move, so the risk is that a path, value or pixel quietly changes while the compiler still passes. These are the behaviors a user would notice, and the test that pins each (added to, or kept by, the task that owns the code):

1. **Values at the ring's ends (`0`/`100`).** A wheel at either end must draw the wrapped neighbours, never a blank or duplicated row: `the_extremes_wrap_to_the_other_end_of_the_ring`, `the_ring_wraps_in_the_temporary_belts_too` (Task 2).
2. **Both themes.** Every wheel token must keep its exact colour in dark and light: `both_themes_fill_every_token`, `the_central_colour_changes_at_the_thresholds` (Task 1).
3. **No pop at the landings.** The first and last frames of any spin must equal the resting strip they come from and land on: `the_first_and_last_frames_are_the_resting_strips_without_a_pop` (Task 4).
4. **No overlapping digits mid-spin.** Visible rows must never overlap at any sampled position: `no_two_visible_rows_overlap_at_any_point_of_a_belt` (Task 4).
5. **A reading that arrives during a spin.** The last one wins and the hold keeps the landing legible: `only_the_last_reading_queues_and_the_hold_keeps_the_landing_visible`, `a_queued_reading_equal_to_the_landing_does_not_animate_again` (Task 2).
6. **A future stray colour literal.** The view must not be able to build a colour without the palette: `every_colour_literal_lives_in_the_palette`, extended to scan `view.rs` once it exists (Task 3).

## File Structure

- `src/wheel/mod.rs` — module docs, shared dimension table (`BAR_H` … `WHEEL_WHEEL_GAP`), `mod` declarations, explicit re-exports. About 110 lines.
- `src/wheel/colors.rs` — `WheelColors`, `wheel_colors`, `ink`, the threshold constants, and the two palette tests. About 100 lines.
- `src/wheel/state.rs` — `Direction`, `Belt`, `rest_rows`, `belt`, `spin_duration_ms`, the timing/ring constants, the CPU/RAM defaults, `WheelMeter`, `Wheel`, `Deck`. About 460 lines.
- `src/wheel/view.rs` — `RowLayout` and row geometry, `shown_value`, `drawn_rows`, `level_color`, `window_rect`, `block`, `labelled`, `view`, `digit_style` and the private font constants. About 320 lines.
- `src/wheel/tests.rs` — the 33 non-palette tests and the `close`, `picture`, `glyph_height` helpers. About 660 lines.

Commands below run from the repository root.

---

### Task 1: Extract the palette into `colors.rs`

**Files:**
- Rename: `src/wheel.rs` → `src/wheel/mod.rs`
- Create: `src/wheel/colors.rs`
- Modify: `src/wheel/mod.rs`

**Interfaces:**
- Consumes: nothing.
- Produces: `crate::wheel::{WheelColors, wheel_colors, WHEEL_WARN_AT, WHEEL_CRITICAL_AT}`, unchanged for every call site; `colors::ink` stays private to `colors.rs`.

- [ ] **Step 1: Record the baseline**

```sh
cargo test 2>&1 | tail -2
cargo build 2>&1 | grep -c '^warning:'
git status --short
```

Expected: `test result: ok. 495 passed; …`; `6` (five warnings plus the summary line); only `?? AGENTS.md`.

- [ ] **Step 2: Move the file into the folder**

```sh
mkdir -p src/wheel && git mv src/wheel.rs src/wheel/mod.rs
```

- [ ] **Step 3: Create `src/wheel/colors.rs` with the palette**

Move these items verbatim out of `mod.rs`, keeping their doc comments and order:
`WHEEL_WARN_AT`, `WHEEL_CRITICAL_AT`, `WheelColors`, `wheel_colors`, `ink`, and the tests `both_themes_fill_every_token` and `every_colour_literal_lives_in_the_palette`.

The file starts with the same `//!` note the palette deserves — one line: `//! The wheel's semantic palette: the only place a colour literal may live.` — then `use rune::Color;`, the constants, the type, the builder and `ink`. The two tests go in one `#[cfg(test)] mod tests { use super::*; … }` at the end.

Change the literal test's source path from `"wheel.rs"` to `"colors.rs"`; its two markers, `pub fn wheel_colors` and `/// A six-digit token`, are both in the new file.

- [ ] **Step 4: Wire the module into `mod.rs`**

Add next to the module docs:

```rust
mod colors;

pub use colors::{WHEEL_CRITICAL_AT, WHEEL_WARN_AT, WheelColors, wheel_colors};
```

Remove from `mod.rs` every item moved in Step 3, and remove `Color` from its `use rune::{…}` list if nothing left there needs it.

- [ ] **Step 5: Run the suite**

```sh
cargo test 2>&1 | tail -2
cargo build 2>&1 | grep -c '^warning:'
```

Expected: `495 passed`; `6`. The two palette tests now live in `colors.rs` but the suite total does not change.

- [ ] **Step 6: Commit**

```sh
git add src/wheel/mod.rs src/wheel/colors.rs
git commit -m "refactor(wheel): move the palette into colors.rs"
```

---

### Task 2: Move the meter state machine into `state.rs`

**Files:**
- Create: `src/wheel/state.rs`
- Modify: `src/wheel/mod.rs`

**Interfaces:**
- Consumes: `crate::usage::Reading` (`{ cpu: Option<i32>, ram: Option<i32> }`), `rune::{Easing, Live}`.
- Produces (all re-exported from `mod.rs` so `crate::wheel::…` is unchanged):
  `Belt`, `CPU_LABEL`, `CPU_VALUE`, `Deck`, `Direction`, `RAM_LABEL`, `RAM_VALUE`, `WHEEL_ANIM_MS_MAX`, `WHEEL_ANIM_MS_MIN`, `WHEEL_HOLD_MS`, `WHEEL_MAX_TRAVEL`, `WHEEL_PAD`, `WHEEL_ROW_MS`, `WHEEL_SPIN_EASING`, `WHEEL_VALUES`, `Wheel`, `WheelMeter`, `belt`, `spin_duration_ms`.
  `rest_rows` is `pub(super)` — visible inside `wheel` only — for the tests. `WHEEL_HOLD_S` stays private.

- [ ] **Step 1: Record the baseline**

```sh
cargo test 2>&1 | tail -2
```

Expected: `495 passed`.

- [ ] **Step 2: Create `src/wheel/state.rs`**

Move these items verbatim out of `mod.rs`:
`Direction`, `Belt`, `rest_rows`, `belt`, `spin_duration_ms`, `WHEEL_PAD`, `WHEEL_MAX_TRAVEL`, `WHEEL_VALUES`, `WHEEL_ROW_MS`, `WHEEL_ANIM_MS_MIN`, `WHEEL_ANIM_MS_MAX`, `WHEEL_HOLD_MS`, `WHEEL_HOLD_S`, `WHEEL_SPIN_EASING`, `CPU_LABEL`, `RAM_LABEL`, `CPU_VALUE`, `RAM_VALUE`, `WheelMeter` with `rest`/`spin`, `Wheel`, `Deck`.

The file starts with `use rune::{Easing, Live};` and `use crate::usage::Reading;`. `rest_rows` changes from `fn` to `pub(super) fn`; nothing else changes. Keep `shown_value` out of this file — it moves with the drawing in Task 3.

- [ ] **Step 3: Re-export from `mod.rs`**

```rust
mod state;

pub use state::{
    Belt, CPU_LABEL, CPU_VALUE, Deck, Direction, RAM_LABEL, RAM_VALUE, WHEEL_ANIM_MS_MAX,
    WHEEL_ANIM_MS_MIN, WHEEL_HOLD_MS, WHEEL_MAX_TRAVEL, WHEEL_PAD, WHEEL_ROW_MS,
    WHEEL_SPIN_EASING, WHEEL_VALUES, Wheel, WheelMeter, belt, spin_duration_ms,
};
```

Delete the moved items from `mod.rs`. Drop only `Easing` and `Live` from its `use rune::{…}` list; the drawing is still in `mod.rs` until Task 3, so `Color`, `El`, `Family`, `TextStyle`, `el`, `row`, `text`, `FRAC_PI_2`, `PI` and `crate::SURFACE` remain in use.

- [ ] **Step 4: Point the tests at the private helper**

The test module at the end of `mod.rs` uses `rest_rows` and constructs `Reading`. Add to it:

```rust
use super::state::rest_rows;
use crate::usage::Reading;
```

Everything else the tests use arrives through `use super::*` and the re-exports.

- [ ] **Step 5: Run the suite and the build**

```sh
cargo test 2>&1 | tail -2
cargo build 2>&1 | grep -c '^warning:'
```

Expected: `495 passed`; `6`.

- [ ] **Step 6: Commit**

```sh
git add src/wheel/mod.rs src/wheel/state.rs
git commit -m "refactor(wheel): move the meter state machine into state.rs"
```

---

### Task 3: Move the drawing into `view.rs`

**Files:**
- Create: `src/wheel/view.rs`
- Modify: `src/wheel/mod.rs`
- Modify: `src/wheel/colors.rs`

**Interfaces:**
- Consumes: `WHEEL_H`, `WHEEL_W`, `WHEEL_CORNER_RADIUS`, `WHEEL_STEP_ANGLE`, `WHEEL_RADIUS`, `WHEEL_FONT_SIZE`, `WHEEL_EDGE_W`, `WHEEL_LABEL`, `WHEEL_LABEL_GAP`, `WHEEL_WHEEL_GAP`, `BAR_H` from `super`; `WheelMeter` from `state`.
- Produces (re-exported from `mod.rs`):
  `RowLayout`, `block`, `level_color`, `row_layout`, `row_layout_with`, `row_opacity`, `shown_value`, `view`, `window_rect`.
  `drawn_rows`, `digit_style`, `WHEEL_FAMILY`, `WHEEL_WEIGHT`, `WHEEL_FEATURES` are `pub(super)` for the tests; `labelled` stays private.

- [ ] **Step 1: Record the baseline**

```sh
cargo test 2>&1 | tail -2
```

Expected: `495 passed`.

- [ ] **Step 2: Create `src/wheel/view.rs`**

Move these items verbatim out of `mod.rs`: `RowLayout`, `row_layout`, `row_layout_with`, `row_opacity`, `drawn_rows`, `shown_value`, `level_color`, `window_rect`, `block`, `labelled`, `view`, `digit_style`, and the constants `WHEEL_FAMILY`, `WHEEL_WEIGHT`, `WHEEL_FEATURES`.

`drawn_rows` and `digit_style` become `pub(super) fn`; `WHEEL_FAMILY`, `WHEEL_WEIGHT` and `WHEEL_FEATURES` become `pub(super) const`. The file's imports are `std::f32::consts::{FRAC_PI_2, PI}`, `rune::{Color, El, Family, TextStyle, el, row, text}` and `use super::*;` for the dimension table plus `WheelMeter`, `WHEEL_WARN_AT`, `WHEEL_CRITICAL_AT`.

- [ ] **Step 3: Re-export from `mod.rs`**

```rust
mod view;

pub use view::{
    RowLayout, block, level_color, row_layout, row_layout_with, row_opacity, shown_value, view,
    window_rect,
};
```

Remove the moved items. `mod.rs` then keeps `use std::f32::consts::PI;`, `use rune::{Family, TextStyle};` and `use crate::SURFACE;` for `BAR_H`, `WHEEL_STEP_ANGLE` and `WHEEL_LABEL`; drop `FRAC_PI_2`, `Color`, `El`, `el`, `row` and `text` from its imports.

- [ ] **Step 4: Point the tests at the private helpers**

Add to the test module in `mod.rs`:

```rust
use super::view::{WHEEL_FAMILY, WHEEL_FEATURES, WHEEL_WEIGHT, digit_style, drawn_rows};
```

- [ ] **Step 5: Extend the palette guard**

In `colors.rs`'s `every_colour_literal_lives_in_the_palette`, after the existing loop, add:

```rust
assert!(
    !include_str!("view.rs").contains("ink(\"#"),
    "the view must ask the palette for every colour"
);
```

- [ ] **Step 6: Run the suite and the build**

```sh
cargo test 2>&1 | tail -2
cargo build 2>&1 | grep -c '^warning:'
```

Expected: `495 passed`; `6`.

- [ ] **Step 7: Commit**

```sh
git add src/wheel/mod.rs src/wheel/view.rs src/wheel/colors.rs
git commit -m "refactor(wheel): move the wheel drawing into view.rs"
```

---

### Task 4: Move the tests into `tests.rs` and close out

**Files:**
- Create: `src/wheel/tests.rs`
- Modify: `src/wheel/mod.rs`

**Interfaces:**
- Consumes: every re-export from `mod.rs`, plus `super::state::rest_rows` and `super::view::{WHEEL_FAMILY, WHEEL_FEATURES, WHEEL_WEIGHT, digit_style, drawn_rows}`.
- Produces: `mod.rs` ends with `#[cfg(test)] mod tests;`. No production surface changes.

- [ ] **Step 1: Record the baseline**

```sh
cargo test 2>&1 | tail -2
```

Expected: `495 passed`.

- [ ] **Step 2: Move the test module**

Cut the whole `#[cfg(test)] mod tests { … }` block from the end of `mod.rs` into `src/wheel/tests.rs`, keeping the body verbatim (the 33 non-palette tests, `close`, `picture`, `glyph_height`). Leave in `mod.rs`:

```rust
#[cfg(test)]
mod tests;
```

The file keeps `use rune::text::advance;` and `use super::*;`, and imports its helpers, `Reading` by path, and the two names the glob does not guarantee:

```rust
use rune::TextStyle;
use super::state::rest_rows;
use super::view::{WHEEL_FAMILY, WHEEL_FEATURES, WHEEL_WEIGHT, digit_style, drawn_rows};
use crate::SURFACE;
use crate::usage::Reading;
```

- [ ] **Step 3: Run the suite and the build**

```sh
cargo test 2>&1 | tail -2
cargo build 2>&1 | grep -c '^warning:'
```

Expected: `495 passed`; `6`.

- [ ] **Step 4: Check the file sizes**

```sh
wc -l src/wheel/*.rs
```

Expected: `mod.rs` about 110, `colors.rs` about 100, `state.rs` about 460, `view.rs` about 320, `tests.rs` about 660. No file near 700 except the tests.

- [ ] **Step 5: Regenerate the wheel snapshots**

Create an English settings file so the reference PNGs are not localised:

```sh
printf '{ "language": "auto" }\n' > /tmp/opencode/en-settings.jsonc
export OMN_BAR_SETTINGS=/tmp/opencode/en-settings.jsonc
export LANG=en_US.UTF-8
for s in dark-0 dark-7 dark-63 dark-63-5 dark-64 dark-100; do
  cargo run -- --window omn-bar-wheel --scene "wheel-$s" \
    --snap "snapshots/wheel-$s.png" --size 56x45 --scale 4 --theme dark --at 1.0
done
cargo run -- --window omn-bar-wheel --scene wheel-light-63 \
  --snap snapshots/wheel-light-63.png --size 56x45 --scale 4 --theme light --at 1.0
cargo run -- --window omn-bar --snap snapshots/bar-wheels-dark.png \
  --size 1280x33 --scale 2 --theme dark --at 1.0
```

Then:

```sh
git status --short snapshots/
git checkout -- snapshots/bar-wheels-dark.png
```

Expected: only `snapshots/bar-wheels-dark.png` was modified (the known live-clock capture); restore it. If any other PNG appears, stop: the move changed a pixel.

- [ ] **Step 6: Restart the live bar**

```sh
cargo build
pkill -x omn-bar
nohup ./target/debug/omn-bar >/tmp/opencode/omn-bar.log 2>&1 &
sleep 1
./target/debug/omn-bar status
```

Expected: `shown`.

- [ ] **Step 7: Commit**

```sh
git add src/wheel/mod.rs src/wheel/tests.rs
git commit -m "refactor(wheel): move the wheel tests into tests.rs"
```
