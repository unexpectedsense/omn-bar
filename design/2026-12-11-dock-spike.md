# A magnified dock: does Rune support it?

Date: 2026-12-11
Status: research complete; steps 2 and 3 built and measured at 15 items and 24 pt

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
| 6 | Cost per frame and while idle | Measured in step 3 at 15 items: 0.00 % idle, 60 fps sweep, 37.5 % of one core for two displays |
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

**Measured in step 3 (the numbers are under *Cost of the curve*).** At research time no dock
existed yet, so the only honest observation was the packaged bar (`/etc/profiles/.../bin/omn-bar`, a different
build than this checkout) averages 12.7 % of one core over 10 s, but spends it in bursts of
roughly 0.6–0.8 s at 50–70 % of a core every ~3 s, and 0 % between them (100 ms buckets). The
period matches `usage::service::provider::CPU_INTERVAL = 3_000 ms`, so those bursts are the usage
provider's sample redrawing the bar, not an idle loop: Rune itself rests (question 4). That is a
warning about *what* triggers a repaint, not about a frame's price.

Measured on the built dock at 15 items (see *Cost of the curve*):

- idle: 0.00 % of one core over 5 s with the pointer away, and no commits after start-up;
- sweep: 60.0 fps on both displays, 37.5 % of one core for the two overlays;
- commits: the 60 Hz poll wakes exactly one frame per surface and the view is not re-run per
  pointer move (`tx.live_only()`).

The idle budget and the 60 fps budget both hold, so the live dock stays at A. Two costs are
inherent to A and were part of the measurement:

- text rasterisation under scaling (Rune buckets it while a value moves and redraws crisp at rest);
- hit regions and drawn rects change every frame, so the overlay's input region is reconfigured
  while the curve moves (Rune diffs it; the wl call is per changed frame).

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

## Step 2: the minimal dock

Built and committed (`866e5bf`, `026fcbc`, `efa98fb`): `crates/omn-dock` as a workspace member,
one bottom overlay per display, a pill with five placeholder squares, a transparent headroom, a
`dock-dark` scene and `scripts/verify-dock-snapshots.sh`, and no magnification.

## Step 3: the curve

### What the AGS dock does

The reference (`omynix-dock`) magnifies with a cosine falloff measured in slots:

```
slot(d) = 1 + (max - 1) * 0.5 * (1 + cos(pi * d / R))    R = 3 slots, max = 2.2
```

with `base 24`, `gap 4`, `baseExpansionFactor 1.12`, rise `0.12` with curve `1.5`, lerps in
`0.4`, out `0.3` and base `0.2`, glass padding `7`, a 1 px white border, `REST_DESCEND_MS 350`,
and a real row of **30 entries** (28 pinned plus Settings and Cookies). Its effective glass radius
is **5**: `~/.config/omn-dock-ags/theme/omn-dock-ags-vars.css` overrides the config's
`glassRadius 6`, and `showGlass`/`glassColor` are merged but never read. Widths are cumulative
with fixed gaps and the row recentres; its tick loop runs at rest.

### What the dock keeps, drops and changes

- **Keeps** the cosine shape, the three-slot radius and the peak `2.2`. It also keeps the `1.12`
  expansion for the centred row, so the tallest icon is `base * 2.2 * 1.12` (59.136 at base 24),
  not `base * 2.2`: AGS's own `maxIconSize()` omits the expansion and its headroom is short by
  that factor. The opt-in pointer anchor has no ambient growth and peaks at `base * 2.2` (52.8).
- **Keeps** the proportions as ratios of one icon: gap `4/24`, horizontal and top padding `7/24`,
  the `6/24` indicator strip under the row, radius `5/24`, bottom gap `0`. At base 24 they are
  exactly AGS's 4/7/7/6/5/0, and every measure scales with the one size switch.
- **Keeps the explicit rise**, `0.12 * width * t^1.5` with
  `t = clamp((scale - 1.12) / (1.12 * 1.2), 0, 1)`. Icons scale about their bottom edge and also
  offset upward by that rise; the headroom uses the real peak plus it.
