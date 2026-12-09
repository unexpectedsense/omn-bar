# Splitting `wheel.rs` into state, drawing and colours

Date: 2026-12-09
Status: proposed

## Problem

`src/wheel.rs` is 1,439 lines and holds the meter's state machine, the palette it paints with,
the row geometry and the drawing, each reachable only by scrolling past the others:

| Range | Content | Lines |
|---|---|---:|
| 1–26 | Module docs and imports | 26 |
| 27–96 | Geometry, label styles and timing constants | 70 |
| 100–219 | `Direction`, `Belt`, `belt`, `spin_duration_ms` | 120 |
| 221–276 | `WheelColors`, `wheel_colors`, `ink` | 56 |
| 277–330 | `WheelMeter` (the hand-off to the view) and its preview constructors | 54 |
| 331–515 | `Wheel`: target, queue, hold, `step`, `wait` | 185 |
| 516–575 | `Deck`: the CPU/RAM pair | 60 |
| 576–643 | `RowLayout`, `row_layout`, `row_opacity`, `drawn_rows` | 68 |
| 644–783 | `level_color`, `block`, `labelled`, `view`, `digit_style` | 140 |
| 784–1439 | 35 tests: belts, geometry, colours, motion, pictures | 656 |

The state machine is pure and testable on its own, yet a colour change and an easing change sit
in the same diff. The long test tail also hides which tests belong to which half.

## Intent and why

Give each responsibility its own file under `src/wheel/`, as `bar/` and `runtime/` now do. The
seam already exists: `WheelMeter` is the snapshot `Wheel::meter` hands to `view`, and the previews
build it directly (`WheelMeter::rest`, `WheelMeter::spin`). The split should make the belt and
queue readable without the drawing, and the drawing readable without the queue.

## Goals

- `state.rs` holds the pure machine: belt construction, spin duration, `WheelMeter`, `Wheel`,
  `Deck`, and the timing constants they use.
- `view.rs` holds the drawing: row geometry, level colour, `block`, `labelled`, `view` and the
  row type style.
- `colors.rs` holds the palette: `WheelColors`, `wheel_colors`, `ink` and the level thresholds.
- `tests.rs` keeps the 33 tests that exercise state, geometry and pictures, in the order
  they have today; the two palette tests move to `colors.rs` with the code they check.
- `mod.rs` keeps the module documentation, the shared dimension table and the re-exports that
  keep every `crate::wheel::…` path working.
- No file is near 700 lines except the test file, which only tests.

## Non-goals

- No behavior, timing, drawing, accessibility or configuration change.
- No new public surface: `mod wheel;` stays private in `main.rs`, so the items stay crate-only.
- No change to any call site outside `src/wheel/`; `bar/` keeps writing `wheel::block`,
  `wheel::wheel_colors`, `wheel::Deck::new`, `wheel::CPU_VALUE`, `wheel::RAM_VALUE`,
  `wheel::WheelMeter`, `wheel::belt`, `wheel::spin_duration_ms`, `wheel::view`,
  `wheel::WHEEL_H`, `wheel::WHEEL_V_MARGIN`, `wheel::WHEEL_WHEEL_GAP`,
  `wheel::WHEEL_LABEL_GAP` and `wheel::WHEEL_VALUES`.
- No global `cargo fmt`.
- No split of `sound.rs`, `network/panel.rs` or the providers in this work.

## Anti-goals

- A duplicate copy of any function while both compile.
- A "re-export everything" glob that hides a moved item: the re-export list is explicit.
- Moving a test into a file that cannot reach its helpers; `tests.rs` keeps one test module and
  `use super::*`.
- A test that no longer checks what it says. The palette test's `include_str!` path changes to
  the file that now holds the palette, and it gains a check that `view.rs` names no `ink(`.

## Constraints

- Rust 2024 on the pinned 1.99.1 toolchain; runtime dependencies unchanged.
- The suite must stay at 495 tests and pass after every task; `cargo build` keeps the same five
  warnings.
- `every_colour_literal_lives_in_the_palette` reads source text with `include_str!`, so its path
  must follow the palette; `ink` becoming private to `colors` makes the compiler enforce that the
  view cannot build a colour from a literal.
- Snapshots must not change. `bar-wheels-dark.png` remains the one known-unstable capture (it
  draws the live clock), excluded as before; regenerate the rest with an English settings file so
  the user's `"language": "es"` does not localise the reference PNGs.
- The live bar is restarted and `status` printed after the final task.

## Approaches considered

**A. A `wheel/` folder with `mod.rs`, `state.rs`, `view.rs`, `tests.rs`.** The folder matches
`bar/` and `runtime/`, and the state/view seam is explicit. Colours stay in `view.rs`, so a palette
change touches the drawing file.

**B. A plus `colors.rs`.** Same seam, with the palette and its two tests in their own file; the
view imports only `WheelColors`. One more module, clearer single responsibility, and the level
thresholds sit with the palette they choose colours from. **Chosen.**

