# Battery signals: palette ink, a connected bolt, and a low-charge blink

Date: 2026-12-04
Status: approved

This supersedes the colour, bolt and warning parts of
[`2026-12-03-battery.md`](2026-12-03-battery.md). The reader, aggregation and the drawn body
stay as they are.

## Intent

Make the battery read as part of the bar's palette instead of as a traffic light. The fill still
shows the charge; the bolt now says whether the machine is connected; a blink says the charge is
low. Green, amber and red leave the module. The user chooses which palette token colours the
battery, and how the low-charge blink behaves, in a new `battery.jsonc`.

The drawing also takes a step toward the macOS battery indicator: the outline and terminal are
slightly translucent, and the bolt is a dark knockout inside a thin ink stroke rather than a
solid light glyph. That keeps the bolt legible over both the accent fill and the empty body.

## Why

- The green plugged colour and the amber/red warning colours are the only colours in the bar
  that do not come from `colors.jsonc`'s palette vocabulary. They pull the module out of the
  theme and clash with a generated palette.
- The bolt already exists and already means "power is coming in". Using it for connection is
  more direct than a colour, and leaves colour free for the palette.
- Urgency is better carried by motion than by a second palette. A blink with a faster period and
  a deeper dim at a lower charge is legible without adding another colour.
- A separate file keeps colour choices (palette names) different from behaviour choices
  (thresholds, periods and opacities), and lets the battery grow without crowding
  `colors.jsonc`.
- A dark bolt with a thin ink outline reads on the accent fill and on the empty body, which lets
  the bolt fill be the bar's own background instead of a third battery colour.

## Goals

- One ink token for the outline, terminal and bolt stroke; one fill token for the capacity fill.
- Both tokens name a key in `colors.jsonc`: `base`, `accent`, `variant` or `heading`.
- The ink is drawn at a configurable alpha (`ink_alpha`, default 0.75); the capacity fill stays
  solid.
- The bolt is a dark knockout filled with the clock pill's background (`clock_fill`) and stroked
  with the same ink as the battery outline, about 0.7 pt, so it reads over the fill and over the
  empty body.
- A visible bolt whenever the machine is connected: `Charging` pulses it, `Plugged` and `Full`
  draw it still. `Discharging` draws no bolt.
- A blink while discharging at or below a configured capacity, with a period and an opacity per
  threshold; the lowest matching threshold wins.
- Under reduced motion the battery holds the matching threshold's opacity instead of looping.
- `Full` still draws a complete fill and no fill motion.
- A new `battery.jsonc` with defaults, first-run documentation, validation warnings and live
  reload, mirroring `colors.jsonc`.
- No new dependency, no unsafe.

## Non-goals

- Changing the sysfs reader, the status mapping or the aggregation.
- Changing the body geometry or the tooltip's power/capacity text.
- A third colour token for the bolt fill; it reuses the clock pill's `clock_fill`.
- Blinking while connected. The bolt already carries that state.
- An escape hatch that blinks despite reduced motion. The system preference is honoured.
- Animating the low blink in headless snapshots; a snapshot is one frame of a live loop.

## Anti-goals

- A module that still needs a warning/critical/charging colour to be understood.
- A config file that silently accepts a token it cannot resolve.
- A bolt that disappears over the fill because ink and fill resolved to the same colour.
- A bolt that disappears on the empty body; the ink stroke prevents that.

## Approaches

1. **Translucent fill.** Ink for outline, terminal and bolt; the fill is the same ink at a
   configurable alpha. Truly one colour and palette-native, but the fill loses the solid
   "ink bar" look and adds an alpha knob that is really a colour decision.
2. **Two palette tokens (chosen).** `ink` at `ink_alpha` for the outline, terminal and bolt
   stroke; `fill` for the solid capacity fill. The bolt's interior is the clock pill's
   `clock_fill`, so it reads as a macOS-style knockout, and the ink stroke keeps it legible on the
   empty body.
3. **Solid base fill, dark bolt.** Rejected: with ink and fill the same colour the bolt needs a
   third token or a track behind it, which changes the drawing more than needed.

Option 2 was picked in the design conversation.

## Configuration

### File

- `$OMN_BAR_BATTERY` when set and non-empty, else
  `~/.config/omynix/apps/omn-bar/battery.jsonc`.
