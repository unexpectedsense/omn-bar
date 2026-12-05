# Network Details View Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a static "network details" view to the Wi-Fi panel, reached from the footer and left with a back arrow or Escape, without changing the existing main view.

**Architecture:** A `PanelView` enum on the panel state selects between the current main content and a new details content inside the same card. Navigation is two small reducers; the details view is built from local mono styles, existing palette/theme tokens and drawn placeholders. No provider command is sent by the new view.

**Tech Stack:** Rust, rune UI, existing palette and theme.

**Spec:** `design/2026-12-05-network-details.md`

## Global Constraints

- Rust and rune only; no new dependencies and no `nmcli`.
- Reuse the palette, theme, styles, icons, radii and helpers the panel already has.
- Monospaced type only in the details view; the main view keeps Inter.
- The main view's toggle, current row and known/available lists do not change.
- No `cargo fmt`; docs, comments and commits in English; no absolute home paths.
- The panel always opens on the main view; a press outside still closes the whole panel.
- The details view sends no provider command and makes no system call.
- Test command from the repo root:
  `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test'`

## Review Focus

- A stale `view = Details` must never survive a close/open; the panel always reopens on the main view.
- Escape must not close the panel from the details view; it only goes back.
- A press outside must still close everything, from either view.
- The details view must not accidentally emit a provider command while the radio is off or an attempt is pending.
- The footer must stay reachable even when `advanced_command` is empty, because it now opens the internal view.

---

### Task 1: View state, navigation and the details header

**Files:**
- Modify: `src/network/panel.rs`

**Interfaces:**
- Consumes: existing `State`, `toggle`, `shut`, `escape`, `view`, `footer`, `fan`, `palette::Colors`, `tok::Theme`.
- Produces:
  - `pub enum PanelView { Main, Details }` (default `Main`)
  - `pub enum DetailsState { Connected, Portal }` (default `Connected`)
  - `pub const DETAILS_PREVIEW: DetailsState = DetailsState::Connected`
  - `State.view: PanelView`, `State.details: DetailsState`
  - `pub fn open_details(state: &mut State)`
  - `pub fn go_back(state: &mut State)`
  - `fn details_view(card: El, state: &State, colors: &palette::Colors, t: &tok::Theme, dark: bool, reduced_motion: bool) -> El`
  - `fn details_header(...) -> El`, `fn back_button(...) -> El`, `fn qr_placeholder(colors: &palette::Colors) -> El`
  - `fn details_ssid(data: &PanelData) -> &str`
  - `fn details_status(details: DetailsState, dark: bool) -> (&'static str, Color)`

- [ ] **Step 1: Write the failing navigation tests**

Add to `src/network/panel.rs` tests:

```rust
#[test]
fn the_panel_opens_on_the_main_view() {
    let mut state = state();
    open_details(&mut state);
    assert_eq!(state.view, PanelView::Details);
    state.open = false;
    assert!(state.toggle(1366.0));
    assert_eq!(state.view, PanelView::Main);
}

#[test]
fn the_back_arrow_returns_to_the_main_view() {
    let mut state = state();
    state.open = true;
    open_details(&mut state);
    go_back(&mut state);
    assert_eq!(state.view, PanelView::Main);
    assert!(state.open, "going back does not close the panel");
}

#[test]
fn escape_returns_from_details_instead_of_closing() {
    let mut state = state();
    state.open = true;
    open_details(&mut state);
    assert!(escape(&mut state));
    assert_eq!(state.view, PanelView::Main);
    assert!(state.open, "Escape only goes back from details");
}

#[test]
fn opening_details_sends_no_provider_command() {
    let (commands, rx) = provider::channel();
    let mut state = state();
    state.commands = commands;
    open_details(&mut state);
    go_back(&mut state);
    assert!(rx.try_recv().is_err(), "phase 1 only changes the view");
}

#[test]
fn closing_from_details_clears_the_view() {
    let mut state = state();
    state.open = true;
    open_details(&mut state);
    assert!(shut(&mut state));
    assert_eq!(state.view, PanelView::Main);
    assert!(!state.open, "the next open must start on the main view");
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run:
`nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test opens_on_the_main_view'`
Expected: compile error, `PanelView` / `open_details` not found.

