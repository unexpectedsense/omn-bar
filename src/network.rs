//! The network indicator's snapshot, the panel's data and the pure helpers both build on.
//!
//! NetworkManager is only read on the provider thread; the bar and the panel see [`Snapshot`] and
//! [`PanelData`]. Equality is deliberately narrow: the drawn state is what schedules a repaint,
//! so a bandwidth sample never redraws a resting bar.

pub mod config;
pub mod provider;

/// An owned D-Bus object path, as used by every NetworkManager reference.
pub type Path = zbus::zvariant::OwnedObjectPath;

/// How many of the three arcs a raw `Strength` percentage lights.
pub fn signal_bars(strength: u8) -> u8 {
    match strength {
        0 => 0,
        1..=33 => 1,
        34..=66 => 2,
        _ => 3,
    }
}

/// The AP's frequency in GHz, always with one decimal.
pub fn frequency_ghz(mhz: u32) -> String {
    format!("{:.1}", mhz as f64 / 1000.0)
}

/// SSIDs are arbitrary bytes; invalid UTF-8 becomes replacement characters.
pub fn decode_ssid(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Whether an AP advertises privacy (the `Flags` privacy bit or any WPA/RSN flag).
pub fn is_secured(flags: u32, wpa: u32, rsn: u32) -> bool {
    flags & 1 != 0 || wpa != 0 || rsn != 0
}

/// A byte rate with a unit that switches at a thousand and at a million.
pub fn format_rate(bytes_per_second: f64) -> String {
    if bytes_per_second < 1_000.0 {
        format!("{:.0} B/s", bytes_per_second)
    } else if bytes_per_second < 1_000_000.0 {
        format!("{:.0} kB/s", bytes_per_second / 1_000.0)
    } else {
        // Half-up, unlike `{:.1}`'s ties-to-even, so 1.25 MB/s reads as 1.3.
        let megabytes = (bytes_per_second / 1_000_000.0 * 10.0).round() / 10.0;
        format!("{:.1} MB/s", megabytes)
    }
}

/// The interface counters sampled while someone is looking.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bandwidth {
    pub rx: f64,
    pub tx: f64,
    pub known: bool,
}

impl Bandwidth {
    /// The tooltip's second line, or `None` until the counters have been read.
    pub fn line(&self) -> Option<String> {
        self.known
            .then(|| format!("⇣{}  ⇡{}", format_rate(self.rx), format_rate(self.tx)))
    }
}

/// NetworkManager's `Connectivity` values that the indicator cares about.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Connectivity {
    None,
    Portal,
    Limited,
    Full,
    Unknown,
}

impl Connectivity {
    pub fn from_nm(value: u32) -> Connectivity {
        match value {
            1 => Connectivity::None,
            2 => Connectivity::Portal,
            3 => Connectivity::Limited,
            4 => Connectivity::Full,
            _ => Connectivity::Unknown,
        }
    }

    /// Captive portals and limited connectivity warrant the warning mark.
    pub fn warning(self) -> bool {
        matches!(self, Connectivity::Portal | Connectivity::Limited)
    }
}

/// What the indicator currently draws.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Kind {
    Wifi {
        ssid: String,
        iface: String,
        mhz: u32,
        bars: u8,
        secured: bool,
        connectivity: Connectivity,
    },
    Ethernet {
        iface: Option<String>,
    },
    Disconnected {
        wireless: bool,
    },
    Unavailable,
}

/// A connection attempt in flight; its identity deliberately does not force a repaint.
#[derive(Clone, Debug)]
pub struct Attempt {
    pub active: Path,
    pub ssid: Option<String>,
    pub mhz: Option<u32>,
    pub bars: Option<u8>,
    pub secured: bool,
}

impl PartialEq for Attempt {
    fn eq(&self, other: &Self) -> bool {
        self.ssid == other.ssid
            && self.mhz == other.mhz
            && self.bars == other.bars
            && self.secured == other.secured
    }
}

/// The bar's view of the network, published by the provider.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub kind: Kind,
    pub attempt: Option<Attempt>,
    pub bandwidth: Bandwidth,
}

impl Default for Snapshot {
    fn default() -> Snapshot {
        Snapshot {
            kind: Kind::Disconnected { wireless: true },
            attempt: None,
            bandwidth: Bandwidth::default(),
        }
    }
}

impl PartialEq for Snapshot {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind && self.attempt == other.attempt
    }
}

impl Snapshot {
    /// Whether the next snapshot changes anything drawn, ignoring bandwidth samples.
    pub fn repaints(&self, next: &Snapshot) -> bool {
        self != next
    }
}

/// A Wi-Fi row in the panel.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Network {
    pub ssid: String,
    pub ap: Path,
    pub strength: u8,
    pub bars: u8,
    pub mhz: u32,
    pub secured: bool,
    pub profile: Option<Path>,
}

/// The network the device is actually on.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Current {
    pub ssid: String,
    pub mhz: u32,
    pub bars: u8,
    pub secured: bool,
    pub active: Path,
    pub device: Path,
}

