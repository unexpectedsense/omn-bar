#!/usr/bin/env bash
# Regenerate every snapshot and compare it with `snapshots/SHA256SUMS`.
#
# Run it inside the development shell, because the binary needs the Wayland,
# GL/EGL and fontconfig libraries:
#
#     nix develop
#     scripts/verify-snapshots.sh
#
# Every command below mirrors README.md. The groups README does not document are
# spelled out here:
#
#     toggle-*   --window omn-bar-toggle --size 120x80 --scale 2 --theme dark
#     volume     --window omn-bar-volume --size 120x80 --scale 4 --theme dark
#
# `snapshots/bar-wheels-dark.png` is deliberately absent from SHA256SUMS: it
# draws live state (the clock and the CPU/RAM wheels), so it never reproduces.
# The script still renders it to prove that nothing else is stale, then restores
# the committed copy, as the wheel plan requires.

set -uo pipefail

cd "$(dirname "$0")/.."

BIN=./target/debug/omn-bar
SNAPSHOTS=snapshots
fail=0

cargo build --quiet || exit 1

run() {
  "$@" >/dev/null 2>&1 || {
    echo "verify-snapshots: failed to render: $*" >&2
    fail=1
  }
}

# Battery: the two blink phases the scenes are captured at.
for s in 85 charging plugged full; do
  run "$BIN" --scene "battery-$s" --snap "$SNAPSHOTS/battery-$s.png" \
    --crop battery --scale 2 --at 0.5
done
for s in 15 5; do
  run "$BIN" --scene "battery-$s" --snap "$SNAPSHOTS/battery-$s.png" \
    --crop battery --scale 2 --at 2.0
done

# Network: the indicator and the panel's screens.
for s in 3 2 1 0 connecting off ethernet limited unavailable; do
  run "$BIN" --scene "network-$s" --snap "$SNAPSHOTS/network-$s.png" \
    --crop network --scale 2 --at 1.0
done
for s in list secret connecting error scanning details details-portal details-custom; do
  run "$BIN" --window omn-bar-panel --scene "panel-$s" --snap "$SNAPSHOTS/panel-$s.png" \
    --size 270x540 --scale 2 --at 1.0
done

# Control centre, including the language selector.
for s in off on; do
  run "$BIN" --window omn-bar-controls --scene "controls-$s" \
    --snap "$SNAPSHOTS/controls-dark-$s.png" --size 220x180 --scale 2 --theme dark --at 1.0
done
run "$BIN" --window omn-bar-controls --scene controls-language \
  --snap "$SNAPSHOTS/controls-dark-language.png" --size 220x270 --scale 2 --theme dark --at 1.0

# Sound panel, slider and device glyphs.
for s in "" "-muted" "-input-muted"; do
  run "$BIN" --window omn-bar-sound --scene "panel-sound$s" \
    --snap "$SNAPSHOTS/panel-sound-dark$s.png" --size 320x360 --scale 2 --theme dark --at 1.0
done
for t in dark light; do
  for s in 0 18 65 100; do
    run "$BIN" --window omn-bar-slider --scene "slider-$s" \
      --snap "$SNAPSHOTS/slider-$t-$s.png" --size 272x60 --scale 2 --theme "$t" --at 1.0
  done
done
run "$BIN" --window omn-bar-device-icons --scene device-icons \
  --snap "$SNAPSHOTS/device-icons-dark.png" --size 112x48 --scale 4 --theme dark --at 1.0

# CPU and RAM wheels, plus the bar capture that shows them (the unstable one).
for s in dark-0 dark-7 dark-63 dark-63-5 dark-64 dark-100; do
  run "$BIN" --window omn-bar-wheel --scene "wheel-$s" \
    --snap "$SNAPSHOTS/wheel-$s.png" --size 56x45 --scale 4 --theme dark --at 1.0
done
run "$BIN" --window omn-bar-wheel --scene wheel-light-63 \
  --snap "$SNAPSHOTS/wheel-light-63.png" --size 56x45 --scale 4 --theme light --at 1.0
run "$BIN" --window omn-bar --snap "$SNAPSHOTS/bar-wheels-dark.png" \
  --size 1280x33 --scale 2 --theme dark --at 1.0

# The toggle and the volume icon: the groups README leaves out.
for s in toggle-dark-off toggle-dark-on toggle-light-off toggle-light-on; do
  run "$BIN" --window omn-bar-toggle --scene "$s" --snap "$SNAPSHOTS/$s.png" \
    --size 120x80 --scale 2 --theme dark --at 1.0
done
run "$BIN" --window omn-bar-volume --scene volume --snap "$SNAPSHOTS/volume-dark.png" \
  --size 120x80 --scale 4 --theme dark --at 1.0

# The live-state capture is the one permitted diff: restore it, then judge.
git checkout -- "$SNAPSHOTS/bar-wheels-dark.png"

if sha256sum -c --quiet "$SNAPSHOTS/SHA256SUMS"; then
  echo "snapshots: all identical"
else
  echo "snapshots: at least one capture differs (see above)" >&2
  fail=1
fi

# A stray capture, or one the list forgot, is a diff too.
stray=$(git status --porcelain -- "$SNAPSHOTS" | grep -v 'bar-wheels-dark' || true)
if [ -n "$stray" ]; then
  echo "snapshots: unexpected changes:" >&2
  echo "$stray" >&2
  fail=1
fi

exit "$fail"