- Read as JSONC through the existing `jsonc::normalize`, like `colors.jsonc`.
- Missing at start-up: write the documented default file, then use the defaults.
- Removed while running: fall back to the defaults but do not recreate the file behind the
  user's back, matching the palette watcher.
- Reloaded when its modification time or length changes, on the existing 2 s config poll.

### Schema

```jsonc
{
  // Palette token for the outline, the terminal and the bolt stroke:
  // "base", "accent", "variant" or "heading".
  "ink": "base",

  // Palette token for the capacity fill. Same tokens as "ink".
  "fill": "accent",

  // Multiplies the ink token's own alpha. 1.0 is fully opaque.
  "ink_alpha": 0.75,

  // While discharging, blink at or below each capacity. The lowest matching
  // threshold wins; "period" is seconds per cycle and "opacity" is the dim
  // point of the loop (and the static point under reduced motion).
  "blink": [
    { "at": 20, "period": 2.0, "opacity": 0.35 },
    { "at": 10, "period": 1.0, "opacity": 0.18 }
  ]
}
```

Defaults: `ink = base`, `fill = accent`, `ink_alpha = 0.75`, blink
`[{ at: 20, period: 2.0, opacity: 0.35 }, { at: 10, period: 1.0, opacity: 0.18 }]`.

### Validation

- A token is compared case-insensitively. An unknown token prints one warning and keeps that
  field's default; the rest of the file still applies.
- A missing `ink` or `fill` keeps its default. A missing `blink` keeps the default rules; an
  explicit empty list means no blink.
- `ink_alpha` must be numeric; it is clamped to 0.1..=1.0. An invalid value prints one warning
  and keeps 0.75.
- A blink entry needs an integer `at` in 0..=100 and a positive numeric `period`. Invalid
  entries print one warning and are skipped. A valid period is clamped to 0.3..=60 seconds, so a
  typo cannot strobe.
- `opacity` is optional, default 0.35, clamped to 0.0..=1.0. An invalid value warns and keeps
  the default; the entry still applies.
- Rules are matched by `capacity <= at`; the matching rule with the smallest `at` wins. Equal
  `at` values keep the first listed.
- The contrast warning compares the two tokens' **resolved colours** in both the light and dark
  themes, not just the token names, so `heading` falling back to `base` and a generated palette
  with `accent == base` are caught. It runs at start-up and on reload, prints once per file load,
  and never refuses the configuration.
- Unknown keys are ignored, as in `colors.jsonc`, so a richer file still loads.
- Any read or parse error keeps the last good configuration and prints one warning.

## Visual model

| Status | Fill | Bolt | Blink |
| --- | --- | --- | --- |
| `Discharging` | capacity, animated | none | loop between the rule's opacity and 1.0; static at that opacity under reduced motion |
| `Charging` | capacity, animated | yes, pulsing | no |
| `Plugged` | capacity, animated | yes, still | no |
| `Full` | 100 %, no fill motion | yes, still | no |

- Outline, terminal and bolt stroke use the `ink` token with its alpha multiplied by
  `ink_alpha`. The interior capacity fill uses the `fill` token at full opacity.
- The bolt's interior is the clock pill's `clock_fill`, drawn as the fill of the closed bolt
  polygon; the stroke is the same ink as the battery outline, about 0.7 pt, round caps and joins.
  The stroke is what keeps the dark fill readable on the empty body.
- The blink is the whole row's opacity. With motion allowed it is
  `LoopSpec::opacity(period, 0.0, opacity, 1.0)`; with reduced motion the row is held at
  `opacity` with `El::opacity`, not with a loop. It applies only while discharging, so it never
  fights the charging bolt's pulse.
- `Full` continues to draw a complete fill with `Spring::NONE`; the still bolt is the only
  addition.
- The tooltip stays `{power}W{arrow} {capacity}%`. The arrow is `↓` while discharging and `↑`
  while connected (`Charging`, `Plugged`, `Full`), so it agrees with the bolt.

## Code shape

- `src/battery/config.rs`, declared by `battery.rs`, holds:
  - `Token { Base, Accent, Variant, Heading }` with `parse` and `color(&Colors)`.
  - `Blink { at: u8, period: f32, opacity: f32 }` and
    `Config { ink: Token, fill: Token, ink_alpha: f32, blink: Vec<Blink> }` with `Default`.
  - `path`, `load`, `read`, `stamp`, `from_json`, `blink_rule(capacity, &Config)`.
  - `blink_rule` returns the smallest matching `at`'s rule, or `None`.
  - `contrast_warning(&Config, &Palette) -> Option<String>` resolves both tokens in both themes
    and reports the first collision.
