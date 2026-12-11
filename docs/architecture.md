# Architecture

`omn-shell` is a Cargo workspace with one member today: `crates/omn-bar`, the bar. The root
manifest holds the shared dependencies, the single `[patch]` table and the shared lints; the
member holds the code. The layout is meant to keep a second component (a dock, a launcher, a
panel) cheap to add later, so the layers say what each file is allowed to know.

## On disk

```text
.
├── Cargo.toml                  # [workspace]: members, shared deps, [patch], lints
├── Cargo.lock
├── crates/omn-bar/
│   ├── Cargo.toml              # the member
│   ├── src/
│   ├── assets/lang/
│   ├── icons/
│   ├── tests/                  # architecture.rs + fixtures/
│   └── snapshots/
├── design/                     # dated design notes
├── docs/                       # this file and the plans
├── scripts/                    # repo-level scripts (snapshot verification)
├── flake.nix, flake.lock
└── README.md, AGENTS.md, TODO.md
```

## Layers

```text
runtime ──▶ bar ──▶ modules ──▶ ui, desktop ──▶ theme, i18n
```

The arrow means *may import*. A file may import its own layer or anything below it; importing
upward is a violation. `theme` and `i18n` sit at the bottom and import nothing above them (they
may import each other).

| Layer | Directories | Holds |
| --- | --- | --- |
| Runtime | `crates/omn-bar/src/runtime/`, `crates/omn-bar/src/main.rs` | Process start, window registry, providers, config watching, IPC |
| Bar | `crates/omn-bar/src/bar/` | The bar's state, layout, regions, widgets, tooltip/drawing of the frame |
| Modules | `crates/omn-bar/src/modules/` | Feature models, parsers, backends, providers, panels, previews |
| Components | `crates/omn-bar/src/ui/`, `crates/omn-bar/src/desktop/` | Reusable widgets, compositor IPC, app launching/icons |
| Base | `crates/omn-bar/src/theme/`, `crates/omn-bar/src/i18n.rs` | Palette, JSONC reader, settings, language tables |

`modules` may import `ui` and `desktop`; the reverse is not allowed. `desktop` may import
`theme`; `theme` never imports `desktop`.

## The rule is checked

`crates/omn-bar/tests/architecture.rs` scans every `crates/omn-bar/src/**/*.rs` file:

- every `crate::` and `super::` path, inside and outside `use` statements;
- grouped and multi-line uses (`use crate::{a::b, c::d}`), globs, and paths written in a type or
  a function body;
- reexports, so `crate::Bar`, `crate::SURFACE`, `crate::Clock`, `crate::epoch_ms` and the
  `modules::usage::wheel` facade resolve to the module that defines them;
- `rune` imports inside any `service/` directory;
- `#[cfg(test)]` code, because a test-only import still couples the layers (a deliberate
  cross-layer test goes in the allowlist).

The scanner starts at `CARGO_MANIFEST_DIR`, never at the working directory, and fails loudly if
it finds no Rust sources: a wrong root cannot turn the check into a no-op.

Failing with a violation prints file, line, rule and path, for example:

```text
src/ui/mod.rs:1: ui may not import bar: crate::bar::Bar
```

The report is crate-relative. The test also runs against small fixture trees: a cross-layer `use`,
a grouped use with a clean sibling, a bare path in a function body, a violation inside
`#[cfg(test)]`, a root reexport, a module facade reexport, an empty tree that must panic, and a
clean tree that must stay silent.

## Allowlist

`EXCEPTIONS` in `crates/omn-bar/tests/architecture.rs` is the only place a cross-layer import is
tolerated. Each entry names the file, the exact path text, the number of occurrences, why it
exists, and what removes it. The list can only shrink; an entry that no longer matches fails as
**stale**, and a new violation fails the test.

The paths in `EXCEPTIONS` start at the crate root (`src/...`); the table below adds the crate
prefix for orientation.

| File | Path | Count | Why |
| --- | --- | --- | --- |
| `crates/omn-bar/src/modules/audio/provider.rs` | `crate::Bar` | 1 | The audio provider pushes its snapshot straight into the bars it was started with |
| `crates/omn-bar/src/modules/battery.rs` | `crate::Bar` | 1 | The battery reader updates every bar overlay directly |
| `crates/omn-bar/src/modules/network/provider.rs` | `crate::Bar` | 3 | The network provider owns the bar and panel overlays it refreshes |
| `crates/omn-bar/src/modules/usage/service/provider.rs` | `rune::OverlayHandle` | 1 | The CPU/RAM sampler holds overlay handles to publish a reading |
| `crates/omn-bar/src/modules/usage/service/provider.rs` | `crate::Bar` | 1 | The sampler calls `update_if` on every bar it holds |
| `crates/omn-bar/src/modules/usage/view/wheel/mod.rs` | `crate::SURFACE` | 1 | The wheel derives its height from the bar's surface |
| `crates/omn-bar/src/modules/usage/view/wheel/tests.rs` | `crate::SURFACE` | 1 | The wheel test asserts its height equals the bar surface |

