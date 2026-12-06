# Switching popups in one click

## Intent and why

With the Wi-Fi panel open, a press on the control icon is eaten by the panel's outside catcher:
it closes the panel, and the press never reaches the bar, so the control card needs a second
click. The partner wants one click to close the open card and open the other one.

The catcher's input region is the display minus its holes, and its `on_press` callback only
carries the button, never the pointer position. So the switch cannot be decided inside the
callback. The sibling icon must be a hole instead, which lets the press reach the bar; the bar
already owns both overlay handles and both icon rects, so it can close one card and open the
other in the same press.

## Goals

- One press on the other popup's icon closes the open card and opens the other, in both
  directions.
- The hole set is a list, so a future icon can join with a rect and no new mechanism.
- Outside presses, Escape, the owning icon and both cards' behaviour stay exactly as they are.

## Non-goals

- Other bar modules (battery, clock) keep dismissing the card, not switching.
- No visual change, no new overlay, no snapshot regeneration.

## Anti-goals

- Two cards open at once.
- Any outside press opening a card, regardless of where it landed.

## Approaches

1. **Sibling icon as an extra pass-through hole.** Chosen: the compositor performs the routing,
   the bar decides the switch, and the mechanism generalises to a list of rects.
2. **Decide in the outside callback.** Rejected: the callback has no coordinates, so it would
   have to open the other card on every outside press.
3. **One overlay that swaps content.** Rejected earlier: it merges two independent lifecycles
   and states for one interaction.

## Design

`network::panel::outside_area` becomes
`outside_area(origin: (f32, f32), card: [f32; 4], pass_through: &[[f32; 4]])`, appending the card
hole last so `holes[1]` keeps its meaning for the existing tests. Both `State` types gain
`pub pass_through: Vec<[f32; 4]>`, empty by default; `panel_hole()` emits the trigger, then every
pass-through rect, then the card.

`Bar::toggle_panel` hides the control card first, then sets `state.trigger`, sets
`state.pass_through = vec![self.controls_rect]`, and toggles. `Bar::toggle_controls` mirrors it
with `network_rect`, keeping the bar-height trigger strip it already uses. Both closes go through
the modules' public `close(state, tx)` inside `handle.update`, which hides an open card and is a
no-op when it is already closed.

Scaling: another icon that should participate appends its rect to `pass_through` in the toggles
it must survive, and its own press handler decides whether to close the current card, open its
own surface, or do nothing. No further changes to the hole machinery.

## What is left to the builder

Exact edits, test names and verification steps are in the plan.