- `battery::view(reading, colors, config, reduced_motion, t)` resolves the two tokens through
  `Colors`, fills the bolt with `clock_fill`, and applies the blink or the static dim to the
  whole row.
- `Bar` gains `battery_config: battery::config::Config`. `init` seeds it with `Default`.
- `main` loads it next to the palette, merges its warnings (including the contrast warning), and
  fills the `Bar` in the per-display initializer. `view` passes `cx.is_reduced_motion()`.
- `watch_config` gains the battery path and stamp and calls `reload_battery_config`, which updates
  every bar or falls back to the defaults when the file is gone.
- `palette.rs` drops `battery`, `battery_warning`, `battery_critical`, `battery_charging` and
  `battery_bolt` from `Palette`, `Colors`, `colors()`, `FIRST_RUN`, `from_json` and the tests.
  Files that still contain those keys keep loading; unknown keys are ignored.

## Repaints and animation

- The provider's rules do not change: a capacity or status change rebuilds the view, which is
  exactly when a blink threshold or the bolt can change.
- The blink is a loop or a static opacity, not a poll or a repaint. No provider change is needed
  to animate it.
- Fix the hover case while here: refresh an open tooltip only when the reading actually changed,
  `repaints(old, next) || (s.battery.hovered && old != next)`, so an idle hover does not restart
  the spring, the bolt pulse or the blink every five seconds.

## Tests

- Config: defaults; whole file; partial file; unknown token warns and defaults; invalid
  `ink_alpha` warns and defaults; invalid blink entry warns and is skipped; invalid `opacity`
  warns and keeps its entry; missing `blink` uses defaults while `[]` disables it; period and
  opacity clamping; lowest matching threshold wins (20/10 boundaries); path precedence with
  `OMN_BAR_BATTERY`; first-run file parses with no warnings.
- Contrast warning: `ink: base` with `fill: heading` and no `heading` in the palette warns
  (both resolve to `base`); a palette that sets `accent == base` warns; distinct colours do not.
- Battery: `blink_rule` at 21/20/11/10/0, including the returned opacity; bolt visibility for
  every status, including `Full`; token resolution against a palette; hover repaint equality.
- Palette: remove the five keys from the key-coverage and first-run tests; add a test that an old
  file containing `battery_charging` still loads and ignores it.
- Headless scenes: regenerate the six existing `battery-*` snapshots; `battery-full` now shows a
  still bolt and the low scenes pick a blink phase with `--at`. Add `battery-low` only if the
  existing 15/5 scenes do not show the blink legibly.

## Documentation

- README's battery section: the new signal model, `battery.jsonc`, the token names,
  `ink_alpha`, the outlined dark bolt, the discharging-only blink, reduced motion, the connected
  tooltip arrow, and the snapshot command.
- README's colour section: remove the five battery keys and point to `battery.jsonc`.
- The first-run `colors.jsonc` comment block loses the battery keys; the new `battery.jsonc`
  documents the choices where they sit.
- The old design note keeps its history; the new note is the current signal design.

## Migration

A user's existing `colors.jsonc` may still contain the five removed keys. They are ignored, so
the bar starts; the user moves any custom battery colours into `battery.jsonc` token names. The
first run writes `battery.jsonc` with the defaults, so the discoverable path exists on every
machine.

## Left to the builder

- Module layout inside `src/battery/config.rs` and the exact helper names, as long as the public
  surface stays `Config`, `Blink`, `Token`, `path`, `load`, `read`, `stamp`, `blink_rule` and
  `contrast_warning`.
- Whether the blink loop sits on the row or on a wrapper that excludes the hover target; the row
  is the intended default.
- The exact bolt stroke width (0.7 pt is the starting point); `clock_fill` is used as configured,
  alpha included.
- The exact snapshot phase for the low scenes, once the loop is visible.
- Wording of warnings, kept in the project's existing style.

## Revision after approval

The bolt's interior was changed from the bar's translucent tint to the clock pill's opaque
`clock_fill`, so the knockout reads solid dark like the time pill instead of picking up the
blurred bar background. The view no longer takes a `tint`; it reads `Colors::clock_fill`.
