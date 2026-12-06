# Control Centre Popup Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Open a small control-centre card under the bar icon with a title, a `Look & feel` heading and one interactive Toggle, and finish the English copy pass for the UI built so far.

**Architecture:** A new `control_center` module mirrors the Wi-Fi panel's per-display overlay lifecycle (state, handle, placement, outside press, Escape) with its own `omn-bar-controls` surface. The bar stores the button rect and the overlay handle, and palette reloads reach the new card. The Wi-Fi panel's strings are translated in place, with its tests and snapshots refreshed.

**Tech Stack:** Rust 2024, Rune UI, existing `palette` and `toggle` modules.

**Spec:** `design/2026-12-06-control-center-popup.md`

## Global Constraints

- All visible copy, comments and commit messages are English.
- No absolute home paths or machine names in committed files.
- The Toggle's geometry (`44x18`, radius `9`, knob `14x14`, margin `2`) and its colour tokens do not change.
- No new crates, external binaries or system dependencies; NetworkManager/DNS behaviour is untouched.
- Do not run `cargo fmt`.
- Build and test with:
  `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test'`
  from the repository root.

## Review Focus

- A short display: the card must clamp to `MAX_H` and never over-cover past the cap; the outside hole follows the laid-out card (Task 1 tests).
- Pressing the icon while the card is open must close it, not reopen or stack another (Task 1 test).
- Escape and a primary press outside must close; other pointer buttons must not (Task 1 tests).
- Opening controls while the Wi-Fi card is open: the Wi-Fi card's outside catcher consumes the first press, so the controls open on the next click. Verify manually; this matches every other bar icon.
- Changing `colors.jsonc` while the card is open must repaint it; the new handle is in the reload list (Task 2, manual check).
- Clicking the Toggle must not dismiss the card: the card is an outside-catcher hole (Task 2, manual check).

---

### Task 1: Control-centre state and lifecycle

**Files:**
- Create: `src/control_center.rs`
- Modify: `src/main.rs` (the `mod` block near `mod control;` / `mod toggle;`)

**Interfaces:**
- Consumes: `palette::Palette`, `network::panel::outside_area(origin, card, trigger)`, Rune's `OverlayHandle`, `OutsideArea`, `OverlayPlacement`, `PointerButton`, `KeyEvent`, `Key`, `Tx`.
- Produces:
  - `pub const PANEL_W: f32 = 220.0; pub const MIN_H: f32 = 110.0; pub const MAX_H: f32 = 320.0; pub const PANEL_GAP: f32 = 6.0;`
  - `pub struct State { pub palette, pub open, pub handle, pub trigger, pub origin, pub card, pub max_height, pub switch_on }`
  - `State::for_display(palette) -> State`, `set_handle(handle)`, `toggle(display_width) -> bool`, `card_layout(rect)`
  - `pub fn placement(trigger, display_width) -> OverlayPlacement`
  - `pub fn close(state, tx)`, `pub fn escape(state) -> bool`, `pub fn on_key(state, event, tx) -> bool`, `pub fn outside_press(state, button, tx)`
  - private `shut(state) -> bool`, `State::panel_hole() -> OutsideArea`

- [ ] **Step 1: Create the module with the tests and stub bodies**

Add `mod control_center;` to `src/main.rs`. In `src/control_center.rs`, declare the constants, `State`, and the signatures above, with `todo!()` bodies for `placement`, `toggle`, `card_layout`, `shut`, `close`, `escape`, `on_key`, `outside_press`. `for_display` returns a `State` with `open: false`, `handle: None`, `trigger: [0.0; 4]`, `origin: (0.0, 0.0)`, `card: [0.0, 0.0, PANEL_W, MIN_H]`, `max_height: MAX_H`, `switch_on: false`.

Write these tests in `#[cfg(test)] mod tests` (use a `state()` helper with `max_height: 300.0`):

