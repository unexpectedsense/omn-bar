//! NetworkManager D-Bus backend: the blocking connection, its proxies and the calls it makes.

use std::collections::HashMap;

use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

use crate::modules::network::backend::{
    self, Backend, DnsOutcome, Error, Progress, Settings, Tracked,
};
use crate::modules::network::{
    Attempt, Connectivity, Current, DnsInfo, Kind, Known, Network, PanelData, Path, Snapshot,
    decode_ssid, dedupe_networks, is_secured, signal_bars, sort_networks,
};

const MANAGER_IFACE: &str = "org.freedesktop.NetworkManager";
const DEVICE_IFACE: &str = "org.freedesktop.NetworkManager.Device";
const WIRELESS_IFACE: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const AP_IFACE: &str = "org.freedesktop.NetworkManager.AccessPoint";
const IP4_IFACE: &str = "org.freedesktop.NetworkManager.IP4Config";
const SETTINGS_IFACE: &str = "org.freedesktop.NetworkManager.Settings";
const CONNECTION_IFACE: &str = "org.freedesktop.NetworkManager.Settings.Connection";
const ACTIVE_IFACE: &str = "org.freedesktop.NetworkManager.Connection.Active";

const DEVICE_TYPE_WIFI: u32 = 2;
const STATE_ACTIVATED: u32 = 2;
const STATE_DEACTIVATED: u32 = 4;
const REASON_NO_SECRETS: u32 = 7;
const UPDATE2_TO_DISK: u32 = 1;

/// One access point's drawn facts.
struct AccessPoint {
    ssid: String,
    strength: u8,
    mhz: u32,
    secured: bool,
}

/// One saved Wi-Fi profile's settings facts.
struct Saved {
    path: Path,
    secured: bool,
}

/// The connection, its manager/settings proxies and the Wi-Fi device it found.
pub struct Nm {
    conn: Connection,
    manager: Proxy<'static>,
    settings: Proxy<'static>,
    device: Option<Path>,
    wireless: Option<Proxy<'static>>,
    primary: Option<Path>,
    activating: Option<Path>,
    active_ap: Option<Path>,
    settings_paths: Vec<Path>,
}

impl Nm {
    /// Connects to the system bus and finds the first Wi-Fi device; Ethernet-only machines still
    /// open, a machine without NetworkManager is an error.
    pub fn open() -> Result<Nm, Error> {
        let conn = Connection::system().map_err(Error::from)?;
        let manager = Proxy::new_owned(conn.clone(), backend::NM_NAME, backend::NM_PATH, MANAGER_IFACE)
            .map_err(Error::from)?;
        let settings = Proxy::new_owned(conn.clone(), backend::NM_NAME, backend::SETTINGS_PATH, SETTINGS_IFACE)
            .map_err(Error::from)?;
        let mut nm = Nm {
            conn,
            manager,
            settings,
            device: None,
            wireless: None,
            primary: None,
            activating: None,
            active_ap: None,
            settings_paths: Vec::new(),
        };
        let devices: Vec<OwnedObjectPath> = nm.manager.call("GetDevices", &()).map_err(Error::from)?;
        for path in devices {
            let device = nm.proxy(&path, DEVICE_IFACE)?;
            let kind: u32 = device.get_property("DeviceType")?;
            if kind == DEVICE_TYPE_WIFI {
                nm.wireless = Some(nm.proxy(&path, WIRELESS_IFACE)?);
                nm.device = Some(path);
                break;
            }
        }
        Ok(nm)
    }