/// Why the last connect attempt ended, for the row's brief message.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub seq: u64,
    pub ssid: String,
    pub ok: bool,
    pub no_secrets: bool,
    pub typed: bool,
}

/// Everything the panel draws, rebuilt from NetworkManager while it is open.
#[derive(Clone, Debug, PartialEq)]
pub struct PanelData {
    pub networks: Vec<Network>,
    pub current: Option<Current>,
    pub scanning: bool,
    pub unavailable: bool,
    pub wireless: bool,
    pub attempt: Option<Attempt>,
    pub outcome: Option<Outcome>,
}

impl Default for PanelData {
    fn default() -> PanelData {
        PanelData {
            networks: Vec::new(),
            current: None,
            scanning: false,
            unavailable: false,
            wireless: true,
            attempt: None,
            outcome: None,
        }
    }
}

/// Drop empty SSIDs and keep only the strongest AP per SSID.
pub fn dedupe_networks(networks: Vec<Network>) -> Vec<Network> {
    let mut kept: Vec<Network> = Vec::new();
    for network in networks {
        if network.ssid.is_empty() {
            continue;
        }
        match kept.iter_mut().find(|row| row.ssid == network.ssid) {
            Some(existing) => {
                if network.strength > existing.strength {
                    *existing = network;
                }
            }
            None => kept.push(network),
        }
    }
    kept
}

/// Known profiles first, then the strongest signal, then the name.
pub fn sort_networks(networks: &mut [Network]) {
    networks.sort_by(|a, b| {
        b.profile
            .is_some()
            .cmp(&a.profile.is_some())
            .then(b.bars.cmp(&a.bars))
            .then(b.strength.cmp(&a.strength))
            .then_with(|| a.ssid.to_lowercase().cmp(&b.ssid.to_lowercase()))
    });
}

/// The shape the indicator draws, independent of theme and motion.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Pose {
    Wifi(u8),
    Connecting,
    Disconnected,
    RadioOff,
    Ethernet,
    Limited,
    Unavailable,
}

pub fn pose(snapshot: &Snapshot) -> Pose {
    if snapshot.attempt.is_some() {
        return Pose::Connecting;
    }
    match &snapshot.kind {
        Kind::Wifi {
            bars, connectivity, ..
        } => {
            if connectivity.warning() {
                Pose::Limited
            } else {
                Pose::Wifi(*bars)
            }
        }
        Kind::Ethernet { .. } => Pose::Ethernet,
        Kind::Disconnected { wireless: true } => Pose::Disconnected,
        Kind::Disconnected { wireless: false } => Pose::RadioOff,
        Kind::Unavailable => Pose::Unavailable,
    }
}

/// The tooltip's first line.
pub fn headline(snapshot: &Snapshot) -> String {
    match &snapshot.kind {
        Kind::Wifi { ssid, mhz, .. } => format!("{ssid} ({} GHz)", frequency_ghz(*mhz)),
        Kind::Ethernet { iface } => iface.clone().unwrap_or_else(|| "Ethernet".to_owned()),
        Kind::Disconnected { wireless: true } => "Disconnected".to_owned(),
        Kind::Disconnected { wireless: false } => "Wi-Fi off".to_owned(),
        Kind::Unavailable => "NetworkManager unavailable".to_owned(),
    }
}

/// The tooltip's second line; only connected Wi-Fi and Ethernet carry rates.
pub fn tooltip_row(snapshot: &Snapshot) -> Option<String> {
    match &snapshot.kind {
        Kind::Wifi { .. } | Kind::Ethernet { .. } => snapshot.bandwidth.line(),
        Kind::Disconnected { .. } | Kind::Unavailable => None,
    }
}