```rust
#[test]
fn the_card_hangs_below_the_trigger_and_aligns_its_right_edge() {
    let placed = placement([900.0, 0.0, 30.0, 33.0], 1280.0);
    assert_eq!(placed, OverlayPlacement::Rect { x: 710.0, y: 39.0, width: PANEL_W, height: MIN_H });
}

#[test]
fn the_card_clamps_inside_the_display() {
    assert_eq!(
        placement([1250.0, 0.0, 30.0, 33.0], 1280.0),
        OverlayPlacement::Rect { x: 1052.0, y: 39.0, width: PANEL_W, height: MIN_H }
    );
    assert_eq!(
        placement([0.0, 0.0, 10.0, 33.0], 1280.0),
        OverlayPlacement::Rect { x: 8.0, y: 39.0, width: PANEL_W, height: MIN_H }
    );
}

#[test]
fn pressing_the_icon_twice_closes_the_card() {
    let mut state = state();
    state.trigger = [900.0, 0.0, 30.0, 33.0];
    assert!(state.toggle(1280.0));
    assert_eq!(state.origin, (710.0, 39.0));
    assert!(!state.toggle(1280.0));
    assert!(!state.open);
}

#[test]
fn the_switch_keeps_its_state_across_reopen() {
    let mut state = state();
    state.switch_on = true;
    state.toggle(1280.0);
    state.toggle(1280.0);
    assert!(state.switch_on);
    state.toggle(1280.0);
    assert!(state.switch_on, "the popup remembers the switch, not resets it");
}

#[test]
fn a_remembered_taller_card_is_clamped_to_the_display_cap() {
    let mut state = state();
    state.card[3] = 900.0;
    state.toggle(1280.0);
    assert_eq!(state.card[3], 300.0);
}

#[test]
fn the_hole_follows_the_laid_out_card_only_while_open() {
    let mut state = state();
    state.trigger = [900.0, 0.0, 30.0, 33.0];
    state.card_layout([0.0, 0.0, PANEL_W, 140.0]);
    assert_eq!(state.card[3], MIN_H, "a closed card ignores layout");
    state.toggle(1280.0);
    state.card_layout([2.0, 3.0, PANEL_W, 140.0]);
    assert_eq!(state.card, [2.0, 3.0, PANEL_W, 140.0]);
}

#[test]
fn escape_and_a_primary_press_close_but_other_buttons_do_not() {
    let mut state = state();
    state.toggle(1280.0);
    assert!(escape(&mut state));
    assert!(!state.open);

    state.toggle(1280.0);
    let mut tx = Tx::default();
    outside_press(&mut state, PointerButton::Secondary, &mut tx);
    assert!(state.open, "a secondary press leaves the card alone");
    outside_press(&mut state, PointerButton::Primary, &mut tx);
    assert!(!state.open);
}

#[test]
fn escape_is_the_only_key_the_card_claims() {
    let mut state = state();
    state.toggle(1280.0);
    let mut tx = Tx::default();
    let event = KeyEvent { key: Key::Escape, mods: Mods::default() };
    assert!(on_key(&mut state, &event, &mut tx));
    assert!(!state.open);
    let tab = KeyEvent { key: Key::Tab, mods: Mods::default() };
    assert!(!on_key(&mut state, &tab, &mut tx));
}
```

Import `Mods` in the test module and use `Tx::default()`, matching
`src/network/panel.rs`'s `enter_in_details_sends_no_provider_command` test.

- [ ] **Step 2: Run the tests to see them fail**

Run: `cargo test control_center::`
Expected: failures from `todo!()` (or compile errors until every signature exists).

- [ ] **Step 3: Implement the lifecycle**

- `placement`: `max_x = (display_width - PANEL_W - 8.0).max(8.0)`;
  `x = (trigger[0] + trigger[2] - PANEL_W).clamp(8.0, max_x)`;
  `y = trigger[1] + trigger[3] + PANEL_GAP`; return `OverlayPlacement::Rect { x, y, width: PANEL_W, height: MIN_H }`.
