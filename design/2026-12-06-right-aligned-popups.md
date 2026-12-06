# Right-aligned popups

## Intent and why

The Wi-Fi panel and the Control Center card currently hang from their bar icon: the panel's right
edge follows the fan, the card's follows the control button. The partner wants both off the icon
and against the display's right edge, with the same small 6 pt margin as the gap between the bar
and the card, so the two surfaces read as one right-anchored family.

## Goals

- Both cards place their right edge 6 pt inside their display, at the same x.
- Vertical placement, width, height and styling stay as they are.
- The tests pin the new right edge; the icon-inset constant goes.

## Non-goals

- No change to the cards' content, width, height, colours or border.
- No change to the outside hole, the key policy or the open/close lifecycle.
- No snapshot regeneration: the snapshots are card cut-outs and do not show placement.

## Anti-goals

- A card that overflows the display on a narrow output.
- Two different right edges for the two cards.

## Approaches

1. **Right edge at `display_width - PANEL_GAP` (6 pt) in both placements.** Chosen: it matches the
   top gap and puts both cards on the same line.
2. **12 pt, aligned with the bar's `EDGE_X` content inset.** Lines the cards up under the battery,
   but leaves more air than asked for.
3. **Keep the current 8 pt clamp.** Rejected: not as far right as possible and not the top gap.

## Design

In `network::panel::placement` and `control_center::placement`, compute
`x = (display_width - PANEL_W - PANEL_GAP).max(PANEL_GAP)` and stop using the trigger's x/width;
the trigger still supplies the vertical anchor and the outside hole. Remove
`network::ICON_RIGHT_INSET`, now unused. Update both placement tests: a normal display asserts
`x = display_width - PANEL_W - 6`, and a display narrower than the card asserts `x = 6`.

## What is left to the builder

The exact edits, test names and verification steps are in the plan.