- **Drops the per-frame lerps** for time-based tweens: 150 ms in, 150 ms out, 200 ms for the
  shared expansion on the way out and 344 ms on the way in. AGS applies
  `x += (target - x) * (1 - (1 - k)^(dt / 16.667))`, which is a first-order filter normalised to
  60 Hz; two retargets mid-flight compose path-dependently and a 120 Hz display would need the same
  correction. `Curve::tween` is a deterministic function of the time since the last retarget:
  150 ms EASE_OUT reaches 90 % in 75 ms and 99 % in 150 ms at any refresh, matching AGS's
  `lerpIn 0.4`; the exit uses the same 150 ms instead of `lerpOut 0.3`'s 215 ms, because the
  120 ms grace already delays the start and the row was still visibly drifting at 350 + 215 ms.
  The expansion is a nested scaler, so the 344 ms growth multiplies the 150 ms bell without either
  animation losing its own clock; on the way down it uses 200 ms.
- **Pill:** AGS centres the content in a window sized for the worst case; the dock does the same in
  the default centred mode. The surface is `base * 1.12 * (n + 3.6) + (n - 1) * gap + 2 * pad`
  wide, the pill is centred and widens symmetrically inside that slack, so no pointer position can
  outgrow the surface. The opt-in pointer anchor sizes its own surface and slides the pill instead
  (see “The pointer anchor”).
- **Pure function:** the curve reads the pointer's x against the *rest* centres, never the drawn
  ones, so hit testing cannot feed back into the curve.
- **Input band:** the union of the pill and every drawn icon, rise included. It opens instantly
  and its "outside" is delayed by 120 ms (`hover_delays`), so a flick onto a magnified icon, or a
  re-entry above the pill, does not collapse the curve.
- **Zone:** the pill is reserved (`PILL_H`); the headroom stays click-through and unreserved.

### Geometry: one size, AGS proportions

Every length is a ratio of the icon size, defined at the top of `dock/layout.rs`:

| measure | ratio | at base 24 |
|---|---|---|
| icon | `1` | 24 |
| gap | `4/24` | 4 |
| horizontal and top padding | `7/24` | 7 |
| indicator strip under the row | `6/24` | 6 |
| radius | `5/24` | 5 |
| peak | `maxScale * expansion = 2.464` | 59.136 |
| rise at the peak | `0.12 * peak` | 7.09632 |
| headroom | `peak + rise - (icon + pad_top)` | 35.23232 |
| window | `headroom + icon + pad_top + pad_bottom` | 72.23232 |
| rest pill, 15 items | `n * icon + (n - 1) * gap + 2 * pad` | 430 |
| rest pill, 30 items | same | 850 |
| surface, 15 items (centred) | `icon * 1.12 * (n + 3.6) + (n - 1) * gap + 2 * pad` | 569.968 |
| surface, 30 items (centred) | same | 1033.168 |

The surface is the worst case: the pill fills it exactly when the pointer is on the centre item
and the whole bell fits. With 15 items the magnified pill is **569.968**, not 613.2: the 30-item
increase (183.168) includes **2.88 pt of ambient expansion per item**, so the increase is
`2.88 * n + 96.768`. At 15 that is 139.968 over 430. At the ends the bell is truncated by the
surface and the pill is narrower, so the centre is the bound.

At rest the 30-item row is 850 pt wide and the 15-item row 430. Magnified, 1033.168 fits the
1280 pt eDP-1 with 123.4 pt a side and the 1366 pt HDMI-A-1 with 166.4 pt; without scrolling the
eDP-1 holds about 37 magnified or 45 rest items, the HDMI-A-1 about 40 or 48.

### Modes and switches

- `Magnify::Full` (level A): the row packs and recentres, icons slide with `live_offset`, the
  pill widens. This is the live dock.
