//! The small backend boundary: what the provider needs from NetworkManager, and the pure
//! settings helpers that need no bus.

use std::collections::HashMap;
use std::fmt;

use zbus::zvariant::{ObjectPath, OwnedValue, Value};

use crate::modules::network::{Attempt, Known, Network, PanelData, Path, Snapshot, decode_ssid};

/// The manager's well-known name and the two paths every read starts from.
pub const NM_NAME: &str = "org.freedesktop.NetworkManager";
pub const NM_PATH: &str = "/org/freedesktop/NetworkManager";
pub const SETTINGS_PATH: &str = "/org/freedesktop/NetworkManager/Settings";

/// A backend failure, reduced to the message the provider logs.
#[derive(Debug)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<zbus::Error> for Error {
    fn from(err: zbus::Error) -> Error {
        Error(err.to_string())
    }
}

/// What one activation does next.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Progress {
    Connecting,
    Activated,
    Failed { no_secrets: bool },
}

/// How far one DNS write got.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DnsOutcome {
    /// Saved and applied to the live device.
    Applied,
    /// Saved, but `Reapply` refused; it applies on the next connection.
    SavedOnly,
}

/// The settings map NetworkManager takes for `AddAndActivateConnection2`.
pub type Settings = HashMap<String, HashMap<String, Value<'static>>>;

/// The backend the provider drives; a future iwd backend implements the same shape.
pub trait Backend: Send {
    fn snapshot(&mut self) -> Result<Snapshot, Error>;
    fn networks(&mut self) -> Result<PanelData, Error>;
    fn scan(&mut self) -> Result<PanelData, Error>;
    fn connect(&mut self, target: &Network, secret: Option<&str>) -> Result<Attempt, Error>;
    fn connect_saved(&mut self, target: &Known) -> Result<Attempt, Error>;
    fn forget(&mut self, profile: &ObjectPath<'_>) -> Result<(), Error>;
    fn progress(&mut self, active: &ObjectPath<'_>) -> Result<Progress, Error>;
    fn disconnect(&mut self, active: &ObjectPath<'_>, device: &ObjectPath<'_>) -> Result<(), Error>;
    fn set_wireless(&mut self, on: bool) -> Result<(), Error>;
    /// Saves a manual or automatic IPv4 DNS choice and reapplies it to the live device.
    fn set_dns(&mut self, servers: Option<&[String]>) -> Result<DnsOutcome, Error>;
    /// The paths the signal thread should forward right now.
    fn tracked(&self) -> Tracked;
}

/// The settings for one Wi-Fi profile; a secret adds the WPA-PSK section.
pub fn settings_for(ssid: &str, secret: Option<&str>) -> Settings {
    let mut settings = Settings::new();

    let mut connection = HashMap::new();
    connection.insert("id".to_owned(), Value::from(ssid.to_owned()));
    connection.insert("type".to_owned(), Value::from("802-11-wireless"));
    settings.insert("connection".to_owned(), connection);

    let mut wifi = HashMap::new();
    wifi.insert("ssid".to_owned(), Value::from(ssid.as_bytes().to_vec()));
    wifi.insert("mode".to_owned(), Value::from("infrastructure"));
    settings.insert("802-11-wireless".to_owned(), wifi);

    if let Some(secret) = secret {
        let mut security = HashMap::new();
        security.insert("key-mgmt".to_owned(), Value::from("wpa-psk"));
        security.insert("psk".to_owned(), Value::from(secret.to_owned()));
        settings.insert("802-11-wireless-security".to_owned(), security);
    }

    settings
}

/// Whether a profile's settings describe Wi-Fi.
pub fn profile_is_wifi(settings: &HashMap<String, HashMap<String, OwnedValue>>) -> bool {
    settings.contains_key("802-11-wireless")
}

/// A profile's SSID, decoded lossily; `None` when the profile is not Wi-Fi.
pub fn profile_ssid(settings: &HashMap<String, HashMap<String, OwnedValue>>) -> Option<String> {
    let value = settings.get("802-11-wireless")?.get("ssid")?;
    let bytes = Vec::<u8>::try_from(value.try_clone().ok()?).ok()?;
    Some(decode_ssid(&bytes))
}

/// Whether a profile's settings carry a security section.
pub fn profile_is_secured(settings: &HashMap<String, HashMap<String, OwnedValue>>) -> bool {
    settings.contains_key("802-11-wireless-security")
}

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
                // NetworkManager's `au` holds what `inet_addr()` returns: the address bytes in
                // network order, read back in the host's native order.
                addresses.push(u32::from_ne_bytes(address.octets()));
            }
            ipv4.insert("dns".to_owned(), Value::from(addresses));
            ipv4.insert("ignore-auto-dns".to_owned(), Value::from(true));
        }
        None => {
            // Update2 only touches keys present in the map, so clearing writes an empty
            // array instead of dropping the key; NetworkManager then saves no DNS.
            ipv4.insert("dns".to_owned(), Value::from(Vec::<u32>::new()));
            ipv4.insert("ignore-auto-dns".to_owned(), Value::from(false));
        }
    }
    Ok(())
}

