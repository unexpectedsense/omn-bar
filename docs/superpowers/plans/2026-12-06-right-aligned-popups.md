# Right-aligned Popups Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Place the Wi-Fi panel and the Control Center card flush against their display's right edge, six points in, instead of hanging from their bar icon.

**Architecture:** Both overlays already compute a `placement` rect from the trigger's x and width. The change ignores the trigger's horizontal fields and always uses `display_width - PANEL_W - PANEL_GAP` as the x, keeping the trigger for the vertical anchor and the outside hole. The now-unused fan inset constant is removed.

**Tech Stack:** Rust 2024, Rune UI, existing `palette` and overlay modules.

**Spec:** `design/2026-12-06-right-aligned-popups.md`

## Global Constraints

- English in copy, comments and commit messages; no absolute home paths or machine names.
- Do not run `cargo fmt`.
- No new crates, dependencies or system changes; the overlay lifecycle, outside hole and key policy stay untouched.
- Build and test with:
  `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test'`
  from the repository root.
- Work stays local; do not push to `origin/main` until the partner asks.

## Review Focus

- A display narrower than the card must not produce a negative x: the card starts at 6 pt and may overflow right, as before (`placements` tests below).
- Vertical placement must not move: `y` stays `trigger[1] + trigger[3] + PANEL_GAP` (39 in the tests).
- Both cards must share the same right edge after the change: one test per module pins its own arithmetic.
- Removing `ICON_RIGHT_INSET` must leave no other user: the build proves it.
- The outside hole and trigger still use the untouched fields: no lifecycle test changes expected.

---

### Task 1: Right-align both placements

**Files:**
- Modify: `src/control_center.rs` (`placement`, its doc comment, and its tests around `src/control_center.rs:99` and `:230`)
- Modify: `src/network/panel.rs` (`placement`, its doc comment, and its test `placement_aligns_the_card_right_with_the_fan_and_clamps_to_the_display` around `:1924`)
- Modify: `src/network.rs:34` (remove `ICON_RIGHT_INSET`)

**Interfaces:**
- Consumes: nothing new; both modules keep `pub fn placement(trigger: [f32; 4], display_width: f32) -> OverlayPlacement`.
- Produces: the same signature with `x = (display_width - PANEL_W - PANEL_GAP).max(PANEL_GAP)`; `network::ICON_RIGHT_INSET` is gone.

- [ ] **Step 1: Rewrite the placement tests to the new right edge**

In `src/control_center.rs`, replace `the_card_hangs_below_the_trigger_and_aligns_its_right_edge` and `the_card_clamps_inside_the_display` with:

```rust
#[test]
fn the_card_sits_six_points_inside_the_right_edge() {
    let placed = placement([900.0, 0.0, 30.0, 33.0], 1280.0);
    assert_eq!(
        placed,
        OverlayPlacement::Rect {
            x: 1054.0,
            y: 39.0,
            width: PANEL_W,
            height: MIN_H
        }
    );
}

#[test]
fn a_narrow_display_keeps_the_card_six_points_in() {
    let placed = placement([0.0, 0.0, 10.0, 33.0], 200.0);
    assert_eq!(
        placed,
        OverlayPlacement::Rect {
            x: 6.0,
            y: 39.0,
            width: PANEL_W,
            height: MIN_H
        }
    );
}
```

In `src/network/panel.rs`, replace `placement_aligns_the_card_right_with_the_fan_and_clamps_to_the_display` with:

```rust
#[test]
fn placement_sits_six_points_inside_the_right_edge() {
    let trigger = [900.0, 0.0, 24.0, 33.0];
    assert_eq!(
        placement(trigger, 1280.0),
        OverlayPlacement::Rect {
            x: 1004.0,
            y: 39.0,
            width: PANEL_W,
            height: MIN_H
        }
    );
    assert_eq!(
        placement([10.0, 0.0, 20.0, 33.0], 200.0),
        OverlayPlacement::Rect {
            x: 6.0,
            y: 39.0,
            width: PANEL_W,
            height: MIN_H
        }
    );
}
```

- [ ] **Step 2: Run the tests to watch them fail**

Run: `cargo test placement`
Expected: the three new tests fail with the old icon-aligned x (`710.0`, `8.0` and the fan-aligned value).

- [ ] **Step 3: Implement the right edge in both modules**

In `src/control_center.rs`, replace the body of `placement` with:

```rust
let x = (display_width - PANEL_W - PANEL_GAP).max(PANEL_GAP);
let y = trigger[1] + trigger[3] + PANEL_GAP;
```

In `src/network/panel.rs`, do the same with its own `PANEL_W` and `PANEL_GAP`. Update both doc comments to say the card sits against the display's right edge, six points in.

In `src/network.rs`, delete the `ICON_RIGHT_INSET` constant and its doc comment.

- [ ] **Step 4: Run the tests to watch them pass**

Run: `cargo test placement`
Expected: the three new placement tests pass.

- [ ] **Step 5: Run the full suite**

Run: `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test'`
Expected: `test result: ok. 229 passed; 0 failed` (227 before, two net new tests).

- [ ] **Step 6: Relaunch the bar and see both cards against the right edge**

```bash
pkill -x omn-bar; sleep 0.3
env -u LD_LIBRARY_PATH setsid ./target/debug/omn-bar >/tmp/opencode/omn-bar.log 2>&1 < /dev/null &
```

Click the Wi-Fi indicator and the control icon: both cards share the display's right edge, six points in, and still hang six points below the bar.

- [ ] **Step 7: Commit**

```bash
git add src/control_center.rs src/network/panel.rs src/network.rs design/2026-12-06-right-aligned-popups.md docs/superpowers/plans/2026-12-06-right-aligned-popups.md
git commit -m "feat(bar): right-align both bar popups"
```
