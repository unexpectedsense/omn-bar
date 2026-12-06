# Functional DNS in the network details view

Status: implemented.

The details view's DNS selector was a static mock. This phase makes it show the
active connection's real servers and write the chosen servers back to the saved Wi-Fi
profile through NetworkManager, so "Personalizado" can accept addresses.

## Goals

- Read the active Wi-Fi connection's current IPv4 DNS servers and whether they are automatic.
- DHCP, Cloudflare and Google apply their preset on press.
- Personalizado opens an input, validates the addresses and applies them with a button.
- Update the saved profile and the live device without a full reconnect (`Device.Reapply`).
- Show a pending state and a visible error when NetworkManager refuses.

## Non-goals

- IPv6 DNS, split DNS, search domains, or DNS for other devices.
- Real IP/gateway/ping readings, the captive-portal action and the QR code.
- Creating a profile for an open or volatile network.

## Constraints

- NetworkManager over zbus only; no `nmcli`, no new dependencies.
- The UI thread sends commands; the provider owns every D-Bus call.
- A network without a saved profile cannot be edited; the section says so and disables the
  controls.
- At most one DNS change in flight. No polling.

## Approaches

1. **Persist and reapply (chosen).** `Update2` writes the saved profile, then
   `GetAppliedConnection` plus `Reapply` applies the same `ipv4` keys to the live device
   without dropping Wi-Fi.
2. **Persist only.** Simpler, but the change does not take effect until the next connection;
   rejected because the user expects it now.
3. **Call an external resolver tool.** Violates the D-Bus-only constraint; rejected.

## Decisions

- `PanelData` gains `dns: DnsInfo`:
  - `servers: Vec<String>`, the live IPv4 servers from `IP4Config.Nameservers`;
  - `automatic: bool`, from the profile's `ipv4.ignore-auto-dns`;
  - `editable: bool`, whether the active connection has a saved profile;
  - `pending: bool` and `error: Option<String>`.
- `Command::SetDns { active, device, servers: Option<Vec<String>> }`; `None` restores DHCP.
- `Backend::set_dns` resolves the profile through `ActiveConnection.Connection`, reads
  `GetSettings`, sets `ipv4.ignore-auto-dns` and `ipv4.dns`, calls `Update2(TO_DISK)`, then
  modifies the applied settings and calls `Reapply(settings, version, 0)`.
- DNS validation is a pure function: comma- or space-separated, one to three unique IPv4
  dotted quads. IPv6 is a later phase.
- The selected preset is derived from `dns.automatic` and `dns.servers`, not stored twice.
  Pressing a preset sends the command; pressing Personalizado only opens the editor.
- The custom editor is one full-width text field under the presets plus an Apply button,
  prefilled with the current manual servers. Apply is disabled while empty or invalid.
- Pending disables every DNS control; an error appears under the section and clears on the
  next action.
- `panel-details` gets demo DNS data; a new `panel-details-custom` scene shows the editor.

## Implementation notes

- `Update2` takes `(a{sa{sv}} settings, u flags, a{sv} args)`; the third argument is a
  required empty map.
- `ipv4.dns` is an `au` whose integers are the address in network order read back in the
  host's native order (what `inet_addr()` returns), not the big-endian integer.
- `Update2` only changes keys present in the map, so DHCP is restored with an empty `dns`
  array plus `ignore-auto-dns = false`, not by dropping the key.
- A backend failure is logged to stderr; the section only says
  "No se pudo aplicar el DNS". Sending a write collapses the editor so the highlighted
  preset falls back to the profile when the write is refused.

## Tests

- Validation accepts one to three addresses separated by commas or spaces; rejects junk,
  IPv6 and more than three.
- The settings helper removes `dns` and clears `ignore-auto-dns` for DHCP, sets both for a
  manual list, and keeps every other group.
- Provider: `SetDns` resolves the profile, writes and reapplies once; a second press while
  pending is ignored; a backend error lands in `dns.error`.
- Panel: a preset press sends the right servers; Personalizado does not send until Apply;
  invalid input sends nothing; pending disables Apply.
- Snapshots: `panel-details`, `panel-details-portal` and `panel-details-custom`.

## Fallback

If `Reapply` is refused, the profile is already saved; the note says the change applies on
the next connection instead of reconnecting the user without asking.
