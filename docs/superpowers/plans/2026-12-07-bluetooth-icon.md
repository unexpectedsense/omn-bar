# Bluetooth Icon Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development
> (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps
> use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Draw the Bluetooth glyph with Rune's vector `canvas` in a new `bluetooth` module,
place it immediately before the Wi-Fi fan, and verify the rendered bar headlessly.

**Architecture:** Geometry is authored on a 24×24 grid like `volume.rs`. The scale is
measured from the real ink box (stroke caps and joins included) so the ink's height is
exactly 13.4 pt; the slot takes the ink's measured width. The component is decorative —
no press handler — and the temporary `bluetooth` text button stays untouched.

**Tech Stack:** Rust, Rune (`Shape`, `canvas`, `LineCap`), existing `palette::Colors`.

**Spec:** Approved design in the conversation (bluetooth-dev, 2026-12-07): measured ink
height 13.4 pt, `colors.base` ink, 1.4 pt stroke weight, inserted just before the Wi-Fi
fan; click does nothing for now; the temporary text button remains.

## Global Constraints

- No SVG files or external images; vector primitives only.
- Ink height exactly 13.4 pt; stroke weight 1.4 pt; ink `colors.base`.
- Placed immediately before the Wi-Fi fan in the right row (after the volume icon).
- No press handler on the new button; the temporary text button is unchanged.
- All work on branch `bluetooth-dev`; no commit without explicit approval.

## Review Focus

- **Scale off by the join:** the ink height must include round joins/caps, or the glyph
  renders a hair under 13.4 pt. Pinned by the `ink_bbox` test in Task 1.
- **Slot narrower than ink:** a slot smaller than the measured ink clips the glyph.
  Pinned by the slot-width test in Task 1.
- **Off-centre ink:** mis-centring the measured box inside the slot misaligns the glyph
  against the fan and the volume icon. Pinned by the centred-bbox test in Task 1.
- **Duplicate launcher:** the temporary text button must keep launching bluetuith; the
  new icon must not acquire the same handler. Pinned by the unchanged
  `the_temporary_bluetooth_button_launches_bluetuith_in_a_float` test still passing.
- **Wrong neighbour:** inserting before the battery or the volume icon instead of the
  Wi-Fi fan breaks the requested order. Pinned by the render's accessibility order in
  Task 2.

---

### Task 1: Bluetooth glyph module (`bluetooth.rs`)

**Files:**
- Create: `src/bluetooth.rs`
- Modify: `src/main.rs:97-115` (register `mod bluetooth;` in the module list)

**Interfaces:**
- Consumes: `rune::{canvas, Shape, LineCap, el}`, `crate::palette::Colors`,
  `crate::volume::SLOT_H` (13.4 pt, the shared ink height).
- Produces: `pub const SLOT_H: f32` (13.4), `pub const SLOT_W: f32` (measured ink
  width + a hair), `pub fn view(colors: &palette::Colors) -> El` (decorative, no
  handlers).

- [ ] **Step 1: Write the failing geometry tests**

In the new module's `#[cfg(test)] mod tests`, mirroring `volume.rs`'s tests:

- `the_ink_height_is_134`: `ink_bbox()[3] - ink_bbox()[1] == 13.4` (within 1e-4) and
  `SLOT_H == 13.4`.
- `the_slot_holds_the_measured_ink`: `SLOT_W - SLOT_PAD == ink_bbox()[2] - ink_bbox()[0]`
  (within 1e-3) and `SLOT_W > 0.0`.
- `the_ink_is_centred_in_the_slot`: the centred bbox's centre equals
  `(SLOT_W / 2.0, SLOT_H / 2.0)` (within 1e-6).
- `the_ink_is_within_the_slot`: centred bbox inside `[0, SLOT_W] × [0, SLOT_H]` with
  1e-5 float slop.

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test bluetooth::tests`
Expected: compile error (module and constants do not exist yet).

- [ ] **Step 3: Implement the glyph**

Author the path on the 24-grid in this exact order, as one open polyline:

```
(6.0, 20.0) → (17.8, 13.6) → (12.0, 4.0) → (12.0, 20.0) → (17.8, 10.4) → (6.0, 4.0)
```

- Stroke weight 2 grid units at scale (so the measured ink lands on 1.4 pt), round caps
  and round joins, ink `colors.base`, no fill.
- `SCALE = SLOT_H / measured_ink_height`, where the measured ink height includes the
  stroke's round joins at the top and bottom vertices — compute it from
  `ink_bbox()` the same way `volume.rs` does, never from the bare path height.
- `SLOT_W` takes the measured ink width at that scale plus a hair (`SLOT_PAD = 0.01`)
  so float rounding never clips an edge.
- `view()` centres the measured ink box inside the `SLOT_W × SLOT_H` slot (same
  offset helper shape as `volume::ink_offset`).

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test bluetooth::tests`
Expected: PASS (4 tests).

- [ ] **Step 5: Run the full suite**

Run: `cargo test`
Expected: PASS, including the unchanged temporary-button test.

### Task 2: Slot the glyph before the Wi-Fi fan + headless render

**Files:**
- Modify: `src/main.rs` — in `view`, insert
  `.child(bluetooth::view(&colors))` immediately before the `network::view(...)` child
  in the right row (after the volume icon child, before the battery match).

**Interfaces:**
- Consumes: `bluetooth::view(&colors)` from Task 1.
- Produces: the bar's right row order: … volume icon → bluetooth icon → Wi-Fi fan →
  battery. No handler on the bluetooth child; `.role("image")` + `.label("Bluetooth")`
  so the slot is announced, matching how the network module labels its drawing.

- [ ] **Step 1: Add a render-order test**

A headless test in `main.rs`'s `mod tests` (the same `Runtime::new` +
`accessibility_json` pattern `sound.rs` uses): render `view` with a default `Bar`,
collect the accessibility names in order, and assert `"Bluetooth"` appears immediately
before the Wi-Fi fan's label.

- [ ] **Step 2: Run it to verify it fails**

Run: `cargo test bluetooth`
Expected: FAIL — no "Bluetooth" node exists yet.

- [ ] **Step 3: Insert the child and the module registration**

- Add `mod bluetooth;` to `main.rs`'s module list.
- In `view`, add the bluetooth child directly before `network::view(...)`.
- Leave `bluetooth_button` (the temporary text button) and its handler untouched.

- [ ] **Step 4: Run the tests and render a snapshot**

Run: `cargo test`
Expected: PASS (full suite).

Render the bar headlessly (`--scene` path the binary already exposes, or
`Runtime::frame` + PNG output) and save the PNG under `snapshots/`; verify from the
image's pixel bounds that the glyph's ink is centred in its slot, 13.4 pt tall, and
sitting immediately left of the Wi-Fi fan.

- [ ] **Step 5: Report; no commit**

Report the geometry constants (scale, slot width, ink bbox), test counts, and the
snapshot path. No commit without explicit approval.
