# Known and Available Network Sections Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Split the Wi-Fi panel list into a saved-profiles section and an available-networks section, with connect and confirmed forget on saved rows.

**Architecture:** The NM backend already reads every saved connection's settings to attach a profile path to scanned APs. It now also returns the saved Wi-Fi profiles themselves, so the panel can list profiles with no AP in range. The panel groups the data into two sections; only that grouping, the titles and the saved row change.

**Tech Stack:** Rust, rune UI, zbus blocking D-Bus.

**Spec:** `design/2026-12-04-network-panel.md` (the section/layout rules in this plan supersede its list/ordering bullets).

## Global Constraints

- Everything through NetworkManager D-Bus with `zbus`; no `nmcli`, no external binaries, no new dependencies.
- Reply to the user in Spanish; docs, comments and commits in English.
- No absolute home paths or machine names in committed files.
- Do not run `cargo fmt`.
- Operations stay off the UI thread; the backend trait is the seam.
- The password is never logged or retained beyond an attempt.
- Test command: `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test'` from the repo root.
- Only the list scrolls; header, current row, settings footer and divider stay fixed.
- One network appears in at most one section.
- Current network is excluded from both sections.
- Known section hidden entirely when there are no saved profiles besides the current one.
- Available section hidden when it has no rows.
- Panel width 270 pt, height cap 420 pt.

## Review Focus

- A saved profile out of range must still connect through its saved profile, not through a transient profile with an unknown password.
- Deleting a profile is destructive: the first press must only arm the confirmation, and any connect/open/close must cancel it.
- A profile can vanish between a scan and an update: grouping must not duplicate it or leave it in both sections.
- Forgetting the profile that is currently expanded or carrying an error must not leave stale UI state.
- A saved profile that is in range but fails with `NO_SECRETS` must still expand the password field, as an available network does.

---

### Task 1: Expose saved profiles and add backend operations

**Files:**
- Modify: `src/network.rs`
- Modify: `src/network/backend.rs`
- Modify: `src/network/nm.rs`
- Modify: `src/network/provider.rs`
- Test: `src/network/backend.rs` (unit tests)
- Test: `src/network/panel.rs` (fixtures that build `Network`/`PanelData`)

**Interfaces:**
- Consumes: existing `Backend`, `PanelData`, `Network` and `Nm::profiles`.
- Produces:
  - `pub struct Known { pub ssid: String, pub profile: Path, pub secured: bool }`
  - `PanelData { pub known: Vec<Known>, ... }`
  - `pub fn profile_is_secured(settings: &HashMap<String, HashMap<String, OwnedValue>>) -> bool`
  - `Backend::connect_saved(&mut self, target: &Known) -> Result<Attempt, Error>`
  - `Backend::forget(&mut self, profile: &ObjectPath<'_>) -> Result<(), Error>`
  - `provider::Command::ConnectSaved(Known)` and `Command::Forget { profile: Path }`
  - `fn fail_before_connect(&mut self, ssid: &str, typed: bool)`

- [ ] **Step 1: Write the failing backend test**

In `src/network/backend.rs` tests add:

```rust
#[test]
fn a_profile_is_secured_when_it_has_a_security_section() {
    let mut settings = HashMap::new();
    settings.insert("802-11-wireless".to_owned(), HashMap::new());
    assert!(!profile_is_secured(&settings));
    settings.insert("802-11-wireless-security".to_owned(), HashMap::new());
    assert!(profile_is_secured(&settings));
}
```

- [ ] **Step 2: Run it to verify it fails**

Run: `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test a_profile_is_secured'`
Expected: compile error, `profile_is_secured` not found.

- [ ] **Step 3: Add `Known`, `PanelData.known` and `profile_is_secured`**

Add to `src/network.rs` next to `Network`:

```rust
/// A saved Wi-Fi profile, whether or not an access point is in range.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Known {
    pub ssid: String,
    pub profile: Path,
    pub secured: bool,
}
```

Add `pub known: Vec<Known>` to `PanelData` and `known: Vec::new()` to its `Default`.

In `src/network/backend.rs`, import `Known` and add:

```rust
/// Whether a profile's settings carry a security section.
pub fn profile_is_secured(settings: &HashMap<String, HashMap<String, OwnedValue>>) -> bool {
    settings.contains_key("802-11-wireless-security")
}
```

Add the two trait methods after `connect`:

```rust
fn connect_saved(&mut self, target: &Known) -> Result<Attempt, Error>;
fn forget(&mut self, profile: &ObjectPath<'_>) -> Result<(), Error>;
```

- [ ] **Step 4: Read saved profiles and implement the operations in `nm.rs`**

Replace `Nm::profiles`'s map value with a private struct:

```rust
struct Saved {
    path: Path,
    secured: bool,
}
```

so its signature becomes `Result<(HashMap<String, Saved>, Vec<Path>), Error>`, built with `Saved { path, secured: backend::profile_is_secured(&settings) }`.

In `networks()`, build:

```rust
let known: Vec<Known> = profiles
    .iter()
    .map(|(ssid, saved)| Known {
        ssid: ssid.clone(),
        profile: saved.path.clone(),
        secured: saved.secured,
    })
    .collect();
```

use `profiles.get(&info.ssid).map(|saved| saved.path.clone())` for each AP, and add `known` to the returned `PanelData`.

Implement:

```rust
fn connect_saved(&mut self, target: &Known) -> Result<Attempt, Error> {
    let device = self
        .device
        .clone()
        .ok_or_else(|| Error("no Wi-Fi device".to_owned()))?;
    let active: Path = self.manager.call(
        "ActivateConnection",
        &(target.profile.clone(), device, root()),
    )?;
    self.activating = Some(active.clone());
    Ok(Attempt {
        active,
        ssid: Some(target.ssid.clone()),
        mhz: None,
        bars: None,
        secured: target.secured,
    })
}

fn forget(&mut self, profile: &ObjectPath<'_>) -> Result<(), Error> {
    let connection = self.proxy(profile, CONNECTION_IFACE)?;
    let _: () = connection.call("Delete", &())?;
    Ok(())
}
```

- [ ] **Step 5: Wire the provider commands**

Add to `Command`:

```rust
ConnectSaved(Known),
Forget {
    profile: Path,
},
```

Import `Known` in `provider.rs`. In `command()`:

```rust
Command::ConnectSaved(target) => self.connect_saved(target),
Command::Forget { profile } => {
    if let Some(backend) = self.backend.as_mut() {
        if let Err(err) = backend.forget(&profile) {
            self.warn(err);
        }
    }
    self.refresh();
}
```

Refactor `connect`'s tail into `started(result, ssid: &str, typed: bool)` holding the existing success/error body, and add:

```rust
fn connect_saved(&mut self, target: Known) {
    let Some(backend) = self.backend.as_mut() else {
        return;
    };
    let result = backend.connect_saved(&target);
    self.started(result, &target.ssid, false);
}
```

Change `fail_before_connect` to take `ssid: &str`. Update the two callers.

Add the two methods to the `Flaky` test backend (`connect_saved` returns `Err("unused")`, `forget` returns `Ok(())`).

- [ ] **Step 6: Run the tests**

Run: `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test'`
Expected: all existing tests plus the new backend test pass. Fixtures with `..PanelData::default()` need no edit; literals without it must add `known`.

---

### Task 2: Group the list, add titles and saved rows

**Files:**
- Modify: `src/network/panel.rs`
- Modify: `src/main.rs` (panel demo)
- Test: `src/network/panel.rs` (unit tests)

**Interfaces:**
- Consumes: `Known`, `PanelData.known`, `provider::Command::ConnectSaved`, `provider::Command::Forget`.
- Produces:
  - `pub struct Sections<'a> { pub known: Vec<(&'a Known, Option<&'a Network>)>, pub available: Vec<&'a Network> }`
  - `pub fn sections(data: &PanelData) -> Sections<'_>`
  - `pub fn forget_press(state: &mut State, saved: &Known)`
  - `State { pub confirm_forget: Option<Path>, ... }`
  - `fn saved_row(state: &State, saved: &Known, colors: &palette::Colors, t: &tok::Theme, reduced_motion: bool) -> El`
  - `fn section_title(label: &str, colors: &palette::Colors) -> El`
  - `fn network_row(..., forget: Option<&Known>) -> El`

