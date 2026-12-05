# Network indicator and native Wi-Fi panel

Status: approved
Date: 2026-12-04

## Intent

Replace the `network` module of waybar and the `wifitui` TUI with one drawn indicator in the
bar's right region, immediately left of the battery, whose click opens a Wi-Fi panel drawn with
Rune. Everything is resolved through NetworkManager over D-Bus with `zbus`; no `nmcli`, no other
binary, no new system dependency.

The indicator should read as a macOS Wi-Fi fan, not a font glyph: a dot and three concentric
arcs, active arcs at full ink and the rest dimmed. Clicking it opens a macOS-style dropdown with
the radio switch, the current network, the available networks and a footer that can still launch
an advanced TUI.

## Why

`wifitui` is a terminal program launched on click, so checking or changing networks means leaving
the desktop for a TUI. A bar-native panel keeps the interaction in place, matches the bar's own
look, and lets the indicator react to NetworkManager events instead of polling the shell.

## Goals

- A drawn Wi-Fi fan with signal arcs, a connecting sweep, a disconnected slash, a wired icon and
  a limited-connectivity warning, all in palette colours.
- One shared, event-driven NetworkManager provider behind a small backend trait, so an `iwd`
  backend can be added later without touching the indicator or the panel.
- A panel that lists networks, scans on open, connects to saved, open and WPA-PSK networks,
  disconnects, and toggles the radio.
- Operation results and errors leave the UI thread and arrive as state.
- Unit tests for signal mapping, rates, SSID decoding, list de-duplication and ordering, and the
  settings passed to `AddAndActivateConnection`; headless snapshots for the indicator and panel
  states.

## Non-goals

- No secret agent, no 802.1X/enterprise/EAP, no WPS, no hotspot, no VPN, no proxy or DNS editing.
- No `iwd` backend in this change; only the trait boundary that makes it possible.
- No polling of NetworkManager state. Bandwidth is the one sampled value; it never changes the
  state that schedules a repaint except while the tooltip is open.
- No network configuration editor. The footer launches the user's command.

## Anti-goals

- The bar must still start and draw when NetworkManager is missing, stopped or restarted.
- No password may appear in omn-bar's logs, its persistent state or a committed snapshot.
  NetworkManager keeps the key of a saved profile in its own keyfile on disk.
- A connect attempt must not freeze the bar; the panel stays responsive while it runs.

## Constraints

- Rune only for drawing; no new font glyphs for the fan, the wired icon, the lock or the check.
- Colours come from the palette's `base`, `accent`, `variant` and `heading`; no status colours.
- `zbus` 5 is already in the lockfile (Rune depends on it) and is added as a direct dependency;
  no system packages and no external commands.
- Committed files contain no absolute home paths or machine names; `$HOME` is expanded at run
  time.
- Match the module layout and test style of `src/battery.rs` and `src/battery/config.rs`.

## Approaches

### Provider concurrency

1. **Provider thread + command channel + signal threads (chosen).** One thread owns the blocking
   `zbus` connection and the network state. A second thread reads NetworkManager signals through
   one broad match rule and forwards typed events; a third, tiny one watches the manager's bus
   name so a restart is noticed. The bar and the panel send commands through a
   `std::sync::mpsc` channel; results are published with `OverlayHandle::update` /
   `update_if`.
   - No async runtime, same process shape as the battery reader.
   - One owner of state; the signal thread filters against a `Tracked` snapshot the provider
     rewrites, so changing the tracked AP needs no re-subscription.
   - Cost: three mostly-idle threads and one extra hop per event.

2. **Async `zbus` on a small executor.** Signal and command streams can be fused and cancelled
   cleanly, but it adds a second concurrency model next to the bar's threads for little gain.

3. **No provider; call NetworkManager from the view or on demand.** Shortest to start, but it
   polls, duplicates the connection and blocks a frame. It violates the event-driven requirement.

### Popover surface

- **A separate overlay per display (chosen).** Rune's layer-shell overlay supports a rect
  placement, its own input region, an outside-press catcher, content-sized height, and on-demand
  keyboard focus. The bar keeps its size and exclusive zone.
- **Grow the bar surface downward.** One surface, but it changes the exclusive zone and input
  region every time the panel opens, and a mistake leaves a full-width hole over windows.

## Architecture

### Modules

