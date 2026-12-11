# omn-shell

A desktop shell for [niri](https://github.com/YaLTeR/niri), built with
[Rune](https://github.com/anomalyco/rune). Today it holds one component, `omn-bar`.

## omn-bar

A frosted top bar for niri: one `wlr-layer-shell` surface per display, anchored to the top edge
and full width, reserving its height so maximized windows and tiled columns start below it
instead of underneath. It draws the workspaces, the focused window's title, a clock, two inset
CPU and RAM wheels, the Wi-Fi fan and the battery, plus whatever items `items.jsonc` adds, with a
translucent tint over compositor blur where the compositor offers it.

## Requirements

- Linux with a Wayland compositor that supports `zwlr_layer_shell_v1`. niri is the tested one;
  other wlroots compositors and KDE are untested.
- `niri msg` on `PATH`: workspaces, the window title and workspace clicks go through niri's IPC.
- Rust 1.99.1 through rustup (`rust-toolchain.toml` pins it), or Nix.

## Build

```sh
nix develop          # runtime libraries and the pinned toolchain
cargo build -p omn-bar --release
cargo test --workspace

# or the package directly
nix build .#omn-bar
nix run .#omn-bar
```

The Nix package bundles the runtime libraries the windowing, graphics and font backends load:
Wayland, X11, GL/EGL, the Vulkan loader, fontconfig and FreeType. GPU drivers and Vulkan ICDs come
from the host system. On systems where adapter detection needs help, set `VK_ICD_FILENAMES` (or
`VK_DRIVER_FILES`) and `WGPU_BACKEND` in the bar's environment.

`scripts/verify-snapshots.sh` renders every capture in `crates/omn-bar/snapshots/` with the
commands below, checks them against `crates/omn-bar/snapshots/SHA256SUMS` and exits non-zero on
any diff. Run it inside `nix develop` after a visual change; it finds the repository root, so it
works from the root and from `crates/omn-bar`.

## Run

```sh
cargo run -p omn-bar            # or target/release/omn-bar, or ./result/bin/omn-bar
```

It runs windowless: there is no window to close, so `Ctrl+C` stops it. With `LD_LIBRARY_PATH`
unset it still starts, because the Nix wrapper supplies the libraries; a plain `cargo` build needs
`nix develop` or an equivalent environment.

The bar's own items and the programs they launch (`niri`, `walker`, `omynix-menu`, whatever
`on_click` names) must be on the `PATH` the compositor gives its children. Nothing else is bundled.

## Battery

The battery sits at the far right and is drawn rather than set in a font: a rounded outline, a
terminal, a fill proportional to the charge, and a bolt while the machine is connected. The
outline, terminal and bolt stroke use the `ink` palette token at `ink_alpha`; the fill uses the
`fill` token and stays solid. The bolt itself is a dark knockout filled with the clock pill's
background (`clock_fill`) and outlined in the same ink, so it reads over both the fill and the
empty body. `Charging` pulses it; `Plugged` and `Full` draw it still, with no fill motion at
`Full`. It appears only when the machine has a system battery.

It is read from `/sys/class/power_supply` every five seconds, off the frame loop. Supplies are
classified by their `type`, never by a fixed `BAT0` or `AC` name, and peripherals whose `scope` is
`Device` are ignored. Several batteries are one reading: capacity is weighted by their full
charge, power is summed, and any charging battery marks the whole machine as charging. If
`power_now` is missing, current times voltage stands in for it.

The tooltip shows the power and the percentage (`5.0W↓ 85%`); the arrow points down while
discharging and up whenever the machine is connected. While discharging at or below a configured
capacity the module blinks between that rule's opacity and 1.0. A lower threshold can blink
faster and deeper, and the lowest matching threshold wins. Reduced motion holds the matching
opacity instead of blinking. A watts-only update does not redraw a resting bar, but it does
refresh an open tooltip.

The colours and the blink live in
[`battery.jsonc`](#battery-signals), beside `colors.jsonc`.

The module's snapshots live in `crates/omn-bar/snapshots/`, and these regenerate them:

```sh
for s in 85 charging plugged full; do
  cargo run -p omn-bar -- --scene "battery-$s" --snap "crates/omn-bar/snapshots/battery-$s.png" \
    --crop battery --scale 2 --at 0.5
done
for s in 15 5; do
  cargo run -p omn-bar -- --scene "battery-$s" --snap "crates/omn-bar/snapshots/battery-$s.png" \
    --crop battery --scale 2 --at 2.0
done
```

## Network

The Wi-Fi indicator sits immediately left of the battery and is drawn, not typeset: a dot and
three concentric arcs. The arcs light as signal bars (0–100: three at 67 or more, two at 34, one
above zero), and light outward one at a time while an attempt connects; reduced motion holds a
static frame. Disconnected or Wi-Fi off is a dimmed fan with a diagonal slash; Ethernet alone is a
drawn cable; limited connectivity or a captive portal keeps the fan and adds a warning mark.

Hovering shows `SSID (5.2 GHz)` and, on the next line, the interface's current rate
(`⇣1.2 MB/s  ⇡34 kB/s`); Ethernet shows the rate alone, and no network reads `Disconnected`. The
rate comes from `/sys/class/net/<iface>/statistics` while the tooltip or the panel is open, never
from a resting bar.

Clicking the indicator opens the panel below it, on the display whose bar was clicked. The header
has the `Wi-Fi` title and a switch for `WirelessEnabled`; the current network gets a row with the
fan, the SSID, a check and `Disconnect`. Opening scans once and then follows
`AccessPointAdded`/`AccessPointRemoved`; rows are deduplicated by SSID (the strongest AP wins)
and empty SSIDs are hidden. The list is split into `Known networks` (saved profiles minus the
current one; in range first by signal, then the dimmed out-of-range ones by name) and `Available
networks` (the scan minus the current and known SSIDs, by signal). A lock marks protected
networks. Saved rows add `Forget`, which asks for a second press before deleting the profile.

Known and open networks connect on click, including a saved profile with no access point in
range. A new protected network expands a password field (eight characters minimum) and
`Connect`, or Return; the secret is passed to NetworkManager once to create a saved profile,
and omn-bar never stores, logs or keeps it after the attempt. A wrong key reopens the field, a
saved key that stopped working (the router's password changed) reopens it too when its AP is in
range, and any other failure shows `Couldn't connect` and leaves the row retryable. The
footer's `Network settings…` replaces the panel content with a details view (header,
connection grid, DNS controls and, in the portal look, a captive-portal block); the back arrow
or Escape returns to the list and a press outside closes the panel. The signal, IP, gateway and
ping values are still placeholders, but the DNS section is live: it shows the active connection's
resolvers, `DHCP`, `Cloudflare` and `Google` apply their preset, and `Custom` opens a field
for one to three IPv4 addresses. A change writes the saved profile and reapplies it to the device
without dropping Wi-Fi; if `Reapply` is refused the profile stays saved for the next connection.
A network without a saved profile disables the controls. IPv6 DNS is not supported yet. The
`advanced_command` setting in [`network.jsonc`](#network-signals) is kept for a future
advanced link but the footer no longer runs it.

Everything is NetworkManager over D-Bus through `zbus`: the bar follows `State`, `Connectivity`,
`PrimaryConnection`, `WirelessEnabled`, the active access point and its `Strength`/`Frequency`,
plus both settings and access-point lists, without polling. When NetworkManager is stopped the
indicator dims and the panel says it is unavailable; starting it again recovers.

The indicator and panel snapshots live in `crates/omn-bar/snapshots/`, and these regenerate them:

```sh
for s in 3 2 1 0 connecting off ethernet limited unavailable; do
  cargo run -p omn-bar -- --scene "network-$s" --snap "crates/omn-bar/snapshots/network-$s.png" \
    --crop network --scale 2 --at 1.0
done
for s in list secret connecting error scanning details details-portal details-custom; do
  cargo run -p omn-bar -- --window omn-bar-panel --scene "panel-$s" \
    --snap "crates/omn-bar/snapshots/panel-$s.png" --size 270x540 \
    --scale 2 --at 1.0
done
```

Limitations: there is no secret agent, so a new protected network is typed in the panel; the
resulting profile is saved to disk and joins `Known networks`, where it can be reconnected or
forgotten. An open network is used only for the session and is not saved. NetworkManager writes
the key in its own keyfile and keeps its default `autoconnect`, so a saved network may join on a
later boot; omn-bar itself never stores or logs the password. There is no iwd backend yet (the
backend trait is the seam); scan completion depends on `LastScan` (with a three-second fallback);
access-point list events are dropped while no panel is open; the signal list scrolls when it
outgrows the panel's height cap.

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

## Control centre

The switch icon right of the battery opens a small card. It holds a `Look & feel` switch for
thick popup borders and a `Language` selector. The selector shows `Automatic` (follow the system
locale) or one catalog's `<name> (<abbr>)`, and pressing it drops a row per language in `lang/`;
opening the card rescans that folder. A choice is saved in `settings.jsonc` and applies to the
bar and both panels at once. Escape, a primary press outside the card, or the icon again closes
it. Pressing the Wi-Fi icon while the card is open switches to the Wi-Fi panel in the same click,
and the reverse works too. Its snapshots regenerate with:

```sh
for s in off on; do
  cargo run -p omn-bar -- --window omn-bar-controls --scene "controls-$s" \
    --snap "crates/omn-bar/snapshots/controls-dark-$s.png" --size 220x180 \
    --scale 2 --theme dark --at 1.0
done
cargo run -p omn-bar -- --window omn-bar-controls --scene controls-language \
  --snap "crates/omn-bar/snapshots/controls-dark-language.png" --size 220x270 \
  --scale 2 --theme dark --at 1.0
```

The switch itself has its own preview, one scene per mode; the scene picks the mode, so the
theme flag does not change it:

```sh
for s in toggle-dark-off toggle-dark-on toggle-light-off toggle-light-on; do
  cargo run -p omn-bar -- --window omn-bar-toggle --scene "$s" \
    --snap "crates/omn-bar/snapshots/$s.png" --size 120x80 --scale 2 --theme dark --at 1.0
done
```

## Sound

The speaker icon left of the Wi-Fi fan opens the sound card, and the card drives PipeWire through
`wpctl` and `pactl` (PulseAudio's tools speak to the same server). The track is a thick pill with
the knob inside it, the fill runs from the left edge to the knob's centre and the title shows the
value; a click jumps, a drag follows and throttles its commands to one every 50 ms, and the last
value always goes out on release. The fill dims to half while muted. `Output` lists the sinks the
server really has — the description, a Lucide glyph from the device's icon/form factor, and one
check on `pactl get-default-sink`'s answer. When a sink exposes several ports, the active port
(`active_port`) picks the glyph (headphones/headset, speakers, HDMI) and, when that port is usable,
the row shows its description; single-port and Bluetooth sinks keep their existing glyph. Choosing
a sink calls `pactl set-default-sink` and
normally carries streams along automatically; if a stream remains on the old default or on a sink
that no longer exists, it moves only that stream with `pactl move-sink-input`, leaving streams
explicitly routed elsewhere alone. More than five sinks scroll inside the card; an empty
list says `No output devices`.

`Input` is the microphone half: the same slider and mute button under a small grey title, its
percentage on the right, and the list of real sources below. The slider and mute drive
`wpctl @DEFAULT_AUDIO_SOURCE@`; the list comes from `pactl -f json list sources`, where monitors
(`.monitor` names or `device.class: "monitor"`) are dropped and every row carries the microphone
glyph. A source with several ports shows the active port's description, as a sink does. Choosing a
source calls `pactl set-default-source`, then, after 300 ms, `pactl move-source-output` for each
stream left on the old default or on a source that disappeared, leaving pinned streams alone. The
section appears only when `wpctl` can read the default source, so a machine without a microphone
simply hides it; with a readable level but no listed source the list says
`No input devices` and the slider is hidden.

`Output` also lists inactive one-sink outputs of the sound cards, derived from
`pactl -f json list cards`, as `<description> (activate)`. Choosing one calls
`pactl set-card-profile`, waits up to five seconds for the new sink, and makes it the default; the
inferred sink name is only a preference, and a sole new sink under another name is accepted. Zero
or several new sinks leave the default alone and show `Couldn't identify the new output`.
While the switch runs the list says `Changing…` and ignores presses. Multi-sink profiles such as
`pro-audio` are never offered, and channel layouts of one physical output (`hdmi-stereo`,
`hdmi-surround`, …) collapse to a single row; the active output is not listed again.

One `pactl subscribe` child stays alive for the bar's lifetime. A sink, source, card or server
event debounces for 100 ms, then the volume, mute, sinks, sources, cards and both defaults are read
again — so a multimedia key, another mixer, or an unplugged Bluetooth headset reaches the card and
the icon. Stream events (`sink-input`, `source-output`) are ignored: an application opening the
microphone does not re-read anything. The card body scrolls once it reaches 70% of the display's
height, so `Input` grows the card without pushing the footer off screen. The subscription
restarts after a failure with a 1, 2, 4, 8, then 10-second backoff, and opening the card re-reads
once. Volume is read with `wpctl get-volume` and set with `wpctl set-volume -l 1.0`, so over-
amplified values such as 120% are shown as they are while the slider still stops at 100.

The icon's waves follow the panel's ranges: none when muted or at zero, one up to 33, two up to
66, three above; a missing `wpctl` leaves the three waves and `Audio unavailable` in the card.
Wheel away from you over the icon raises the volume by 5 and toward you lowers it (`5%+` / `5%-`),
unmuting when raising from a muted sink; a middle click toggles mute; a left click opens or closes
the card. A failed command shows
one short line in the card and re-reads the real state — the tool's own text only reaches stderr.
Escape, a primary press outside the card, or the icon again closes it. Opening the sound card
closes the Wi-Fi panel, and opening either the Wi-Fi panel or the control card closes the sound
card, so only one is ever open. The footer's `Sound settings…` runs `pavucontrol` and
closes the card; when the program is not on `PATH`, the row is hidden.

Its snapshots regenerate with:

```sh
for s in "" "-muted" "-input-muted"; do
  cargo run -p omn-bar -- --window omn-bar-sound --scene "panel-sound$s" \
    --snap "crates/omn-bar/snapshots/panel-sound-dark$s.png" --size 320x360 \
    --scale 2 --theme dark --at 1.0
done
for t in dark light; do
  for s in 0 18 65 100; do
    cargo run -p omn-bar -- --window omn-bar-slider --scene "slider-$s" \
      --snap "crates/omn-bar/snapshots/slider-$t-$s.png" --size 272x60 \
      --scale 2 --theme "$t" --at 1.0
  done
done
cargo run -p omn-bar -- --window omn-bar-device-icons --scene device-icons \
  --snap crates/omn-bar/snapshots/device-icons-dark.png --size 112x48 \
  --scale 4 --theme dark --at 1.0
```

The volume icon beside the control switch is drawn by the same code, so its preview is its own
window:

```sh
cargo run -p omn-bar -- --window omn-bar-volume --scene volume \
  --snap crates/omn-bar/snapshots/volume-dark.png --size 120x80 --scale 4 --theme dark --at 1.0
```

## CPU and RAM

Two wheels sit in the right-hand status row, immediately left of the sound icon. Each is a 44 pt
window inset 1.5 pt from the bar's top and bottom, rounded and clipped at the corners, with a vertical
vignette and a faint gold rule down each side that fades to nothing at its ends. The current value
is centred in the largest type; the numbers above and below ride a cylinder —
`y = R · sin(d · 38°)`, shrinking by `cos(d · 38°)`.

Each wheel paints a short *belt*. At rest it is the value plus `WHEEL_PAD` (3) consecutive
neighbours on each side, and the meter is a ring: past `100` the padding paints `0`, and before
`0` it paints `100`, so `100` shows `0` below it and `0` shows `100` above it. A change of
at most `WHEEL_MAX_TRAVEL` (5) rows keeps every real integer between old and new; a longer jump
compresses to five rows — the two neighbours next to the movement, two evenly spaced fillers and
the endpoints — so `75 → 87` rolls through `76, 79, 83, 86` and `87 → 23` through
`24, 45, 65, 86`. Every row is a fixed-size box (width `WHEEL_W`, height `WHEEL_FONT_SIZE`)
anchored by its centre; only the position moves, and `El::scale` shrinks the neighbours around
that centre. Opacity is `1 - 0.5|d|` through one row and falls linearly to zero at `1.5`, so a
row at opacity zero is never built.

One continuous `pos`, in belt indices, eases from the change's start row to its end row on
`WHEEL_SPIN_EASING` (Rune's `Easing::EASE_IN_OUT`, smooth at both ends). The duration is
`WHEEL_ROW_MS` (110 ms) per row travelled, clamped to `WHEEL_ANIM_MS_MIN` (300 ms) and
`WHEEL_ANIM_MS_MAX` (650 ms). The central number and its level colour take the target from the
first frame; when the spin lands the temporary belt gives way to the rest strip of the new value
without a pop. A reading that arrives mid-spin waits in a one-slot queue (the last one wins) and
starts only after `WHEEL_HOLD_MS` (1200 ms) on the landing; a queued reading equal to the landing
is dropped. The bar wakes for the end of the hold through `Deck::wait`, so a settled wheel still
redraws nothing.

The `CPU` label sits 6 pt to the left of its window and the `RAM` label 6 pt to its right, so both
labels stay outside and the two windows meet at the centre with a 2 pt gap. The labels are 20%
smaller than the original nine-point size. The central value is neutral through 70, amber from 71
to 90 and red from 91; the neighbours stay neutral and inherit the position's opacity. One
semantic palette (`wheel_colors`) supplies every colour in both modes, as the toggle and the
slider do, so the view never names a colour of its own.

The digits take `WHEEL_FONT_RATIO` of the window height (0.44, tunable between 0.36 and 0.44).

The wheels read the machine itself, through one shared sampler. It reads
`/proc/stat` every 3 s and `/proc/meminfo` every 10 s; the CPU share is
`100 · (1 - Δidle / Δtotal)` with `idle + iowait` as idle, and the memory share is
`(MemTotal - MemAvailable) / MemTotal`, falling back to
`MemFree + Buffers + Cached + SReclaimable - Shmem` when an older kernel has no `MemAvailable`.
The first CPU read only takes the baseline, so the first percentage lands after one interval.
Five consecutive failed reads paint `--` on that wheel alone; a good read clears the run, and
after one the next CPU read re-establishes the baseline. Hiding the bar stops the reads and
forgets that baseline, so the paused interval never reaches the next share. The wheel preview
(`omn-bar-wheel`) starts on `CPU_VALUE` and `RAM_VALUE`; the live bar starts on `--` and fills
each wheel as its first reading arrives. The `bar-dark` scene pins both wheels at 63 and 88, so
the full-bar capture needs no sampler and reproduces byte for byte.

The block sits between the status divider and the sound icon, with the `bluetooth` button to its
left and the volume, Bluetooth, network, battery and control switch to its right.

Its snapshots regenerate with:

```sh
for s in dark-0 dark-7 dark-63 dark-63-5 dark-64 dark-100; do
  cargo run -p omn-bar -- --window omn-bar-wheel --scene "wheel-$s" \
    --snap "crates/omn-bar/snapshots/wheel-$s.png" --size 56x45 --scale 4 --theme dark --at 1.0
done
cargo run -p omn-bar -- --window omn-bar-wheel --scene wheel-light-63 \
  --snap crates/omn-bar/snapshots/wheel-light-63.png --size 56x45 --scale 4 --theme light --at 1.0
cargo run -p omn-bar -- --window omn-bar --scene bar-dark \
  --snap crates/omn-bar/snapshots/bar-dark.png --size 1280x33 --scale 2 --theme dark --at 1.0
```

`wheel-dark-63-5` is the halfway point of the real `63 → 64` spin. `bar-dark` is the whole bar with
every live value pinned: the clock stays at `TUE DEC 01 11:41` as literal English strings, and the
CPU and RAM wheels rest at 63 and 88. It reads no clock, time zone, language or sampler, so it is
byte-identical across runs and is checked by `crates/omn-bar/snapshots/SHA256SUMS` like the other
captures.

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
theme and the bar follows without a rebuild. The battery picks its colours by token name in
[`battery.jsonc`](#battery-signals), not here.

### Battery signals

`~/.config/omynix/apps/omn-bar/battery.jsonc`, or `$OMN_BAR_BATTERY`. Its `ink` and `fill` name a
palette key (`base`, `accent`, `variant` or `heading`); `ink` colours the outline, terminal and
bolt stroke, scaled by `ink_alpha`, while `fill` colours the solid capacity fill. The `blink`
rules apply only while discharging.

```jsonc
{
  "ink": "base",
  "fill": "accent",
  "ink_alpha": 0.75,
  "blink": [
    { "at": 20, "period": 2.0, "opacity": 0.35 },
    { "at": 10, "period": 1.0, "opacity": 0.18 }
  ]
}
```

Tokens ignore case, and an unknown one warns and keeps that field's default. `ink_alpha` is
clamped to `0.1..=1.0`, a blink `period` to `0.3..=60` seconds and its `opacity` to `0..=1`; an
invalid blink entry is skipped with a warning. At or below a rule's `at`, the module loops
between its `opacity` and 1.0 every `period` seconds; the lowest matching threshold wins, and
equal thresholds keep the first listed. An empty `blink` list turns the blink off. Reduced
motion holds that opacity instead of blinking. If `ink` and `fill` resolve to the same colour in
either theme, the bar warns once that the bolt may vanish over the fill but still uses the file.
The file is reloaded while the bar runs; deleting it falls back to the defaults without writing
it again. Old `colors.jsonc` files with `battery`, `battery_warning`, `battery_critical`,
`battery_charging` or `battery_bolt` still load, and those keys are ignored.

### Network signals

`~/.config/omynix/apps/omn-bar/network.jsonc`, or `$OMN_BAR_NETWORK`. The only key is
`advanced_command`, a program and its arguments reserved for a future "Advanced…" link in the
details view. The footer no longer runs it, and an empty list no longer hides the footer; it
just leaves no command to run. `$HOME` expands when the command would run, not when the file
is read.

```jsonc
{
  "advanced_command": ["rio", "-e", "wifitui", "--theme=$HOME/.config/wifitui/theme.toml"]
}
```

The file is reloaded while the bar runs; deleting it falls back to the default command without
writing it again.

### Sound settings

`~/.config/omynix/apps/omn-bar/sound.jsonc`, or `$OMN_BAR_SOUND`. The only key is
`settings_command`, the program the card's `Sound settings…` footer opens. An empty list
hides the footer, and so does a program that is not on `PATH` — a press that could not run anything
would be a dead control. `$HOME` expands in each argument when the command runs.

```jsonc
{
  "settings_command": ["pavucontrol"]
}
```

The file is read at start-up; a malformed file warns and keeps the default. The default is written
on the first run.

### Settings

`~/.config/omynix/apps/omn-bar/settings.jsonc`, or `$OMN_BAR_SETTINGS`. It holds the popup border
weight and the language:

```jsonc
{
  // Popup cards: a 2 pt border when true, the 1 pt one when false.
  "thick_borders": true,
  // "auto" follows the system locale; any code in lang/ selects that catalog.
  "language": "auto"
}
```

A missing key keeps its default, an unknown key is ignored, and a value of the wrong type warns
and keeps the default. The switch and the selector rewrite the whole file together, so one choice
never loses the other. Deleting the file brings back both defaults.

### Languages

The bar's texts live in JSONC catalogs under `~/.config/omynix/apps/omn-bar/lang/`, or the folder
`$OMN_BAR_LANG` names. On the first run the bar writes `en.jsonc` and `es.jsonc` there from the
copies compiled into the binary; it never overwrites a file that already exists. If the folder
cannot be written, the built-in pair still runs and the failure is printed once on stderr.

Every `*.jsonc` file in the folder is read, up to 256 KiB each. A file that is too large, is not
valid JSONC, or has no `meta.code` is ignored with a warning; a valid file with the same code as
an earlier one (alphabetically) is ignored with a warning too. The folder wins over the built-in
catalogs, so a local `en.jsonc` may be edited or replaced. `format_version` is `1` for this build.

```jsonc
{
  "meta": { "code": "pt", "name": "Português", "name_en": "Portuguese", "abbr": "PT",
             "format_version": 1 },
  "date": {
    "days": ["segunda-feira", "…"], "days_short": ["seg", "…"],
    "months": ["janeiro", "…"], "months_short": ["jan", "…"]
  },
  "strings": {
    "sound.title": "Som",
    "wifi.connect_to": "Conectar a {ssid}"
  }
}
```

`date` lists seven day names Monday first and twelve month names January first; the bar draws the
short forms in upper case. `strings` maps stable English ids such as `sound.title` to the text.
`{name}` marks a named placeholder (`{ssid}`, `{percent}`, `{capacity}`); a placeholder the catalog
does not know is left as written. There is no plural handling: a catalog writes each message as
one string. Missing keys fall back to the built-in English and then to the key id itself; a
missing key is printed once.

`auto` reads `LC_ALL`, `LC_MESSAGES`, `LANGUAGE`, then `LANG`, takes the first non-empty value and
matches its language prefix (`es_AR.UTF-8` and `es` both select `es`). If nothing matches, or the
saved code no longer has a catalog, the bar uses `en`. Changing the language in the control card,
or editing `settings.jsonc` while the bar runs, repaints every surface with the new text at once.

Drawing keeps each panel at its size: a long language name or message is cut with an ellipsis
rather than growing the card. The rune text stack draws left-to-right scripts only, so a
right-to-left catalog is not mirrored, and a catalog's alphabet must be covered by the installed
fonts or the missing glyphs show as boxes.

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

## Fonts

Every text on the bar is set in Inter, looked up on the system. The static `Inter` collection
fontconfig exposes resolves only regular, medium and bold: a request for 300 lands on regular and
a request for 900 lands on bold, so a pair meant to read black against light comes out bold
against regular. When a weight below 400 or above 700 matters, name the variable family first:
`Family::Named("Inter Variable, Inter")`. The variable face carries the full `wght` axis, while
the static family stays last as a fallback; the comma list is a CSS family list, tried in order
before the sans slot. The empty-workspace greeting uses this so `World` draws in a real light
against a real black `Hello`.

## Architecture

`omn-shell` is a Cargo workspace with one member, `crates/omn-bar`; `omn-bar` is its only
component today. The root manifest holds the shared dependencies, one `[patch]` table and the
shared lints. The code is arranged in layers, and a file may import its own layer or anything
below it:

```text
runtime ──▶ bar ──▶ modules ──▶ ui, desktop ──▶ theme, i18n
```

- `runtime` starts the process, the providers, the config watcher and the control socket;
- `bar` is the bar's state, layout, regions and popups;
- `modules` holds each feature's model, parsers, backends, providers, panels and previews;
- `ui` and `desktop` are component-neutral widgets and the compositor/app integration;
- `theme` and `i18n` are the base: the palette, the JSONC reader and the language tables.

`crates/omn-bar/tests/architecture.rs` checks every `crate::`/`super::` path under
`crates/omn-bar/src/`, resolves reexports, and fails on a new upward import. A short allowlist
records the couplings that exist today — mostly providers holding the overlays they update, and
the wheel reading the bar height — each with the change that removes it. The full rule, the
allowlist and the known debt (the CPU/RAM wheel is not yet generic,
`network`/`audio`/`battery`/`bluetooth` still mix service and view code, and three files are over a
thousand lines) are in [`docs/architecture.md`](docs/architecture.md).

## Built with Rune

The root `Cargo.toml` pins `anomalyco/rune` at
`efdfd97e11b2c22120014f495cb4ef3c198f9719` in `[workspace.dependencies]`. Cargo does not inherit
`[patch.crates-io]` from a dependency, so the eight patched crates sit in that same manifest at
the same rev; bump them together. `8fd139591` on `dev` does not compile (a duplicate `Gradient`
re-export in `rune-core`), which is why the pin stops one commit short of it.

## Licence

MIT for the crate. The three icons in `crates/omn-bar/icons/` are Lucide drawings under the ISC
licence; see `crates/omn-bar/icons/LICENSE`.
