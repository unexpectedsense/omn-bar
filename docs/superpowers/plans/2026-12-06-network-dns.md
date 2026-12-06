# Functional DNS — implementation plan

Design: `design/2026-12-05-network-dns.md`. Phase 1 shipped the static details view; this plan
makes the DNS section read the live IPv4 servers and write the selected preset (or a validated
custom list) back through NetworkManager.

Every task runs its tests before the next one. Commands run from the repository root:

```sh
nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test'
```

Paths below are relative to the `omn-bar` directory. Comments and commit messages are English;
user-facing strings stay Spanish.

---

## Task 1 — Parse and write DNS keys

**Files:** `src/network.rs`, `src/network/backend.rs`

1. In `src/network.rs`, beside `Current`, add:

```rust
/// A comma- or space-separated list of one to three unique IPv4 addresses.
pub fn parse_dns(text: &str) -> Option<Vec<String>> {
    let mut servers: Vec<String> = Vec::new();
    for word in text
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|word| !word.is_empty())
    {
        let address: std::net::Ipv4Addr = word.parse().ok()?;
        let address = address.to_string();
        if !servers.contains(&address) {
            servers.push(address);
        }
    }
    (!servers.is_empty() && servers.len() <= 3).then_some(servers)
}
```

2. In `src/network/backend.rs`, add:

```rust
/// Writes a manual or automatic IPv4 DNS choice into one group map, leaving every other
/// group and key untouched. `None` restores DHCP.
pub fn set_dns_settings(settings: &mut Settings, servers: Option<&[String]>) -> Result<(), Error> {
    let ipv4 = settings.entry("ipv4".to_owned()).or_default();
    match servers {
        Some(servers) => {
            let mut addresses = Vec::with_capacity(servers.len());
            for server in servers {
                let address: std::net::Ipv4Addr = server
                    .parse()
                    .map_err(|_| Error(format!("invalid DNS address: {server}")))?;
                addresses.push(u32::from(address));
            }
            ipv4.insert("dns".to_owned(), Value::from(addresses));
            ipv4.insert("ignore-auto-dns".to_owned(), Value::from(true));
        }
        None => {
            ipv4.remove("dns");
            ipv4.insert("ignore-auto-dns".to_owned(), Value::from(false));
        }
    }
    Ok(())
}
```

3. Tests:
   - `parse_dns` accepts `"1.1.1.1, 1.0.0.1"` and `"8.8.8.8 8.8.4.4"`, de-duplicates, rejects empty,
     junk, IPv6, and four addresses.
   - `set_dns_settings` on `settings_for("Home", None)` keeps `connection` and
     `802-11-wireless`, sets `ipv4.dns` to the three `u32`s and `ignore-auto-dns == true`; the
     `None` case removes `dns` and sets `ignore-auto-dns == false`.
   - The `None` case starts from a map that already has a `dns` key.

Commit: `network: parse and write IPv4 DNS settings`

---

## Task 2 — Read live DNS into `PanelData`

**Files:** `src/network.rs`, `src/network/nm.rs`, every `PanelData { .. }` literal.

1. Add to `src/network.rs`:

```rust
/// The active connection's IPv4 DNS servers and the controls' state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DnsInfo {
    /// The live servers, in resolver order.
    pub servers: Vec<String>,
    /// The profile takes its servers from DHCP.
    pub automatic: bool,
    /// The active connection is Wi-Fi with a saved profile.
    pub editable: bool,
    /// A write is running.
    pub pending: bool,
    /// The last write failed.
    pub error: Option<String>,
    /// The profile was saved but not applied to the live device.
    pub notice: Option<String>,
}
```

2. `PanelData` gains `pub dns: DnsInfo`; `Default` sets `DnsInfo::default()`.

3. Add `const IP4_IFACE: &str = "org.freedesktop.NetworkManager.IP4Config";` to `nm.rs`.

4. In `nm.rs`, add a private helper by `update_psk`:

```rust
fn dns_info(&self) -> DnsInfo {
    let mut info = DnsInfo::default();
    let Some(primary) = &self.primary else {
        return info;
    };
    let active = match self.proxy(primary, ACTIVE_IFACE) {
        Ok(proxy) => proxy,
        Err(_) => return info,
    };
    let ip4: Path = active.get_property("Ip4Config").unwrap_or_else(|_| root());
    if ip4.as_str() != "/"
        && let Ok(proxy) = self.proxy(&ip4, IP4_IFACE)
    {
        let data: Vec<HashMap<String, OwnedValue>> =
            proxy.get_property("NameserverData").unwrap_or_default();
        info.servers = data
            .iter()
            .filter_map(|entry| {
                let value = entry.get("address")?.try_clone().ok()?;
                String::try_from(value).ok()
            })
            .collect();
        if info.servers.is_empty() {
            let legacy: Vec<u32> = proxy.get_property("Nameservers").unwrap_or_default();
            info.servers = legacy
                .into_iter()
                .map(|address| std::net::Ipv4Addr::from(address).to_string())
                .collect();
        }
    }
    let profile: Path = active.get_property("Connection").unwrap_or_else(|_| root());
    if profile.as_str() == "/" {
        return info;
    }
    let Ok(connection) = self.proxy(&profile, CONNECTION_IFACE) else {
        return info;
    };
    let Ok(settings) = connection.call::<_, HashMap<String, HashMap<String, OwnedValue>>>(
        "GetSettings",
        &(),
    ) else {
        return info;
    };
    let saved = connection
        .get_property::<String>("Filename")
        .is_ok_and(|filename| profile_is_saved(&filename));
    info.editable = saved && backend::profile_is_wifi(&settings);
    info.automatic = settings
        .get("ipv4")
        .and_then(|ipv4| ipv4.get("ignore-auto-dns"))
        .and_then(|value| {
            let value = value.try_clone().ok()?;
            bool::try_from(value).ok()
        })
        .is_none_or(|ignore| !ignore);
    info
}
```

5. In `networks()`, before `Ok(PanelData { .. })`, `let dns = self.dns_info();` and add
   `dns,` to the literal. Fill the remaining literals with `dns: DnsInfo::default()` or
   `..PanelData::default()` where they already use it (`provider.rs`, `panel.rs` tests,
   `main.rs::panel_demo`).

6. Tests (pure, no bus): none for `dns_info` itself; add a `network.rs` test that `DnsInfo`
   defaults to automatic and non-editable is **not** required. Keep the suite compiling.

Commit: `network: read the active connection's IPv4 DNS`

---

## Task 3 — `SetDns` command through the provider

**Files:** `src/network/backend.rs`, `src/network/nm.rs`, `src/network/provider.rs`

1. `backend.rs`:

```rust
/// How far one DNS write got.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DnsOutcome {
    /// Saved and applied to the live device.
    Applied,
    /// Saved, but `Reapply` refused; it applies on the next connection.
    SavedOnly,
}
```

2. Extend `Backend`:

```rust
fn set_dns(&mut self, servers: Option<&[String]>) -> Result<DnsOutcome, Error>;
```

3. `nm.rs`: extract the owned-map conversion from `update_psk` into
   `fn settings_map(stored: HashMap<String, HashMap<String, OwnedValue>>) -> Settings`, use it in
   `update_psk`, then implement:

```rust
fn set_dns(&mut self, servers: Option<&[String]>) -> Result<DnsOutcome, Error> {
    let primary = self
        .primary
        .clone()
        .ok_or_else(|| Error("no active connection".to_owned()))?;
    let device = self
        .device
        .clone()
        .ok_or_else(|| Error("no Wi-Fi device".to_owned()))?;
    let active = self.proxy(&primary, ACTIVE_IFACE)?;
    let profile: Path = active.get_property("Connection")?;
    if profile.as_str() == "/" {
        return Err(Error("the network has no saved profile".to_owned()));
    }
    let connection = self.proxy(&profile, CONNECTION_IFACE)?;
    let stored: HashMap<String, HashMap<String, OwnedValue>> =
        connection.call("GetSettings", &())?;
    let mut settings = settings_map(stored);
    backend::set_dns_settings(&mut settings, servers)?;
    let _: HashMap<String, HashMap<String, OwnedValue>> =
        connection.call("Update2", &(settings, UPDATE2_TO_DISK))?;

    let device = self.proxy(&device, DEVICE_IFACE)?;
    let (applied, version): (HashMap<String, HashMap<String, OwnedValue>>, u64) =
        device.call("GetAppliedConnection", &(0u32,))?;
    let mut applied = settings_map(applied);
    backend::set_dns_settings(&mut applied, servers)?;
    match device.call::<_, ()>("Reapply", &(applied, version, 0u32)) {
        Ok(()) => Ok(DnsOutcome::Applied),
        Err(_) => Ok(DnsOutcome::SavedOnly),
    }
}
```