```
src/network.rs             indicator, shared snapshot, provider loop, repaint rules
src/network/backend.rs     Backend trait, Network, command and event types
src/network/nm.rs          blocking zbus implementation of Backend and signal parsing
src/network/config.rs      network.jsonc: path, load, read, stamp, advanced command
src/network/panel.rs       panel state, panel view, open/close, panel key handling
```

### Threads

```
 UI (bar overlays, one per display)        panel overlays (one per display)
   | commands (mpsc)                            | commands (mpsc)
   +---------------> provider thread <----------+
                        |  ^
       snapshot/panel data |  | typed events (mpsc)
                        v  |
                  OverlayHandle::update
                        |
                 NM signal thread (one blocking MessageIterator)
                        |
        provider writes Tracked (Arc<RwLock<_>>) directly;
        the signal thread filters every message against it.
```

- The provider starts once per process, after the bars and panels exist, exactly where
  `battery::watch` starts today. Headless snapshots and `--scene` never start it.
- The provider owns the backend, the network state and the in-flight attempt. It receives UI
  commands and typed signal events on one `mpsc`, and uses `recv_timeout` so the 3 s bandwidth
  sample can fire while the tooltip or a panel is open.
- The provider holds `Vec<OverlayHandle<Bar>>` and `Vec<OverlayHandle<panel::State>>`.
- A command is a plain enum; a typed secret lives only in the command and in the in-flight
  attempt's own copy, and is dropped when the attempt ends.
- If the provider cannot reach the bus, it publishes `Unavailable`; the panel shows a message and
  the toggle is disabled. It retries when the panel opens and when a name-watch thread reports
  that `org.freedesktop.NetworkManager` has an owner again.

### Signal thread

A blocking `MessageIterator` cannot wait on a rule and a command channel at once, and its rule
cannot be changed without rebuilding it while blocked. So the signal thread subscribes once, for
the process lifetime, with one broad rule:

```
type='signal', sender='org.freedesktop.NetworkManager',
path_namespace='/org/freedesktop/NetworkManager'
```

That covers `PropertiesChanged` on the manager, devices, APs, active connections and settings,
plus `AccessPointAdded`/`Removed`, `StateChanged`, `DeviceAdded`/`Removed` and
`NewConnection`/`ConnectionRemoved`. The provider publishes the paths it currently tracks in an
`Arc<RwLock<Tracked>>`; the signal thread matches each message against that set and forwards only
what the provider needs, as a typed `Event`. Re-pointing the active AP or panel is one write to
`Tracked`, not a re-subscription or a third channel.

A second, tiny thread owns the `org.freedesktop.DBus` `NameOwnerChanged` rule for
`org.freedesktop.NetworkManager`, because a single rule cannot name two senders. It only reports
appearance and disappearance.

### Backend trait

```rust
pub trait Backend: Send {
    fn snapshot(&mut self) -> Result<Snapshot, Error>;
    fn networks(&mut self) -> Result<PanelData, Error>;
    fn scan(&mut self) -> Result<PanelData, Error>;
    fn connect(&mut self, target: &Network, secret: Option<&str>) -> Result<Attempt, Error>;
    /// Follows an activation started here or seen on the bus.
    fn progress(&mut self, active: &ObjectPath) -> Result<Progress, Error>;
    fn disconnect(&mut self, active: &ObjectPath, device: &ObjectPath) -> Result<(), Error>;
    fn set_wireless(&mut self, on: bool) -> Result<(), Error>;
    /// The paths the signal thread should forward right now.
    fn tracked(&self) -> Tracked;
}
```

`scan` calls `RequestScan` and then reads the access point list; `networks` reads it without
scanning and is what an open panel and the AP list signals use. `connect` decides from the row:

- `profile: Some(path)` and `secret: None` → `ActivateConnection(profile, device, ap)`.
- any other row → `AddAndActivateConnection2` (persisted as a saved profile) and, when a secret
  is given, the `802-11-wireless-security` section.

This keeps one command shape for the panel, and puts the only policy that needs D-Bus types
(settings maps) inside the NM backend. `Attempt` carries the active-connection path to follow.
The NM implementation owns the connection, the tracked device, the active AP and the active
connection. Pure helpers (settings maps, dedup, ordering, decoding) live outside the trait so
they are unit-tested without a bus.

### State and repaint rule