/// The bar module's view state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub snapshot: Snapshot,
    pub hovered: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(text: &str) -> Path {
        Path::try_from(text).expect("a valid object path")
    }

    #[test]
    fn bars_follow_the_three_thresholds() {
        assert_eq!(signal_bars(0), 0);
        for strength in [1, 33] {
            assert_eq!(signal_bars(strength), 1);
        }
        for strength in [34, 66] {
            assert_eq!(signal_bars(strength), 2);
        }
        for strength in [67, 100] {
            assert_eq!(signal_bars(strength), 3);
        }
    }

    #[test]
    fn frequency_always_has_one_decimal() {
        assert_eq!(frequency_ghz(2412), "2.4");
        assert_eq!(frequency_ghz(2437), "2.4");
        assert_eq!(frequency_ghz(5180), "5.2");
        assert_eq!(frequency_ghz(6000), "6.0");
    }

    #[test]
    fn ssids_decode_lossily_and_keep_empty() {
        assert_eq!(decode_ssid(b"HOME-2.4"), "HOME-2.4");
        assert_eq!(decode_ssid(&[0xff, 0xfe]), "\u{fffd}\u{fffd}");
        assert_eq!(decode_ssid(&[]), "");
    }

    #[test]
    fn rates_switch_units_at_a_thousand_and_a_million() {
        assert_eq!(format_rate(0.0), "0 B/s");
        assert_eq!(format_rate(999.0), "999 B/s");
        assert_eq!(format_rate(1_000.0), "1 kB/s");
        assert_eq!(format_rate(1_500.0), "2 kB/s");
        assert_eq!(format_rate(1_000_000.0), "1.0 MB/s");
        assert_eq!(format_rate(1_250_000.0), "1.3 MB/s");
    }

    #[test]
    fn bandwidth_line_has_both_directions() {
        let bandwidth = Bandwidth {
            rx: 1_200_000.0,
            tx: 34_000.0,
            known: true,
        };
        assert_eq!(bandwidth.line().as_deref(), Some("⇣1.2 MB/s  ⇡34 kB/s"));
        assert!(Bandwidth::default().line().is_none());
    }

    #[test]
    fn connectivity_flags_limited_and_portal() {
        assert!(Connectivity::from_nm(2).warning());
        assert!(Connectivity::from_nm(3).warning());
        assert!(!Connectivity::from_nm(4).warning());
        assert!(!Connectivity::from_nm(5).warning());
        assert!(!Connectivity::from_nm(1).warning());
    }

    #[test]
    fn dedupe_keeps_the_strongest_ap_and_drops_empty() {
        let row = |ssid: &str, strength: u8, ap: &str| Network {
            ssid: ssid.to_owned(),
            ap: path(ap),
            strength,
            bars: signal_bars(strength),
            mhz: 5180,
            secured: true,
            profile: None,
        };
        let deduped = dedupe_networks(vec![
            row("", 99, "/org/freedesktop/NetworkManager/AccessPoint/1"),
            row("Cafe", 20, "/org/freedesktop/NetworkManager/AccessPoint/2"),
            row("Cafe", 80, "/org/freedesktop/NetworkManager/AccessPoint/3"),
        ]);
        assert_eq!(deduped.len(), 1);
        assert_eq!(deduped[0].strength, 80);
        assert_eq!(
            deduped[0].ap,
            path("/org/freedesktop/NetworkManager/AccessPoint/3")
        );
    }

    #[test]
    fn sorting_puts_known_then_signal_then_name() {
        let row = |ssid: &str, strength: u8, profile: Option<&str>| Network {
            ssid: ssid.to_owned(),
            ap: path("/org/freedesktop/NetworkManager/AccessPoint/1"),
            strength,
            bars: signal_bars(strength),
            mhz: 2412,
            secured: false,
            profile: profile.map(path),
        };
        let mut rows = vec![
            row("zeta", 80, None),
            row("Alpha", 40, None),
            row("beta", 40, None),
            row("known", 10, Some("/org/freedesktop/NetworkManager/Settings/1")),
            row("Zulu", 90, None),
        ];
        sort_networks(&mut rows);
        let names: Vec<&str> = rows.iter().map(|row| row.ssid.as_str()).collect();
        assert_eq!(names, ["known", "Zulu", "zeta", "Alpha", "beta"]);
    }

    #[test]
    fn snapshot_repaints_on_visual_fields_only() {
        let base = Snapshot::default();
        let mut same = base.clone();
        same.bandwidth = Bandwidth {
            rx: 10.0,
            tx: 5.0,
            known: true,
        };
        assert!(!base.repaints(&same));

        let mut bars = base.clone();
        bars.kind = Kind::Wifi {
            ssid: "HOME".to_owned(),
            iface: "wlo1".to_owned(),
            mhz: 5180,
            bars: 2,
            secured: true,
            connectivity: Connectivity::Full,
        };
        assert!(base.repaints(&bars));

        let mut same_bars = bars.clone();
        same_bars.kind = Kind::Wifi {
            ssid: "HOME".to_owned(),
            iface: "wlo1".to_owned(),
            mhz: 5180,
            bars: 2,
            secured: true,
            connectivity: Connectivity::Limited,
        };
        assert!(bars.repaints(&same_bars));

        let attempt = |active: &str, bars: u8| Attempt {
            active: path(active),
            ssid: Some("HOME".to_owned()),
            mhz: Some(5180),
            bars: Some(bars),
            secured: true,
        };
        let mut first = base.clone();
        first.attempt = Some(attempt(
            "/org/freedesktop/NetworkManager/ActiveConnection/1",
            2,
        ));
        let mut second = first.clone();
        second.attempt = Some(attempt(
            "/org/freedesktop/NetworkManager/ActiveConnection/2",
            2,
        ));
        assert!(!first.repaints(&second));
        second.attempt = Some(attempt(
            "/org/freedesktop/NetworkManager/ActiveConnection/2",
            3,
        ));
        assert!(first.repaints(&second));
    }

    #[test]
    fn a_snapshot_pose_prefers_a_live_attempt() {
        assert_eq!(pose(&Snapshot::default()), Pose::Disconnected);
        let mut snapshot = Snapshot::default();
        snapshot.attempt = Some(Attempt {
            active: path("/org/freedesktop/NetworkManager/ActiveConnection/1"),
            ssid: Some("HOME".to_owned()),
            mhz: Some(5180),
            bars: Some(2),
            secured: true,
        });
        assert_eq!(pose(&snapshot), Pose::Connecting);
    }
}