- `Magnify::InPlace` (level B): icons stay on their rest slots and only scale; drawn rects
  overlap and the pill keeps its width. `OMN_DOCK_MAGNIFY=in-place` (or `b`) selects it.
- `OMN_DOCK_ICON_SIZE` (16..=96, default 24) and `OMN_DOCK_ITEMS` (1..=60, default 15) are the
  temporary `TODO(config)` switches; out-of-range values clamp with a warning on stderr.
- `OMN_DOCK_ANCHOR=pointer` selects the pointer anchor below; the default `center` keeps the
  centred row and its approved captures. The mode is read once at start-up, so each mode sizes its
  overlay for its own worst case.
- `OMN_DOCK_SWEEP=1` runs a 4 s internal left-to-right sweep at 60 Hz, with a 0.25 s hold on each
  end, then rests. It crosses all 15 items, so both truncated ends are part of the measurement.
  A registered poll keeps an overlay on the monitor clock, so the runtime registers
  `.poll(dock::poll)` when the sweep is on or the anchor is `pointer`. The pointer poll returns
  `false` without a wake once the gain settles, so at rest the dock still owns no timer work.

### The pointer anchor

The centred row is the approved behaviour; `OMN_DOCK_ANCHOR=pointer` is an opt-in alternative that
keeps the rest point under the pointer fixed instead. The row is one continuous map, not a per-slot
sampling: with the rest coordinate `u`, the pointer `p` and one global gain `g`, the bell is

- `s(x) = 1 + A/2 (1 + cos(pi x / L))` for `|x| < L`, else `1`, with `A = max_scale - 1` and
  `L = magnifyRadiusSlots * pitch` (`84` at 24 pt);
- `s_g(x) = 1 + g (s(x) - 1)`, whose integral from 0 is
  `I_g(x) = x + g A/2 (x + (L/pi) sin(pi x / L))` inside the falloff and
  `x + sign(x) g A/2 L` beyond it;
- every rest coordinate draws at `X(u) = p + I_g(u - p)`, so `X(p) = p` and the map is strictly
  increasing (`I'_g = s_g >= 1`), hence no icon can reorder or overlap.

An icon draws the post-image of its rest interval, `[X(iP), X(iP + base)]`: its width is the
interval average of the bell, its centre the midpoint of that drawn interval, and the gap is the
post-image of the rest gap, so gaps never shrink below 4 pt. The pill borders are the post-image of
the first icon's rest left edge minus `pad_x` and the last one's rest right edge plus `pad_x`.

The earlier rule — width sampled at each icon's *centre*, growth split by the pointer's position
inside its slot — is rejected. It was memoryless but not continuous in the pointer: at 400 pt/s and
60 fps in the full bell its borders moved up to **4.09 pt/frame** and the right border reversed
**16** times, which is the visible sarandeo. The continuous map holds both borders perfectly still
there (**0.0000 pt/frame, 0 reversals**) and moves them monotonically elsewhere; the end flanks
reach `max_scale - 1 = 1.2x` the pointer speed, the exact `1x` bound only holds for
`max_scale <= 2` (documented and asserted as `<= 1.2x`).

Pointer mode has no ambient `1.12` growth. At 15 items and 24 pt that gives a `52.8` pointwise peak,
a `6.336` rise, `28.136` headroom, a `65.136` window and a `430` rest row — the last is identical
in both modes, so only the pointer-inside behaviour differs:

| measure | centred | pointer |
|---|---|---|
| peak / rise | `24 × 2.2 × 1.12 = 59.136` / `7.09632` | `24 × 2.2 = 52.8` / `6.336` |
| window | `72.23232` | `65.136` |
| surface, 15 items | `569.968` | `530.8` |
| surface, 30 items | `1033.168` | `950.8` |

The full bell moves the first and last drawn edges out by the bell's whole area per side,
`A/2 · L = 50.4`, so the full-bell pill is exactly `c − 265.4 .. c + 265.4`, width `530.8`:
`430 + 2 × 50.4`. The surface is sized from that area, not from a per-pointer scan. At the item
centres the display-relative pill is:

| item | left | right | width |
|---|---|---|---|
| 4..=12 | `c − 265.4` | `c + 265.4` | `530.8` |
| 3 / 13 | `c − 264.8372` / `c − 265.4` | `c + 265.4` / `c + 264.8372` | `530.2372` |
| 2 / 14 | `c − 254.998` / `c − 265.4` | `c + 265.4` / `c + 254.998` | `520.398` |
| 1 / 15 | `c − 229.1607` / `c − 265.4` | `c + 265.4` / `c + 229.1607` | `494.5607` |

Only the near border contracts at an end; the far one stays at the full-bell edge. The mapped
width is the interval average of the bell, so its peak is `52.32` (not the `52.8` pointwise peak)
and the widest gap is `8.7976`; no icon is narrower than the rest `24`, and no gap narrower than
the rest `4`.

The motion is one gain, not per-icon smoothing. `aim` starts a 150 ms `EASE_OUT` ramp to `g = 1`
on entry and, on exit, keeps the last pointer position and ramps to `g = 0` over
`OMN_DOCK_OUT_MS` after the usual grace; only `g` is animated, the pointer is raw, and every
bound value is snapped from the map each frame. That also removes the old per-icon springs: a
headless release `Runtime` stepping 6,000 frames at 60 fps costs **63.6 µs/frame** for the pointer
row, against **112.5 µs/frame** for the old sampled rule (earlier harness) and **102.9 µs/frame**
for the centred row in the same current harness. The input band unions the live pill, icons and
rise with the *rest* pill, so a pointer that enters on the 7 pt padding at either end stays armed
while the near border slides away; at rest the band is exactly the pill.

### The way out

The exit is a grace plus two returns. `Timing` holds one set per dock, so a test can pin the old
values; the live dock reads the three temporary `TODO(config)` switches:

| switch | default | range | role |
|---|---|---|---|
| `OMN_DOCK_EXIT_DELAY_MS` | 120 | 0..=1000 | input band armed and row held after the pointer leaves |
| `OMN_DOCK_OUT_MS` | 150 | 20..=2000 | bell and slide back to rest (99 %) |
| `OMN_DOCK_BASE_OUT_MS` | 200 | 20..=2000 | shared 1.12 -> 1 expansion back to rest (99 %) |

The entry (150 ms) is untouched. In the centred row Rune's `Rect` binding has one animation for
both directions, so the pill's rect still uses the 150 ms entry curve both ways and the band's
rect is instant both ways; the grace lives entirely in the hover, which is why the whole rest
waits, not just the input region. In pointer mode the single gain eases back to `0` over
`OMN_DOCK_OUT_MS` after the same grace, and there is no separate base return because there is no
ambient expansion.

Measured by `the_exit_reaches_ninety_percent_within_the_target`, on a controlled 1 ms clock, from
`pointer_leave()` until icon 8's *drawn* scale (bell times expansion) is 90 % of the way from the
peak `2.464` back to `1`:

| timing | grace | out / base out | to 90 % |
|---|---|---|---|
| new default | 120 ms | 150 / 200 ms | **232 ms** |
| old grace, new curves | 350 ms | 150 / 200 ms | 462 ms |
| original | 350 ms | 215 / 344 ms | 514 ms |

The 232 ms figure leaves 68 ms of margin under the 300 ms target. The original 560-700 ms estimate
was the time to *fully* quiet (99 %): 90 % arrives midway through both tweens, hence the measured
514 ms. The input region stays armed for exactly the grace: `the_band_disarms_on_the_grace_boundary`
steps a 1 ms clock and finds the pointer released on the 120th millisecond, with the band's rect at
its rest target that frame (`Anim::INSTANT`), so it stops taking clicks 120 ms after the pointer
leaves. The row keeps descending after the region has closed.