```rust
pub struct Snapshot {
    pub kind: Kind,
    /// An activation in flight, whether started here or seen on the bus.
    pub attempt: Option<Attempt>,
    pub bandwidth: Bandwidth, // excluded from equality
}

pub enum Kind {
    Wifi { ssid: String, iface: String, mhz: u32, bars: u8, secured: bool, connectivity: Connectivity },
    Ethernet { iface: Option<String> },
    Disconnected { wireless: bool }, // false: radio off
    Unavailable,
}

pub struct Attempt {
    /// The active connection to follow; it is not part of the visual equality.
    pub active: ObjectPath,
    pub ssid: Option<String>,
    pub mhz: Option<u32>,
    pub bars: Option<u8>,
    pub secured: bool,
}

pub enum Progress {
    Connecting,
    Activated,
    Failed { no_secrets: bool },
}

pub struct PanelData {
    pub networks: Vec<Network>,       // deduped and ordered by the pure helpers
    pub known: Vec<Known>,            // every saved Wi-Fi profile
    pub current: Option<Current>,
    pub scanning: bool,
    pub unavailable: bool,
    /// The radio switch's state; `false` also means the radio is off.
    pub wireless: bool,
    /// The activation in flight, so every open panel draws its row spinner.
    pub attempt: Option<Attempt>,
    /// One attempt's result, delivered once; `seq` lets a panel ignore an old outcome.
    pub outcome: Option<Outcome>,
}

pub struct Known {
    pub ssid: String,
    pub profile: ObjectPath,
    pub secured: bool,                // the profile has a security section
}

pub struct Outcome {
    pub seq: u64,
    pub ssid: String,
    pub ok: bool,
    pub no_secrets: bool,
    /// Whether the attempt carried a typed secret.
    pub typed: bool,
}

pub struct Network {
    pub ssid: String,
    pub ap: ObjectPath,
    pub strength: u8,
    pub bars: u8,
    pub mhz: u32,
    pub secured: bool,
    pub profile: Option<ObjectPath>,  // Some: a saved profile matches this SSID
}

pub struct Current {
    pub ssid: String,
    pub mhz: u32,
    pub bars: u8,
    pub secured: bool,
    pub active: ObjectPath,           // active connection, for Deactivate
    pub device: ObjectPath,
}
```

- `attempt` comes from `ActivatingConnection` / device `State == CONNECTING` when the attempt was
  not started here, and from the command's own `Network` when it was. It drives the sweep and
  the tooltip; it is `None` once the active connection reports success or failure.
- Store `bars: u8` (0..=3), not raw strength. Two readings with the same bars compare equal.
- `PartialEq` for `Snapshot` compares `kind` and `attempt` (SSID, band, bars, secured). Bandwidth
  never commits a state change; it is repainted only for a bar whose tooltip is open.
- The panel holds `PanelData` plus its own UI state (expanded row, typed secret, error, hover).
  A provider update replaces `data` and asks the UI state to reconcile (drop a row that vanished,
  keep the typed secret for the same row), never the other way around.

## Data

### NetworkManager

| Object | Members read | Signals followed |
| --- | --- | --- |
| `/org/freedesktop/NetworkManager` | `State`, `Connectivity`, `PrimaryConnection`, `WirelessEnabled`, `Devices`, `ActivatingConnection` | `PropertiesChanged` |
| Wi-Fi device | `ActiveAccessPoint`, `State`, `StateReason`, `Interface`, `IpInterface`, `LastScan` | `PropertiesChanged`, `AccessPointAdded`, `AccessPointRemoved` |
| Active AP | `Ssid`, `Strength`, `Frequency`, `Flags`, `WpaFlags`, `RsnFlags` | `PropertiesChanged` |
| Active connection | `State`, `Devices`, `SpecificObject`, `Id` | `PropertiesChanged` |
| Settings | `ListConnections`, each connection's `Filename` and `GetSettings` | `NewConnection`, `ConnectionRemoved` |

- Wi-Fi signal bars: `>= 67 -> 3`, `>= 34 -> 2`, `> 0 -> 1`, `0 -> 0`.
- Frequency: `MHz / 1000`, one decimal, e.g. `2437 -> 2.4 GHz`, `5180 -> 5.2 GHz`.
- SSID: raw `ay` decoded with lossy UTF-8; empty SSIDs are hidden.
- Secured: `Flags & 1` or non-zero `WpaFlags`/`RsnFlags`.
- Known: a file-backed connection in Settings with `802-11-wireless.ssid` equal to the network's
  SSID; the profile path travels with the `Network` row. Volatile profiles (empty `Filename`) are
  skipped, so an in-memory profile never claims a known row. Profiles with no matching AP are
  still returned in `known`, so the panel can list them dimmed.
