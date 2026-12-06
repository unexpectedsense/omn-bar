# Control centre popup

## Intent and why

The bar's control-centre button already wears the reference icon: a static off/on pair of
toggles. Pressing it should open the first piece of a settings surface. This step only proves the
surface and the switch: a title, one section heading and an interactive Toggle. Wiring the Toggle
to a real setting comes later, and so does translation.

## Goals

- A popup anchored under the control-centre icon, styled like the Wi-Fi panel (same glass, 6 pt
  radius, 2 pt divider border, 12 pt padding, Inter).
- Title `Control Center`, section heading `Look & feel`, and one interactive Toggle that flips
  locally. It performs no system action.
- All visible copy in English. The Wi-Fi panel and the provider's notices are translated in the
  same pass, with their tests and snapshots updated.
- The future language system is recorded in `TODO.md`, not built.

## Non-goals

- No behaviour behind the Toggle (theme, palette or config changes).
- No generalised panel shell; the Wi-Fi panel is not refactored.
- No translation table, locale detection or config key yet.
- No keyboard navigation beyond Escape; no focus ring inside the card.

## Anti-goals

- Two cards stacked on top of each other, or a card that opens detached from its icon.
- A popup that steals clicks from the bar while it is closed.
- Spanish copy left in the UI we built.

## Constraints

- English in copy, comments and commits; no absolute home paths or machine names.
- The Toggle's validated geometry and colours stay untouched.
- NetworkManager/DNS work stays event-driven and untouched; no new crates or binaries.
- `cargo fmt` is not run.

## Approaches

1. **A second per-display overlay** (`omn-bar-controls`) with its own module, mirroring the Wi-Fi
   panel's lifecycle. Chosen: decoupled, grows into a real control centre, and a mistake cannot
   reach the network panel. Cost: ~120 lines of lifecycle glue repeated.
2. **Extract a shared panel shell** and build both cards on it. Cleaner, but it rewrites tested
   Wi-Fi code for one small card. Rejected for now.
3. **A new view inside the Wi-Fi overlay.** Cheapest, but it couples unrelated state and routes
   through the network provider. Rejected.

## Design

Card: 220 pt wide, fit-height, `MIN_H 110`, `MAX_H 320`, 12 pt padding, 6 pt gap, 2 pt border.
Title row 28 pt tall (`13.0/900`), a divider, the `Look & feel` section label (`10.5/300`), and a
28 pt row with the Toggle pushed to the right edge, aligned with the label's 6 pt inset.

```
┌────────────────────────────┐
│ Control Center             │
│ ────────────────────────── │
│ Look & feel                │
│                   (o──)    │
└────────────────────────────┘
```

Opening: right edge under the button's right edge, clamped 8 pt inside the display; 6 pt below
the bar. Closing: the button again, a primary press outside the card and button, or Escape. The
Toggle starts off and keeps its state while the process lives.

The bar owns the button rect and the overlay handle. A second overlay is created per display, and
palette reloads reach it like they reach the Wi-Fi panel. Headless preview scenes render both
Toggle states for snapshots.

## Copy pass

The Wi-Fi panel's strings are translated 1:1 and the three tests that pin them are updated
(the connection error, `Connected`, `Sign-in required`). Demo data (`AGUIBAL-5.8Ghz`) and the
user's SSIDs stay as they are. The eight committed panel snapshots are regenerated.

## What is left to the builder

Exact lifecycle glue, test names and snapshot commands are in the plan. The Toggle works; making
it change the theme or palette is a separate feature.