- [ ] **Step 1: Write the failing grouping tests**

In `src/network/panel.rs` tests add helpers:

```rust
fn saved(ssid: &str, path: &str, secured: bool) -> Known {
    Known {
        ssid: ssid.to_owned(),
        profile: Path::try_from(path).unwrap(),
        secured,
    }
}
```

and tests:

```rust
#[test]
fn sections_put_known_profiles_first_and_never_duplicate_a_network() {
    let current = row("Current", true, Some("/org/freedesktop/NetworkManager/Settings/1"));
    let in_range = row("Casa", true, Some("/org/freedesktop/NetworkManager/Settings/2"));
    let weak = row("Cafe", false, None);
    let strong = row("Plaza", false, None);
    let data = PanelData {
        networks: vec![current.clone(), in_range.clone(), weak, strong],
        known: vec![
            saved("Current", "/org/freedesktop/NetworkManager/Settings/1", true),
            saved("Oficina", "/org/freedesktop/NetworkManager/Settings/3", true),
            saved("Casa", "/org/freedesktop/NetworkManager/Settings/2", true),
        ],
        current: Some(Current {
            ssid: "Current".to_owned(),
            mhz: 5180,
            bars: 3,
            secured: true,
            active: Path::try_from("/org/freedesktop/NetworkManager/ActiveConnection/1").unwrap(),
            device: Path::try_from("/org/freedesktop/NetworkManager/Devices/1").unwrap(),
        }),
        ..PanelData::default()
    };
    let sections = sections(&data);
    let known: Vec<&str> = sections.known.iter().map(|(saved, _)| saved.ssid.as_str()).collect();
    assert_eq!(known, ["Casa", "Oficina"], "in range first, out of range by name, current out");
    let available: Vec<&str> = sections.available.iter().map(|n| n.ssid.as_str()).collect();
    assert_eq!(available, ["Plaza", "Cafe"], "by signal, current and known removed");
    assert_eq!(sections.known[0].1.map(|n| n.ssid.as_str()), Some("Casa"));
    assert!(sections.known[1].1.is_none());
}
```

- [ ] **Step 2: Write the failing forget-confirmation test**

```rust
#[test]
fn forgetting_a_profile_needs_a_second_press() {
    let (commands, rx) = provider::channel();
    let mut state = state();
    state.commands = commands;
    let target = saved("Oficina", "/org/freedesktop/NetworkManager/Settings/3", true);
    forget_press(&mut state, &target);
    assert_eq!(state.confirm_forget, Some(target.profile.clone()));
    assert!(rx.try_recv().is_err(), "the first press only arms the confirmation");
    forget_press(&mut state, &target);
    assert_eq!(state.confirm_forget, None);
    match rx.try_recv() {
        Ok(provider::Message::Command(provider::Command::Forget { profile })) => {
            assert_eq!(profile, target.profile);
        }
        _ => panic!("expected a Forget command"),
    }
}
```

- [ ] **Step 3: Run them to verify they fail**

Run: `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test sections_put_known'`
Expected: compile error, `Known`/`sections` not found.

- [ ] **Step 4: Add `sections`, the state field and the forget flow**

In `src/network/panel.rs` import `Known`. Add:

```rust
/// The two list sections; a saved profile pairs with its AP when one is in range.
pub struct Sections<'a> {
    pub known: Vec<(&'a Known, Option<&'a Network>)>,
    pub available: Vec<&'a Network>,
}

pub fn sections(data: &PanelData) -> Sections<'_> {
    let current = data.current.as_ref().map(|current| current.ssid.as_str());
    let known_ssids: Vec<&str> = data.known.iter().map(|saved| saved.ssid.as_str()).collect();
    let mut known: Vec<(&Known, Option<&Network>)> = data
        .known
        .iter()
        .filter(|saved| current != Some(saved.ssid.as_str()))
        .map(|saved| {
            let network = data.networks.iter().find(|network| network.ssid == saved.ssid);
            (saved, network)
        })
        .collect();
    known.sort_by(|(a_saved, a_net), (b_saved, b_net)| {
        b_net.is_some()
            .cmp(&a_net.is_some())
            .then_with(|| match (a_net, b_net) {
                (Some(a), Some(b)) => b.bars.cmp(&a.bars).then(b.strength.cmp(&a.strength)),
                _ => std::cmp::Ordering::Equal,
            })
            .then_with(|| a_saved.ssid.to_lowercase().cmp(&b_saved.ssid.to_lowercase()))
    });
    let mut available: Vec<&Network> = data
        .networks
        .iter()
        .filter(|network| {
            current != Some(network.ssid.as_str())
                && !known_ssids.contains(&network.ssid.as_str())
        })
        .collect();
    available.sort_by(|a, b| {
        b.bars
            .cmp(&a.bars)
            .then(b.strength.cmp(&a.strength))
            .then_with(|| a.ssid.to_lowercase().cmp(&b.ssid.to_lowercase()))
    });
    Sections { known, available }
}
```

Add `pub confirm_forget: Option<Path>` to `State`, initialize it to `None`, and clear it in `apply` when the profile is gone:

```rust
if self
    .confirm_forget
    .as_ref()
    .is_some_and(|profile| !next.known.iter().any(|saved| &saved.profile == profile))
{
    self.confirm_forget = None;
}
```

Clear it in `toggle`, `shut`, `escape` and both `begin_connect` paths.

Add:

```rust
pub fn forget_press(state: &mut State, saved: &Known) {
    if state.confirm_forget.as_ref() == Some(&saved.profile) {
        state.confirm_forget = None;
        state.commands.command(provider::Command::Forget {
            profile: saved.profile.clone(),
        });
    } else {
        state.confirm_forget = Some(saved.profile.clone());
    }
}

pub fn begin_connect_saved(state: &mut State, target: &Known) {
    state.pending = Some(Pending {
        ap: target.profile.clone(),
        ssid: target.ssid.clone(),
        typed: false,
    });
    state.confirm_forget = None;
    state.error = None;
    state.secret.clear();
    state.commands.command(provider::Command::ConnectSaved(target.clone()));
}
```

Adjust `finish` so a profile with no AP in range never expands the password field:

```rust
} else if (outcome.typed || outcome.no_secrets)
    && self.data.networks.iter().any(|network| network.ap == ap)
{
```

- [ ] **Step 5: Render the two sections**

Replace the body of `list()` with:

```rust
fn list(
    state: &State,
    colors: &palette::Colors,
    t: &tok::Theme,
    reduced_motion: bool,
) -> El {
    let mut list = col()
        .key("network-list")
        .w_full()
        .gap(1.0)
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .focus_group();
    let sections = sections(&state.data);
    if !sections.known.is_empty() {
        list = list.child(section_title("Redes conocidas", colors));
        for (saved, network) in &sections.known {
            list = list.child(match network {
                Some(network) => network_row(state, network, colors, t, reduced_motion, Some(saved)),
                None => saved_row(state, saved, colors, t, reduced_motion),
            });
        }
    }
    if !sections.available.is_empty() {
        list = list.child(section_title("Redes disponibles", colors));
        for network in &sections.available {
            list = list.child(network_row(state, network, colors, t, reduced_motion, None));
        }
    }
    if sections.known.is_empty() && sections.available.is_empty() {
        let message = if state.data.unavailable {
            "NetworkManager no está disponible"
        } else if state.data.wireless {
            "No hay redes"
        } else {
            "Wi-Fi desactivado"
        };
        list = list.child(
            text(message)
                .font(type_::LABEL)
                .color(colors.variant)
                .padding(8.0),
        );
    }
    list
}
```

Add:

```rust
fn section_title(label: &str, colors: &palette::Colors) -> El {
    text(label)
        .font(type_::LABEL)
        .color(colors.variant)
        .px(6.0)
        .pt(4.0)
        .pb(2.0)
        .single_line()
        .truncate()
}
```

Add `saved_row` for out-of-range profiles: row height 24, 6 pt horizontal padding, 8 pt gap; a 16×13 empty icon slot, SSID in `variant` with truncation, the lock when secured, and the forget action. Its press calls `begin_connect_saved`; when the attempt or pending matches its SSID, draw `fan(Pose::Connecting, ...)` in the slot; render the error below when `state.error` matches its profile path.