- Forget: `Delete` on the matching `Settings.Connection` object; the panel confirms in place.
- Connectivity `limited` or `portal` draws the warning.
- `scanning` starts when `RequestScan` is sent and clears when the device's `LastScan` changes;
  a one-shot 3 s fallback clears it if no `LastScan` update arrives. Reduced motion replaces the
  shimmer with a static label.
- When `ActiveAccessPoint` changes, the provider rewrites `Tracked`; the signal thread's next
  message filters against the new path. While no panel is open the provider drops AP list
  events, so a resting bar does no list work.

### Bandwidth

- Counters: `/sys/class/net/<iface>/statistics/{rx,tx}_bytes`, where `<iface>` is the primary
  connection's device interface (`Interface` or `IpInterface`).
- Sample every 3 s only while a network tooltip is hovered or the panel is open. The hover
  handler and panel open/close set an `AtomicBool`; a resting bar reads nothing.
- The rate comes from the delta between consecutive samples divided by their real elapsed time.
- Formatting: `B/s` below 1000, integer `kB/s` above, one decimal `MB/s` above 1 000 000.
- Bandwidth is stored in `Snapshot` but outside its `PartialEq`; a sample only repaints bars whose
  `hovered` is true and never changes the committed state.

## Indicator

Module size 20×26 hit target, drawn at roughly 16×13. `.key("network")`, `.role("image")`,
label and tooltip.

### States

| State | Drawing |
| --- | --- |
| Wi-Fi, bars 1–3 | dot + 3 arcs; first `bars` arcs at full ink, the rest at 0.25 |
| Wi-Fi, bars 0 | all arcs at 0.25, no dot highlight |
| Connecting | arcs light up outward in sequence, looping; reduced motion holds the lit pose |
| Disconnected / radio off | dim fan with a diagonal slash across it |
| Ethernet primary | drawn cable: plug body, strain relief, two contact lines, cable tail |
| Limited / portal | fan plus a small warning triangle in `accent` at the lower right |
| NetworkManager unavailable | same as disconnected, tooltip `NetworkManager unavailable` |

- Active arcs and the dot use `base`; inactive arcs are `base` at 0.25 alpha; the slash is
  `variant`; the warning is `accent`; the cable is `base`.
- Arc geometry: centre at the dot, three radii, 90° sweep, round caps, stroke about 1.4 pt.
  Points are built by sampling the arc so the same function can be tested and reused by the panel
  rows.
- Arc changes animate with the existing no-bounce spring; connecting uses three
  `LoopSpec::opacity` tracks with increasing `delay` (about 0 / 0.2 / 0.4 s, period 1.2 s).
- Reduced motion: connecting draws the fully lit fan; no loop is attached.

### Tooltip

- Wi-Fi: `.help("SSID (5.2 GHz)")` plus `.help_row("⇣1.2 MB/s  ⇡34 kB/s")`.
- Ethernet: one row with the bandwidth line.
- Disconnected: `Disconnected`; radio off: `Wi-Fi off`; unavailable: as above.
- Connecting while the SSID is known: the Wi-Fi rows, no extra state word.

### Click

A press toggles the panel for that display: it computes the module's on-screen rect, places the
panel under it and shows it; a second press hides it.

### Displays

Each display owns an independent panel: opening one on display B leaves display A's open, and
A's outside catcher dismisses only A. The panel UI state (expanded row, typed secret, error) is
per display; the provider broadcasts the shared `PanelData` to every open panel. Bandwidth
interest is an `AtomicUsize` of open panels, so sampling stops only when the last one closes.

## Panel

```
┌───────────────────────────────┐
│ Wi-Fi                    [◉]  │   header: title + radio switch
│  ◕  AGUIBAL-5.8Ghz        ✓  │   current network, fan, Disconnect
│  Configuración de red…        │   advanced command, right after the current row
│  ───────────────────────────  │
│  Redes conocidas              │   saved profiles, current excluded
│  ◕  Casa              🔒 Olvidar │   in range: fan, lock, forget
│     Oficina           🔒 Olvidar │   out of range: dim text, no fan
│  Redes disponibles            │   scan minus current and known
│  ◔  Cafe-Guest           🔒   │
│  ◔  [ password field ] [Conn] │   expanded secured row
│  ◔  Hotel            error…   │   brief failure + retry
└───────────────────────────────┘
```