**C. Keep `src/wheel.rs` as the root and add only `src/wheel/view.rs` and `src/wheel/tests.rs`.**
Least churn, but the root keeps both the constants and the state, and the layout is asymmetric
with the rest of the crate.

## The how

### `src/wheel/mod.rs`

Module docs (the current header, unchanged in meaning), the shared dimension table —
`BAR_H`, `WHEEL_V_MARGIN`, `WHEEL_H`, `WHEEL_W`, `WHEEL_CORNER_RADIUS`, `WHEEL_STEP_ANGLE`,
`WHEEL_RADIUS`, `WHEEL_FONT_RATIO`, `WHEEL_FONT_SIZE`, `WHEEL_EDGE_W`, `WHEEL_LABEL`,
`WHEEL_LABEL_GAP`, `WHEEL_WHEEL_GAP` — the `mod` declarations, and explicit re-exports:

```rust
pub use colors::{WHEEL_CRITICAL_AT, WHEEL_WARN_AT, WheelColors, wheel_colors};
pub use state::{
    Belt, CPU_LABEL, CPU_VALUE, Deck, Direction, RAM_LABEL, RAM_VALUE, WHEEL_ANIM_MS_MAX,
    WHEEL_ANIM_MS_MIN, WHEEL_HOLD_MS, WHEEL_MAX_TRAVEL, WHEEL_PAD, WHEEL_ROW_MS,
    WHEEL_SPIN_EASING, WHEEL_VALUES, Wheel, WheelMeter, belt, spin_duration_ms,
};
pub use view::{
    RowLayout, block, level_color, row_layout, row_layout_with, row_opacity, shown_value, view,
    window_rect,
};
```

### `src/wheel/state.rs`

`Direction`, `Belt`, `rest_rows`, `belt`, `spin_duration_ms`, `WHEEL_PAD`, `WHEEL_MAX_TRAVEL`,
`WHEEL_VALUES`, `WHEEL_ROW_MS`, `WHEEL_ANIM_MS_MIN`, `WHEEL_ANIM_MS_MAX`, `WHEEL_HOLD_MS`,
`WHEEL_HOLD_S`, `WHEEL_SPIN_EASING`, the CPU/RAM labels and start values, `WheelMeter` with
`rest`/`spin`, `Wheel` and `Deck`. It reads the dimension table through `use super::*` and
`crate::usage::Reading`.

### `src/wheel/colors.rs`

`WheelColors`, `wheel_colors`, `ink`, `WHEEL_WARN_AT`, `WHEEL_CRITICAL_AT`, plus the moved
`both_themes_fill_every_token` and `every_colour_literal_lives_in_the_palette` tests. The literal
test scans `include_str!("colors.rs")` for `ink("#` inside `wheel_colors` and asserts that
`include_str!("view.rs")` contains no `ink("#`.

### `src/wheel/view.rs`

`RowLayout`, `row_layout`, `row_layout_with`, `row_opacity`, `drawn_rows`, `shown_value`,
`level_color`, `window_rect`, `block`, `labelled`, `view`, `digit_style`, and the private
`WHEEL_FAMILY`, `WHEEL_WEIGHT`, `WHEEL_FEATURES` the digit style needs.

### `src/wheel/tests.rs`

The other 33 tests verbatim, one `#[cfg(test)] mod tests` with `use super::*`, and the `close`,
`picture` and `glyph_height` helpers.

Six helpers stay private to `state.rs`/`view.rs` but the tests call them — `rest_rows`,
`drawn_rows`, `digit_style`, `WHEEL_FAMILY`, `WHEEL_WEIGHT`, `WHEEL_FEATURES` — so they become
`pub(super)` and `tests.rs` imports them by path (`use super::state::rest_rows;`,
`use super::view::{digit_style, drawn_rows, WHEEL_FAMILY, WHEEL_FEATURES, WHEEL_WEIGHT};`). It
also imports `crate::usage::Reading` itself instead of inheriting `state.rs`'s private import.
`pub(super)` is visible only inside `wheel`, so the crate-visible surface does not grow and no
test body changes.

## What is left to the builder

- Exact line splits and whether `drawn_rows`/`shown_value` sit in `view.rs` or with the geometry
  helpers; the plan may move a helper within the file without changing the interface.
- Whether `Direction` and the label constants need re-exports for the previews (today only
  `CPU_LABEL`/`RAM_LABEL` are used there; the list above is the safe superset).
- Commit granularity: one commit per module, or one for the whole move, as long as each commit
  builds and passes the suite.
- Whether the palette test's `view.rs` scan is worth keeping once `ink` is private; keep it unless
  it turns out to be brittle.

## Verification

- `cargo build`: the same five warnings.
- `cargo test`: 495 passed, including the moved tests.
- `wc -l src/wheel/*.rs`: no file near 700 lines except `tests.rs`.
- Every `README.md` snapshot command regenerated (English settings file): `git status --short
  snapshots/` shows only the known `bar-wheels-dark.png`, which is restored.
- Live bar restarted; `status` prints `shown`.
