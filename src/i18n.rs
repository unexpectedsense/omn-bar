//! The bar's languages: catalogs under `<config>/lang/*.jsonc`, seeded from the two embedded
//! files.
//!
//! A catalog carries its own `meta` (how the selector names it), the date names and a flat map of
//! stable English keys. [`Msg`] names the keys the code asks for, with the placeholders as fields,
//! so no text lives in the enum. [`t`] looks a message up in the active language and falls back to
//! the embedded English and then to the key itself.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, RwLock};

use serde_json::Value;

use crate::theme::jsonc;

/// The only catalog format this build understands.
pub const FORMAT_VERSION: u32 = 1;
/// The largest catalog the loader reads, in bytes.
pub const MAX_BYTES: u64 = 256 * 1024;

pub const EN: &str = include_str!("../assets/lang/en.jsonc");
pub const ES: &str = include_str!("../assets/lang/es.jsonc");

/// How the selector shows one language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meta {
    pub code: String,
    pub name: String,
    pub name_en: String,
    pub abbr: String,
}

/// The names of the days (Monday first) and months (January first).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DateNames {
    pub days: Vec<String>,
    pub days_short: Vec<String>,
    pub months: Vec<String>,
    pub months_short: Vec<String>,
}

/// One parsed catalog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lang {
    pub meta: Meta,
    pub date: DateNames,
    strings: HashMap<String, String>,
}

impl Lang {
    pub fn string(&self, key: &str) -> Option<&str> {
        self.strings.get(key).map(String::as_str)
    }

    /// The catalog's keys, for the coverage test.
    #[cfg(test)]
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.strings.keys().map(String::as_str)
    }
}

/// One row of the selector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub code: String,
    pub name: String,
    pub abbr: String,
}

/// The catalogs the bar knows: the embedded pair plus whatever the folder adds or overrides.
#[derive(Clone, Debug)]
pub struct Registry {
    languages: BTreeMap<String, Lang>,
    fallback: Lang,
    warnings: Vec<String>,
}

impl Registry {
    /// The two embedded catalogs, without touching the user's folder.
    pub fn embedded() -> Registry {
        let (en, es) = embedded_pair();
        let mut languages = BTreeMap::new();
        languages.insert(en.meta.code.clone(), en.clone());
        languages.insert(es.meta.code.clone(), es);
        Registry {
            languages,
            fallback: en,
            warnings: Vec::new(),
        }
    }

    /// Seed the folder and load the embedded catalogs plus every valid file in `dir`.
    pub fn load_from(dir: &Path) -> Registry {
        let mut warnings = seed(dir);
        let (en, es) = embedded_pair();
        let mut languages = BTreeMap::new();
        languages.insert(en.meta.code.clone(), en);
        languages.insert(es.meta.code.clone(), es);
        let mut from_folder: BTreeSet<String> = BTreeSet::new();
        match std::fs::read_dir(dir) {
            Ok(entries) => {
                let mut files: Vec<PathBuf> = entries
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|path| path.extension().is_some_and(|ext| ext == "jsonc"))
                    .collect();
                files.sort();
                for file in files {
                    let name = file
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let size = std::fs::metadata(&file).map(|meta| meta.len()).unwrap_or(0);
                    if size > MAX_BYTES {
                        warnings.push(format!(
                            "{name}: larger than {} KiB; ignored",
                            MAX_BYTES / 1024
                        ));
                        continue;
                    }
                    let text = match std::fs::read_to_string(&file) {
                        Ok(text) => text,
                        Err(err) => {
                            warnings.push(format!("{name}: {err}"));
                            continue;
                        }
                    };
                    match parse(&name, &text) {
                        Ok(lang) => {
                            let code = lang.meta.code.clone();
                            if !from_folder.insert(code.clone()) {
                                warnings.push(format!(
                                    "{name}: language \"{code}\" conflicts with an earlier file; ignored"
                                ));
                            } else {
                                languages.insert(code, lang);
                            }
                        }
                        Err(why) => warnings.push(why),
                    }
                }
            }
            Err(err) => warnings.push(format!("{}: {err}", dir.display())),
        }
        let fallback = languages
            .get("en")
            .cloned()
            .unwrap_or_else(|| embedded_pair().0);
        Registry {
            languages,
            fallback,
            warnings,
        }
    }

    /// [`Registry::load_from`] on the configured folder.
    pub fn load() -> Registry {
        match path() {
            Some(dir) => Registry::load_from(&dir),
            None => Registry::embedded(),
        }
    }

    pub fn lang(&self, code: &str) -> Option<&Lang> {
        self.languages.get(code)
    }

    pub fn codes(&self) -> impl Iterator<Item = &str> {
        self.languages.keys().map(String::as_str)
    }

    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    pub fn choices(&self) -> Vec<Choice> {
        self.languages
            .values()
            .map(|lang| Choice {
                code: lang.meta.code.clone(),
                name: lang.meta.name.clone(),
                abbr: lang.meta.abbr.clone(),
            })
            .collect()
    }

    fn lookup(&self, code: &str, key: &str) -> Option<&str> {
        self.languages
            .get(code)
            .and_then(|lang| lang.string(key))
            .or_else(|| self.fallback.string(key))
    }

    /// The text for `key` in `code` with no placeholders, for the fallback test.
    #[cfg(test)]
    pub fn text(&self, code: &str, key: &str) -> String {
        self.text_with(code, key, Vec::new())
    }

    /// The text for `key` in `code` with named placeholders filled in. Unknown placeholders stay
    /// put.
    pub fn text_with(&self, code: &str, key: &str, args: Vec<(&str, String)>) -> String {
        let mut text = self.lookup(code, key).unwrap_or(key).to_owned();
        for (name, value) in args {
            text = text.replace(&format!("{{{name}}}"), &value);
        }
        text
    }

    /// The uppercase short weekday from the catalog, Sunday as index 0.
    pub fn weekday_short(&self, code: &str, sunday_index: i64) -> String {
        let names = self
            .languages
            .get(code)
            .map(|lang| &lang.date.days_short)
            .filter(|names| names.len() == 7)
            .unwrap_or(&self.fallback.date.days_short);
        let index = (sunday_index.rem_euclid(7) as usize + 6) % 7;
        names
            .get(index)
            .map(|name| name.to_uppercase())
            .unwrap_or_default()
    }

    /// The uppercase short month from the catalog, January as index 0.
    pub fn month_short(&self, code: &str, month_index: usize) -> String {
        let names = self
            .languages
            .get(code)
            .map(|lang| &lang.date.months_short)
            .filter(|names| names.len() == 12)
            .unwrap_or(&self.fallback.date.months_short);
        names
            .get(month_index)
            .map(|name| name.to_uppercase())
            .unwrap_or_default()
    }

    /// [`Registry::text_with`] driven by a [`Msg`].
    pub fn translate(&self, code: &str, msg: &Msg) -> String {
        self.text_with(code, msg.key(), msg.args())
    }
}