- [ ] **Step 3: Add the view enums, fields and reducers**

Add near the top of `src/network/panel.rs`:

```rust
/// Which view the card shows; it always opens on `Main`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PanelView {
    #[default]
    Main,
    Details,
}

/// Phase 1's two static looks.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DetailsState {
    #[default]
    Connected,
    Portal,
}

/// The hand switch for the two static looks; change it to `Portal` and rebuild.
pub const DETAILS_PREVIEW: DetailsState = DetailsState::Connected;
```

Add to `State`: `pub view: PanelView`, `pub details: DetailsState`. Initialise them to
`PanelView::Main` and `DETAILS_PREVIEW`.

In `toggle`'s open branch set `self.view = PanelView::Main;`. In `shut` set
`state.view = PanelView::Main;`.

Add:

```rust
/// The footer's action: replace the main content with the network details.
pub fn open_details(state: &mut State) {
    state.view = PanelView::Details;
}

/// The back arrow and Escape: return to the main content without closing the panel.
pub fn go_back(state: &mut State) {
    state.view = PanelView::Main;
}
```

In `escape`, before the expanded-row check:

```rust
if state.view == PanelView::Details {
    go_back(state);
    return true;
}
```

- [ ] **Step 4: Wire the footer and branch the card content**

Change `footer`'s press handler to `open_details(state)` and make the footer unconditional
in `view` (remove the `state.config.command().is_some()` guard).

Extract the current card children into `fn main_view(...) -> El` and dispatch:

```rust
card = match state.view {
    PanelView::Main => main_view(card, state, &colors, &t, cx.is_reduced_motion()),
    PanelView::Details => details_view(card, state, &colors, &t, dark, cx.is_reduced_motion()),
};
```

Add the Task 1 `details_view` with only the header for now. Add `details_header`,
`back_button` (a 20x22 hit area with a drawn `‹` chevron), `qr_placeholder` (three drawn
finder squares and four dots, 14x14, `colors.variant.alpha(0.5)`), `details_ssid` (current
SSID or `DEMO_SSID`), `details_status` and the two `oklch` ink helpers. Use:

```rust
const DETAILS_TITLE: TextStyle = TextStyle::new(14.0, 700.0).mono();
const DETAILS_STATUS: TextStyle = TextStyle::new(10.0, 500.0).mono().tracking(1.0);
const DEMO_SSID: &str = "AGUIBAL-5.8Ghz";
```

Header row: `.w_full().gap(4.0).items_center()` with `back_button`, `fan(Pose::Wifi(bars),
...)`, a growing `col` (SSID over status) and `qr_placeholder`.

Add `#[allow(dead_code)]` with a comment to `pub fn launch` if the compiler warns after the
footer stops calling it.

- [ ] **Step 5: Add the SSID and status tests**

```rust
#[test]
fn details_use_the_current_ssid_or_the_demo_name() {
    let mut data = PanelData::default();
    assert_eq!(details_ssid(&data), DEMO_SSID);
    data.current = Some(Current {
        ssid: "Casa".to_owned(),
        mhz: 5180,
        bars: 3,
        secured: true,
        active: Path::try_from("/org/freedesktop/NetworkManager/ActiveConnection/1").unwrap(),
        device: Path::try_from("/org/freedesktop/NetworkManager/Devices/1").unwrap(),
    });
    assert_eq!(details_ssid(&data), "Casa");
}

#[test]
fn details_status_names_the_two_states() {
    assert_eq!(details_status(DetailsState::Connected, true).0, "CONECTADO");
    assert_eq!(
        details_status(DetailsState::Portal, true).0,
        "INICIO DE SESIÓN REQUERIDO"
    );
    assert_ne!(
        details_status(DetailsState::Connected, true).1,
        details_status(DetailsState::Portal, true).1
    );
}
```

- [ ] **Step 6: Run the tests to verify they pass**

Run: `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test network::panel::tests'`
Expected: PASS.

- [ ] **Step 7: Commit**

```bash
git add src/network/panel.rs
git commit -m "feat(network): add the details view shell and its navigation"
```

---

### Task 2: Connection grid, divider and DNS selector

**Files:**
- Modify: `src/network/panel.rs`