- Width 270 pt, height fitted to content (min about 220, capped at 420 pt or whatever the display
  leaves below the bar, whichever is shorter). Rounded card
  in the bar's tint with the same glass material, hairline border and 6 pt radius. Padding 12,
  listed row height 24 (the current row is 30), section gaps 6. The expanded editor sits 4 pt
  above its layout slot so the field hugs the row's name, and keeps 6 pt of padding below so the
  next row does not crowd it.
- Header: `Wi-Fi` in `heading` at 13 pt Inter Black and a drawn toggle; the toggle uses `accent`
  when on and `variant` when off, and disables itself when unavailable. The family is named
  explicitly because the built-in faces stop at SemiBold; naming it loads the installed Inter
  weights, and a machine without them falls back to the closest bundled face.
- Current row: fan (same component), SSID in `base`, a drawn check in `accent`, and a
  `Desconectar` action that calls `DeactivateConnection` on the current Wi-Fi active connection.
  Hidden when no Wi-Fi network is active.
- List: on open, `RequestScan` and immediately show `scanning`; the list fills from
  `GetAllAccessPoints`, updated by `AccessPointAdded`/`Removed` until close. A subtle looping
  shimmer sits in the header while scanning; reduced motion shows a static dim label. The list
  is the only scrollable region: when the card reaches its height cap, the rows scroll under the
  fixed header, current row and footer instead of being clipped. It is split into two sections:
  `Redes conocidas` lists the saved Wi-Fi profiles minus the current SSID, and `Redes
  disponibles` lists the scan minus the current SSID and every known SSID, so a network appears
  in one section only. Section labels are 10.5 pt Inter Light in `variant`, a step under the
  rows. A section with no rows is hidden; the empty-list message remains only when both are
  empty.
- Rows: fan, SSID, drawn lock when secured; hover uses Rune's hover style only (no own hover
  state). Saved rows add an `Olvidar` text action: the first press arms `¿Olvidar?`, the second
  deletes the profile, and connecting, opening or closing cancels it. A saved profile with no AP
  in range keeps the icon slot empty and uses `variant` ink; its lock comes from the profile.
- Ordering: saved profiles with an AP in range first, by descending bars then raw strength, then
  the out-of-range profiles by case-insensitive SSID; available networks by descending bars,
  then raw strength, then case-insensitive SSID. Dedup by SSID keeps the strongest AP and its
  path. Empty SSIDs are dropped.
- Connect:
  - Known SSID: `ActivateConnection(profile, device, ap)`.
  - Saved profile with no AP in range: `ActivateConnection(profile, device, "/")`.
  - Known SSID whose activation fails and the row is secured: the row expands for a password,
    including when NetworkManager reports a supplicant failure (a changed key) instead of
    `NO_SECRETS`. Submitting the secret calls `Settings.Connection.Update2` on the same profile
    (read with `GetSettings`, replace `802-11-wireless-security.psk`) and activates it again, so
    the saved profile keeps its other settings and no duplicate is left for the SSID. The field
    opens only when an AP is in range; an out-of-range saved profile shows the error under its
    dim row instead.
  - New open SSID: `AddAndActivateConnection2(settings, device, ap, {"persist": "volatile"})`
    with `802-11-wireless` (`ssid`, `mode: infrastructure`) and no security section. The
    profile stays in memory and is dropped when the connection ends, so an open network is
    never saved and never joins `Redes conocidas`.
  - New secured SSID: the row expands with a `text_input(...).secure()` field and a `Conectar`
    button. Settings add `802-11-wireless-security` with `key-mgmt: wpa-psk` and `psk`. Enter in
    the field submits; Escape collapses the row. `Conectar` stays disabled until the password
    has at least 8 characters.
  - A protected profile added from the panel is persisted to disk and keeps NetworkManager's
    `autoconnect` default, so the network joins `Redes conocidas` and may join on a later boot.
    If the activation never reaches `State == 2`, the profile the attempt added is deleted, so a
    rejected key neither persists nor shadows a retry. `Filename` filtering keeps in-memory
    profiles out of `known`.
  - While an attempt is pending or `WirelessEnabled` is off, row presses are ignored; the
    pending row shows the connecting sweep.
  - Success is active-connection `State == 2`; failure is `4`. Any failure of an in-range
    secured row re-expands the field with `No se pudo conectar; revisa la contraseña`, so a
    rotated key can be typed again. An open row or an out-of-range saved profile keeps the plain
    `No se pudo conectar` error.