The anti-flicker worst case is a pointer that enters and leaves through the top of the surface,
where the peak band ends exactly at `y = 0`. `anti_flicker_holds_up_to_the_default_grace` runs five
20-200 ms leave/re-enter cycles at that edge:

| grace | jitter covered with no disarm | first disarm |
|---|---|---|
| 120 ms | 20-100 ms (zero disarms) | exactly 120 ms |
| 350 ms | 20-200 ms (zero disarms) | > 200 ms |

A gap of exactly 120 ms is the boundary, not a flicker: the leave timer and the re-entry land on
the same millisecond, so either ordering is defensible; there is no arm/disarm chatter, and every
gap over the grace disarms once per cycle. Covering 200 ms absences needs a grace above 200 ms
(220 ms leaves a frame of margin); the default keeps the snappier 120 ms and accepts that a
pointer gone longer than that restarts from rest, which is the honest trade. A shorter lateral
delay would need either two hit regions (pill + headroom) with different `hover_delays` or a
custom timer in state, because `hover_delays` is a static element property that never sees where
the pointer left; the gain over 120 ms does not pay for the extra wake and the second region.

Six snapshots (`dock-exit-0`, `-60`, `-120`, `-180`, `-240`, `-300`) freeze the real runtime with a
1 ms clock. At 0 and 60 ms the row is still at the peak (the images are byte-identical), 120 ms is
the last grace frame, then it descends; at 300 ms it is at rest.

### Cost of the curve

Measured on the release build (`target/release/omn-dock`, opt-level 3) at 15 items and 24 pt, mode
A, with niri and the packaged bar running. The CPU is `/proc/<pid>/stat` ticks for the **whole
process**: both overlays, not per surface. The first 3.6 s sample read 37.5 %; three 5 s samples
per point later gave a median of 26.2 % for the same two-display case, so treat the absolute number
as load-dependent (±20 %) and the comparisons as the signal. Each sample starts 0.8 s after launch
and lasts 5 s.

| profile | displays | items | CPU, one core | CPU per frame |
|---|---|---|---|---|
| release | eDP-1 (scale 1.5) | 5 | 11.4 % | 1.9 ms |
| release | eDP-1 | 15 | 19.4 % | 3.2 ms |
| release | eDP-1 | 30 | 21.6 % | 3.6 ms |
| release | both (eDP-1 1.5 + HDMI-A-1 1) | 5 | 22.0 % | 3.7 ms |
| release | both | 15 | 26.2 % | 4.4 ms |
| release | both | 30 | 31.2 % | 5.2 ms |
| debug | both | 15 | 94.0 % | 15.7 ms |

The two-display figure is a worst case: the internal sweep drives both docks, while a real pointer
is only over one display, so the other dock stays at rest. A per-frame price of 3-5 ms against the
16.7 ms budget sounds cheaper than 26-37 % of a core because it is paid every frame for as long as
the pointer moves. At rest the overlay commits nothing and registers no poll: idle is 0.00 % (9 -> 9
ticks over 5 s) and the post-sweep rest is 0.00 %.

The sweep produced one commit per surface per frame, 30 per half second on each = 60.0 fps, and its
per-half-second histogram is flat from the first item to the last. `WAYLAND_DEBUG=client` shows one
`damage_buffer` per commit; after start-up's full-surface damage they are about `469x102` at a
moving x offset on the scale-1.5 output, whose buffer is `855x108`. The damage is not the whole
width (the resting ends are left out) but it is nearly the whole height, because the magnified icons
rise into the transparent headroom. Rune tracks the changed band; the buffer itself is always the
full worst-case surface.

The cost is mostly fixed per animated frame, not per square. Going from 5 to 30 items (6x the icons
and a 4x wider surface) costs 1.9x on one display, so the Vulkan present, the surface commit and
the layout pass dominate; the extra `Live` tracks and glyphs are a smaller share. Text is the
placeholder's, not the real dock's.

**What could be avoided, without changing a drawn pixel** (not implemented):