    fn proxy(&self, path: &ObjectPath<'_>, iface: &'static str) -> Result<Proxy<'static>, Error> {
        Proxy::new_owned(self.conn.clone(), backend::NM_NAME, path.to_owned(), iface)
            .map_err(Error::from)
    }

    fn ap_info(&self, path: &ObjectPath<'_>) -> Result<AccessPoint, Error> {
        let ap = self.proxy(path, AP_IFACE)?;
        let ssid: Vec<u8> = ap.get_property("Ssid")?;
        let strength: u8 = ap.get_property("Strength")?;
        let mhz: u32 = ap.get_property("Frequency")?;
        let flags: u32 = ap.get_property("Flags")?;
        let wpa: u32 = ap.get_property("WpaFlags")?;
        let rsn: u32 = ap.get_property("RsnFlags")?;
        Ok(AccessPoint {
            ssid: decode_ssid(&ssid),
            strength,
            mhz,
            secured: is_secured(flags, wpa, rsn),
        })
    }

    fn device_iface(&self) -> Result<String, Error> {
        let Some(device) = &self.device else {
            return Ok(String::new());
        };
        Ok(self.proxy(device, DEVICE_IFACE)?.get_property("Interface")?)
    }

    fn device_reason(&self) -> Option<u32> {
        let device = self.device.as_ref()?;
        let proxy = self.proxy(device, DEVICE_IFACE).ok()?;
        proxy.get_property("StateReason").ok()
    }

    /// The AP an active connection points at, falling back to the device's active AP.
    fn active_ap_of(&self, active: &Proxy<'static>) -> Result<Option<Path>, Error> {
        let specific: Path = active.get_property("SpecificObject").unwrap_or_else(|_| root());
        if specific.as_str() != "/" {
            return Ok(Some(specific));
        }
        let Some(wireless) = &self.wireless else {
            return Ok(None);
        };
        let ap: Path = wireless.get_property("ActiveAccessPoint").unwrap_or_else(|_| root());
        Ok((ap.as_str() != "/").then_some(ap))
    }

    fn attempt(&self, path: &Path) -> Result<Attempt, Error> {
        let active = self.proxy(path, ACTIVE_IFACE)?;
        let id: String = active.get_property("Id").unwrap_or_default();
        let ap = self.active_ap_of(&active)?;
        let info = match &ap {
            Some(ap) => self.ap_info(ap).ok(),
            None => None,
        };
        Ok(Attempt {
            active: path.clone(),
            ssid: (!id.is_empty()).then_some(id),
            mhz: info.as_ref().map(|ap| ap.mhz),
            bars: info.as_ref().map(|ap| signal_bars(ap.strength)),
            secured: info.as_ref().is_some_and(|ap| ap.secured),
            created: None,
        })
    }

    fn kind_for(&mut self, primary: &Path, connectivity: u32) -> Result<Kind, Error> {
        let active = self.proxy(primary, ACTIVE_IFACE)?;
        let kind: String = active.get_property("Type")?;
        if kind == "802-11-wireless" {
            let Some(ap) = self.active_ap_of(&active)? else {
                return Ok(Kind::Disconnected { wireless: true });
            };
            let info = self.ap_info(&ap)?;
            self.active_ap = Some(ap);
            return Ok(Kind::Wifi {
                ssid: info.ssid,
                iface: self.device_iface()?,
                mhz: info.mhz,
                bars: signal_bars(info.strength),
                secured: info.secured,
                connectivity: Connectivity::from_nm(connectivity),
            });
        }
        let devices: Vec<Path> = active.get_property("Devices").unwrap_or_default();
        let iface = devices.first().and_then(|device| {
            self.proxy(device, DEVICE_IFACE)
                .ok()?
                .get_property::<String>("Interface")
                .ok()
        });
        Ok(Kind::Ethernet { iface })
    }

    fn profiles(&self) -> Result<(HashMap<String, Saved>, Vec<Path>), Error> {
        let connections: Vec<Path> = self.settings.call("ListConnections", &())?;
        let mut ssids = HashMap::new();
        let mut paths = Vec::with_capacity(connections.len());
        for path in connections {
            paths.push(path.clone());
            let Ok(connection) = self.proxy(&path, CONNECTION_IFACE) else {
                continue;
            };
            // A volatile profile lives only in memory and has no backing file; the known list
            // only claims saved networks.
            let filename: zbus::Result<String> = connection.get_property("Filename");
            let Ok(filename) = filename else {
                continue;
            };
            if !profile_is_saved(&filename) {
                continue;
            }
            let settings: zbus::Result<HashMap<String, HashMap<String, OwnedValue>>> =
                connection.call("GetSettings", &());
            let Ok(settings) = settings else {
                // One unreadable profile must not hide every other network.
                continue;
            };
            if backend::profile_is_wifi(&settings)
                && let Some(ssid) = backend::profile_ssid(&settings)
            {
                ssids.entry(ssid).or_insert(Saved {
                    path,
                    secured: backend::profile_is_secured(&settings),
                });
            }
        }
        Ok((ssids, paths))
    }

    fn current(&self) -> Result<Option<Current>, Error> {
        let Some(primary) = self.primary.clone() else {
            return Ok(None);
        };
        let active = self.proxy(&primary, ACTIVE_IFACE)?;
        let kind: String = active.get_property("Type")?;
        if kind != "802-11-wireless" {
            return Ok(None);
        }
        let Some(ap) = self.active_ap_of(&active)? else {
            return Ok(None);
        };
        let Some(device) = self.device.clone() else {
            return Ok(None);
        };
        let info = self.ap_info(&ap)?;
        Ok(Some(Current {
            ssid: info.ssid,
            mhz: info.mhz,
            bars: signal_bars(info.strength),
            secured: info.secured,
            active: primary,
            device,
        }))
    }

    /// Replaces a saved profile's key with the secret typed after its activation failed.
    fn update_psk(&self, profile: &ObjectPath<'_>, secret: &str) -> Result<(), Error> {
        let connection = self.proxy(profile, CONNECTION_IFACE)?;
        let stored: HashMap<String, HashMap<String, OwnedValue>> =
            connection.call("GetSettings", &())?;
        let mut settings = settings_map(stored);
        let security = settings
            .entry("802-11-wireless-security".to_owned())
            .or_default();
        security
            .entry("key-mgmt".to_owned())
            .or_insert_with(|| Value::from("wpa-psk".to_owned()));
        security.insert("psk".to_owned(), Value::from(secret.to_owned()));
        update2(&connection, settings)
    }

    /// The active connection's live servers and whether its saved profile can be edited.
    fn dns_info(&self) -> DnsInfo {
        let mut info = DnsInfo::default();
        let Some(primary) = &self.primary else {
            return info;
        };
        let Ok(active) = self.proxy(primary, ACTIVE_IFACE) else {
            return info;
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
                    .map(|address| {
                        std::net::Ipv4Addr::from(address.to_ne_bytes()).to_string()
                    })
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
        let settings: HashMap<String, HashMap<String, OwnedValue>> =
            match connection.call("GetSettings", &()) {
                Ok(settings) => settings,
                Err(_) => return info,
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
}

impl Backend for Nm {
    fn snapshot(&mut self) -> Result<Snapshot, Error> {
        let primary: Path = self.manager.get_property("PrimaryConnection")?;
        let activating: Path = self.manager.get_property("ActivatingConnection")?;
        let wireless_enabled: bool = self.manager.get_property("WirelessEnabled")?;

        self.primary = (primary.as_str() != "/").then_some(primary);
        self.activating = (activating.as_str() != "/").then_some(activating);
        self.active_ap = None;

        let connectivity: u32 = self.manager.get_property("Connectivity")?;
        let kind = match self.primary.clone() {
            Some(primary) => self.kind_for(&primary, connectivity)?,
            None => Kind::Disconnected {
                wireless: wireless_enabled,
            },
        };
        let attempt = match self.activating.clone() {
            Some(active) => Some(self.attempt(&active)?),
            None => None,
        };
        Ok(Snapshot {
            kind,
            attempt,
            bandwidth: Default::default(),
        })
    }

    fn networks(&mut self) -> Result<PanelData, Error> {
        let (profiles, settings_paths) = self.profiles()?;
        self.settings_paths = settings_paths;
        let known: Vec<Known> = profiles
            .iter()
            .map(|(ssid, saved)| Known {
                ssid: ssid.clone(),
                profile: saved.path.clone(),
                secured: saved.secured,
            })
            .collect();

        let mut networks = Vec::new();
        if let Some(wireless) = &self.wireless {
            let access_points: Vec<Path> = wireless.call("GetAllAccessPoints", &())?;
            for ap in access_points {
                let Ok(info) = self.ap_info(&ap) else {
                    continue;
                };
                networks.push(Network {
                    profile: profiles.get(&info.ssid).map(|saved| saved.path.clone()),
                    ssid: info.ssid,
                    ap,
                    strength: info.strength,
                    bars: signal_bars(info.strength),
                    mhz: info.mhz,
                    secured: info.secured,
                });
            }
        }
        let mut networks = dedupe_networks(networks);
        sort_networks(&mut networks);

        let wireless: bool = self.manager.get_property("WirelessEnabled")?;
        let attempt = match self.activating.clone() {
            Some(active) => Some(self.attempt(&active)?),
            None => None,
        };
        let dns = self.dns_info();
        Ok(PanelData {
            networks,
            known,
            current: self.current()?,
            dns,
            scanning: false,
            unavailable: false,
            wireless,
            attempt,
            outcome: None,
        })
    }

    fn scan(&mut self) -> Result<PanelData, Error> {
        if let Some(wireless) = &self.wireless {
            let options: HashMap<String, Value> = HashMap::new();
            let _: () = wireless.call("RequestScan", &(options,))?;
        }
        self.networks()
    }

    fn connect(&mut self, target: &Network, secret: Option<&str>) -> Result<Attempt, Error> {
        let device = self
            .device
            .clone()
            .ok_or_else(|| Error("no Wi-Fi device".to_owned()))?;
        let mut created = None;
        let active: Path = if let Some(profile) = &target.profile {
            if let Some(secret) = secret {
                // The saved key was rejected; replace it in place so a retry does not leave a
                // second profile for the same SSID.
                self.update_psk(profile, secret)?;
            }
            self.manager.call(
                "ActivateConnection",
                &(profile.clone(), device, target.ap.clone()),
            )?
        } else {
            let settings: Settings = backend::settings_for(&target.ssid, secret);
            let options = connect_options(target.secured);
            let (profile, active, _): (Path, Path, HashMap<String, OwnedValue>) = self
                .manager
                .call(
                    "AddAndActivateConnection2",
                    &(settings, device, target.ap.clone(), options),
                )?;
            created = Some(profile);
            active
        };
        self.activating = Some(active.clone());
        Ok(Attempt {
            active,
            ssid: Some(target.ssid.clone()),
            mhz: Some(target.mhz),
            bars: Some(target.bars),
            secured: target.secured,
            created,
        })
    }

    fn connect_saved(&mut self, target: &Known) -> Result<Attempt, Error> {
        let device = self
            .device
            .clone()
            .ok_or_else(|| Error("no Wi-Fi device".to_owned()))?;
        let active: Path = self
            .manager
            .call("ActivateConnection", &(target.profile.clone(), device, root()))?;
        self.activating = Some(active.clone());
        Ok(Attempt {
            active,
            ssid: Some(target.ssid.clone()),
            mhz: None,
            bars: None,
            secured: target.secured,
            created: None,
        })
    }

    fn forget(&mut self, profile: &ObjectPath<'_>) -> Result<(), Error> {
        let connection = self.proxy(profile, CONNECTION_IFACE)?;
        let _: () = connection.call("Delete", &())?;
        Ok(())
    }

    fn progress(&mut self, active: &ObjectPath<'_>) -> Result<Progress, Error> {
        let proxy = self.proxy(active, ACTIVE_IFACE)?;
        let state: u32 = proxy.get_property("State")?;
        match state {
            STATE_ACTIVATED => Ok(Progress::Activated),
            STATE_DEACTIVATED => Ok(Progress::Failed {
                no_secrets: self.device_reason() == Some(REASON_NO_SECRETS),
            }),
            _ => Ok(Progress::Connecting),
        }
    }

    fn disconnect(&mut self, active: &ObjectPath<'_>, _device: &ObjectPath<'_>) -> Result<(), Error> {
        let _: () = self
            .manager
            .call("DeactivateConnection", &(active.to_owned(),))?;
        Ok(())
    }

    fn set_wireless(&mut self, on: bool) -> Result<(), Error> {
        self.manager
            .set_property("WirelessEnabled", on)
            .map_err(|err| Error(err.to_string()))
    }

    fn set_dns(&mut self, servers: Option<&[String]>) -> Result<DnsOutcome, Error> {
        let primary = self
            .primary
            .clone()
            .ok_or_else(|| Error("no active connection".to_owned()))?;
        let device_path = self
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
        update2(&connection, settings)?;

        let device = self.proxy(&device_path, DEVICE_IFACE)?;
        let (applied, version): (HashMap<String, HashMap<String, OwnedValue>>, u64) =
            device.call("GetAppliedConnection", &(0u32,))?;
        let mut applied = settings_map(applied);
        backend::set_dns_settings(&mut applied, servers)?;
        let reapplied: Result<(), zbus::Error> =
            device.call("Reapply", &(applied, version, 0u32));
        match reapplied {
            Ok(()) => Ok(DnsOutcome::Applied),
            Err(_) => Ok(DnsOutcome::SavedOnly),
        }
    }

    fn tracked(&self) -> Tracked {
        Tracked {
            manager: true,
            device: self.device.clone(),
            access_point: self.active_ap.clone(),
            active: self.primary.clone().or_else(|| self.activating.clone()),
            settings: self.settings_paths.clone(),
            panel: false,
        }
    }
}

/// Saves a profile with `Update2`; its third argument is the required empty options map.
fn update2(connection: &Proxy<'static>, settings: Settings) -> Result<(), Error> {
    let options: HashMap<String, Value<'static>> = HashMap::new();
    let _: HashMap<String, OwnedValue> =
        connection.call("Update2", &(settings, UPDATE2_TO_DISK, options))?;
    Ok(())
}

/// Converts the owned map `GetSettings` and `GetAppliedConnection` return into a writable one.
fn settings_map(stored: HashMap<String, HashMap<String, OwnedValue>>) -> Settings {
    let mut settings: Settings = HashMap::with_capacity(stored.len());
    for (group, keys) in stored {
        let values = keys
            .into_iter()
            .map(|(key, value)| (key, Value::from(value)))
            .collect();
        settings.insert(group, values);
    }
    settings
}

/// The root path NetworkManager uses for "none".
fn root() -> Path {
    Path::try_from("/").expect("the root path")
}

/// A saved profile has a backing keyfile; a volatile one (`persist: volatile`) has no `Filename`.
fn profile_is_saved(filename: &str) -> bool {
    !filename.is_empty()
}

/// `AddAndActivateConnection2` options: an open network stays in memory, a protected one is
/// saved so it joins the known list.
fn connect_options(secured: bool) -> HashMap<String, Value<'static>> {
    let mut options = HashMap::new();
    if !secured {
        options.insert("persist".to_owned(), Value::from("volatile".to_owned()));
    }
    options
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_grouped() {
        let settings = backend::settings_for("Home", Some("password1"));
        assert!(settings.contains_key("connection"));
        assert!(settings.contains_key("802-11-wireless"));
        assert!(settings.contains_key("802-11-wireless-security"));
    }

    #[test]
    fn open_networks_are_volatile_and_protected_ones_are_saved() {
        assert_eq!(
            connect_options(false).get("persist"),
            Some(&Value::from("volatile".to_owned())),
            "an open network must not persist"
        );
        assert!(
            connect_options(true).is_empty(),
            "a typed key is saved so the SSID joins the known list"
        );
    }

    #[test]
    fn a_profile_ssid_is_decoded_lossily() {
        let mut settings = HashMap::new();
        let mut wifi = HashMap::new();
        wifi.insert(
            "ssid".to_owned(),
            OwnedValue::try_from(Value::from(vec![0xffu8, 0xfe])).unwrap(),
        );
        settings.insert("802-11-wireless".to_owned(), wifi);
        assert_eq!(backend::profile_ssid(&settings).as_deref(), Some("\u{fffd}\u{fffd}"));
        assert!(backend::profile_is_wifi(&settings));
    }

    #[test]
    fn a_hidden_ap_is_secured_only_when_a_flag_is_set() {
        assert!(is_secured(1, 0, 0));
        assert!(is_secured(0, 0x1, 0));
        assert!(is_secured(0, 0, 0x2));
        assert!(!is_secured(0, 0, 0));
    }

    #[test]
    fn a_profile_without_a_keyfile_is_volatile() {
        assert!(profile_is_saved(
            "/etc/NetworkManager/system-connections/home.nmconnection"
        ));
        assert!(
            !profile_is_saved(""),
            "an in-memory profile has no backing keyfile"
        );
    }
}