/// The embedded pair; the assets are compiled in, so a parse failure is a build bug.
fn embedded_pair() -> (Lang, Lang) {
    match (parse("en.jsonc", EN), parse("es.jsonc", ES)) {
        (Ok(en), Ok(es)) => (en, es),
        (Err(why), _) | (_, Err(why)) => panic!("the embedded language catalogs are invalid: {why}"),
    }
}

/// Parse one JSONC catalog. `file` only names it in the error.
pub fn parse(file: &str, text: &str) -> Result<Lang, String> {
    let value: Value = serde_json::from_str(&jsonc::normalize(text))
        .map_err(|err| format!("{file}: not valid JSON ({err})"))?;
    let object = value
        .as_object()
        .ok_or_else(|| format!("{file}: not a JSON object"))?;
    let meta = object
        .get("meta")
        .and_then(Value::as_object)
        .ok_or_else(|| format!("{file}: no meta object"))?;
    let code = meta
        .get("code")
        .and_then(Value::as_str)
        .filter(|code| !code.is_empty())
        .ok_or_else(|| format!("{file}: no meta.code"))?;
    let version = meta
        .get("format_version")
        .and_then(Value::as_u64)
        .unwrap_or(FORMAT_VERSION as u64);
    if version != FORMAT_VERSION as u64 {
        return Err(format!(
            "{file}: unsupported format_version {version}; this build reads {FORMAT_VERSION}"
        ));
    }
    let text_of = |key: &str| {
        meta.get(key)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    let name = text_of("name").unwrap_or_else(|| code.to_owned());
    let name_en = text_of("name_en").unwrap_or_else(|| name.clone());
    let abbr = text_of("abbr").unwrap_or_else(|| code.to_uppercase());

    let mut date = DateNames::default();
    if let Some(fields) = object.get("date").and_then(Value::as_object) {
        for (key, names) in [
            ("days", &mut date.days),
            ("days_short", &mut date.days_short),
            ("months", &mut date.months),
            ("months_short", &mut date.months_short),
        ] {
            if let Some(list) = fields.get(key).and_then(Value::as_array) {
                *names = list
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect();
            }
        }
    }

    let mut strings = HashMap::new();
    if let Some(fields) = object.get("strings").and_then(Value::as_object) {
        for (key, value) in fields {
            if let Some(text) = value.as_str() {
                strings.insert(key.clone(), text.to_owned());
            }
        }
    }

    Ok(Lang {
        meta: Meta {
            code: code.to_owned(),
            name,
            name_en,
            abbr,
        },
        date,
        strings,
    })
}

/// Write the embedded catalogs into `dir` when they are missing, never overwriting a file.
pub fn seed(dir: &Path) -> Vec<String> {
    let mut warnings = Vec::new();
    if let Err(err) = std::fs::create_dir_all(dir) {
        warnings.push(format!("language folder {}: {err}", dir.display()));
        return warnings;
    }
    for (file, text) in [("en.jsonc", EN), ("es.jsonc", ES)] {
        let path = dir.join(file);
        if path.exists() {
            continue;
        }
        if let Err(err) = std::fs::write(&path, text) {
            warnings.push(format!("language folder {}: {err}", path.display()));
        }
    }
    warnings
}

/// The folder: `$OMN_BAR_LANG`, else `~/.config/omynix/apps/omn-bar/lang/`.
pub fn path() -> Option<PathBuf> {
    path_from(std::env::var_os("OMN_BAR_LANG"))
}

fn path_from(env: Option<OsString>) -> Option<PathBuf> {
    if let Some(path) = env.filter(|path| !path.is_empty()) {
        return Some(PathBuf::from(path));
    }
    rune::dirs::AppDirs::new("omynix")
        .map(|dirs| dirs.config().join("apps").join("omn-bar").join("lang"))
}

/// The language `auto` resolves to from the locale variables.
pub fn auto_code(env: &[(&str, &str)], available: &BTreeSet<String>) -> String {
    const ORDER: [&str; 4] = ["LC_ALL", "LC_MESSAGES", "LANGUAGE", "LANG"];
    let Some(value) = ORDER
        .iter()
        .filter_map(|name| {
            env.iter()
                .find(|(key, value)| key == name && !value.is_empty())
                .map(|(_, value)| *value)
        })
        .next()
    else {
        return "en".to_owned();
    };
    for part in value.split(':') {
        let tag = part.split(['.', '@']).next().unwrap_or("").to_ascii_lowercase();
        if tag.is_empty() {
            continue;
        }
        if available.contains(&tag) {
            return tag;
        }
        if let Some((prefix, _)) = tag.split_once('_')
            && available.contains(prefix)
        {
            return prefix.to_owned();
        }
    }
    "en".to_owned()
}

/// The code a saved setting leads to: the named language when it still exists, else `auto`.
pub fn resolve_with(registry: &Registry, setting: &str, env: &[(&str, &str)]) -> String {
    let available: BTreeSet<String> = registry.codes().map(str::to_owned).collect();
    if setting != "auto" && available.contains(setting) {
        return setting.to_owned();
    }
    auto_code(env, &available)
}

/// [`resolve_with`] using the process environment.
pub fn resolve(registry: &Registry, setting: &str) -> String {
    let env = process_env();
    let pairs: Vec<(&str, &str)> = env.iter().map(|(name, value)| (*name, value.as_str())).collect();
    resolve_with(registry, setting, &pairs)
}

fn process_env() -> Vec<(&'static str, String)> {
    ["LC_ALL", "LC_MESSAGES", "LANGUAGE", "LANG"]
        .into_iter()
        .map(|name| (name, rune::env::var(name).unwrap_or_default()))
        .collect()
}

struct Active {
    registry: Registry,
    code: String,
}

static ACTIVE: OnceLock<RwLock<Active>> = OnceLock::new();
static MISSING: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
/// Called after the active language changes, so every surface repaints with the new catalog.
static LISTENER: OnceLock<Mutex<Option<Listener>>> = OnceLock::new();

pub type Listener = std::sync::Arc<dyn Fn() + Send + Sync>;

fn active() -> &'static RwLock<Active> {
    ACTIVE.get_or_init(|| {
        RwLock::new(Active {
            registry: Registry::embedded(),
            code: "en".to_owned(),
        })
    })
}