**Interfaces:**
- Consumes: `details_view` from Task 1; `palette::Colors`, `tok::Theme`.
- Produces:
  - `pub enum DnsChoice { Dhcp, Cloudflare, Google, Custom }` (default `Dhcp`)
  - `State.dns: DnsChoice`
  - `pub fn select_dns(state: &mut State, choice: DnsChoice)`
  - `fn details_grid(colors, t) -> El`, `fn detail_pair(...) -> El`, `fn detail_cell(...) -> El`,
    `fn detail_full(...) -> El`, `fn dns_section(state, colors, t) -> El`, `fn dns_button(...) -> El`

- [ ] **Step 1: Write the failing DNS test**

```rust
#[test]
fn selecting_a_dns_preset_is_ui_only() {
    let (commands, rx) = provider::channel();
    let mut state = state();
    state.commands = commands;
    assert_eq!(state.dns, DnsChoice::Dhcp);
    select_dns(&mut state, DnsChoice::Cloudflare);
    assert_eq!(state.dns, DnsChoice::Cloudflare);
    assert!(rx.try_recv().is_err(), "no system command goes out in phase 1");
}
```

- [ ] **Step 2: Run it to verify it fails**

Run:
`nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test selecting_a_dns_preset'`
Expected: compile error, `DnsChoice` / `select_dns` not found.

- [ ] **Step 3: Add the enum, field and reducer**

```rust
/// The DNS presets shown by the static selector.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DnsChoice {
    #[default]
    Dhcp,
    Cloudflare,
    Google,
    Custom,
}

/// Phase 1 only updates the visual selection.
pub fn select_dns(state: &mut State, choice: DnsChoice) {
    state.dns = choice;
}
```

Add `pub dns: DnsChoice` to `State`, initialised to `DnsChoice::Dhcp`.

- [ ] **Step 4: Build the grid, divider and DNS section**

Append to `details_view`, after the header:

```rust
card = card.child(details_grid(colors, t));
card = card.child(el().w_full().h(1.0).fill(colors.divider));
card = card.child(dns_section(state, colors, t));
```

`details_grid` is a `col().w_full().gap(4.0)` with three `detail_pair` rows and one
`detail_full` row. Use these exact values:

```rust
("Señal", "-52 dBm", "Frecuencia", "5 GHz")
("IP", "192.168.1.34", "Gateway", "192.168.1.1")
("Ping", "12 ms", "", "")
("DNS en uso", "192.168.1.1")
```

Each pair is a `row().w_full().gap(12.0)` with two growing cells. A cell is a
`row().gap(4.0).items_center()` with the label, a growing spacer and the right-aligned value;
an empty label returns `el()` so the Ping row's right cell stays empty. The full row is the
label, a growing spacer and the value.

Use:

```rust
const DETAILS_LABEL: TextStyle = TextStyle::new(10.0, 400.0).mono();
const DETAILS_VALUE: TextStyle = TextStyle::new(10.0, 500.0).mono();
const DETAILS_SECTION: TextStyle = TextStyle::new(10.0, 500.0).mono().tracking(1.0);
const DETAILS_DNS: TextStyle = TextStyle::new(8.0, 500.0).mono().tracking(-0.3);
const DETAILS_NOTE: TextStyle = TextStyle::new(9.0, 400.0).mono();
```

`dns_section` is a `col().w_full().gap(6.0)` with the uppercase title `SERVIDOR DNS`, a
`row().w_full().gap(2.0)` of four equal `dns_button`s, and the demo note
`VPN activa: el DNS puede estar definido por la VPN` in `colors.variant.alpha(0.7)`.

A `dns_button` is a text element with `.h(26.0).align(Align::Center).align_y(Align::Center)
.grow(1.0).radius(6.0).hit().role("button")`; the selected one has `.fill(t.control_off)`,
the others `.border(1.0, colors.divider)`. The press calls `select_dns(state, choice)`.

- [ ] **Step 5: Run the panel tests**

Run: `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test network::panel::tests'`
Expected: PASS.

- [ ] **Step 6: Commit**

```bash
git add src/network/panel.rs
git commit -m "feat(network): draw the details grid and DNS selector"
```

---

### Task 3: Captive-portal block and the connected/portal switch

**Files:**
- Modify: `src/network/panel.rs`

