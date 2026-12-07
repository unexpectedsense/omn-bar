# Thick borders: the first real setting behind the control card switch

## Intent and why

The control card's `Look & feel` switch flips nothing. The partner wants it to control the popup
border: on, the current 2 pt border; off, the 1 pt border the cards had before. The choice must
survive a restart, so it is written to the suite's config folder.

## Goals

- The switch is labelled `Thick borders`, sits at the right of its row, and starts from the saved
  value.
- On draws a 2 pt border on the Wi-Fi panel and the control card; off draws 1 pt.
- Flipping writes the value to `settings.jsonc` and takes effect at once on the open card and on
  the other card the next time it opens.
- Every display shares one value.
- Deleting the file returns to the default, thick borders.

## Non-goals

- No other settings or sections yet.
- No new fonts, colours, animations or card sizes.
- No change to the Wi-Fi panel's inner borders (fields, buttons) or the toggle widget.

## Anti-goals

- A switch that shows one state while the cards draw another.
- Writing the config file on every frame or every palette reload.

## Approaches

1. **A shared `Borders` handle cloned into both popup states.** Chosen: one `Arc<AtomicBool>`
   keeps every display and both cards in agreement, and the handle knows the file path, so the
   flip both stores and saves. No process-global and no new channel.
2. **A process-global atomic read by the views.** Simpler call sites, but global mutable state
   makes tests order-dependent and hides the dependency.
3. **A message to the bar, which owns the value and writes it.** Consistent with the network
   provider, but far more machinery than one boolean needs.

## Design

New `src/settings.rs`:

- `pub const THICK_WIDTH: f32 = 2.0; pub const THIN_WIDTH: f32 = 1.0;`
- `pub struct Borders` (cloneable): an `Arc<AtomicBool>` for the value and an optional `PathBuf`.
  `thick()`, `width()` and `flip()`; `flip` stores the new value and, when the handle has a path,
  rewrites the file (a logged warning on failure). `detached(thick)` builds one with no path, for
  previews and tests.
- `pub fn load() -> (Borders, Vec<String>)` resolves
  `$OMN_BAR_SETTINGS` or `~/.config/omynix/apps/omn-bar/settings.jsonc`, writes the documented
  default on first run, and falls back to thick with a notice when the file does not parse.
- The file is JSONC with one boolean:

  ```jsonc
  {
    // Popup cards: a 2 pt border when true, the 1 pt one when false.
    "thick_borders": true
  }
  ```

`control_center::State` and `network::panel::State` gain `pub borders: settings::Borders`,
passed by `for_display`. Both card views use `.border(state.borders.width(), colors.divider)`.
The control card drops `switch_on`: the switch reads `state.borders.thick()`, and
`flip_switch(state)` calls `state.borders.flip()`.

The bar loads the setting once in `init` and clones the handle into each display's two popup
states, so a flip on one display shows on the other.

Preview scenes: `controls-off` uses `Borders::detached(false)` (1 pt border) and `controls-on`
uses `detached(true)`; the panel preview keeps `detached(true)`, so its snapshots do not change.
The two control snapshots are regenerated.

## What is left to the builder

Exact signatures, test names and commands are in the plan.