- Forget: `Settings.Connection.Delete` on the profile's settings object. The `Olvidar` action is
  confirmed in place (first press arms `¿Olvidar?`, second deletes); the confirmation is panel
  state, never a dialog.
- Password lifetime: typed only in the expanded row's `TextEdit`; moved into the command and
  dropped when the attempt ends. It is never written to the panel state after the command is
  built, never logged, and never in a snapshot. NetworkManager stores the key of a saved
  profile in its own keyfile; omn-bar only passes it over the bus.
- Footer: `Configuración de red…` sits right after the current row (or after the header when
  nothing is connected), above the list divider. It runs `advanced_command` as argv, expanding
  `$HOME` in each argument. Default:
  `["rio", "-e", "wifitui", "--theme=$HOME/.config/wifitui/theme.toml"]`.
- Keyboard: the list is a `focus_group`; Up/Down move, Enter activates, Escape collapses an
  expanded row or closes the panel. The overlay requests keys when shown (decided), so Escape and
  arrows work immediately; focus is released when it hides.
- Dismissal: Escape, a press outside (outside-press catcher with holes for the card and the
  trigger), or a second press on the indicator. The card hole follows `card_layout`; a reopen
  starts from the last measured rect, clamped to the display's maximum, and the first open
  starts at that maximum, so a first frame can only over-cover. A too-large hole lets a click
  through, while a too-small one would close the panel.
- Placement: `OverlayPlacement::Rect` at `y = SURFACE + 6`, with the card's right edge under the
  fan's right edge and clamped to the display, on the clicked display's output,
  `WaylandLayer::Overlay`, `ExclusiveZone::Ignore`, `ContentSizing::FitHeight`,
  `KeyPolicy::OnDemand`.

## Config

New `network.jsonc` at `~/.config/omynix/apps/omn-bar/network.jsonc`, written with comments on
first run, parsed like `battery.jsonc` (partial files keep defaults, unknown keys ignored), with
a live-reload stamp in `watch_config`.

```jsonc
{
  // Runs the advanced network TUI from the panel's footer. `$HOME` expands per argument.
  "advanced_command": ["rio", "-e", "wifitui", "--theme=$HOME/.config/wifitui/theme.toml"]
}
```

A missing or malformed file keeps the last good command and warns once; an empty array disables
the footer action.

## Integration

- `Bar` gains `network: network::State`, `network_panel: OverlayHandle<panel::State>`,
  `network_config: network::config::Config`, `network_rect: [f32; 4]` and a command sender.
- The right region inserts `network::view` immediately before `battery::view`. The network
  module reports its rect with `on_layout`, in the bar's display-local points.
- Each display creates its panel overlay first, then its bar overlay; the bar state gets a clone
  of the panel handle and the command sender. The panel state starts with the current palette and
  `network.jsonc`, and its `Slot` shares the display's output name.
- `main` collects `Vec<OverlayHandle<panel::State>>` and passes it to `watch_config`, so
  `reload_colours` and the new `reload_network_config` update open panels live along with the
  bars.
- The provider starts once after both vectors exist, like `battery::watch`; a headless run does
  not start it and adds the `omn-bar-panel` snapshot window instead.
- No new dependency beyond `zbus = "5"`.

## Tests

Pure, no bus:

- `signal_bars`: 0, 1, 33, 34, 66, 67, 100 -> 0, 1, 1, 2, 2, 3, 3.
- `format_rate`: bytes, kB/s, MB/s and the tooltip line.
- `frequency_ghz`: 2412 -> `2.4`, 5180 -> `5.2`, always one decimal.
- `decode_ssid`: valid UTF-8 and lossy replacement for invalid bytes.
- `dedupe_networks`: empty hidden, duplicate SSID keeps the strongest and its AP path.
- `sort_networks`: known first, then bars, then raw strength, then case-insensitive SSID;
  stable.
- `sections`: current excluded; empty SSIDs and duplicate saved SSIDs dropped; known in range
  before out of range, in-range by signal and out-of-range by name; available by signal; no SSID
  in both sections; a section with no rows is empty.
- `begin_connect*`: a press is ignored while an attempt is pending or `WirelessEnabled` is off;
  starting one disarms `Olvidar`.