- Bind only the icons inside the cosine bell. The rest ends are exactly at `1.0` and Rune already
  leaves them out of the damage, yet the view binds all 15 icons twice (slide + bell) and steps 31
  tracks every frame. A static end plus a live bell would cut that to about 9 tracks and 7 hit
  rectangles. From the 5 vs 15 slope, expect roughly 20-30 % of the one-display sweep CPU
  (~0.5-1 ms/frame); it must be measured, and the first icon entering the bell has to start from
  rest without a snap.
- Do not count both displays in the measurement: in real use only the dock under the pointer
  animates. This is a measurement fix, not a dock change, and it halves the reported number.
- A per-frame cap at 30 fps while the row moves sub-pixel distances would save the last frames of
  the exit, but it changes how the motion looks, so it is not on the table.

These are `wl_surface.commit` counts from `WAYLAND_DEBUG=client` and `/proc/<pid>/stat` ticks
sampled around each phase. The mouse was never moved: the sweep is driven inside the process. The
packaged bar and `omn-dock-ags` were not touched.

### Snapshot lesson

A headless `--snap` renders a single frame, and a `Live` snapped before the tree attaches only
reaches the paint on the next frame: the first captures of every scene came out at rest. The
scenes therefore mark themselves with `backdrop`, and the view paints the settled pose directly
for a captured scene (plain `scale`/`offset`/rects) while the live dock keeps the bindings. This
is the "debug snapshot of a live curve" risk above, met in practice.

The scene table pins a fresh `Dock` rather than mutating one: the per-icon `Live`s are sized from
the item count, and a scene that only swapped the geometry left a 30-item row writing past the 15
`Live`s it had. `every_scene_resizes_the_row` now reads that invariant before any capture. Twenty-five
scenes are committed: 15 items at rest, on item 8, item 2 and item 15; 20 and 32 pt around the 24
default; 5 items (rest and centre) plus the 30-item rest row; the six `dock-exit-*` frames; the
eight `dock-pointer-*` poses on the 530.8 wide surface; and `dock-glass`/`dock-blur`.

An exit frame cannot use the snapped `Live`s (they would show the rest target), so its scene runs a
real headless `Runtime` on a 1 ms clock and freezes the presented rects into `Dock::capture`; the
view paints that pose directly. The frame is the genuine animated state, not a second easing
implementation. `the_exit_scenes_descend_from_the_peak_to_rest` guards the sequence, and the
0/60 ms captures are byte-identical because the 120 ms grace holds the peak.

### Glass and blur

Two opt-in switches (`TODO(config)`) change the pill's fill without touching geometry:

| switch | fill | border | compositor |
|---|---|---|---|
| unset | dark panel, `oklcha(0.20, 0.012, 265, 0.86)` | `oklcha(0.32, …, 0.72)` | none |
| `OMN_DOCK_GLASS=1` | white at 18 % | white at 30 %, 1 pt | none |
| `OMN_DOCK_BLUR=1` | white at 18 % | white at 30 %, 1 pt | `WindowBackdrop::Blur` |

The blur request goes through Rune's Wayland backdrop (`ext_background_effect_v1`, with
`org_kde_kwin_blur_manager` as the fallback). niri 26.04 advertises the protocol, and
`WAYLAND_DEBUG=client` shows the dock requesting `set_blur_region` on both layer surfaces. niri
applies the effect only to a namespace whose `layer-rule` sets `blur true` (the user's rules
already do this for `walker` and `waybar`), so without a matching rule the request is accepted and
invisible. The rule is below; it is **not applied** (the user's `rules.kdl` is untouched):

```kdl
// Not applied. The dock's layer namespace is `omn-dock`; enable only after a visual check.
layer-rule {
    match namespace="^omn-dock$"
    blur true
}
```

`dock-glass` and `dock-blur` snapshots pin the fill against the fixed snapshot backdrop. A headless
frame has no compositor behind it, so the blur itself has no pixels: the two PNGs are byte-identical
and `dock-blur` documents the fill the blur sits behind, not a simulated blur.