/// The paths the signal thread filters against; the provider ORs `panel` with its own flag.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tracked {
    pub manager: bool,
    pub device: Option<Path>,
    pub access_point: Option<Path>,
    pub active: Option<Path>,
    pub settings: Vec<Path>,
    pub panel: bool,
}

impl Tracked {
    /// Whether a signal at `path` matters while these paths are tracked.
    pub fn wants(&self, path: &ObjectPath<'_>) -> bool {
        let path = path.as_str();
        (self.manager && path == NM_PATH)
            || self.device.as_ref().is_some_and(|p| p.as_str() == path)
            || self.access_point.as_ref().is_some_and(|p| p.as_str() == path)
            || self.active.as_ref().is_some_and(|p| p.as_str() == path)
            || self.settings.iter().any(|p| p.as_str() == path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value<'a>(map: &'a Settings, section: &str, key: &str) -> &'a Value<'static> {
        &map[section][key]
    }

    #[test]
    fn an_open_network_has_no_security_section() {
        let settings = settings_for("Cafe", None);
        assert_eq!(
            Vec::<u8>::try_from(
                value(&settings, "802-11-wireless", "ssid")
                    .try_clone()
                    .unwrap()
            )
            .unwrap(),
            b"Cafe".to_vec()
        );
        assert_eq!(
            value(&settings, "802-11-wireless", "mode")
                .downcast_ref::<&str>()
                .unwrap(),
            "infrastructure"
        );
        assert!(!settings.contains_key("802-11-wireless-security"));
        assert_eq!(
            value(&settings, "connection", "type")
                .downcast_ref::<&str>()
                .unwrap(),
            "802-11-wireless"
        );
    }

    #[test]
    fn a_psk_network_carries_key_mgmt_and_the_secret() {
        let settings = settings_for("Home", Some("correct horse"));
        let security = &settings["802-11-wireless-security"];
        assert_eq!(security["key-mgmt"].downcast_ref::<&str>().unwrap(), "wpa-psk");
        assert_eq!(security["psk"].downcast_ref::<&str>().unwrap(), "correct horse");
    }

    #[test]
    fn a_profile_is_secured_when_it_has_a_security_section() {
        let mut settings = HashMap::new();
        settings.insert("802-11-wireless".to_owned(), HashMap::new());
        assert!(!profile_is_secured(&settings));
        settings.insert("802-11-wireless-security".to_owned(), HashMap::new());
        assert!(profile_is_secured(&settings));
    }

    #[test]
    fn a_profile_without_wifi_settings_is_not_wifi() {
        let mut settings = HashMap::new();
        settings.insert("connection".to_owned(), HashMap::new());
        assert!(!profile_is_wifi(&settings));
        assert_eq!(profile_ssid(&settings), None);
    }

    #[test]
    fn tracked_paths_are_the_manager_the_device_the_ap_and_its_profiles() {
        let mut tracked = Tracked {
            manager: true,
            panel: false,
            ..Tracked::default()
        };
        assert!(tracked.wants(&ObjectPath::from_static_str(NM_PATH).unwrap()));
        assert!(!tracked.wants(&ObjectPath::from_static_str(SETTINGS_PATH).unwrap()));
        tracked.device =
            Some(Path::try_from("/org/freedesktop/NetworkManager/Devices/2").unwrap());
        assert!(tracked.wants(
            &ObjectPath::from_static_str("/org/freedesktop/NetworkManager/Devices/2").unwrap()
        ));
        assert!(!tracked.wants(
            &ObjectPath::from_static_str("/org/freedesktop/NetworkManager/Devices/3").unwrap()
        ));
    }

    #[test]
    fn dns_settings_set_and_clear_the_ipv4_keys() {
        let mut settings = settings_for("Home", None);
        set_dns_settings(
            &mut settings,
            Some(&["8.8.4.4".to_owned(), "149.112.112.112".to_owned()]),
        )
        .unwrap();
        assert!(settings.contains_key("connection"), "other groups stay");
        assert!(settings.contains_key("802-11-wireless"));

        let addresses =
            Vec::<u32>::try_from(value(&settings, "ipv4", "dns").try_clone().unwrap()).unwrap();
        assert_eq!(
            addresses,
            vec![
                u32::from_ne_bytes([8, 8, 4, 4]),
                u32::from_ne_bytes([149, 112, 112, 112]),
            ],
            "NM wants the inet_addr() value, not the big-endian integer"
        );
        assert_eq!(
            value(&settings, "ipv4", "ignore-auto-dns")
                .downcast_ref::<bool>()
                .ok(),
            Some(true)
        );

        set_dns_settings(&mut settings, None).unwrap();
        let addresses =
            Vec::<u32>::try_from(value(&settings, "ipv4", "dns").try_clone().unwrap()).unwrap();
        assert!(
            addresses.is_empty(),
            "clearing writes an empty array so Update2 unsets the saved list"
        );
        assert_eq!(
            value(&settings, "ipv4", "ignore-auto-dns")
                .downcast_ref::<bool>()
                .ok(),
            Some(false)
        );
    }

    #[test]
    fn dns_settings_reject_an_address_that_would_not_parse() {
        let mut settings = settings_for("Home", None);
        let err = set_dns_settings(&mut settings, Some(&["not-an-ip".to_owned()])).unwrap_err();
        assert!(err.to_string().contains("invalid DNS address"));
    }
}