- `toggle`: a reopen clamps the remembered card to the display cap; the first open starts at it.
- `profile_is_saved`: an empty `Filename` marks a volatile profile, a path marks a saved one.
- `forget_press`: first press arms the confirmation, second sends `Forget` and drops the
  field/error that belonged to the SSID; a vanished or current profile, a new connection and a
  close/open clear the confirmation.
- Provider commands: a failed `Forget` keeps the backend and still refreshes; a `ConnectSaved`
  that never starts yields an outcome and leaves no attempt in flight.
- `settings_for`: open vs WPA-PSK map keys and values; psk only in the secured case; SSID bytes.
- `connect_options`: a secured profile has no `persist` option (saved); an open one is
  `volatile`.
- `profile_is_secured`: true only when the settings carry the security section.
- `Snapshot::repaints`: raw signal changes within the same bars do not repaint; SSID, status,
  connectivity, bars and `attempt` do; bandwidth never does.
- `network::config`: first-run file parses, partial defaults, malformed keeps last, empty command
  disables.
- Panel reducers: scan result dedup/order, expanded row, failure keeps retry, success clears the
  typed secret, a vanished row collapses, data updates keep the typed secret.

Integration (manual, with NetworkManager present): scan, connect, disconnect, toggle, wrong
password, cable unplugged, panel dismissal.

## Snapshots

Headless runs draw the app's main `view` in an ordinary window, not its overlays. The panel
therefore gets a headless-only second window so its real `panel::view` is the thing captured:
`main` returns `[WindowSpec::from_app("omn-bar", app), panel_window]` only when
`rune::is_headless()`. `panel_window` is keyed `omn-bar-panel`; its state owns a fixed panel
snapshot (list, expanded secret row, connecting, error) selected with `--scene`, and it is never
created in a live run. The bar snapshots keep using the module crop on the first window.

```
cargo run -- --window omn-bar-panel --scene panel-list --snap snapshots/panel-list.png \
  --size 270x540 --scale 2 --at 1.0
```

Indicator (`--crop network`): `network-3`, `network-1`, `network-0`, `network-connecting`,
`network-off`, `network-ethernet`, `network-limited`.

Panel (`--window omn-bar-panel --size 270x540`): `panel-list`, `panel-secret`,
`panel-connecting`, `panel-error`.

## Limitations and workarounds

- **Headless overlays:** Rune does not render overlays headlessly. Panel snapshots use the
  headless-only `omn-bar-panel` window described above; live behaviour is checked with the dev
  binary.
- **Wayland window positions:** absolute screen coordinates are hidden, but the bar is anchored
  at the top of each display, so the module's window points are the display-local points the
  overlay rect needs. No workaround beyond one panel per display.
- **AP list subscription:** the blocking zbus iterator keeps its broad rule for the process
  lifetime; the provider drops AP add/remove events while no panel is open. The work is
  confined to panel-open sessions, though the bus match rule itself is not torn down and
  rebuilt (a blocked iterator cannot be reconfigured).
- **Scan completion:** NetworkManager has no "scan finished" signal; `scanning` clears when the
  device's `LastScan` changes, with a one-shot 3 s fallback.
- **No secret agent:** a wrong or missing secret can produce a generic D-Bus failure instead of
  a specific one. A typed-secret attempt re-expands the field on any failure; an in-range
  secured saved row also re-expands it, so a rotated key is retypeable. A failed profile added
  by an attempt is deleted; a saved profile that was retyped is updated in place.
- **Saved protected profiles:** a protected network added from the panel is written to disk with
  its key, so it joins `Redes conocidas` and reconnects without typing again. omn-bar itself
  never stores the secret; it goes to NetworkManager once during the attempt.
- **Volatile open networks:** an open network added from the panel is created with
  `persist: "volatile"`, so it lives only for the session and never joins `Redes conocidas`.
  Reconnecting later means clicking it again.
- **No iwd backend yet:** only the trait boundary exists. The NM implementation is the only one.
- **NetworkManager restarts:** the provider reconnects when the name reappears and republishes
  state; while it is gone the indicator shows the unavailable/disconnected pose.

## Left to the builder

- Exact fan radii, stroke width, spacing, and the angle sampling step.
- Exact toggle, lock, check, cable and warning geometry; all vector shapes.
- Panel width, paddings, row heights and the exact shimmer.
- Warning wording and the exact failure message.
- Whether the scan activity sits in the header or the list.
- Whether the panel updates the current row from the primary connection or from the Wi-Fi active
  connection; the intent is the Wi-Fi one.
