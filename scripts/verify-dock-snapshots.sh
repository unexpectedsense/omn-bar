#!/usr/bin/env bash
# Regenerate the dock's snapshot and compare it with
# `crates/omn-dock/snapshots/SHA256SUMS`.
#
# Run it inside the development shell, because the binary needs the Wayland,
# GL/EGL and fontconfig libraries. The script finds the repository root, so it
# works from the root and from inside `crates/omn-dock`:
#
#     nix develop
#     scripts/verify-dock-snapshots.sh
#     cd crates/omn-dock && ../../scripts/verify-dock-snapshots.sh
#
# The scene turns on a fixed opaque backdrop: the dock's headroom above the pill
# is transparent in the live dock, and without a wallpaper behind it the capture
# would be unreadable and its pixels under the transparent area unstable.

set -uo pipefail

cd "$(dirname "$0")/.."

BIN=./target/debug/omn-dock
SNAPSHOTS=crates/omn-dock/snapshots
fail=0

cargo build --quiet -p omn-dock || exit 1

run() {
  "$@" >/dev/null 2>&1 || {
    echo "verify-dock-snapshots: failed to render: $*" >&2
    fail=1
  }
}

# The whole surface: the pill plus the transparent headroom over the fixed backdrop.
run "$BIN" --scene dock-dark --snap "$SNAPSHOTS/dock-dark.png" \
  --size 372x90 --scale 2 --theme dark --at 1.0

if sha256sum -c --quiet "$SNAPSHOTS/SHA256SUMS"; then
  echo "dock snapshots: all identical"
else
  echo "dock snapshots: the capture differs (see above)" >&2
  fail=1
fi

# A capture the list forgot is a diff too: the hash check only sees listed files.
listed=$(awk '{print $2}' "$SNAPSHOTS/SHA256SUMS" | sort)
present=$(find "$SNAPSHOTS" -maxdepth 1 -type f -name '*.png' -printf '%p\n' | sort)
if [ "$listed" != "$present" ]; then
  echo "dock snapshots: the folder and SHA256SUMS disagree:" >&2
  diff <(printf '%s\n' "$listed") <(printf '%s\n' "$present") >&2 || true
  fail=1
fi

exit "$fail"
