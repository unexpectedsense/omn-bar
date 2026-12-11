# A magnified dock: does Rune support it?

Date: 2026-12-11
Status: research complete; step 2 (a minimal `omn-dock`) awaits approval

## Question

`omn-bar` shows a top bar for niri. The next component would be `omn-dock`, a bottom pill with
app icons that magnifies under the pointer the way the macOS Dock does. Before writing it, this
spike asks one thing: does the pinned Rune (`efdfd97`) expose enough API to build that, and how
far up the ladder can it go?

- **A** — full magnification: an icon grows under the pointer, its neighbours grow less with a
  falloff curve, and the pill itself widens; the rest of the row shifts.
- **B** — scale in place: the icon under the pointer and its immediate neighbours grow, the
  layout does not move.
- **C** — highlight only: the icon under the pointer changes appearance, no scaling.

Step 1 is read-only: nothing is built, no crate is added, no file outside this one changes.

## Verdict

**Yes, all three levels are possible; A is reachable without any Rune change and without
per-frame re-layout.** The recommended level is **A, built on `Live<f32>` per item**, with **B as
the fallback** if step 2's cost measurement says the moving pill is too expensive.

The reason A is reachable is that Rune splits drawing from layout: `El::scale` and
`El::live_scale` change what is *drawn* about the element's origin while the layout box stays
put, and `El::live_offset` moves the drawn box without reflowing siblings. So a dock can compute a
macOS-style curve from one pointer coordinate, write one `Live<f32>` per item and one
`Live<[f32; 2]>` per slide, and repaint at display rate — no view rebuild, no relayout, no surface
resize. The pill's own shape can follow with `live_rect`.

## The eight questions

| # | Question | Answer |
|---|---|---|
| 1 | Input only on the pill, rest click-through | Yes — `OverlayInput::Regions` + `El::hit()` |
| 2 | Pointer position, continuous and fractional | Yes — `on_pointer_move_local` (`f32`) |
| 3 | Per-item scale/offset, no relayout | Yes — `live_scale`, `live_offset`, `live_rect` |
| 4 | Animation that stops drawing at rest | Yes — the overlay loop idles when clean |
| 5 | Fixed surface, transparent overhang | Yes — the bar's `TIP_ROOM` shape |
| 6 | Cost per frame and while idle | Not measured yet; plan below |
| 7 | Reuse the bar's runtime | No — `omn-bar` is a binary; extraction needed |
| 8 | Does the dock widen? | Yes — live geometry, or `ContentSizing::Fit` |

### 1. Regional input: the pill only

**Yes.** With `OverlayOptions { input: OverlayInput::Regions, .. }`, the Wayland input region is
the union of the elements marked `.hit()`, each clipped by its ancestors. Rune's own test
(`crates/rune/src/runtime/tests/pointer_hit.rs`, `overlay_hit_regions_follow_live_geometry…`)
asserts that the regions track live geometry and ancestor clips in the same frame.

```rust
el().hit()            // this drawn, clipped rectangle becomes native input
```

`El::hit()` is documented as "mark the drawn, ancestor-clipped rectangle as native overlay input.
Does not add a handler", so a hit element can be a pure input region with no callback.
Everything outside the hit rects stays click-through — the bar already relies on this
(`crates/omn-bar/src/runtime/overlays.rs:219`, and `:225-226` for the exclusive zone and
`span_edge`).

Consequence for the dock: `hit()` each icon so its *magnified* drawn rect is clickable (Rune's
hit testing follows the drawn rect in paint order), and `hit()` the pill body for the gaps.

### 2. Continuous pointer position

**Yes.** `El::on_pointer_move_local` receives a `PointerEvent` with `x`, `y` (element layout
points, divided by any drawn scale), `w`, `h`, `window_x`, `window_y` and `pressing`, plus a
`&mut Tx`. `El::on_pointer_move` gives the window point only. The coordinates are `f32`, so a
1×-point coordinate is fractional and the curve can be smooth.

