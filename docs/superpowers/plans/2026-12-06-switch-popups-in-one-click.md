# Switch Popups in One Click Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make a press on the other popup's icon close the open card and open the other one in the same click, with the pass-through rects kept as a list for future icons.

**Architecture:** The outside catcher's input region is the display minus a hole list. Each popup adds the sibling icon rect to its holes so the press reaches the bar, and the bar closes the open card through its public `close` before toggling the other. `outside_area` takes the pass-through list instead of one trigger.

**Tech Stack:** Rust 2024, Rune overlays, existing `network::panel` and `control_center` modules.

**Spec:** `design/2026-12-06-switch-popups-in-one-click.md`

## Global Constraints

- English in copy, comments and commit messages; no absolute home paths or machine names.
- Do not run `cargo fmt`.
- No new crates; no change to placement, styling, keys or snapshots.
- Build and test with:
  `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test'`
  from the repository root.
- Work stays local; do not push to `origin/main` until the partner asks.

## Review Focus

- The card hole must stay last: existing tests read `holes[1]` for the card when the pass-through
  list is just the trigger.
- A closed state must not change behaviour: `pass_through` defaults to empty.
- Closing the other card must go through its handle (`state.handle` is set), never `tx.close_window`.
- The sibling rect passed to Wi-Fi is `controls_rect` (24 pt) and to the control card is
  `network_rect` (26 pt); the control card keeps its bar-height trigger strip for placement.

---

### Task 1: Generalise the outside holes and pass both icons through

**Files:**
- Modify: `src/network/panel.rs` (`State`, `for_display`, `panel_hole`, `outside_area`, tests)
- Modify: `src/control_center.rs` (`State`, `for_display`, `panel_hole`, tests)
- Modify: `src/main.rs` (`Bar::toggle_panel`, `Bar::toggle_controls`, two close helpers)
- Modify: `README.md` (one sentence in the Control centre section)

**Interfaces:**
- Consumes: nothing new.
- Produces: `pub fn outside_area(origin: (f32, f32), card: [f32; 4], pass_through: &[[f32; 4]]) -> OutsideArea`
  and `pub pass_through: Vec<[f32; 4]>` on both states.

- [ ] **Step 1: Update the hole tests to the list form**

In `src/network/panel.rs`, make `outside_area_leaves_the_trigger_and_card_clickable` pass
`&[[120.0, 0.0, 20.0, 33.0]]` and assert the card hole at `holes[1]`. Add:

```rust
#[test]
fn the_hole_keeps_a_pass_through_icon_clickable() {
    let mut state = state();
    state.trigger = [900.0, 0.0, 24.0, 26.0];
    state.pass_through = vec![[1250.0, 0.0, 26.0, 24.0]];
    state.open = true;
    let holes = state.panel_hole().holes;
    assert_eq!(holes.len(), 3);
    assert_eq!(holes[0], [...]);
    assert_eq!(holes[1], [1250.0, 0.0, 26.0, 24.0]);
    assert_eq!(holes[2], [...]);
}
```

In `src/control_center.rs`, add the mirror test with its own rects.

- [ ] **Step 2: Run the tests to watch them fail**

Run: `cargo test hole`
Expected: compile error on the old `outside_area` signature and the missing `pass_through`.

- [ ] **Step 3: Implement the list and the wiring**

`outside_area` appends the card to the pass-through list; `panel_hole()` in both modules builds
`[trigger] ++ pass_through`; `for_display` initialises `pass_through: Vec::new()`.

`Bar::toggle_panel` becomes, with the control card closed first:

```rust
fn close_wifi(&mut self) {
    if let Some(panel) = &self.network_panel {
        panel.update(network::panel::close);
    }
}

fn close_controls(&mut self) {
    if let Some(panel) = &self.controls_panel {
        panel.update(control_center::close);
    }
}
```

and each toggle calls the other's close before `state.toggle(width)`, setting
`state.pass_through = vec![other_rect]`.

- [ ] **Step 4: Run the full suite**

Run: the global test command.
Expected: all tests pass, including the two new hole tests.

- [ ] **Step 5: Relaunch and verify**

```bash
pkill -x omn-bar; sleep 0.3
env -u LD_LIBRARY_PATH setsid ./target/debug/omn-bar >/tmp/opencode/omn-bar.log 2>&1 < /dev/null &
```

Both directions must switch in one click; outside presses and Escape still close.

- [ ] **Step 6: Commit**

```bash
git add src/control_center.rs src/network/panel.rs src/main.rs README.md \
  design/2026-12-06-switch-popups-in-one-click.md \
  docs/superpowers/plans/2026-12-06-switch-popups-in-one-click.md
git commit -m "feat(bar): switch between popups in one click"
```