4. `provider.rs`:
   - `Command::SetDns { servers: Option<Vec<String>> }`.
   - `Provider` gains `dns_pending: bool` and `dns_message: Option<DnsMessage>` with
     `enum DnsMessage { Error(String), Notice(String) }` (private), both reset by `unavailable()`.
   - `fn attach_dns(&self, mut data: PanelData) -> PanelData` copies `dns_pending` and the
     message into `data.dns`; call it on the `Ok` paths of `refresh_with` and `scan`.
   - Dispatch and handler:

```rust
Command::SetDns { servers } => self.set_dns(servers),

fn set_dns(&mut self, servers: Option<Vec<String>>) {
    self.dns_pending = true;
    self.dns_message = None;
    self.panel.dns.pending = true;
    self.panel.dns.error = None;
    self.panel.dns.notice = None;
    self.publish_panel();
    let result = match self.backend.as_mut() {
        Some(backend) => backend.set_dns(servers.as_deref()),
        None => Err(backend::Error("NetworkManager is not available".to_owned())),
    };
    self.dns_pending = false;
    match result {
        Ok(DnsOutcome::Applied) => {}
        Ok(DnsOutcome::SavedOnly) => {
            self.dns_message = Some(DnsMessage::Notice(
                "Guardado; se aplicará en la próxima conexión".to_owned(),
            ));
        }
        Err(err) => self.dns_message = Some(DnsMessage::Error(err.0)),
    }
    self.refresh();
}
```

Use a Spanish message for the unavailable case too (`"NetworkManager no está disponible"`).

5. Add `set_dns` to every `impl Backend` in tests (`Flaky`, `Stub`). `Stub` gains
   `fail_dns: bool` and `saved_only: bool`, notes `"set_dns"`, and returns the matching outcome.

6. Provider tests with `Stub`:
   - `Command::SetDns { servers: Some(vec!["1.1.1.1".into()]) }` logs `["set_dns", "snapshot"]`,
     leaves `pending == false` and `error == None`.
   - `fail_dns` sets `panel.dns.error` and still refreshes.
   - `saved_only` sets `panel.dns.notice` and no error.

Commit: `network: apply DNS through Update2 and Reapply`

---

## Task 4 — Panel reducers

**Files:** `src/network/panel.rs`

1. `State`: remove `pub dns: DnsChoice`; add `pub dns_editing: bool` and
   `pub dns_custom: TextEdit`. Initialize to `false` / `TextEdit::new("")`.

2. Clear both in `toggle`, `shut` and `open_details` (with `dns_custom.clear()`).

3. Add:

```rust
/// The addresses a preset applies; DHCP restores automatic DNS.
pub fn preset_addresses(choice: DnsChoice) -> Option<Vec<String>> {
    match choice {
        DnsChoice::Dhcp => None,
        DnsChoice::Cloudflare => Some(vec!["1.1.1.1".to_owned(), "1.0.0.1".to_owned()]),
        DnsChoice::Google => Some(vec!["8.8.8.8".to_owned(), "8.8.4.4".to_owned()]),
        DnsChoice::Custom => None,
    }
}

/// Which preset the live profile matches; custom while its editor is open.
pub fn dns_choice(state: &State) -> DnsChoice {
    if state.dns_editing {
        return DnsChoice::Custom;
    }
    let dns = &state.data.dns;
    if dns.automatic {
        return DnsChoice::Dhcp;
    }
    for choice in [DnsChoice::Cloudflare, DnsChoice::Google] {
        if preset_addresses(choice).as_deref() == Some(dns.servers.as_slice()) {
            return choice;
        }
    }
    DnsChoice::Custom
}

/// A preset press writes immediately; Personalizado only opens the editor.
pub fn select_dns(state: &mut State, choice: DnsChoice) {
    if state.data.dns.pending {
        return;
    }
    match choice {
        DnsChoice::Custom => {
            if !state.data.dns.editable {
                return;
            }
            state.dns_editing = true;
            state.dns_custom.text = state.data.dns.servers.join(", ");
        }
        _ => {
            if !state.data.dns.editable {
                return;
            }
            state.dns_editing = false;
            state.commands.command(provider::Command::SetDns {
                servers: preset_addresses(choice),
            });
        }
    }
}

/// Applies the typed list; invalid or empty input sends nothing.
pub fn apply_dns(state: &mut State) {
    if !state.data.dns.editable || state.data.dns.pending {
        return;
    }
    let Some(servers) = parse_dns(&state.dns_custom.text) else {
        return;
    };
    state.commands.command(provider::Command::SetDns {
        servers: Some(servers),
    });
}
```