/// Make `code` the active language, with `registry` as its catalog set.
pub fn install(registry: Registry, code: String) {
    *active().write().unwrap_or_else(|err| err.into_inner()) = Active { registry, code };
}

/// Registers the repaint hook run whenever the language changes. The last one wins.
pub fn on_change(listener: Listener) {
    *LISTENER
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(|err| err.into_inner()) = Some(listener);
}

fn notify() {
    let listener = LISTENER
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .clone();
    if let Some(listener) = listener {
        listener();
    }
}

/// Reload the folder, resolve `setting` and make it active; returns the code and the warnings.
pub fn refresh(setting: &str) -> (String, Vec<String>) {
    let registry = Registry::load();
    let code = resolve(&registry, setting);
    let warnings = registry.warnings().to_vec();
    install(registry, code.clone());
    notify();
    (code, warnings)
}

/// Switch to `setting` within the catalogs already loaded; returns the code actually used.
pub fn select(setting: &str) -> String {
    let registry = active()
        .read()
        .unwrap_or_else(|err| err.into_inner())
        .registry
        .clone();
    let code = resolve(&registry, setting);
    install(registry, code.clone());
    notify();
    code
}

/// The active selector rows, for the control card.
pub fn choices() -> Vec<Choice> {
    active()
        .read()
        .unwrap_or_else(|err| err.into_inner())
        .registry
        .choices()
}

