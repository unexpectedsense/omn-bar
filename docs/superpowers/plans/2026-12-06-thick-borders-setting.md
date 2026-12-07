# Thick Borders Setting Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Turn the control card's switch into a persisted `Thick borders` setting that draws 2 pt popup borders when on and the previous 1 pt border when off.

**Architecture:** A new `settings` module owns a cloneable `Borders` handle: one `Arc<AtomicBool>` for the value plus the file path, so both popup states on every display share it. The two card views ask the handle for their border width; the switch reads and flips the same handle. The value is saved to `settings.jsonc` by `flip`.

**Tech Stack:** Rust 2024, Rune UI, `serde_json` through the existing `jsonc` helper.

**Spec:** `design/2026-12-06-thick-borders-setting.md`

## Global Constraints

- English in copy, comments and commit messages; no absolute home paths or machine names.
- Do not run `cargo fmt`.
- No new crates; the popup sizes, placements, keys and Wi-Fi inner borders stay untouched.
- Build and test with:
  `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test'`
  from the repository root.
- Work stays on the `feat/thick-borders` branch; do not push until the partner asks.

## Review Focus

- The switch must never disagree with the border: both read `borders.thick()`.
- Two displays share one handle, so flipping on one changes the other's next render.
- Tests must never write the real config file: `detached` has no path; the save test uses its own
  temporary file.
- Deleting the file gives thick borders again, and a malformed file must not stop the bar.
- The panel preview must stay `detached(true)`, so the eight panel snapshots do not change.

---

### Task 1: The settings module

**Files:**
- Create: `src/settings.rs`
- Modify: `src/main.rs` (`mod settings;`, first-run notices)

**Interfaces:**
- Produces: `settings::THICK_WIDTH`, `settings::THIN_WIDTH`,
  `settings::Borders` (`thick`, `width`, `flip`, `detached`), `settings::load()`.

- [ ] **Step 1: Write the failing tests**

Cover: a missing file yields thick and writes the documented file; a saved `false` round-trips;
comments and trailing commas parse; a malformed file yields thick with one notice;
`detached(false).width() == THIN_WIDTH`; `flip` on a detached handle touches no disk; `flip` on a
handle with a temporary path writes `"thick_borders": false`.

- [ ] **Step 2: Implement and run**

`cargo test settings`, then the full suite.

- [ ] **Step 3: Commit**

```bash
git add src/settings.rs src/main.rs design/2026-12-06-thick-borders-setting.md
git commit -m "feat(settings): persist a thick borders preference"
```

---

### Task 2: The switch drives the borders

**Files:**
- Modify: `src/control_center.rs` (state, view row, `flip_switch`, tests)
- Modify: `src/network/panel.rs` (`State::for_display`, view border, test helper)
- Modify: `src/main.rs` (state creation, preview scenes and `-off`/`-on` initialisers)
- Modify: `README.md` (setting and file)

**Interfaces:**
- Consumes: `settings::Borders`.
- Produces: `control_center::State::for_display(palette, borders)` and
  `network::panel::State::for_display(..., borders)`.

- [ ] **Step 1: Update the tests**

Rename the switch test to `the_switch_flips_the_shared_border`; add one asserting
`border_width(false) == 1.0` and `border_width(true) == 2.0` for both previews.

- [ ] **Step 2: Implement**

Both views use `.border(state.borders.width(), colors.divider)`. The control row gains
`text("Thick borders")` on the left with `.justify_between()`, the toggle on the right labelled
`Thick borders`, checked from `state.borders.thick()`. `flip_switch` calls
`state.borders.flip()`. `init` loads once and clones the handle into both states per display;
`panel_init` and `controls_preview_init` use detached handles; the `controls-off`/`controls-on`
scenes set the handle rather than a removed `switch_on` field.

- [ ] **Step 3: Run the suite**

Expected: all pass; the control card's height is unchanged.

- [ ] **Step 4: Regenerate the two control snapshots and check the eight panel ones**

```sh
for s in off on; do
  cargo run -- --window omn-bar-controls --scene "controls-$s" \
    --snap "snapshots/controls-dark-$s.png" --size 220x116 --scale 2 --theme dark --at 1.0
done
```

Expected: `off` has the 1 pt border, `on` the 2 pt one; panel snapshots are byte-identical.

- [ ] **Step 5: Relaunch and commit**

```bash
pkill -x omn-bar; sleep 0.3
env -u LD_LIBRARY_PATH setsid ./target/debug/omn-bar >/tmp/opencode/omn-bar.log 2>&1 < /dev/null &
git add src/control_center.rs src/network/panel.rs src/main.rs README.md snapshots/controls-dark-off.png snapshots/controls-dark-on.png docs/superpowers/plans/2026-12-06-thick-borders-setting.md
git commit -m "feat(bar): drive popup borders from the control card switch"
```