4. Tests:
   - Cloudflare/Google/DHCP send the exact server list (`None` for DHCP) through a
     `provider::channel()`, and close the editor.
   - Custom sends nothing, opens the editor, and prefills the live servers.
   - `apply_dns` with `"1.1.1.1 basura"` sends nothing; with `"9.9.9.9, 149.112.112.112"` sends
     those two.
   - Neither preset nor apply sends when `editable == false` or `pending == true`.
   - `dns_choice` is DHCP when automatic, Cloudflare/Google for those exact lists, and Custom
     for a different manual list or while editing.
   - Replace `selecting_a_dns_preset_is_ui_only` with the new behavior.

Commit: `panel: send DNS presets and custom servers`

---

## Task 5 — DNS section renders real state

**Files:** `src/network/panel.rs`

1. `details_grid(state, colors)` reads `state.data.dns.servers` for the “DNS en uso” row:
   `join(", ")` when non-empty, otherwise `"Automático"`. Pass `colors` as today.

2. `dns_section`:
   - `let choice = dns_choice(state);`
   - `let enabled = state.data.dns.editable && !state.data.dns.pending;`
   - `dns_button` takes `selected: bool` and `enabled: bool`; build with
     `.role("radio").checked(selected)` and `.disabled(!enabled)`, and only attach `.on_press`
     when enabled.
   - After the presets row, when `state.dns_editing`, add the editor:

```rust
row()
    .w_full()
    .gap(4.0)
    .items_center()
    .child(
        text_input(&state.dns_custom, type_::LABEL)
            .key("network-dns")
            .grow(1.0)
            .h(26.0)
            .px(8.0)
            .radius(4.0)
            .fill(t.control_track)
            .placeholder("1.1.1.1, 1.0.0.1", colors.variant.alpha(0.6))
            .single_line(),
    )
    .child(dns_apply_button(state, colors, t))
```

   - `dns_apply_button` uses `DETAILS_DNS`, `.radius(4.0)`, `.role("button")`,
     `.label("Aplicar")`, and is `.disabled(!valid)` where
     `valid = parse_dns(&state.dns_custom.text).is_some() && !state.data.dns.pending`.
   - Below the row: `state.data.dns.error` in `colors.accent`, `state.data.dns.notice` in
     `colors.variant`; when `!state.data.dns.editable`, show
     `"Esta red no tiene un perfil guardado"` in `colors.variant`.
   - Keep the existing VPN note.

3. Rendering tests (no snapshots yet):
   - `dns_choice` drives the selected button; a unit test on `dns_choice` covers it.
   - Add a light smoke test that `dns_section` builds without panicking for default data and for
     an editable/pending state (the suite has no element-tree assertions elsewhere).

Commit: `panel: render live DNS, the custom editor and errors`

---

## Task 6 — Demo, scene and snapshots

**Files:** `src/main.rs`, `snapshots/`, `README.md`

1. `panel_demo()` gains:

```rust
dns: network::DnsInfo {
    servers: vec!["192.168.1.1".to_owned()],
    automatic: true,
    editable: true,
    ..network::DnsInfo::default()
},
```

2. Add `scene_panel_details_custom`: details view, `dns_editing = true`,
   `dns_custom = TextEdit::new("1.1.1.1, 1.0.0.1")`, and register
   `("panel-details-custom", scene_panel_details_custom)` in `PANEL_SCENES`.

3. Regenerate:

```sh
cargo run -- --window omn-bar-panel --scene "panel-details" --snap "snapshots/panel-details.png" --size 270x420
cargo run -- --window omn-bar-panel --scene "panel-details-portal" --snap "snapshots/panel-details-portal.png" --size 270x420
cargo run -- --window omn-bar-panel --scene "panel-details-custom" --snap "snapshots/panel-details-custom.png" --size 270x420
```

(Use the exact command from `README.md` around line 135; keep its flags.)

4. README: the details view now reads and writes DNS; list the new scene.

Commit: `panel: add the custom DNS scene and snapshots`

---

## Task 7 — Docs and verification

**Files:** `design/2026-12-05-network-dns.md`, `TODO.md`

1. Mark the design as implemented; note that `Reapply` failures are nonfatal (`SavedOnly`).
2. Remove the DNS line from the deferred list in `TODO.md` if present.
3. Full suite and build:

```sh
nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test'
nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo build'
```

4. Relaunch the bar only after the user agrees, since a DNS change touches the live Wi-Fi.

Commit: `docs: record the functional DNS behavior`