/// Translate one message in the active language. A key missing from it is logged once.
pub fn t(msg: Msg) -> String {
    let guard = active().read().unwrap_or_else(|err| err.into_inner());
    let key = msg.key();
    if guard
        .registry
        .lang(&guard.code)
        .and_then(|lang| lang.string(key))
        .is_none()
    {
        let mut logged = MISSING
            .get_or_init(|| Mutex::new(HashSet::new()))
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        if logged.insert(key.to_owned()) {
            eprintln!(
                "omn-bar: language: \"{}\" has no key \"{key}\"; using the embedded English",
                guard.code
            );
        }
    }
    guard.registry.translate(&guard.code, &msg)
}

/// The active language's uppercase short weekday, Sunday as index 0.
pub fn short_weekday(sunday_index: i64) -> String {
    let guard = active().read().unwrap_or_else(|err| err.into_inner());
    guard.registry.weekday_short(&guard.code, sunday_index)
}

/// The active language's uppercase short month, January as index 0.
pub fn short_month(month_index: usize) -> String {
    let guard = active().read().unwrap_or_else(|err| err.into_inner());
    guard.registry.month_short(&guard.code, month_index)
}

/// One message: the stable key id and its placeholder values. No text lives here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Msg {
    BarBluetooth,
    BarSound,
    BarBluetoothAccessible,
    BarControlCenter,
    BarWorkspace { index: u32 },
    BarWorkspaceNamed { index: u32, name: String },
    BatteryDischarging { capacity: u32, power: String },
    BatteryCharging { capacity: u32, power: String },
    BatteryPluggedIn { capacity: u32, power: String },
    BatteryFull { capacity: u32, power: String },
    NetworkSsidFrequency { ssid: String, frequency: String },
    NetworkEthernet,
    NetworkDisconnected,
    NetworkWifiOff,
    NetworkUnavailable,
    NetworkConnectingTo { ssid: String },
    NetworkConnecting,
    NetworkWifiLimited,
    NetworkWifiBars { ssid: String, bars: u8 },
    WifiScanning,
    WifiDisconnect,
    WifiKnownNetworks,
    WifiAvailableNetworks,
    WifiNoNetworks,
    WifiConnectTo { ssid: String },
    WifiForget,
    WifiForgetConfirm,
    WifiForgetSsid { ssid: String },
    WifiConnect,
    WifiPassword,
    WifiSettings,
    WifiCouldntConnectPassword,
    WifiCouldntConnect,
    WifiOpenPortal,
    WifiPortalNote,
    WifiAutomatic,
    WifiTitle,
    WifiDhcp,
    WifiSignal,
    WifiFrequency,
    WifiDnsInUse,
    WifiDnsServer,
    WifiCustom,
    WifiNoSavedProfile,
    WifiVpnDns,
    WifiApply,
    WifiBack,
    WifiConnected,
    WifiSignInRequired,
    WifiDnsSaved,
    WifiDnsFailed,
    SoundTitle,
    SoundOutput,
    SoundChanging,
    SoundInput,
    SoundNoInputDevices,
    SoundNoOutputDevices,
    SoundUnavailable,
    SoundSettings,
    SoundSettingsAccessible,
    SoundMute,
    SoundUnmute,
    SoundMuteInput,
    SoundUnmuteInput,
    SoundUse { device: String },
    SoundActivate { label: String },
    SoundCandidate { description: String },
    AudioOpenSettings,
    AudioMute,
    AudioMuteInput,
    AudioChangeOutput,
    AudioChangeInput,
    AudioIdentifyOutput,
    AudioChangeProfile,
    AudioChangeVolume,
    AudioChangeInputVolume,
    AudioEnable,
    AudioRead,
    ControlTitle,
    ControlLookAndFeel,
    ControlThickBorders,
    ControlLanguage,
    ControlLanguageAuto,
}

