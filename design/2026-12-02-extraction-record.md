# Extraction record

Date: 2026-12-02
Status: done

What the extraction from `examples/omn-bar` actually took, including the parts the design did not
foresee. The design is `2026-12-02-extraction-design.md`; this is the record of carrying it out.

## Result

The bar lives at `github.com/unexpectedsense/omn-bar`, branch `main`. The first four commits are the
extraction itself (`feat: extract omn-bar from the Rune workspace`, `docs: describe omn-bar as its
own project`, `build: package omn-bar with Nix`, `build: alias the vendored rune directory by
version`).

In the Rune workspace, `examples/omn-bar`, its workspace member entry and the root `flake.nix` /
`flake.lock` are gone, and the release note no longer points at the example.

## The pin

`anomalyco/rune` at `efdfd97e11b2c22120014f495cb4ef3c198f9719`. `8fd139591` does not compile:
*shape gradients* added a second `Gradient` re-export to `crates/rune-core/src/lib.rs`.

The port itself is three builders, replacing the local `OverlayOptions::exclusive`:

```rust
.wayland_layer(WaylandLayer::Top)
.exclusive_zone(ExclusiveZone::Reserve(SURFACE as u32))
.span_edge(true)
```

`WaylandLayer::Top` also closes the old "Layer" TODO: overlays used to be created on
`WaylandLayer::Overlay`, so notifications drew under the bar.

## Lints

`Cargo.toml` carries a literal copy of Rune's `[workspace.lints.rust]` and
`[workspace.lints.clippy]`, and `clippy.toml` carries the shared-lints configuration. Leaving the
workspace surfaced errors the workspace build never reported:

- `SystemTime::now` is a disallowed method: `epoch_ms` uses `rune::time::system_now()`.
- Two `let _ = Command::…status()` calls (`launch` in `main.rs`, `focus_workspace` in `niri.rs`) are
  now `drop(…)`, so the non-binding let lint is satisfied.
- Default clippy warnings: a redundant `'static` in `BUILTINS`'s type, a nested `if` collapsed into a
  let-chain in `items_json::expand`, and an `Ok(…?)` in `palette::read` turned into a direct `map_err`.

## Nix

`rustPlatform.buildRustPackage` over the repo, `cargoLock.lockFile = ./Cargo.lock`, `doCheck = true`.

- `cargoLock.outputHashes` needs one key per git-sourced package in the lock: 20 of them, all the
  same value (`sha256-F86bnJwt58kJ3zkZCeUklQ+HViWcRTekFuFjdOF+pN4=`), because every one comes from
  the same repository at the same rev. The keys are `name-version`, so they move when the pin does.
- The design assumed the build would just work. It did not: `rune-text` includes
  `../../../rune/assets/*.ttf`, but Cargo vendors a git workspace member as `rune-0.0.1/`, so the
  relative path resolves outside the vendored tree. `preBuild` symlinks `cargo-vendor-dir/rune` to
  `cargo-vendor-dir/rune-<version>`. The glob matches `rune-[0-9]*`, not the literal
  `rune-0.0.1`, so a version bump does not break it.
- The wrapper prefixes `LD_LIBRARY_PATH` with Wayland, libxkbcommon, libglvnd, the Vulkan loader,
  the X11 libraries, fontconfig and FreeType. No GPU drivers or ICDs; `PATH` and the rest of the
  environment are inherited untouched.
- No `mlua` hash and no C++ compiler: the extracted lockfile has no Luau.

## Verification

- `cargo test`: 42 passed. `cargo clippy --all-targets`: clean.
- `nix build .#omn-bar`, `nix flake check`: pass; `nix develop` runs `cargo check` and clippy clean.
- Runtime, `LD_LIBRARY_PATH` unset, niri 26.04 at scale 1.5: a maximized tile is 629.33 pt with the
  bar off and 591.33 pt with it on, exactly the 38 pt zone; hiding returns 629.33, showing takes it
  back. `niri msg layers` lists namespace `omn-bar` on the Top layer.
- `status` / `hide` / `show` / `toggle` answer `shown`/`hidden` correctly, both toggles included.
  Without `XDG_RUNTIME_DIR` and without `OMN_BAR_SOCKET` a client exits `1` with a message; an
  unknown command exits `2`. Nothing panics, and the bar's log stays empty.

## nixos-config

`omn-bar` is a flake input pointing at the repository, with `inputs.nixpkgs.follows = "nixpkgs"`.
It deliberately keeps its own `rust-overlay` input: the one pinned in `nixos-config` predates Rust
1.99.1 (`attribute "1.99.1" missing`). The package goes in `home/packages/custom-tools.nix`; with
`useUserPackages` it lands in `/etc/profiles/per-user/$USER/bin/` on the next
`nixos-rebuild switch`. The old `$HOME/.local/bin/omn-bar` symlink into the Rune checkout's
`target/debug` was removed: it shadowed the profile package and dangled once the checkout left.

## On a pin bump

1. Change `rev` in `rune` and in all eight `[patch.crates-io]` entries.
2. `cargo update && cargo check`, then `cargo test` and `cargo clippy --all-targets`.
3. Regenerate the `outputHashes` keys if a package version changed; `nix build` prints the hash the
   first time and the build fails with the expected value until it is filled in.
4. Re-run the runtime checks above, especially the exclusive zone and the layer.