Add `forget_button`:

```rust
fn forget_button(state: &State, saved: &Known, colors: &palette::Colors, t: &tok::Theme) -> El {
    let confirming = state.confirm_forget.as_ref() == Some(&saved.profile);
    let target = saved.profile.clone();
    text(if confirming { "¿Olvidar?" } else { "Olvidar" })
        .font(type_::LABEL)
        .color(if confirming { colors.accent } else { colors.variant })
        .h(24.0)
        .align_y(Align::Center)
        .px(6.0)
        .radius(6.0)
        .hover(t.hover)
        .hit()
        .role("button")
        .label(format!("Olvidar {}", saved.ssid))
        .on_press(move |state: &mut State| forget_press(state, saved))
}
```

The closure needs an owned `Known`; clone it before the closure.

Add a `forget: Option<&Known>` parameter to `network_row` and append `forget_button` after the lock when `Some`. Update the available call to pass `None`.

- [ ] **Step 6: Run the panel tests**

Run: `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test network::panel'`
Expected: new tests pass; existing panel tests pass.

- [ ] **Step 7: Update the headless demo**

In `src/main.rs` `panel_demo()`: give `Casa` a `profile` (`Settings/2`), add `known` entries for the current profile (`Settings/1`), Casa (`Settings/2`) and `Oficina` (`Settings/3`, secured, not in `networks`). Import/qualify `network::Known`.

- [ ] **Step 8: Build and run the full suite**

Run: `nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo test'`
Expected: all tests pass.

---

### Task 3: Refresh evidence and shipped docs

**Files:**
- Modify: `design/2026-12-04-network-panel.md`
- Modify: `README.md` (only if its panel description lists ordering/sections)
- Modify: `snapshots/panel-{list,secret,connecting,error,scanning}.png`

- [ ] **Step 1: Regenerate the five snapshots**

Run from the repo root:

```bash
for s in list secret connecting error scanning; do
  nix-shell ../shell.nix --run "export PATH=\"\$HOME/.cargo/bin:/run/current-system/sw/bin:\$PATH\"; cargo run --quiet -- --window omn-bar-panel --scene \"panel-$s\" --snap \"snapshots/panel-$s.png\" --size 270x540 --scale 2 --at 1.0"
done
```

Expected: all five write; inspect `panel-list.png` and `panel-secret.png` visually.

- [ ] **Step 2: Update the design document**

In `design/2026-12-04-network-panel.md`:
- diagram: add `Redes conocidas` and `Redes disponibles` titles and one out-of-range known row;
- list bullet: describe the two sections, exclusions, no duplicates and hidden empty sections;
- rows bullet: saved rows connect and offer a confirmed `Olvidar`; out-of-range rows are dim, no fan, lock from the profile;
- ordering bullet: known in range by signal, then known out of range by name, then available by signal;
- connect bullet: saved out of range uses `ActivateConnection(profile, device, "/")`;
- add a forget bullet: `Settings.Connection.Delete`, second press confirms;
- tests list: `profile_is_secured`, the section split/order and the forget confirmation.

- [ ] **Step 3: Check the README**

Run: `grep -n "known\|orden\|section\|lista\|list" README.md`
Update only a sentence that now contradicts the two sections; do not rewrite the README.

- [ ] **Step 4: Build and relaunch the bar**

Run:

```bash
nix-shell ../shell.nix --run 'export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:$PATH"; cargo build'
pkill -x omn-bar
sleep 0.6
setsid ./target/debug/omn-bar > /tmp/opencode/omn-bar-known.log 2>&1 < /dev/null &
sleep 2.5
pgrep -ax omn-bar
```

Expected: one `omn-bar` process.

- [ ] **Step 5: Verify the tree and commit**

Run: `git diff --check && git status -sb`
Then commit everything once:

```bash
git add src/network.rs src/network/backend.rs src/network/nm.rs src/network/provider.rs src/network/panel.rs src/main.rs design/2026-12-04-network-panel.md README.md snapshots/
git commit -m "feat(network): split saved and available networks in the panel"
```
