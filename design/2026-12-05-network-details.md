# Network details view (phase 1)

The Wi-Fi panel gets a second view in the same card: a static "network details" mock
reached from the footer. This phase is navigation and visual skeleton only; no system
reads or writes.

## Intent

The footer's "Configuración de red…" currently launches an external command. It becomes
the door to a details view that will later show real connection data, DNS presets and a
captive-portal action. Building the surface and its navigation first lets us settle the
look before wiring NetworkManager.

## Goals

- The same card and the same width; the footer replaces the content, it does not expand
  the card or open another overlay.
- A back arrow and Escape return to the main view; a press outside still closes the panel.
- The panel always opens on the main view.
- Static details: header with SSID and state, an optional captive-portal block, a
  two-column connection grid, a hairline divider and a DNS preset selector.
- One hand switch (`DETAILS_PREVIEW`) to validate the connected and portal looks.
- The details view issues no provider command and makes no system call.

## Non-goals

- Real IP, gateway, ping, DNS or captive-portal data.
- A working QR code, a working portal button or DNS changes.
- Re-exposing the external `advanced_command` (reserved for a future "Avanzado…" link).
- Scrolling the details view.

## Constraints

- Rust and rune only; no new dependencies and no `nmcli`.
- Reuse the palette, theme, styles, icons, radii and helpers the panel already has.
- Inter everywhere, in the details view and the rest of the bar; icon glyphs keep their Nerd
  Font fallback faces.
- The main view's toggle, current row and known/available lists do not change.
- No `cargo fmt`; docs, comments and commits in English; no absolute home paths.

## Approaches

1. **A second overlay or window.** Rejected: the request is the same surface and the
   outside catcher already belongs to this card.
2. **Grow the card downward and append the details.** Rejected: the request replaces the
   content and the height follows the current view.
3. **A view enum on the panel state, with the card shell shared.** Chosen: the surface,
   placement, outside hole and provider interest stay exactly as they are.

## Decisions

- `PanelView { Main, Details }` lives in `State`; `toggle` and `shut` reset it to `Main`,
  so every open starts on the main view.
- `DetailsState { Connected, Portal }` plus `DETAILS_PREVIEW: DetailsState = Connected`;
  `State.details` is initialised from it. A headless scene can set `Portal` without
  editing the constant.
- `open_details` and `go_back` are small reducers; the footer and the back arrow call them,
  and `escape` checks `PanelView::Details` before its existing collapse/close path.
- The footer is always rendered now: it is navigation, not an external command. The
  `advanced_command` config and `panel::launch` stay in the code behind a targeted
  `#[allow(dead_code)]`, ready for a later "Avanzado…" link.
- The details view uses Inter for the title, status, labels, values, section title and
  note. The DNS buttons use 8 pt Inter with slight negative tracking so "Personalizado"
  fits its quarter of the 246 pt content width. The whole bar now uses Inter; a future
  setting will make the face configurable for the bar, its popups and tooltips.
- The SSID comes from `data.current`; with no current network it falls back to
  `DEMO_SSID` ("AGUIBAL-5.8Ghz"). Everything else is fixed.
- Static values: Señal `-52 dBm`, Frecuencia `5 GHz`, IP `192.168.1.34`, Gateway
  `192.168.1.1`, Ping `12 ms`, DNS en uso `192.168.1.1`.
- Status colours are local `oklch` values: soft green for `CONECTADO`, muted red for
  `INICIO DE SESIÓN REQUERIDO`, with a darker pair for the light theme.
- The DNS selector is UI-only in this phase: `State.dns` starts at `Dhcp` and the buttons
  update it. Phase 2 replaces it with live data and real writes
  (`design/2026-12-05-network-dns.md`). The VPN note is shown in this phase so its style can
  be checked.
- The QR mark is a drawn placeholder; the portal button is a visual button with no action.
- The card height is content-sized. The details content is about 300 pt, below the 420 pt
  cap; no scroll is added in phase 1.

## Tests and snapshots

- Navigation: footer opens details; the arrow and Escape return without closing; `toggle`
  reopens on the main view; Escape still collapses then closes from the main view.
- `details_ssid`: the current SSID when connected, `DEMO_SSID` otherwise.
- `details_status`: `CONECTADO` for connected, `INICIO DE SESIÓN REQUERIDO` for portal.
- `select_dns`: in phase 1 it changes the selection and sends no provider command; phase 2
  rewrites it (see `design/2026-12-05-network-dns.md`).
- Snapshots: `snapshots/panel-details.png` and `snapshots/panel-details-portal.png`.

## Phase 2

`design/2026-12-05-network-dns.md` is implemented: the DNS section reads the active IPv4
servers, the presets write through `Update2` plus `Reapply`, and Personalizado accepts a
validated list. `State.dns` is gone; the highlighted preset is derived from the profile.
