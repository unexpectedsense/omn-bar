# Extracting omn-bar into its own repository

Date: 2026-12-02
Status: proposed

## Problem

`omn-bar` lives in `examples/omn-bar` inside the Rune workspace. Installing it declaratively in
`~/nixos-config` then means taking the whole Rune checkout as a flake input: a 29 GB `target/`
directory, a workspace that builds Luau's C++ sources, and a config that only evaluates on the one
machine that has the checkout.

The bar is an app, not a Rune example: it has its own control socket, its own config files and its
own release cadence.

## Decision

Move the bar to its own repository at `rune-experiments/omn-bar`, pinned to an upstream Rune rev.
The repo carries its sources, its lockfile and its Nix flake; `~/nixos-config` takes that repo as an
input and installs the package from it. No Rune checkout is needed to build the bar, and no fork is
maintained.

## The Rune pin

`omn-bar` needs a layer-shell exclusive zone: a bar that reserves its height so tiled windows start
below it. Upstream `anomalyco/rune` merged that in `ae992b12f` (*feat(wayland): layer-shell bars and
docks*, #138), with an API that is a superset of the one the bar used on the local branch:

```rust
.wayland_layer(WaylandLayer::Top)
.exclusive_zone(ExclusiveZone::Reserve(SURFACE as u32))
.span_edge(true)
```

`OverlayOptions::exclusive` does not exist upstream. The extraction replaces the bar's
`exclusive: SURFACE` line with the three builders above, which is the whole port. `WaylandLayer::Top`
also closes the bar's open "Layer" TODO item: Rune used to create every overlay on
`WaylandLayer::Overlay`.

Pin `rev = "efdfd97e11b2c22120014f495cb4ef3c198f9719"`, the `dev` tip of 2026-12-02 before
`8fd139591`. Every `[patch.crates-io]` entry uses the same URL and rev, as `rune new` generates them.
`8fd139591` cannot be used: *shape gradients* added a second `Gradient` re-export to
`crates/rune-core/src/lib.rs`, so `rune-core` does not compile at that rev. Bump with
`cargo update -p rune` once upstream fixes it.

A copy of the crate pinned to this rev passes `cargo check` (55 s, nothing else to port).

## Repository layout

```
omn-bar/
  Cargo.toml        package, inlined lints, rune pin + eight [patch.crates-io]
  Cargo.lock
  rust-toolchain.toml  1.99.1, the toolchain Rune pins
  .gitignore       /target
  README.md        English, about this repo
  TODO.md          moved from examples/omn-bar
  design/          moved from examples/omn-bar/design, plus this document
  icons/           three Lucide SVGs and their LICENSE
  src/             seven files, unchanged
  flake.nix        moved from the Rune root, repointed at this repo
  flake.lock
```

## Cargo

- `name = "omn-bar"`, `version = "0.0.1"`, `edition = "2024"`, `license = "MIT"`,
  `default-run = "omn-bar"`.
- Dependencies: `rune` (git, default features) and `serde_json = "1"`.
- `[lints] workspace = true` becomes the literal copy of Rune's shared lints block
  (`unsafe_code`, `unwrap_used`, `expect_used`, `todo`, and the rest), so the bar keeps the same
  warnings it has today.
- No `rune.toml`: the bar does not use `rune dev` or hot reload.

## Nix

- `rustPlatform.buildRustPackage` over this repository, `cargoLock.lockFile = ./Cargo.lock`.
- `cargoLock.outputHashes`: one entry per git-sourced package in the lock (the Rune crates plus the
  eight patched crates). All values are equal, because every one of them comes from the same
  repository at the same rev.
- No `mlua` hash: the extracted lockfile has no Luau, so the package builds without a C++ compiler.
- `makeWrapper` prefixes `LD_LIBRARY_PATH` with wayland, libxkbcommon, libglvnd, vulkan-loader, the
  X11 libraries, fontconfig and freetype. No Mesa drivers or Vulkan ICDs are packaged; the wrapper
  keeps the user's `PATH` and environment.
- The flake exposes `packages.<system>.{default,omn-bar}` and matching `apps`.

## Rune workspace cleanup

- Delete `examples/omn-bar` on the branch.
- Remove the root `flake.nix` and `flake.lock`: they only packaged the bar and have nothing left to
  build once the example is gone.

## Verification

- In the new repo: `cargo test`, `cargo clippy --all-targets`, `cargo build --release`.
- `nix build .#omn-bar`, then `nix flake check`.
- Runtime, with `LD_LIBRARY_PATH` unset and `OMN_BAR_SOCKET` pointing at a throwaway socket:
  `status`, `hide`, `show`, `toggle` all answer, and the bar unmaps after the fade.
- `~/nixos-config`: add the repo as an input, install the package through Home Manager, and confirm
  `omn-bar` resolves to the store wrapper.

## Non-goals

- Upstreaming the bar itself as a Rune example; that is separate work.
- Changing niri's autostart or bindings; the extraction keeps the existing command name.

## Risks

- The pin lags `dev` while its tip is broken. The bar keeps building; bump the rev once upstream
  lands the gradient fix.
- The bar follows `dev`, which is fast-forward-only but moves fast: a rev bump can bring API drift.
  `cargo check` is the gate before each bump.
