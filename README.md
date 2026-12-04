# omn-bar

A frosted top bar for the [niri](https://github.com/YaLTeR/niri) compositor, built with
[Rune](https://github.com/anomalyco/rune).

One `wlr-layer-shell` surface per display, anchored to the top edge and full width, reserving its
height so maximized windows and tiled columns start below it instead of underneath. It draws the
workspaces, the focused window's title and a clock, plus whatever items `items.jsonc` adds, with a
translucent tint over compositor blur where the compositor offers it.

## Requirements

- Linux with a Wayland compositor that supports `zwlr_layer_shell_v1`. niri is the tested one;
  other wlroots compositors and KDE are untested.
- `niri msg` on `PATH`: workspaces, the window title and workspace clicks go through niri's IPC.
- Rust 1.99.1 through rustup (`rust-toolchain.toml` pins it), or Nix.

## Build

```sh
nix develop          # runtime libraries and the pinned toolchain
cargo build --release

# or the package directly
nix build .#omn-bar
nix run .#omn-bar
```

The Nix package bundles the runtime libraries the windowing, graphics and font backends load:
Wayland, X11, GL/EGL, the Vulkan loader, fontconfig and FreeType. GPU drivers and Vulkan ICDs come
from the host system. On systems where adapter detection needs help, set `VK_ICD_FILENAMES` (or
`VK_DRIVER_FILES`) and `WGPU_BACKEND` in the bar's environment.

## Run

```sh
target/release/omn-bar          # or ./result/bin/omn-bar after nix build
```

It runs windowless: there is no window to close, so `Ctrl+C` stops it. With `LD_LIBRARY_PATH`
unset it still starts, because the Nix wrapper supplies the libraries; a plain `cargo` build needs
`nix develop` or an equivalent environment.

The bar's own items and the programs they launch (`niri`, `walker`, `omynix-menu`, whatever
`on_click` names) must be on the `PATH` the compositor gives its children. Nothing else is bundled.

## Battery

The battery sits at the far right and is drawn rather than set in a font: a rounded outline, a
terminal, a fill proportional to the charge, and a bolt while charging (pulsing) or plugged in
(static). A full battery is drawn complete and still. It appears only when the machine has a
system battery.

It is read from `/sys/class/power_supply` every five seconds, off the frame loop. Supplies are
classified by their `type`, never by a fixed `BAT0` or `AC` name, and peripherals whose `scope` is
`Device` are ignored. Several batteries are one reading: capacity is weighted by their full
charge, power is summed, and any charging battery marks the whole machine as charging. If
`power_now` is missing, current times voltage stands in for it.

The tooltip shows the power and the percentage (`5.0W↓ 85%`; the arrow points up while charging
or plugged in). At 20% or less the drawing turns to the warning colour, and at 10% or less to the
critical one. A watts-only update does not redraw a resting bar, but it does refresh an open
tooltip.

The module's snapshots live in `snapshots/`, and this regenerates them:

```sh
for s in 85 15 5 charging plugged full; do
  cargo run -- --scene "battery-$s" --snap "snapshots/battery-$s.png" \
    --crop battery --scale 2 --at 0.5
done
```

## Control

```sh
omn-bar show
omn-bar hide
omn-bar toggle
omn-bar status
```

The client talks to the running bar over `$OMN_BAR_SOCKET`, else
`$XDG_RUNTIME_DIR/omn-bar.sock`. Every command prints the state it left (`shown` or `hidden`), so a
script can read it. Exit codes: `0` answered, `1` nothing listening or no socket to reach, `2`
unknown command.

Hiding fades and lifts the bar as one block, then unmaps each surface, which is what makes the
compositor give the reserved height back; showing remaps at once and brings the space and the bar
back the same way. One socket moves every display together. Without `XDG_RUNTIME_DIR` and without
`OMN_BAR_SOCKET` the bar runs without a socket, and clients exit `1`.

A niri binding:

```kdl
Mod+Shift+ArrowUp { spawn "omn-bar" "toggle"; }
```

## Configuration

Every file is read at start-up, written with defaults on the first run, and followed while the bar
runs. Deleting `items.jsonc` falls back to the three items compiled into the bar.

### Colours

`~/.config/omynix/apps/omn-bar/colors.jsonc`, or `$OMN_BAR_COLORS`. The file is read as JSONC:
`//` and `/* */` comments and trailing commas are accepted, and the shipped file documents each
key where it sits.

```jsonc
{
  // The bar's glass tint; without alpha it takes the glass alpha (0.42 with blur, 0.78 without).
  "background": "#151619",
  "base": "#eff0f2",
  "accent": "#4392f7",
  "variant": "#a2a5aa",
  "heading": "#becdd4"
}
```

`#rgb`, `#rrggbb` and `#rrggbbaa` all parse. A `background` without alpha takes the glass alpha for
the current mode, so the blur still shows through; an `#rrggbbaa` one keeps its own. `heading` is
optional and falls back to `base`; the centre date and, unless `app_ink` overrides it, the window
title draw with it. A missing key or a colour that does not parse keeps that part's built-in colour
and prints one warning. A palette generator (matugen, pywal) can write the file from the desktop's
theme and the bar follows without a rebuild. The battery adds five optional keys: `battery` (the
normal ink, falling back to `base`), `battery_warning`, `battery_critical`, `battery_charging`,
and `battery_bolt` (the bolt, also falling back to `base`).

### App names

`~/.config/omynix/apps/omn-bar/apps.jsonc`, or `$OMN_BAR_APPS`. The pill's title goes through an
ordered rule list: the first glob that matches the whole `app_id` wins, `*` stands for any run of
characters, and matching ignores case. A rule sets the name, and `italic` opts that one into the
italic face; every other name stays upright. `icon` names an SVG in the `icons/` folder beside
this file, which the title half paints in its ink before the name.

```jsonc
{
  "rules": [
    { "match": "ai.opencode.desktop", "name": "Opencode Desktop", "icon": "opencode" },
    { "match": "*firefox*", "name": "Firefox", "italic": true }
  ]
}
```

The icon is `icons/opencode.svg` beside `apps.jsonc` here; the `.svg` suffix is optional in the
rule. A missing file prints one warning and the name shows alone.

Put a specific rule before a general one, or the general one claims the id. Without a matching
rule the name is derived from the id: a `.desktop` suffix, the domain-like segments and a generic
last word (`Client`, `Desktop`) drop, `-` and `_` become spaces, and each word keeps its
capitalisation. So `com.mitchellh.ghostty` reads `Ghostty`, `dev.zed.Zed` reads `Zed`, and
`ai.opencode.desktop` reads `Opencode`.

### Items

`~/.config/omynix/apps/omn-bar/items.jsonc`, or `$OMN_BAR_ITEMS`. JSONC: `//` and `/* */`
comments and trailing commas are accepted.

```jsonc
{
  "left": [
    { "builtin": "square-terminal", "on_click": ["rio"] },
    { "builtin": "clock-4", "on_click": ["gnome-clocks"], "tooltip": "Clocks" }
  ],
  "center": [],
  "right": [
    { "svg": "~/icons/battery.svg", "size": 15, "ink": "accent",
      "on_click": ["gnome-power-statistics"] }
  ]
}
```

Each item names a drawing with `builtin` (one compiled into the bar: `square-terminal`, `clock-4`,
`calendar-days`) or `svg` (a path to your own, `~` is your home), and may set:

- `size`: in points, 15 when left out.
- `ink`: the palette colour it takes, `base` (default), `accent`, `variant` or `heading`.
- `on_click`: the program and arguments a click runs.
- `tooltip`: the bubble drawn under the bar while the pointer rests on the item.

A bad item is skipped with one warning and the rest of the region still draws.

## Blur on niri

The bar asks for `ext_background_effect_manager_v1` blur under a translucent tint. niri turns on
xray as soon as a surface blurs (it blurs the wallpaper instead of the windows underneath) and adds
grain over the blur, which reads as static on a bar. A layer rule fixes both:

```kdl
layer-rule {
    match namespace="^omn-bar$"

    background-effect {
        xray false
        noise 0.0
    }
}
```

Compositors without behind-window blur draw the tint alone, a little denser so content stays
readable. `RUNE_SYSTEM_MATERIAL=off` forces that path.

## Built with Rune

`Cargo.toml` pins `anomalyco/rune` at
`efdfd97e11b2c22120014f495cb4ef3c198f9719`. Cargo does not inherit `[patch.crates-io]` from a
dependency, so the eight patched crates sit in this crate's manifest at the same rev; bump them
together. `8fd139591` on `dev` does not compile (a duplicate `Gradient` re-export in `rune-core`),
which is why the pin stops one commit short of it.

## Licence

MIT for the crate. The three icons in `icons/` are Lucide drawings under the ISC licence; see
`icons/LICENSE`.
