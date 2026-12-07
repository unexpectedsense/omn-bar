# Sound: the `Entrada` section

**Goal:** add the microphone section to the approved sound card: an input slider with its mute
button and percentage, the list of real sources with the check on the default one, and the live
updates that keep both in step with PipeWire. No commit.

**Spec:** the user's `Entrada` message (branch `audio-dev`). Real `pactl -f json list sources`
captured first; monitors carry both `name` ending in `.monitor` and `device.class: "monitor"`.

## Constraints

- Do not change `Salida`'s layout, styles, slider math or its tests' expectations.
- Every system call behind `audio::Backend`; tests drive a fake and never touch the sound server.
- Volume and mute of the input go through `wpctl` with `@DEFAULT_AUDIO_SOURCE@`; the source list
  and the default come from `pactl`.
- A failing `wpctl` for the input hides the section instead of leaving an error line.
- No commits.

## Tasks

- [x] Task 1: `device_icon` gains the Lucide `mic` and `mic-off` glyphs (the user pasted them).
- [x] Task 2: `audio` parses `list sources`, drops monitors, and listens to `source` events.
- [x] Task 3: `Backend` reads/sets the default source; `pactl move-source-output` after 300 ms.
- [x] Task 4: the provider carries the input level, sources and the input drag throttle.
- [x] Task 5: the panel draws `Entrada`, hides the slider with no inputs and scrolls past its cap.
- [x] Task 6: wiring (70% of the display), previews, README and the final report.