Seven entries, nine occurrences. The provider entries all share one fix: publish messages on the
provider channel and let the bar (and panel) apply them. The wheel entries share another: pass the
height in, or move the shared layout constant below the bar.

The per-module `previews.rs` files and the adapters in `crates/omn-bar/src/bar/previews.rs` are
not exceptions: they are written as their own layer.

## Known debt

### The generic wheel

`crates/omn-bar/src/modules/usage/view/wheel` is still the CPU/RAM wheel, not a reusable meter.
Five things block a second metric (a GPU wheel, for example):

1. The ring is integer percent only: `WHEEL_VALUES = 101`, `i32` rows, a clamp in `Wheel::set` and
   `debug_assert` bounds in `belt`.
2. Warn and critical are fixed percentages: `WHEEL_WARN_AT = 71`, `WHEEL_CRITICAL_AT = 91`.
3. `Deck` is exactly two wheels named `cpu` and `ram`, and `set_reading` consumes
   `usage::Reading`.
4. The view's `block` hardcodes the labelled pair and its order; the labels are the `CPU_LABEL`
   and `RAM_LABEL` constants.
5. The wheel's height is `BAR_H = crate::SURFACE`, so it cannot leave this bar's frame.

Resolution: give a wheel a domain and range, its own thresholds and a label, replace `Deck` with a
list of wheels, and pass the frame height in. A new metric then becomes a reading source, not a
second view.

### Missing service/view split

`crates/omn-bar/src/modules/usage` is the only feature split into `service/` (backend, provider,
pure arithmetic) and `view/` (wheel). The others are still mixed:

- `crates/omn-bar/src/modules/network` and `crates/omn-bar/src/modules/audio` keep `panel.rs` and
  `provider.rs` side by side;
- `crates/omn-bar/src/modules/battery` keeps the sysfs reader and its drawing in one `battery.rs`;
- `crates/omn-bar/src/modules/bluetooth.rs` is a single small file where state and drawing still
  sit together.

The next split should follow `usage`: pure data and system calls in `service/`, drawing in
`view/`. That split is also what removes the provider entries from the allowlist.

### The three giant files

| File | Lines |
| --- | --- |
| `crates/omn-bar/src/modules/network/panel.rs` | 2541 |
| `crates/omn-bar/src/modules/audio/panel.rs` | 1672 |
| `crates/omn-bar/src/modules/network/provider.rs` | 1453 |

`crates/omn-bar/src/modules/audio/provider.rs` (1207) is next in line. Cut them along the seams
they already have (tabs/sections, backend commands, reconnect logic), not by arbitrary line counts.

## Sharing with a second component

The bottom of the stack is deliberately component-neutral and is the first candidate to move into
a shared crate:

- `theme` — palette tokens, JSONC normalisation, the settings reader;
- `i18n` — message keys, catalogs, language switching;
- `ui` — the generic panel, slider and toggle (they already import only `theme`);
- `desktop` — niri IPC and the app/icon lookups.

What does **not** share as-is: `bar` (its state is the bar's composition and popups) and
`runtime` (process start, sockets, config watching). `modules` is mixed: the parsers and backends
are already portable, the providers carry the overlay coupling in the allowlist.

The workspace is the seam for that move: a shared crate becomes another member under `crates/`,
and the root manifest already owns the dependencies, the Rune pin and the patches.

## Where does X go?

| X | Layer |
| --- | --- |
| A colour, spacing token, or a JSONC default | `theme` |
| A user-visible string, its translation and plural rules | `i18n` |
| A generic button, toggle, slider or popup surface | `ui` |
| Compositor IPC, window/workspace model, launching an app | `desktop` |
| A feature's parser, backend, provider, channel protocol | `modules/<feature>` |
| A feature's panel or wheel drawing | `modules/<feature>/view/` (or its module root until split) |
| The bar's state, regions, layout and popups | `bar` |
| Starting threads, providers, sockets, watching config files | `runtime` |