Moves reaching interactive descendants still reach ancestors with a handler — Rune tests exactly
that (`pointer_hit.rs`, `pinned_sibling_blocks_pointer_move_hover_change…`: "moves and hover over
the child still reach the parent"), so one handler on the pill root can drive the whole row, and
`on_hover_change` gives enter/leave for the resting state.

`PointerDispatch` exists (`Batched` default, `Immediate` for presses) but changes nothing for the
visual rate: visual changes are display-paced either way.

### 3. Per-item transform without relayout

**Yes** — this is the key API and it is explicit about the trade-off:

- `El::scale(k)` / `El::origin(x, y)` — "fills, borders, text, icons and images all scale… Layout
  keeps the unscaled size, so siblings don't move; hit testing follows the drawn rect in paint
  order." Text rasterises at the scaled size once it rests.
- `El::live_scale(&live)` — "Bind uniform scale about the element's origin… layout remains at
  its target size, and hit testing follows the drawn rect in paint order", *without rebuilding or
  laying out the view*. While scaling, text rasterises in `2^(1/4)` buckets, then crisp at rest.
- `El::live_offset(&live)` — "Bind an additive parent-space offset in points. Descendants and hit
  tests follow it."
- `El::live_rect(&live)` — "[x, y, width, height] in parent points… Does not reflow siblings or
  rewrap text."
- `Live::smooth_with(anim)` → a `Binding` that eases every `set` with a rune-motion animation
  (the bar's 110 ms `Curve::tween` is `crates/omn-bar/src/bar/motion.rs`); `Tx::live_only()`
  marks a handler whose state change needs no view rebuild.

Sketch of one item:

```rust
const CURVE: Curve = Curve::tween(0.10, Easing::EASE_OUT);

let scale: Live<f32> = Live::new(1.0);          // one per item
let slide: Live<[f32; 2]> = Live::new([0.0; 2]);

el().origin(0.5, 1.0)                            // grow from the pill's floor
    .live_scale(scale.smooth_with(Anim::new(CURVE)))
    .live_offset(&slide)
    .hit()
    .child(icon)
```

The pointer handler computes, per item, `d = (pointer_x - item_center_x) / radius` and
`k = 1 + AMP * max(0, 1 - d*d)`, sets each item's `scale` and `slide` from the same curve, then
calls `tx.live_only()`. One frame per vsync regardless of how many items or moves.

The macOS "neighbours spread apart" effect is the `slide` half of the same curve; `scale` alone
gives B.

### 4. Animation that rests

**Yes.** The overlay loop draws only when something asks for a frame.
`crates/rune/src/overlay/frame.rs` has `rests(app, runtime_idle, dirty)` — "only the compositor
animates, nothing is dirty, no poll is due, the tree has no playground and no wake deadline" — and
`idle_after(rt, animating, next_tick)`. A dock whose only inputs are pointer moves and `Live`
tweens therefore spends nothing between gestures, and a `Live::smooth_with` tween keeps asking
for frames only until it settles.

The bar depends on this: its hide/show `Anim` is 110 ms and the surface then unmaps
(`bar/motion.rs`), and its `poll` wakes on the clock tick.

### 5. Fixed surface, transparent overhang

**Yes; the bar is the proof.** A layer surface clips to its own box, so anything drawn outside it
is lost. The bar solves the same problem for tooltips below itself: `SURFACE = 33` is the visible
glass, `TIP_ROOM = 76` is a transparent tail, and the overlay surface is `WINDOW_H = 109`
(`crates/omn-bar/src/bar/layout.rs:7-14`) while the exclusive zone stays `SURFACE`. The tail takes
no input because input is `Regions`.

The dock needs the mirror image: a bottom-anchored surface `PILL_H + OVERHANG_ROOM` tall, the
pill drawn at the bottom, transparent room above for the magnified icon tops, and

```rust
OverlaySpec {
    name: "omn-dock",
    size: (MAX_W, PILL_H + OVERHANG_ROOM),
    edge: ScreenEdge::Bottom,
    margin: 0.0,
    align: Align::Center,        // centred along the bottom edge
    inset: 0.0,
    interactive: true,
    view,
}
.options(OverlayOptions { input: OverlayInput::Regions, ..Default::default() })
.wayland_layer(WaylandLayer::Top)
.exclusive_zone(ExclusiveZone::Reserve(PILL_H as u32))  // windows stop above the pill,
                                                        // not above the overhang
```

`ExclusiveZone::Reserve(points)` reserves points along the anchored edge only, which is what a
dock with an invisible overhang needs; `ExclusiveZone::Ignore` would let windows run under it.
A root element with no `.fill()` draws nothing, i.e. transparent, as the bar's tail does.

### 6. Cost and frame rate

**Not measured yet for a dock; not measurable on the pinned build from today's evidence.** One
honest observation is available: the *packaged* bar (`/etc/profiles/.../bin/omn-bar`, a different
build than this checkout) averages 12.7 % of one core over 10 s, but spends it in bursts of
roughly 0.6–0.8 s at 50–70 % of a core every ~3 s, and 0 % between them (100 ms buckets). The
period matches `usage::service::provider::CPU_INTERVAL = 3_000 ms`, so those bursts are the usage
provider's sample redrawing the bar, not an idle loop: Rune itself rests (question 4). That is a
warning about *what* triggers a repaint, not about a frame's price.

What step 2 must measure, on `omn-dock` at the pinned rev:

- idle: CPU over 10 s with the pointer away (expect 0.0 %; step 2's dock has no timer);
- sweep: CPU and frames over a scripted left-to-right pointer sweep, both at rest width and with
  the widest overhang, on a 2× display;
- commits: `FrameStats` count for a fixed set of `Live` updates, to confirm the view is not
  re-run per pointer move (the debug check for `live_only` should stay silent).

Budget to agree before merging: no measurable idle CPU, and a sweep that holds 60 fps on the
workstation. If a sweep cannot hold 60 fps, drop to B (no slide, no pill growth) before dropping
magnification entirely.

Two costs are inherent to A and belong in the measurement:

- text/icon rasterisation under scaling (bucketed at `2^(1/4)` while moving, crisp at rest);
- hit regions and drawn rects change every frame, so the overlay's input region is reconfigured
  while the curve moves (Rune already diffs it; the wl call is per changed frame).

### 7. Sharing the runtime with `omn-bar`

**No, not today.** `crates/omn-bar` is a binary crate (`src/main.rs`, no `lib.rs`), so `omn-dock`
cannot `use omn_bar::...`. The dock needs very little of it — an `App`, one overlay per display,
`run_windows_with`, a view and a poll — so step 2 should write its own small `runtime` and *not*
extract anything.

If a third component ever needs the bar's machinery, the extraction list is:

| Module | What it carries | Needed by a dock? |
|---|---|---|
| `theme` (`palette`, `jsonc`, `settings`) | colours, JSONC loading, fonts | yes, for looks |
| `ui` (`panel`, `slider`, `toggle`) | component-neutral widgets | not for static icons |
| `i18n` | message keys and catalogs | no |
| `runtime::ipc` (`protocol`, `server`, `client`) | control socket | no |
| `runtime::config_watch` | watch and reload config | no |
| `runtime::providers` | the provider-thread pattern | no |

For step 2, one file may hold a temporary palette/geometry marked `TODO(shared-theme)` instead.
Nothing is moved or copied out of `omn-bar`.

### 8. Does the dock widen?

**Yes, two ways, with different costs.**

- *Continuous (macOS-like), recommended:* the surface is already wide enough for the maximum
  magnification (level A); the visible pill is a `live_rect` whose width follows the curve, and
  icons slide with `live_offset`. No surface reconfigure, no layout, one repaint per frame. The
  transparent side margins are the price; they take no input.
- *Stepped:* `ContentSizing::Fit` / `FitWidth` fits the surface to the root's natural width, and
  Rune reconfigures the layer surface when the fitted size changes
  (`overlay/sizing.rs`, `take_live_fit_resize`; `ConfiguredOverlay::sizing`, `min_size`,
  `max_size`). Since `scale` leaves layout untouched, growth still has to be produced by layout
  (padding/spacing), so it moves in steps and reallocates a drawable per step.
  `OverlayHandle::resize` and `set_align(Align::Center, …)` keep it centred, but this is the
  wrong tool for a per-frame animation.

Note that Rune's `El::scale` alone does **not** widen anything: siblings keep their boxes. The
widen is `live_rect` on the pill plus `live_offset` on the icons, not a side effect of scaling.

## The ladder, priced

| Level | Build | Risk | Look |
|---|---|---|---|
| C | hover colour only; `on_hover_change` | none; the bar already does this | flat |
| B | `live_scale` + falloff curve | low: no offsets, no pill growth | grows in place |
| A | B + `live_offset` + `live_rect` | medium: hit rects move | macOS-like |

**Recommendation: build A in step 2 behind one switch** (`magnify: full | in-place`), so the
fallback to B is a constant, not a rewrite. The step-2 screenshot must be the magnified state, and
the cost numbers decide whether A ships.

## What step 2 will build and measure

Only after approval:

1. `crates/omn-dock` as a workspace member (`rune.workspace = true`), binary `omn-dock`, layer
   namespace `omn-dock`, bottom pill with five static placeholder icons;
2. a deterministic headless scene that sets the pointer to a fixed x (no animation) and a snapshot
   in `crates/omn-dock/snapshots/` with its own `SHA256SUMS` and its own verify script — the
   bar's `scripts/verify-snapshots.sh` and `crates/omn-bar/snapshots/` must stay byte-identical;
3. the curve math as a pure function with unit tests (scale and slide per item, monotonic, zero
   away from the pointer);
4. the measurements of question 6, with the process table checked before launching anything;
5. verification: `cargo test --workspace`, the bar's `scripts/verify-snapshots.sh` and its
   snapshots unchanged, `nix build .#omn-bar` still green, and `Cargo.lock` gaining only the new
   package.

The dock starts with no config directory, no control socket, no `flake.nix` change and no niri
query; those come later, if at all.

## Risks to verify in step 2

- **Hit rect vs. pointer feedback.** Under A, an icon's drawn rect overlaps its neighbour's. If
  presses are dispatched by drawn rect, clicking the left edge of icon *n* can land on *n-1*.
  Mitigation: dispatch presses from the pointer's x to the layout slot (the pill band is always
  under every icon), and keep the curve a pure function of pointer x so hit testing cannot feed
  back into the curve. Must be tested, not assumed.
- **Text crispness.** Scaling text is bucketed while moving and crisp at rest; a dock of Rune
  `Shape` icons avoids most of it, but any label must be checked at rest.
- **Two bars, two docks.** The bar is already running from the Nix profile. Before any launch,
  `pgrep -ax omn-bar` and `pgrep -ax omn-dock`; never kill the packaged bar or `omn-dock-ags`.
- **Layer rules.** niri may have layer rules for `omn-dock` (the old AGS dock uses
  `omn-dock-ags`). If a run collides, use a different namespace for that run and say so.
- **Debug snapshot of a live curve.** The preview scene must set a plain `f32` pointer in state
  and compute the curve in the view, not wait for a `Live` tween, or the capture depends on
  `--at`.

## Non-goals for step 1

No crate, no config, no socket, no providers, no niri, no `flake.nix`, no change to `omn-bar`,
and no decision about the dock's actual contents or theming. This document is the deliverable.

## Evidence

Rune rev `efdfd97e11b2c22120014f495cb4ef3c198f9719` (source under
`~/.cargo/git/checkouts/rune-c9b805e9ed8a3730/efdfd97/crates`):

- `rune/src/overlay.rs` — `OverlaySpec`, `ScreenEdge::Bottom`, `App::overlay`;
- `rune/src/overlay/options.rs` — `OverlayInput::{Regions,All,None}`, `OverlayOptions`,
  `ConfiguredOverlay::{sizing, min_size, max_size, wayland_layer, exclusive_zone, span_edge}`;
- `rune/src/overlay/wayland_layer.rs` — `ExclusiveZone::{Reserve, None, Ignore}`, `span_edge`;
- `rune/src/overlay/sizing.rs` — `ContentSizing::{Fixed, Fit, FitHeight, FitWidth}`,
  `take_live_fit_resize`, `resolve_content_size`;
- `rune/src/overlay/handle.rs` — `resize`, `set_align`, `place`, `set_edge`;
- `rune/src/overlay/frame.rs` — `rests`, `idle_after`;
- `rune/src/el/layout/pointer.rs` — `hit`, `on_pointer_move`, `on_pointer_move_local`,
  `on_hover_change`;
- `rune/src/el/handlers.rs` — `PointerEvent { x, y, w, h, window_x, window_y, pressing }`;
- `rune/src/el/visuals/motion.rs`, `rune/src/el.rs` — `scale`, `origin`, `live_scale`,
  `live_offset`, `live_rect`;
- `rune-core/src/live.rs` — `Live::{new, set, get, smooth, smooth_with}`, `Binding`;
- `rune/src/el/tx.rs` — `Tx::live_only`;
- `rune/src/runtime/tests/pointer_hit.rs` — live hit regions, ancestor propagation.

Repository evidence:

- `crates/omn-bar/src/runtime/overlays.rs:204-227` — the bar's `OverlaySpec` recipe;
- `crates/omn-bar/src/bar/layout.rs:7-14` — `SURFACE`, `TIP_ROOM`, `WINDOW_H`;
- `crates/omn-bar/src/bar/motion.rs` — `Anim::new(Curve::tween(0.11, Easing::EASE_OUT))`;
- `crates/omn-bar/src/runtime/mod.rs` — `run_windows_with`, one overlay per display, `poll`.