**Interfaces:**
- Consumes: `DetailsState`, `DETAILS_PREVIEW`, `details_view` from Tasks 1 and 2.
- Produces: `fn portal_box(colors: &palette::Colors, dark: bool) -> El`

- [ ] **Step 1: Write the failing portal test**

```rust
#[test]
fn the_portal_preview_has_its_own_state() {
    let state = state();
    assert_eq!(state.details, DETAILS_PREVIEW);
    assert_eq!(DETAILS_PREVIEW, DetailsState::Connected);
}
```

- [ ] **Step 2: Run it to verify it fails**

Run:
`nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test the_portal_preview'`
Expected: compile error until `DetailsState` is in scope (it is added in Task 1; if this task
runs alone, add the enum first).

- [ ] **Step 3: Insert the portal block**

In `details_view`, between the header and the grid:

```rust
if state.details == DetailsState::Portal {
    card = card.child(portal_box(colors, dark));
}
```

`portal_box` is a `col().w_full().gap(6.0).padding(8.0).radius(8.0)` with
`.fill(ink.alpha(0.08)).border(1.0, ink.alpha(0.35))`, where `ink` is the muted red from
`details_status`. It holds:

- a `row().w_full().h(28.0).center().gap(6.0).radius(6.0).fill(ink.alpha(0.12))` with the
  `↗` glyph and `Abrir portal cautivo`, both in `ink`, with no action;
- a small `colors.variant` note: `Iniciá sesión o aceptá los términos de la red para
  acceder a internet.`

- [ ] **Step 4: Run the panel tests**

Run: `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test network::panel::tests'`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/network/panel.rs
git commit -m "feat(network): show the captive-portal block in the details preview"
```

---

### Task 4: Headless scenes, snapshots and documentation

**Files:**
- Modify: `src/main.rs` (panel scenes)
- Modify: `README.md`
- Create: `snapshots/panel-details.png`, `snapshots/panel-details-portal.png`

**Interfaces:**
- Consumes: `network::panel::PanelView`, `DetailsState`, `State.view`, `State.details`, `panel_demo`.
- Produces: scenes `panel-details` and `panel-details-portal`.

- [ ] **Step 1: Add the two scenes**

```rust
fn scene_panel_details(state: &mut network::panel::State) {
    state.data = panel_demo();
    state.view = network::panel::PanelView::Details;
    state.details = network::panel::DetailsState::Connected;
}

fn scene_panel_details_portal(state: &mut network::panel::State) {
    state.data = panel_demo();
    state.view = network::panel::PanelView::Details;
    state.details = network::panel::DetailsState::Portal;
}
```

Add `("panel-details", scene_panel_details)` and
`("panel-details-portal", scene_panel_details_portal)` to `PANEL_SCENES`.

- [ ] **Step 2: Generate the snapshots**

```bash
cargo run -- --window omn-bar-panel --scene panel-details --snap snapshots/panel-details.png --size 270x540 --scale 2 --at 1.0
cargo run -- --window omn-bar-panel --scene panel-details-portal --snap snapshots/panel-details-portal.png --size 270x540 --scale 2 --at 1.0
```

Open both PNGs and check: header with chevron, fan, SSID, uppercase status and QR mark; the
grid values; the divider; the DNS row with DHCP selected; and, in the portal snapshot, the
red-bordered box between the header and the grid. Adjust only the new helpers if a value
clips.

- [ ] **Step 3: Update the README snapshot loop**

Change the panel loop to:

```sh
for s in list secret connecting error scanning details details-portal; do
  cargo run -- --window omn-bar-panel --scene "panel-$s" --snap "snapshots/panel-$s.png" \
    --size 270x540 --scale 2 --at 1.0
done
```

- [ ] **Step 4: Run the full suite and build**

Run:
`nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test'`
Expected: all tests pass.

Run:
`nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo build'`
Expected: build succeeds. If `launch` or `Config::command` is reported dead, add a targeted
`#[allow(dead_code)]` with a comment; do not delete them.

- [ ] **Step 5: Commit**

```bash
git add src/main.rs README.md snapshots/panel-details.png snapshots/panel-details-portal.png design/2026-12-05-network-details.md docs/superpowers/plans/2026-12-05-network-details.md
git commit -m "feat(network): add headless details scenes and snapshots"
```
