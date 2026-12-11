# TODO: the bar's own work

Done:

- **Reserving space.** The bar sets
  `exclusive_zone(ExclusiveZone::Reserve(SURFACE))` and spans the top edge (`span_edge(true)`), so
  maximized windows and other surfaces stop below it instead of drawing under it. Hiding the bar is
  the only thing that frees the space: Rune unmaps the surface once the fade has played out and the
  compositor drops its zone.
- **Layer.** The bar sits on `WaylandLayer::Top`, so notifications and toasts draw above it; it no
  longer sits on the overlay layer.
- **Separate repository.** The bar, its Nix package and its releases live here; the Rune workspace
  no longer holds a copy.

## Remaining

- **Clean shutdown on SIGINT/SIGTERM.** `omn-bar` does not exit when it receives `SIGINT` or
  `SIGTERM`; today it is stopped with `SIGKILL`. Investigate the signal path and make the bar
  close its windows and provider threads and exit with a clean status.
- **An orphan `omn-bar.sock` after `SIGKILL`.** Confirm that a stale socket left behind by a
  killed process never blocks the next start-up (bind, unlink or retry as needed), so a crash
  cannot leave the bar unable to start again.
- **Preview code in release builds.** `bar::previews`, `runtime::headless` and every module's
  preview scenes are compiled into the release binary; only the window registry is gated at
  runtime by `rune::is_headless()`. Evaluate compiling them behind a Cargo feature or only in
  development builds, so a release drops the demo state and the standalone preview views.
- **Rune pin.** `Cargo.toml` pins `efdfd97e11b2c22120014f495cb4ef3c198f9719` because
  `8fd139591` on `anomalyco/rune` does not compile: *shape gradients* added a second `Gradient`
  re-export to `crates/rune-core/src/lib.rs`. Bump `rune` and the eight `[patch.crates-io]` entries
  together when upstream fixes it, and gate each bump with `cargo check`.
- **Hide and show.** Done on niri: `omn-bar toggle` goes through a unix socket (`control.rs`),
  unmaps every bar's surface, and the compositor drops its zone — with a column maximized, that
  column grew by exactly the reserved 38 pt on hide and shrank by it again on show. The bar fades
  and lifts as one block when it hides (a `Live` offset and opacity on the root, well under the
  two-material budget), then unmaps when the fade ends, a quick 110 ms ease-out; showing remaps at
  once and animates back the same way (`motion.rs`). Still open: skip the wait outright under
  reduce-motion; the same check on wlroots and KDE; and hiding only the focused display's bar,
  since today the socket moves every display together, which is what a desktop-wide binding wants.
- **Fractional scale.** The zone is in surface-local points like the surface size; confirm on a
  1.5 scale output that a 38 pt bar reserves 57 device pixels and that windows line up exactly.
- **Compositors.** niri is the only one tested so far. Worth one pass on a wlroots compositor
  and on KDE.
- **Two bars.** A second surface reserving the top edge stacks below the first, which is why the
  bar appears under waybar while waybar still runs.
- **Development-build consumption.** Measure the bar built from this checkout (the debug binary
  and the `nix develop` build) the same way the packaged one was: average CPU over 10 s plus the
  length and period of its CPU/RAM sampling bursts, and compare them with the packaged bar's
  12.7 % of one core in 0.6–0.8 s bursts every ~3 s. Do not investigate yet.

## Later: GPU wheel

- **A third `WheelMeter` for GPU usage.** Build it when a machine with a powerful GPU is
  available. The current dev machine has only an Intel UHD (CometLake-U GT2, i915) integrated GPU
  with no `gpu_busy_percent`: the simple metric there is a proxy (the awake fraction from RC6
  residency in `/sys/class/drm/card1/power/rc6_residency_ms`), and the precise one
  (`intel_gpu_top`) needs `CAP_PERFMON` and NixOS changes.
- **Sources.** AMD via `/sys/class/drm/card*/device/gpu_busy_percent`; NVIDIA via `nvidia-smi` or
  NVML. With two GPUs, read only the active one so the discrete GPU is not woken up.
- **Implementation.** Reuse `WheelMeter` and the shared sampler, adding a new data source behind
  the existing trait with a fake backend for tests. Open question: where a third wheel fits in the
  central zone, since the two wheels already use about 150 pt.

## Later: a settings popup

- **Right-click on empty bar space** opens a popup with the bar's own settings. Today the bar is
  configured from outside (`colors.jsonc`, `items.jsonc`, `apps.jsonc`), and this is the bar editing
  those files
  itself: pick the palette colours, add or reorder an item, choose its drawing and `ink`. Two
  pieces of work behind it: a hit test for "empty" (the leftover of a region's row, not an item or
  a workspace line), and a surface above the bar, for which the tooltip tail already reserves room.

## Later: rich tooltips

- **A tooltip with a widget in it.** `tooltip` is text, drawn as the bubble under the bar. A
  month grid on the calendar, or a list of upcoming alarms, is a surface of its own, opened on
  hover or on click and sitting above the bar's overlay; the item schema already has the field to
  hang it off, and the open question is whether the extra surface is the bar's own or a second
  overlay.

## Later: configurable font

- **One font setting for the whole bar.** Every text now uses Inter, and icon glyphs use
  their Nerd Font fallbacks. A future setting should let `colors.jsonc` or a new
  `fonts.jsonc` choose the family and weight for the bar, the panel, popups, tooltips and
  rich widgets, with the glyph faces staying fallback-only.

## Later: internationalisation

- **One language table for every string.** All visible copy is English today and hard-coded at
  the drawing site. A future `i18n` module should key each string (bar, panel, control centre,
  tooltips), read a table or language file beside the other configs, and fall back to English
  when a key or file is missing. Text resolves at view time, like the palette; the `Live`
  bindings and the network provider stay untouched.

## Later: releases

- **Source builds and executable releases for other distributions.** The Nix package stays the
  NixOS path; a release workflow, a `.deb`/`.rpm` or an AppImage, and the runtime-library notes
  each one needs belong here.

## Later: other window managers

- **Hyprland and MangoWC.** Every feature in the bar — workspace lines and their clicks, the
  focused window's title, the urgent mark — should work there too, not just on niri. Both are
  wlroots-based, so layer-shell, the exclusive zone and the blur effect should carry over as they
  are; the work is the IPC behind `niri.rs`: `hyprctl -j` plus Hyprland's event socket, and
  MangoWC's own IPC, each mapped onto the same `Model` (`workspaces`, `windows`,
  `focused_window`) so the view does not learn a second shape. An AGS (TypeScript) dock already
  talks to Hyprland this way; its scripts are the reference for the exact calls and events.
- **Detect the compositor.** One binary has to pick its backend at start-up (an environment
  variable the compositors set, or probing their sockets) and fall back to a quiet bar with no
  workspaces when it does not recognise the desktop, instead of failing to start.

## Display an estimate of the remaining usage time for the device—based on its current charge percentage—in a second row within the battery tooltip.

## Reduce the border-radius of the tooltips and align their styles and colors with the application's color palette.

## change hello in empty workspace for "HelloWorld!", and reduce the top padding to improve vertical centering, specifically for this particular case