- `toggle`: if `open`, `shut` and return `false`. Otherwise set `open`, clamp
  `card[3]` to `[MIN_H, max_height.max(MIN_H)]`, compute `placement`, store its `x`/`y` in `origin`, then with a handle: `set_placement`, `show`, `request_keys`, `set_outside(Some(self.panel_hole()))`. Return `true`.
- `shut`: return `true` when already closed; otherwise clear `open`; with a handle release keys,
  `set_outside(None)`, `hide`, and return `true`; with no handle return `false`.
- `card_layout`: return early when closed; store `card` and refresh `set_outside`.
- `panel_hole`: `network::panel::outside_area(self.origin, self.card, self.trigger)`.
- `close`: if `!shut(state)` then `tx.close_window()`.
- `escape`: `shut(state); true`. `on_key`: `Key::Escape => escape(state); true`, otherwise `false`.
- `outside_press`: `PointerButton::Primary => close(state, tx)`, otherwise nothing.

- [ ] **Step 4: Run the tests to see them pass**

Run: `cargo test control_center::`
Expected: all `control_center` tests pass.

- [ ] **Step 5: Commit**

```bash
git add src/control_center.rs src/main.rs
git commit -m "feat(bar): add the control centre popup state and lifecycle"
```

---

### Task 2: The card view, the live overlay and the snapshots

**Files:**
- Modify: `src/control_center.rs` (add `view` and its helpers)
- Modify: `src/main.rs` (Bar fields, `toggle_controls`, button handlers, overlay creation, reload wiring, preview window and scenes)
- Modify: `README.md` (snapshot commands)
- Create: `snapshots/controls-dark-off.png`, `snapshots/controls-dark-on.png`

**Interfaces:**
- Consumes: Task 1's `State`, `placement`, `close`, `escape`, `on_key`, `outside_press`; `toggle::{toggle_colors, view}`; `palette::Palette`.
- Produces: `pub fn view(state: &State, cx: &mut Cx<State>) -> El`; Bar fields `controls_rect: [f32; 4]` and `controls_panel: Option<OverlayHandle<control_center::State>>`; `Bar::toggle_controls()`; headless scenes `controls-off` and `controls-on` on the `omn-bar-controls` window.

- [ ] **Step 1: Implement the card view**

Use the same card recipe as `network::panel::view`: `w(PANEL_W)`, `padding(12.0)`, `gap(6.0)`,
`on_layout(|state, rect| state.card_layout(rect))`, `fill(state.palette.tint(dark, blur))`,
`system_material(SystemMaterial::Glass)`, `radius(6.0)`, `border(2.0, colors.divider)`. Add:

- title row `.h(28.0).items_center()` with `text("Control Center")` in
  `TextStyle::new(13.0, 900.0).family(Family::Named("Inter"))` and `colors.heading`;
- `el().w_full().h(1.0).fill(colors.divider)`;
- a column with `text("Look & feel")` in `TextStyle::new(10.5, 300.0).family(Family::Named("Inter"))`,
  `colors.variant`, `.px(6.0).pt(4.0).pb(2.0)`;
- a 28 pt row `.w_full().justify_end().items_center().px(6.0)` holding
  `toggle::view(state.switch_on, &toggle::toggle_colors(dark, colors.accent))` with
  `.hit().cursor(Cursor::Pointer).role("switch").label("Look & feel")` and
  `.on_press(|state: &mut State| state.switch_on = !state.switch_on)`.

- [ ] **Step 2: Add the headless preview**

In `main.rs`, inside `if rune::is_headless()`, push a `WindowSpec::new("omn-bar-controls", …)`
whose `AppSpec` has `scenes: CONTROL_SCENES`, size `(240.0, 180.0)`, `controls_preview_init`
(`control_center::State::for_display(palette::Palette::default())`) and
`view: control_center::view`. Add `CONTROL_SCENES` with `controls-off` and `controls-on`, which
set `switch_on` false/true.

- [ ] **Step 3: Build and render both snapshots**

Run:

```bash
nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo build'
./target/debug/omn-bar --window omn-bar-controls --scene controls-off --snap snapshots/controls-dark-off.png --size 240x180 --scale 2 --theme dark --at 1.0
./target/debug/omn-bar --window omn-bar-controls --scene controls-on --snap snapshots/controls-dark-on.png --size 240x180 --scale 2 --theme dark --at 1.0
```

Inspect both images: card, title, divider, section label, Toggle right-aligned; off has the knob
left, on has it right. Reject if the card is clipped or the Toggle touches the padding edge.

- [ ] **Step 4: Wire the live bar**

- Add the two Bar fields and their defaults in `init`; set `controls_panel: Some(control_handle)`
  in the per-display `Bar { … }` literal and `controls_rect: [0.0; 4]`.
- Add `fn toggle_controls(&mut self)` mirroring `toggle_panel`, using `controls_panel`,
  `controls_rect` and `self.width`.
- In `control_button`, add
  `.on_layout(|s: &mut Bar, rect| s.controls_rect = rect)` and
  `.on_press(|s: &mut Bar| s.toggle_controls())`; change its label/help to `Control Center`.
- Create the overlay after the Wi-Fi overlay in the display loop: name `omn-bar-controls`,
  `OverlaySpec` like the Wi-Fi one (`view: control_center::view`, `Align::Start`,
  `ScreenEdge::Top`, `interactive: true`), `OverlayInput::All`, `KeyPolicy::OnDemand`,
  `prewarm: true`, `ContentSizing::FitHeight`, min `(PANEL_W, MIN_H)`, max
  `(PANEL_W, control_max)` where
  `control_max = MAX_H.min((height - SURFACE - PANEL_GAP).max(MIN_H))`,
  `WaylandLayer::Overlay`, `ExclusiveZone::Ignore`, outside name
  `omn-bar-controls` plus the display suffix, `outside_press`, `on_key`. Install the handle with
  `update(|state, _| state.set_handle(installed))` and collect it in `let mut controls = Vec::new();`.
- Pass `controls` to `watch_config` and `reload_colours`, and update both signatures to loop over
  the control handles' `palette` exactly like the network panels (both the success and the
  file-removed branches).

- [ ] **Step 5: Verify the live behaviour**

Run the full suite, relaunch the bar, and check by hand:

```bash
nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test'
pkill -x omn-bar; sleep 0.3
env -u LD_LIBRARY_PATH setsid ./target/debug/omn-bar >/tmp/opencode/omn-bar.log 2>&1 < /dev/null &
```

Click the icon: the card opens under it. Click the Toggle: it flips and the card stays. Press
Escape and click outside: it closes. Click the icon twice: it closes on the second press. With
the card open, touch `colors.jsonc` and confirm the card repaints.

- [ ] **Step 6: Document the snapshot commands and commit**

Add a short README section with the two `--window omn-bar-controls` commands above.

```bash
git add src/control_center.rs src/main.rs README.md snapshots/controls-dark-off.png snapshots/controls-dark-on.png design/2026-12-06-control-center-popup.md docs/superpowers/plans/2026-12-06-control-center-popup.md
git commit -m "feat(bar): open the control centre card from the bar icon"
```

---

### Task 3: English copy pass for the Wi-Fi panel

**Files:**
- Modify: `src/network/panel.rs`
- Modify: `src/network/provider.rs`
- Modify: `src/main.rs` (the demo connection error at `scene_panel_error`)
- Modify: `snapshots/panel-*.png`

- [ ] **Step 1: Replace the strings**

Keep `Wi-Fi`, `DHCP`, `Cloudflare`, `Google`, `IP`, `Gateway`, `Ping` and `AGUIBAL-5.8Ghz`.
Replace, with the same capitalisation style:

| Spanish | English |
|---|---|
| `No se pudo conectar; revisa la contraseña` | `Couldn't connect; check the password` |
| `No se pudo conectar` | `Couldn't connect` |
| `Abrir portal cautivo` (label and text) | `Open captive portal` |
| `Iniciá sesión o aceptá los términos de la red para acceder a internet.` | `Sign in or accept the network's terms to get online.` |
| `Automático` | `Automatic` |
| `Señal` / `Frecuencia` | `Signal` / `Frequency` |
| `DNS en uso` | `DNS in use` |
| `SERVIDOR DNS` | `DNS SERVER` |
| `Personalizado` | `Custom` |
| `Esta red no tiene un perfil guardado` | `This network has no saved profile` |
| `VPN activa: el DNS puede estar definido por la VPN` | `VPN active: DNS may be set by the VPN` |
| `Aplicar` (text and label) | `Apply` |
| `Volver` | `Back` |
| `CONECTADO` | `CONNECTED` |
| `INICIO DE SESIÓN REQUERIDO` | `SIGN-IN REQUIRED` |
| `Buscando…` | `Scanning…` |
| `Desconectar` (label and text) | `Disconnect` |
| `NetworkManager no está disponible` | `NetworkManager unavailable` |
| `Wi-Fi desactivado` | `Wi-Fi off` |
| `Redes conocidas` | `Known networks` |
| `Redes disponibles` | `Available networks` |
| `No hay redes` | `No networks` |
| `Conectar a {}` | `Connect to {}` |
| `¿olvidar?` / `olvidar` | `forget?` / `forget` |
| `Olvidar {}` | `Forget {}` |
| `Conectar` (text and label) | `Connect` |
| `Contraseña` (placeholder) | `Password` |
| `Configuración de red…` (label and text) | `Network settings…` |
| `NetworkManager no está disponible` in `provider.rs` | `NetworkManager unavailable` |
| `Guardado; se aplicará en la próxima conexión` | `Saved; it will apply on the next connection` |

Also update the doc comments that name `Personalizado` (`Custom`) and `Avanzado…`
(`Advanced…`), and the demo error in `scene_panel_error`.

- [ ] **Step 2: Update the tests that pin copy**

In `src/network/panel.rs` tests: the failed-attempt assertion now expects
`"Couldn't connect; check the password"`, and `details_status_names_the_two_states` expects
`"CONNECTED"` and `"SIGN-IN REQUIRED"`.

- [ ] **Step 3: Prove no Spanish copy remains**

Run:
`grep -rn '[áéíóúñ¿¡]' src`
Expected: only `src/jsonc.rs`'s `café ☕` fixture. Also grep the unaccented words above and expect
none.

- [ ] **Step 4: Regenerate the panel snapshots**

```bash
for s in list secret connecting error scanning details details-portal details-custom; do
  ./target/debug/omn-bar --window omn-bar-panel --scene "panel-$s" --snap "snapshots/panel-$s.png" --size 270x540 --scale 2 --at 1.0
done
```

Inspect them: no clipped English strings, same layout as before.

- [ ] **Step 5: Run the suite and commit**

```bash
nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test'
git add src/network/panel.rs src/network/provider.rs src/main.rs snapshots/panel-*.png
git commit -m "style(network): write the Wi-Fi panel in English"
```

---

### Task 4: Record the future language system

**Files:**
- Modify: `TODO.md`

- [ ] **Step 1: Add the note**

Under `## Later`, add:

```markdown
## Later: internationalisation

- **One language table for every string.** All visible copy is English today and hard-coded at
  the drawing site. A future `i18n` module should key each string (bar, panel, control centre,
  tooltips), read a table or language file beside the other configs, and fall back to English
  when a key or file is missing. Text resolves at view time, like the palette; the `Live`
  bindings and the network provider stay untouched.
```

- [ ] **Step 2: Final verification and commit**

```bash
nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test'
pkill -x omn-bar; sleep 0.3
env -u LD_LIBRARY_PATH setsid ./target/debug/omn-bar >/tmp/opencode/omn-bar.log 2>&1 < /dev/null &
git add TODO.md
git commit -m "docs: note the future internationalisation pass"
```

Expected: suite green, bar running with the control card and the English panel.