impl Msg {
    /// Every variant, with empty placeholders: the catalogs must cover these keys.
    #[cfg(test)]
    pub const ALL: &'static [Msg] = &[
        Msg::BarBluetooth,
        Msg::BarSound,
        Msg::BarBluetoothAccessible,
        Msg::BarControlCenter,
        Msg::BarWorkspace { index: 0 },
        Msg::BarWorkspaceNamed { index: 0, name: String::new() },
        Msg::BatteryDischarging { capacity: 0, power: String::new() },
        Msg::BatteryCharging { capacity: 0, power: String::new() },
        Msg::BatteryPluggedIn { capacity: 0, power: String::new() },
        Msg::BatteryFull { capacity: 0, power: String::new() },
        Msg::NetworkSsidFrequency { ssid: String::new(), frequency: String::new() },
        Msg::NetworkEthernet,
        Msg::NetworkDisconnected,
        Msg::NetworkWifiOff,
        Msg::NetworkUnavailable,
        Msg::NetworkConnectingTo { ssid: String::new() },
        Msg::NetworkConnecting,
        Msg::NetworkWifiLimited,
        Msg::NetworkWifiBars { ssid: String::new(), bars: 0 },
        Msg::WifiScanning,
        Msg::WifiDisconnect,
        Msg::WifiKnownNetworks,
        Msg::WifiAvailableNetworks,
        Msg::WifiNoNetworks,
        Msg::WifiConnectTo { ssid: String::new() },
        Msg::WifiForget,
        Msg::WifiForgetConfirm,
        Msg::WifiForgetSsid { ssid: String::new() },
        Msg::WifiConnect,
        Msg::WifiPassword,
        Msg::WifiSettings,
        Msg::WifiCouldntConnectPassword,
        Msg::WifiCouldntConnect,
        Msg::WifiOpenPortal,
        Msg::WifiPortalNote,
        Msg::WifiAutomatic,
        Msg::WifiTitle,
        Msg::WifiDhcp,
        Msg::WifiSignal,
        Msg::WifiFrequency,
        Msg::WifiDnsInUse,
        Msg::WifiDnsServer,
        Msg::WifiCustom,
        Msg::WifiNoSavedProfile,
        Msg::WifiVpnDns,
        Msg::WifiApply,
        Msg::WifiBack,
        Msg::WifiConnected,
        Msg::WifiSignInRequired,
        Msg::WifiDnsSaved,
        Msg::WifiDnsFailed,
        Msg::SoundTitle,
        Msg::SoundOutput,
        Msg::SoundChanging,
        Msg::SoundInput,
        Msg::SoundNoInputDevices,
        Msg::SoundNoOutputDevices,
        Msg::SoundUnavailable,
        Msg::SoundSettings,
        Msg::SoundSettingsAccessible,
        Msg::SoundMute,
        Msg::SoundUnmute,
        Msg::SoundMuteInput,
        Msg::SoundUnmuteInput,
        Msg::SoundUse { device: String::new() },
        Msg::SoundActivate { label: String::new() },
        Msg::SoundCandidate { description: String::new() },
        Msg::AudioOpenSettings,
        Msg::AudioMute,
        Msg::AudioMuteInput,
        Msg::AudioChangeOutput,
        Msg::AudioChangeInput,
        Msg::AudioIdentifyOutput,
        Msg::AudioChangeProfile,
        Msg::AudioChangeVolume,
        Msg::AudioChangeInputVolume,
        Msg::AudioEnable,
        Msg::AudioRead,
        Msg::ControlTitle,
        Msg::ControlLookAndFeel,
        Msg::ControlThickBorders,
        Msg::ControlLanguage,
        Msg::ControlLanguageAuto,
    ];

    /// The stable catalog key this message reads.
    pub fn key(&self) -> &'static str {
        match self {
            Msg::BarBluetooth => "bar.bluetooth",
            Msg::BarSound => "bar.sound",
            Msg::BarBluetoothAccessible => "bar.bluetooth_accessible",
            Msg::BarControlCenter => "bar.control_center",
            Msg::BarWorkspace { .. } => "bar.workspace",
            Msg::BarWorkspaceNamed { .. } => "bar.workspace_named",
            Msg::BatteryDischarging { .. } => "battery.discharging",
            Msg::BatteryCharging { .. } => "battery.charging",
            Msg::BatteryPluggedIn { .. } => "battery.plugged_in",
            Msg::BatteryFull { .. } => "battery.full",
            Msg::NetworkSsidFrequency { .. } => "network.ssid_frequency",
            Msg::NetworkEthernet => "network.ethernet",
            Msg::NetworkDisconnected => "network.disconnected",
            Msg::NetworkWifiOff => "network.wifi_off",
            Msg::NetworkUnavailable => "network.unavailable",
            Msg::NetworkConnectingTo { .. } => "network.connecting_to",
            Msg::NetworkConnecting => "network.connecting",
            Msg::NetworkWifiLimited => "network.wifi_limited",
            Msg::NetworkWifiBars { .. } => "network.wifi_bars",
            Msg::WifiScanning => "wifi.scanning",
            Msg::WifiDisconnect => "wifi.disconnect",
            Msg::WifiKnownNetworks => "wifi.known_networks",
            Msg::WifiAvailableNetworks => "wifi.available_networks",
            Msg::WifiNoNetworks => "wifi.no_networks",
            Msg::WifiConnectTo { .. } => "wifi.connect_to",
            Msg::WifiForget => "wifi.forget",
            Msg::WifiForgetConfirm => "wifi.forget_confirm",
            Msg::WifiForgetSsid { .. } => "wifi.forget_ssid",
            Msg::WifiConnect => "wifi.connect",
            Msg::WifiPassword => "wifi.password",
            Msg::WifiSettings => "wifi.settings",
            Msg::WifiCouldntConnectPassword => "wifi.couldnt_connect_password",
            Msg::WifiCouldntConnect => "wifi.couldnt_connect",
            Msg::WifiOpenPortal => "wifi.open_portal",
            Msg::WifiPortalNote => "wifi.portal_note",
            Msg::WifiAutomatic => "wifi.automatic",
            Msg::WifiTitle => "wifi.title",
            Msg::WifiDhcp => "wifi.dhcp",
            Msg::WifiSignal => "wifi.signal",
            Msg::WifiFrequency => "wifi.frequency",
            Msg::WifiDnsInUse => "wifi.dns_in_use",
            Msg::WifiDnsServer => "wifi.dns_server",
            Msg::WifiCustom => "wifi.custom",
            Msg::WifiNoSavedProfile => "wifi.no_saved_profile",
            Msg::WifiVpnDns => "wifi.vpn_dns",
            Msg::WifiApply => "wifi.apply",
            Msg::WifiBack => "wifi.back",
            Msg::WifiConnected => "wifi.connected",
            Msg::WifiSignInRequired => "wifi.sign_in_required",
            Msg::WifiDnsSaved => "wifi.dns_saved",
            Msg::WifiDnsFailed => "wifi.dns_failed",
            Msg::SoundTitle => "sound.title",
            Msg::SoundOutput => "sound.output",
            Msg::SoundChanging => "sound.changing",
            Msg::SoundInput => "sound.input",
            Msg::SoundNoInputDevices => "sound.no_input_devices",
            Msg::SoundNoOutputDevices => "sound.no_output_devices",
            Msg::SoundUnavailable => "sound.audio_unavailable",
            Msg::SoundSettings => "sound.settings",
            Msg::SoundSettingsAccessible => "sound.settings_accessible",
            Msg::SoundMute => "sound.mute",
            Msg::SoundUnmute => "sound.unmute",
            Msg::SoundMuteInput => "sound.mute_input",
            Msg::SoundUnmuteInput => "sound.unmute_input",
            Msg::SoundUse { .. } => "sound.use",
            Msg::SoundActivate { .. } => "sound.activate",
            Msg::SoundCandidate { .. } => "sound.candidate",
            Msg::AudioOpenSettings => "sound.error.open_settings",
            Msg::AudioMute => "sound.error.mute",
            Msg::AudioMuteInput => "sound.error.mute_input",
            Msg::AudioChangeOutput => "sound.error.change_output",
            Msg::AudioChangeInput => "sound.error.change_input",
            Msg::AudioIdentifyOutput => "sound.error.identify_output",
            Msg::AudioChangeProfile => "sound.error.change_profile",
            Msg::AudioChangeVolume => "sound.error.change_volume",
            Msg::AudioChangeInputVolume => "sound.error.change_input_volume",
            Msg::AudioEnable => "sound.error.enable",
            Msg::AudioRead => "sound.error.read",
            Msg::ControlTitle => "control.title",
            Msg::ControlLookAndFeel => "control.look_and_feel",
            Msg::ControlThickBorders => "control.thick_borders",
            Msg::ControlLanguage => "control.language",
            Msg::ControlLanguageAuto => "control.language_auto",
        }
    }

    /// The placeholder values this message fills.
    pub fn args(&self) -> Vec<(&'static str, String)> {
        match self {
            Msg::BarWorkspace { index } => vec![("index", index.to_string())],
            Msg::BarWorkspaceNamed { index, name } => {
                vec![("index", index.to_string()), ("name", name.clone())]
            }
            Msg::BatteryDischarging { capacity, power }
            | Msg::BatteryCharging { capacity, power }
            | Msg::BatteryPluggedIn { capacity, power }
            | Msg::BatteryFull { capacity, power } => {
                vec![("capacity", capacity.to_string()), ("power", power.clone())]
            }
            Msg::NetworkSsidFrequency { ssid, frequency } => {
                vec![("ssid", ssid.clone()), ("frequency", frequency.clone())]
            }
            Msg::NetworkConnectingTo { ssid } | Msg::WifiConnectTo { ssid } => {
                vec![("ssid", ssid.clone())]
            }
            Msg::NetworkWifiBars { ssid, bars } => {
                vec![("ssid", ssid.clone()), ("bars", bars.to_string())]
            }
            Msg::WifiForgetSsid { ssid } => vec![("ssid", ssid.clone())],
            Msg::SoundUse { device } => vec![("device", device.clone())],
            Msg::SoundActivate { label } => vec![("label", label.clone())],
            Msg::SoundCandidate { description } => vec![("description", description.clone())],
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A unique, empty folder for one test.
    fn temp_dir(tag: &str) -> PathBuf {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "omn-bar-i18n-{tag}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        drop(std::fs::remove_dir_all(&dir));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn catalog(code: &str, name: &str, strings: &str) -> String {
        format!(
            r##"{{
  "meta": {{ "code": "{code}", "name": "{name}", "name_en": "{name}", "abbr": "{}", "format_version": 1 }},
  "date": {{ "days": [], "days_short": [], "months": [], "months_short": [] }},
  "strings": {{ {strings} }}
}}"##,
            code.to_uppercase()
        )
    }

    #[test]
    fn a_catalog_parses_its_meta_date_and_strings() {
        let lang = parse("en.jsonc", EN).expect("the embedded file parses");
        assert_eq!(lang.meta.code, "en");
        assert_eq!(lang.meta.name, "English");
        assert_eq!(lang.date.days.len(), 7);
        assert_eq!(lang.date.days_short.len(), 7);
        assert_eq!(lang.date.months.len(), 12);
        assert_eq!(lang.date.months_short.len(), 12);
        assert_eq!(lang.string("sound.title"), Some("Sound"));
    }

    #[test]
    fn a_catalog_without_a_code_is_rejected() {
        let why = parse(
            "x.jsonc",
            r##"{ "meta": { "format_version": 1 }, "strings": {} }"##,
        )
        .expect_err("no code");
        assert!(why.contains("meta.code"), "{why}");
    }

    #[test]
    fn an_unknown_format_is_rejected() {
        let why = parse(
            "x.jsonc",
            r##"{ "meta": { "code": "xx", "format_version": 99 }, "strings": {} }"##,
        )
        .expect_err("unknown format");
        assert!(why.contains("format"), "{why}");
    }

    #[test]
    fn translated_text_fills_known_placeholders_and_keeps_the_rest() {
        let dir = temp_dir("placeholders");
        std::fs::write(
            dir.join("xx.jsonc"),
            catalog(
                "xx",
                "Test",
                r#""wifi.connect_to": "Join {ssid} {nope}", "sound.title": "Sound""#,
            ),
        )
        .unwrap();
        let registry = Registry::load_from(&dir);
        let text = registry.translate(
            "xx",
            &Msg::WifiConnectTo {
                ssid: "Casa".to_owned(),
            },
        );
        assert_eq!(text, "Join Casa {nope}");
    }

    #[test]
    fn a_missing_key_falls_back_to_english_then_to_its_id() {
        let dir = temp_dir("fallback");
        std::fs::write(
            dir.join("xx.jsonc"),
            catalog("xx", "Test", r#""sound.title": "Sonido""#),
        )
        .unwrap();
        let registry = Registry::load_from(&dir);
        assert_eq!(registry.translate("xx", &Msg::SoundInput), "Input");
        assert_eq!(registry.text("xx", "no.such.key"), "no.such.key");
    }

    #[test]
    fn every_msg_has_a_key_in_both_catalogs_and_no_orphans() {
        let en = parse("en.jsonc", EN).expect("English parses");
        let es = parse("es.jsonc", ES).expect("Spanish parses");
        let keys: HashSet<&str> = Msg::ALL.iter().map(Msg::key).collect();
        assert_eq!(keys.len(), Msg::ALL.len(), "two variants share a key");
        for (name, lang) in [("en", &en), ("es", &es)] {
            for key in &keys {
                assert!(
                    lang.string(key).is_some(),
                    "{name} has no key {key:?}"
                );
            }
            for key in lang.keys() {
                assert!(keys.contains(key), "{name} has an orphan key {key:?}");
            }
        }
    }

    #[test]
    fn a_catalog_without_short_dates_borrows_the_english_ones() {
        let dir = temp_dir("partial-date");
        std::fs::write(
            dir.join("xx.jsonc"),
            r##"{
  "meta": { "code": "xx", "name": "Test", "name_en": "Test", "abbr": "XX", "format_version": 1 },
  "date": { "days": [], "days_short": [], "months": [], "months_short": ["X"] },
  "strings": {}
}"##,
        )
        .unwrap();
        let registry = Registry::load_from(&dir);
        assert_eq!(registry.weekday_short("xx", 2), "TUE");
        assert_eq!(registry.month_short("xx", 11), "DEC");
    }

    #[test]
    fn the_short_date_names_come_from_the_catalog() {
        let registry = Registry::embedded();
        assert_eq!(registry.weekday_short("en", 2), "TUE");
        assert_eq!(registry.weekday_short("es", 2), "MAR");
        assert_eq!(registry.month_short("en", 11), "DEC");
        assert_eq!(registry.month_short("es", 11), "DIC");
    }

    #[test]
    fn the_choices_show_name_and_abbreviation() {
        let choices = Registry::embedded().choices();
        assert_eq!(
            choices,
            vec![
                Choice {
                    code: "en".to_owned(),
                    name: "English".to_owned(),
                    abbr: "EN".to_owned()
                },
                Choice {
                    code: "es".to_owned(),
                    name: "Español".to_owned(),
                    abbr: "ES".to_owned()
                }
            ]
        );
    }

    #[test]
    fn auto_follows_the_locale_prefixes() {
        let available: BTreeSet<String> = ["en", "es"].into_iter().map(str::to_owned).collect();
        let get = |env: &[(&str, &str)]| auto_code(env, &available);
        assert_eq!(get(&[("LC_ALL", "es_AR.UTF-8")]), "es");
        assert_eq!(get(&[("LC_ALL", ""), ("LC_MESSAGES", "es_ES.UTF-8")]), "es");
        assert_eq!(get(&[("LANG", "en_US.UTF-8")]), "en");
        assert_eq!(get(&[("LANG", "C")]), "en");
        assert_eq!(get(&[]), "en");
        assert_eq!(get(&[("LANGUAGE", "es:en")]), "es");
        assert_eq!(get(&[("LANG", "fr_FR.UTF-8")]), "en");
    }

    #[test]
    fn a_saved_language_that_is_gone_falls_back_to_auto() {
        let registry = Registry::embedded();
        let env = [("LANG", "en_US.UTF-8")];
        assert_eq!(resolve_with(&registry, "es", &env), "es");
        assert_eq!(resolve_with(&registry, "pt", &env), "en");
        assert_eq!(resolve_with(&registry, "auto", &env), "en");
    }

    #[test]
    fn seeding_creates_the_folder_and_the_embedded_files() {
        let dir = temp_dir("seed").join("lang");
        let warnings = seed(&dir);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(dir.join("en.jsonc").is_file());
        assert!(dir.join("es.jsonc").is_file());
    }

    #[test]
    fn seeding_never_overwrites_an_existing_file() {
        let dir = temp_dir("overwrite");
        seed(&dir);
        std::fs::write(dir.join("en.jsonc"), "// mine\n{}").unwrap();
        let warnings = seed(&dir);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(
            std::fs::read_to_string(dir.join("en.jsonc")).unwrap(),
            "// mine\n{}"
        );
        assert!(dir.join("es.jsonc").is_file());
    }

    #[test]
    fn a_read_only_folder_still_uses_the_embedded_languages() {
        let dir = temp_dir("readonly");
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        let registry = Registry::load_from(&dir);
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(registry.lang("en").is_some());
        assert!(registry.lang("es").is_some());
        assert!(
            registry.warnings().iter().any(|warning| warning.contains("lang")),
            "the failed seed is reported: {:?}",
            registry.warnings()
        );
    }

    #[test]
    fn a_manual_portuguese_file_appears_in_the_registry() {
        let dir = temp_dir("pt");
        std::fs::write(
            dir.join("pt.jsonc"),
            catalog("pt", "Português", r#""sound.title": "Som""#),
        )
        .unwrap();
        let registry = Registry::load_from(&dir);
        assert!(registry.lang("pt").is_some());
        assert!(registry
            .choices()
            .iter()
            .any(|choice| choice.name == "Português" && choice.abbr == "PT"));
    }

    #[test]
    fn a_broken_file_is_skipped_with_a_warning() {
        let dir = temp_dir("broken");
        std::fs::write(dir.join("bad.jsonc"), "{").unwrap();
        let registry = Registry::load_from(&dir);
        assert!(registry.lang("bad").is_none());
        assert!(
            registry.warnings().iter().any(|warning| warning.contains("bad.jsonc")),
            "{:?}",
            registry.warnings()
        );
    }

    #[test]
    fn a_file_over_the_size_cap_is_rejected() {
        let dir = temp_dir("big");
        let mut text = catalog("big", "Big", r#""sound.title": "Big""#);
        text.push_str(&" ".repeat((MAX_BYTES as usize) + 1));
        std::fs::write(dir.join("big.jsonc"), text).unwrap();
        let registry = Registry::load_from(&dir);
        assert!(registry.lang("big").is_none());
        assert!(
            registry
                .warnings()
                .iter()
                .any(|warning| warning.contains("256")),
            "{:?}",
            registry.warnings()
        );
    }

    #[test]
    fn a_folder_file_wins_over_the_embedded_one() {
        let dir = temp_dir("override");
        std::fs::write(
            dir.join("en.jsonc"),
            catalog("en", "English", r#""sound.title": "Overridden""#),
        )
        .unwrap();
        let registry = Registry::load_from(&dir);
        assert_eq!(registry.translate("en", &Msg::SoundTitle), "Overridden");
    }

    #[test]
    fn the_first_alphabetical_folder_file_wins() {
        let dir = temp_dir("duplicate");
        std::fs::write(
            dir.join("a.jsonc"),
            catalog("zz", "First", r#""sound.title": "First""#),
        )
        .unwrap();
        std::fs::write(
            dir.join("b.jsonc"),
            catalog("zz", "Second", r#""sound.title": "Second""#),
        )
        .unwrap();
        let registry = Registry::load_from(&dir);
        assert_eq!(registry.translate("zz", &Msg::SoundTitle), "First");
        assert!(
            registry
                .warnings()
                .iter()
                .any(|warning| warning.contains("zz") && warning.contains("conflict")),
            "{:?}",
            registry.warnings()
        );
    }

    #[test]
    fn the_env_override_wins_and_the_default_sits_in_the_config_folder() {
        assert_eq!(
            path_from(Some(OsString::from("/tmp/lang"))),
            Some(PathBuf::from("/tmp/lang"))
        );
        let fallback = path_from(Some(OsString::new())).expect("a config folder");
        assert!(fallback.ends_with("omynix/apps/omn-bar/lang"), "{}", fallback.display());
    }
}
