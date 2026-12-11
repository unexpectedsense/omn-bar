//! The audio snapshot the bar and the sound card share, and the pure parsers that read the
//! system's own tools.
//!
//! Nothing here spawns a process: `wpctl`'s "Volume: 0.65 [MUTED]" and `pactl -f json list sinks`
//! are plain text and JSON, so the rules that turn them into a [`Level`] and a list of [`Sink`]s
//! are tested without touching a sound server. The backend in [`backend`] runs the commands and
//! the provider in [`provider`] owns the thread.

pub mod backend;
pub mod config;
pub(crate) mod panel;
pub(crate) mod previews;
pub mod provider;

use std::fmt;
use std::time::Duration;

use crate::modules::icons::device_icon::DeviceIcon;

/// What the bar's icon draws and what the card starts from: the default sink's volume, whether it
/// is muted, and whether anything could be read at all. While `available` is false the icon keeps
/// its three arcs and the card says audio is unavailable.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    /// The volume in points, kept above 100 when the sink itself reports so; only the slider
    /// clamps.
    pub volume: f32,
    pub muted: bool,
    pub available: bool,
}

impl Default for Level {
    fn default() -> Level {
        Level {
            volume: 100.0,
            muted: false,
            available: false,
        }
    }
}

/// One output `pactl` lists, with the glyph its properties ask for.
#[derive(Clone, Debug, PartialEq)]
pub struct Sink {
    pub index: u32,
    pub name: String,
    pub description: String,
    pub icon: DeviceIcon,
}

/// One input `pactl` lists. Monitors are the server's own loopbacks and never reach this list, so
/// every entry is a real microphone; the description follows the active port as the sinks do.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub index: u32,
    pub name: String,
    pub description: String,
}

/// The default source's volume and mute, read from `wpctl`. Its absence hides the whole `Input`
/// section: without a readable level there is nothing to show or to slide.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InputLevel {
    pub volume: f32,
    pub muted: bool,
}

/// What one refresh of the sound server produced.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub volume: f32,
    pub muted: bool,
    pub sinks: Vec<Sink>,
    pub default_sink: String,
    pub cards: Vec<Card>,
    pub sources: Vec<Source>,
    pub default_source: String,
    pub input: Option<InputLevel>,
}

/// What the provider hands to the bar and the card. It is the [`Status`] plus the fixed message a
/// failed command leaves behind, so a snapshot is always the truth about the system.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub level: Level,
    pub sinks: Vec<Sink>,
    pub default_sink: String,
    pub available: bool,
    /// A short message for the card, translated when it is drawn. Never a command's own text.
    pub error: Option<crate::i18n::Msg>,
    pub cards: Vec<Card>,
    pub busy: bool,
    pub sources: Vec<Source>,
    pub default_source: String,
    pub input: Option<InputLevel>,
}

impl Snapshot {
    pub fn empty() -> Snapshot {
        Snapshot {
            level: Level::default(),
            sinks: Vec::new(),
            default_sink: String::new(),
            available: false,
            error: None,
            cards: Vec::new(),
            busy: false,
            sources: Vec::new(),
            default_source: String::new(),
            input: None,
        }
    }
}

/// A parse failure with the text that produced it; the message goes to the log, never the card.
#[derive(Clone, Debug, PartialEq)]
pub struct ParseError(pub String);

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ParseError {}

/// Reads `wpctl get-volume` — `"Volume: 0.65"` or `"Volume: 0.65 [MUTED]"` — as points and mute.
pub fn parse_volume(text: &str) -> Result<(f32, bool), ParseError> {
    let rest = text
        .split_once("Volume:")
        .map(|(_, rest)| rest)
        .ok_or_else(|| ParseError(format!("no volume in {text:?}")))?;
    let fraction: f32 = rest
        .split_whitespace()
        .next()
        .ok_or_else(|| ParseError(format!("no volume in {text:?}")))?
        .parse()
        .map_err(|_| ParseError(format!("no volume in {text:?}")))?;
    Ok(((fraction * 100.0).round(), text.contains("[MUTED]")))
}

/// Reads `pactl -f json list sinks`, or an error for anything else.
pub fn parse_sinks(json: &str) -> Result<Vec<Sink>, ParseError> {
    let values: Vec<serde_json::Value> = serde_json::from_str(json)
        .map_err(|error| ParseError(format!("sink json: {error}")))?;
    values
        .into_iter()
        .map(|value| {
            let index = value
                .get("index")
                .and_then(serde_json::Value::as_u64)
                .ok_or_else(|| ParseError("a sink without an index".to_owned()))?
                as u32;
            let name = value
                .get("name")
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| ParseError("a sink without a name".to_owned()))?
                .to_owned();
            let description = value
                .get("description")
                .and_then(serde_json::Value::as_str)
                .unwrap_or(&name)
                .to_owned();
            let properties = value
                .get("properties")
                .and_then(serde_json::Value::as_object);
            let ports: Vec<SinkPort> = value
                .get("ports")
                .and_then(serde_json::Value::as_array)
                .map(|ports| ports.iter().map(SinkPort::from_json).collect())
                .unwrap_or_default();
            let active_port = value
                .get("active_port")
                .and_then(serde_json::Value::as_str)
                .and_then(|name| ports.iter().find(|port| port.name == name));
            let usable_ports = ports.iter().filter(|port| port.usable).count();
            let active_is_usable = active_port.is_some_and(|port| port.usable);
            let icon = if name.to_lowercase().contains("bluez") || ports.len() <= 1 {
                sink_icon(properties, &name)
            } else {
                active_port
                    .and_then(|port| port.icon())
                    .unwrap_or_else(|| sink_icon(properties, &name))
            };
            let description = if ports.len() > 1 && (active_is_usable || usable_ports > 1) {
                active_port
                    .map(|port| port.description.clone())
                    .filter(|description| !description.is_empty())
                    .unwrap_or(description)
            } else {
                description
            };
            Ok(Sink {
                index,
                name,
                description,
                icon,
            })
        })
        .collect()
}

/// One physical port a sink exposes. The active port names the connector in use when the sink
/// has more than one; its availability follows pactl's `available`, `not available` and
/// `availability unknown` strings.
struct SinkPort {
    name: String,
    description: String,
    usable: bool,
}

impl SinkPort {
    fn from_json(port: &serde_json::Value) -> SinkPort {
        let name = port
            .get("name")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let description = port
            .get("description")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(&name)
            .to_owned();
        let usable = match port.get("availability") {
            Some(serde_json::Value::String(value)) => {
                !matches!(value.as_str(), "not available" | "no" | "unavailable")
            }
            Some(serde_json::Value::Bool(available)) => *available,
            _ => true,
        };
        SinkPort {
            name,
            description,
            usable,
        }
    }

    /// The glyph for the connector in use. `handsfree-output` deliberately does not decide the
    /// icon, so Bluetooth sinks keep their own rule in [`sink_icon`].
    fn icon(&self) -> Option<DeviceIcon> {
        let name = self.name.to_lowercase();
        if name.contains("headphone") || name.contains("headset") {
            Some(DeviceIcon::Headphones)
        } else if name.contains("speaker") {
            Some(DeviceIcon::Speaker)
        } else if name.contains("hdmi") {
            Some(DeviceIcon::Monitor)
        } else {
            None
        }
    }
}

/// Parses `pactl -f json list sources`, dropping the server's own monitors. The description
/// follows the active port under the same rule as a sink: when more than one port exists and the
/// active one (or a spare) is usable, the row speaks of that connector instead of the card.
pub fn parse_sources(json: &str) -> Result<Vec<Source>, ParseError> {
    let values: Vec<serde_json::Value> =
        serde_json::from_str(json).map_err(|error| ParseError(format!("source json: {error}")))?;
    let mut sources = Vec::new();
    for value in values {
        let name = value
            .get("name")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| ParseError("a source without a name".to_owned()))?
            .to_owned();
        let properties = value
            .get("properties")
            .and_then(serde_json::Value::as_object);
        if is_monitor(&name, properties) {
            continue;
        }
        let index = value
            .get("index")
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| ParseError("a source without an index".to_owned()))?
            as u32;
        let description = value
            .get("description")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(&name)
            .to_owned();
        let ports: Vec<SinkPort> = value
            .get("ports")
            .and_then(serde_json::Value::as_array)
            .map(|ports| ports.iter().map(SinkPort::from_json).collect())
            .unwrap_or_default();
        let active_port = value
            .get("active_port")
            .and_then(serde_json::Value::as_str)
            .and_then(|name| ports.iter().find(|port| port.name == name));
        let usable_ports = ports.iter().filter(|port| port.usable).count();
        let active_is_usable = active_port.is_some_and(|port| port.usable);
        let description = if ports.len() > 1 && (active_is_usable || usable_ports > 1) {
            active_port
                .map(|port| port.description.clone())
                .filter(|description| !description.is_empty())
                .unwrap_or(description)
        } else {
            description
        };
        sources.push(Source {
            index,
            name,
            description,
        });
    }
    Ok(sources)
}

/// Whether a `list sources` entry is a monitor. The server marks it twice, and either mark is
/// enough: the name ends in `.monitor` and `properties.device.class` says `monitor`.
fn is_monitor(name: &str, properties: Option<&serde_json::Map<String, serde_json::Value>>) -> bool {
    name.ends_with(".monitor")
        || properties
            .and_then(|properties| properties.get("device.class"))
            .and_then(serde_json::Value::as_str)
            == Some("monitor")
}

/// The glyph for one sink. The device's own properties speak first, except that `speaker` and
/// `internal` are weak hints — on real machines HDMI and optical outputs report `internal` with
/// an analog card icon — so a name that says `hdmi` or `displayport` wins over them.
pub fn sink_icon(
    properties: Option<&serde_json::Map<String, serde_json::Value>>,
    name: &str,
) -> DeviceIcon {
    let mut device = String::new();
    if let Some(properties) = properties {
        for key in ["device.form_factor", "device.icon_name"] {
            if let Some(value) = properties.get(key).and_then(serde_json::Value::as_str) {
                device.push_str(value);
                device.push(' ');
            }
        }
    }
    let device = device.to_lowercase();
    if device.contains("headphone") || device.contains("headset") {
        return DeviceIcon::Headphones;
    }
    if device.contains("hdmi") || device.contains("monitor") || device.contains("display") {
        return DeviceIcon::Monitor;
    }
    let name = name.to_lowercase();
    if name.contains("bluez") {
        return DeviceIcon::Headphones;
    }
    if name.contains("hdmi") || name.contains("displayport") {
        return DeviceIcon::Monitor;
    }
    if device.contains("speaker") || device.contains("internal") {
        return DeviceIcon::Speaker;
    }
    DeviceIcon::Speaker
}

/// One output profile exposed by a pactl card JSON object.
#[derive(Clone, Debug, PartialEq)]
pub struct CardProfile {
    pub name: String,
    pub description: String,
    pub sinks: u64,
    pub sources: u64,
    pub availability: String,
    pub available: bool,
    pub priority: u64,
}

/// A card's active profile and all profiles keyed by their pactl names.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub name: String,
    pub active_profile: String,
    pub profiles: Vec<CardProfile>,
}

/// An inactive, available single-output profile which may add a sink.
#[derive(Clone, Debug, PartialEq)]
pub struct ActivationProfile {
    pub card: String,
    pub profile: String,
    pub description: String,
    pub inferred_sink: String,
    pub icon: DeviceIcon,
}

/// Parses `pactl -f json list cards`. Real pactl JSON names the counts `sinks` and `sources` and
/// the flag `available`; older shapes spell them `n_sinks`, `n_sources` and `availability`, so
/// both are read. Availability may be its string form (`yes`, `no`, `unknown`) or a boolean.
pub fn parse_cards(json: &str) -> Result<Vec<Card>, ParseError> {
    let values: Vec<serde_json::Value> = serde_json::from_str(json)
        .map_err(|error| ParseError(format!("card json: {error}")))?;
    values
        .into_iter()
        .map(|value| {
            let name = value
                .get("name")
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| ParseError("a card without a name".to_owned()))?
                .to_owned();
            let active_profile = value
                .get("active_profile")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let profiles = value
                .get("profiles")
                .and_then(serde_json::Value::as_object)
                .ok_or_else(|| ParseError(format!("card {name} has no profiles object")))?
                .iter()
                .map(|(profile_name, profile)| {
                    let availability_value =
                        profile.get("available").or_else(|| profile.get("availability"));
                    let availability = match availability_value {
                        Some(serde_json::Value::String(value)) => value.clone(),
                        Some(serde_json::Value::Bool(true)) => "yes".to_owned(),
                        Some(serde_json::Value::Bool(false)) => "no".to_owned(),
                        _ => "unknown".to_owned(),
                    };
                    let available = matches!(availability.as_str(), "yes" | "unknown");
                    let count = |key: &str, legacy: &str| {
                        profile
                            .get(key)
                            .or_else(|| profile.get(legacy))
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or(0)
                    };
                    Ok(CardProfile {
                        name: profile_name.clone(),
                        description: profile
                            .get("description")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or(profile_name)
                            .to_owned(),
                        sinks: count("sinks", "n_sinks"),
                        sources: count("sources", "n_sources"),
                        availability,
                        available,
                        priority: profile
                            .get("priority")
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or(0),
                    })
                })
                .collect::<Result<Vec<_>, ParseError>>()?;
            Ok(Card {
                name,
                active_profile,
                profiles,
            })
        })
        .collect()
}

fn profile_input(profile: &str) -> Option<&str> {
    profile
        .split_once("+input:")
        .map(|(_, input)| input)
        .or_else(|| profile.strip_prefix("input:"))
}

/// The physical output a profile drives, with its channel layout removed: `hdmi-stereo`,
/// `hdmi-surround` and `hdmi-surround71` name the same HDMI connector, while `-extra1` stays a
/// different one. This only decides which profiles compete for one row; it is not a sink name.
fn output_family(output: &str) -> String {
    const LAYOUTS: [&str; 16] = [
        "mono", "stereo", "quad", "surround", "surround40", "surround41", "surround50",
        "surround51", "surround71", "ac3", "eac3", "dts", "40", "41", "50", "51",
    ];
    output
        .split('-')
        .filter(|part| !LAYOUTS.contains(part))
        .collect::<Vec<_>>()
        .join("-")
}

/// Derives the currently offerable profiles without assuming the inferred sink name is real.
/// One profile is chosen per physical output; that name is only used to avoid duplicating a sink
/// already listed by pactl.
pub fn activation_profiles(cards: &[Card], sinks: &[Sink]) -> Vec<ActivationProfile> {
    let existing: std::collections::HashSet<&str> =
        sinks.iter().map(|sink| sink.name.as_str()).collect();
    let mut candidates = Vec::new();
    for card in cards {
        let Some(card_suffix) = card.name.strip_prefix("alsa_card.") else {
            continue;
        };
        let active_family = card
            .profiles
            .iter()
            .find(|profile| profile.name == card.active_profile)
            .and_then(|profile| profile.name.strip_prefix("output:"))
            .map(|output| output_family(output.split_once("+input:").map_or(output, |(o, _)| o)));
        let active_input = profile_input(&card.active_profile);
        let mut chosen: Vec<(&CardProfile, String, String)> = Vec::new();
        for profile in &card.profiles {
            let Some(output) = profile.name.strip_prefix("output:") else {
                continue;
            };
            if profile.sinks != 1 || !profile.available {
                continue;
            }
            let output = output.split_once("+input:").map_or(output, |(o, _)| o);
            if output.is_empty() {
                continue;
            }
            let family = output_family(output);
            if active_family.as_deref() == Some(family.as_str()) {
                continue;
            }
            let candidate_matches_active =
                profile_input(&profile.name).is_some_and(|input| Some(input) == active_input);
            if let Some(slot) = chosen
                .iter_mut()
                .find(|(_, known, _)| known.as_str() == family.as_str())
            {
                let old_matches_active = profile_input(&slot.0.name) == active_input;
                if (candidate_matches_active && !old_matches_active)
                    || (candidate_matches_active == old_matches_active
                        && profile.priority > slot.0.priority)
                {
                    *slot = (profile, family, output.to_owned());
                }
            } else {
                chosen.push((profile, family, output.to_owned()));
            }
        }
        for (profile, _, output) in chosen {
            let inferred_sink = format!("alsa_output.{card_suffix}.{output}");
            if existing.contains(inferred_sink.as_str()) {
                continue;
            }
            candidates.push(ActivationProfile {
                card: card.name.clone(),
                profile: profile.name.clone(),
                description: profile.description.clone(),
                icon: if output.to_lowercase().contains("hdmi")
                    || output.to_lowercase().contains("displayport")
                {
                    DeviceIcon::Monitor
                } else {
                    DeviceIcon::Speaker
                },
                inferred_sink,
            });
        }
    }
    candidates
}

/// Whether a line of `pactl subscribe` output is a sink, a source, a card or the server itself.
/// Client and stream churn is noise for the card, and `sink-input`/`source-output` are streams,
/// not devices: an application opening the microphone must not cause a re-read.
pub fn parse_subscription(line: &str) -> bool {
    let Some((_, rest)) = line.split_once(" on ") else {
        return false;
    };
    matches!(
        rest.split_whitespace().next(),
        Some("sink" | "source" | "card" | "server")
    )
}

/// The wait before reconnecting the subscription: 1, 2, 4, 8, then 10 seconds.
pub fn backoff(attempt: u32) -> Duration {
    const STEPS: [u64; 5] = [1, 2, 4, 8, 10];
    Duration::from_secs(STEPS[attempt.min(4) as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn real_cards() -> String {
        std::fs::read_to_string(format!(
            "{}/tests/fixtures/cards-real.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .expect("the real pactl card fixture")
    }

    #[test]
    fn real_card_json_reads_the_sinks_count_and_available_flag() {
        let cards = parse_cards(&real_cards()).expect("real cards parse");
        let profiles = &cards[0].profiles;
        let analog = profiles
            .iter()
            .find(|profile| profile.name == "output:analog-stereo+input:analog-stereo")
            .expect("the analog duplex profile");
        assert_eq!((analog.sinks, analog.sources), (1, 1));
        assert!(analog.available);
        let hdmi_two = profiles
            .iter()
            .find(|profile| profile.name == "output:hdmi-stereo-extra1")
            .expect("the second HDMI profile");
        assert_eq!(hdmi_two.sinks, 1);
        assert!(!hdmi_two.available, "an unplugged HDMI port is unavailable");
    }

    #[test]
    fn one_channel_layout_per_output_is_offered() {
        let cards = parse_cards(&real_cards()).expect("real cards parse");
        let sinks = vec![sink("alsa_output.pci-0000_00_1f.3.hdmi-stereo")];
        let candidates = activation_profiles(&cards, &sinks);
        assert_eq!(candidates.len(), 1, "one row for the analog output");
        assert_eq!(
            candidates[0].profile,
            "output:analog-stereo+input:analog-stereo",
            "the active input and the highest priority choose the analog profile"
        );
        assert_eq!(
            candidates[0].inferred_sink,
            "alsa_output.pci-0000_00_1f.3.analog-stereo"
        );
    }

    #[test]
    fn analog_active_offers_the_hdmi_output_from_the_real_fixture() {
        let mut cards = parse_cards(&real_cards()).expect("real cards parse");
        cards[0].active_profile = "output:analog-stereo+input:analog-stereo".to_owned();
        let sinks = vec![sink("alsa_output.pci-0000_00_1f.3.analog-stereo")];
        let candidates = activation_profiles(&cards, &sinks);
        assert_eq!(candidates.len(), 1, "one row for the HDMI output");
        assert_eq!(
            candidates[0].profile,
            "output:hdmi-stereo+input:analog-stereo",
            "the stereo HDMI profile wins over its surround variants"
        );
        assert_eq!(
            candidates[0].inferred_sink,
            "alsa_output.pci-0000_00_1f.3.hdmi-stereo"
        );
    }

    #[test]
    fn card_json_offers_available_analog_profile_when_hdmi_is_active() {
        let json = r#"[{
          "name":"alsa_card.pci-0000_00_1f.3",
          "active_profile":"output:hdmi-stereo+input:analog-stereo",
          "profiles":{
            "off":{"description":"Off","n_sinks":0,"n_sources":0,"availability":"yes","priority":0},
            "output:analog-stereo+input:analog-stereo":{"description":"Internal Audio","n_sinks":1,"n_sources":1,"availability":"yes","priority":6565},
            "output:hdmi-stereo+input:analog-stereo":{"description":"HDMI Audio","n_sinks":1,"n_sources":1,"availability":"yes","priority":5965},
            "pro-audio":{"description":"Pro Audio","n_sinks":4,"n_sources":1,"availability":"yes","priority":1}
          }
        }]"#;
        let cards = parse_cards(json).unwrap();
        let sinks = vec![sink("alsa_output.pci-0000_00_1f.3.hdmi-stereo")];
        let candidates = activation_profiles(&cards, &sinks);
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].card, "alsa_card.pci-0000_00_1f.3");
        assert_eq!(candidates[0].profile, "output:analog-stereo+input:analog-stereo");
        assert_eq!(candidates[0].description, "Internal Audio");
        assert_eq!(candidates[0].inferred_sink, "alsa_output.pci-0000_00_1f.3.analog-stereo");
        assert_eq!(candidates[0].icon, DeviceIcon::Speaker);
    }

    #[test]
    fn unavailable_analog_profile_is_not_offered_and_hdmi_active_profile_is_not_duplicated() {
        let json = r#"[{
          "name":"alsa_card.pci-0",
          "active_profile":"output:hdmi-stereo+input:analog-stereo",
          "profiles":{
            "output:analog-stereo+input:analog-stereo":{"description":"Internal Audio","n_sinks":1,"n_sources":1,"availability":"no","priority":6565},
            "output:hdmi-stereo+input:analog-stereo":{"description":"HDMI Audio","n_sinks":1,"n_sources":1,"availability":"yes","priority":5965}
          }
        }]"#;
        let cards = parse_cards(json).unwrap();
        let sinks = vec![sink("alsa_output.pci-0.hdmi-stereo")];
        assert!(activation_profiles(&cards, &sinks).is_empty());
    }

    #[test]
    fn profile_candidates_accept_unknown_and_infer_arbitrary_output_names() {
        let json = r#"[{
          "name":"alsa_card.usb.Studio",
          "active_profile":"input:mic",
          "profiles":{
            "output:studio-line+input:mic":{"description":"Studio Line","n_sinks":1,"n_sources":1,"availability":"unknown","priority":7},
            "output:studio-line":{"description":"Studio Line Output","n_sinks":1,"n_sources":0,"availability":true,"priority":6},
            "output:pro-audio":{"description":"Pro Audio","n_sinks":4,"n_sources":1,"availability":"yes","priority":99},
            "off":{"description":"Off","n_sinks":0,"n_sources":0,"availability":"yes","priority":0}
          }
        }]"#;
        let cards = parse_cards(json).unwrap();
        let candidates = activation_profiles(&cards, &[]);
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].profile, "output:studio-line+input:mic");
        assert_eq!(candidates[0].inferred_sink, "alsa_output.usb.Studio.studio-line");
    }

    #[test]
    fn existing_inferred_sink_suppresses_activation_row() {
        let json = r#"[{
          "name":"alsa_card.pci-0",
          "active_profile":"output:hdmi+input:mic",
          "profiles":{"output:analog+input:mic":{"description":"Analog","n_sinks":1,"n_sources":1,"availability":"yes","priority":3}}
        }]"#;
        let cards = parse_cards(json).unwrap();
        let sinks = vec![sink("alsa_output.pci-0.analog")];
        assert!(activation_profiles(&cards, &sinks).is_empty());
    }

    #[test]
    fn same_output_falls_back_to_highest_priority_when_active_input_does_not_match() {
        let json = r#"[{
          "name":"alsa_card.pci-0",
          "active_profile":"output:hdmi+input:mic",
          "profiles":{
            "output:analog+input:line":{"description":"Analog Line","n_sinks":1,"n_sources":1,"availability":"yes","priority":20},
            "output:analog":{"description":"Analog Output","n_sinks":1,"n_sources":0,"availability":"yes","priority":90}
          }
        }]"#;
        let cards = parse_cards(json).unwrap();
        let candidates = activation_profiles(&cards, &[]);
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].profile, "output:analog");
    }

    #[test]
    fn priority_wins_regardless_of_profile_order_when_no_input_matches() {
        let card = Card {
            name: "alsa_card.pci-0".to_owned(),
            active_profile: "output:hdmi+input:mic".to_owned(),
            profiles: vec![
                CardProfile {
                    name: "output:analog+input:line".to_owned(),
                    description: "Line".to_owned(),
                    sinks: 1,
                    sources: 1,
                    availability: "yes".to_owned(),
                    available: true,
                    priority: 20,
                },
                CardProfile {
                    name: "output:analog".to_owned(),
                    description: "Analog".to_owned(),
                    sinks: 1,
                    sources: 0,
                    availability: "yes".to_owned(),
                    available: true,
                    priority: 90,
                },
            ],
        };
        let candidates = activation_profiles(&[card], &[]);
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].profile, "output:analog", "highest priority");
    }

    #[test]
    fn same_output_prefers_active_input_then_highest_priority() {
        let json = r#"[{
          "name":"alsa_card.pci-0",
          "active_profile":"output:hdmi+input:mic",
          "profiles":{
            "output:analog":{"description":"Analog no input","n_sinks":1,"n_sources":0,"availability":"yes","priority":900},
            "output:analog+input:mic":{"description":"Analog with active input","n_sinks":1,"n_sources":1,"availability":"yes","priority":100},
            "output:analog+input:line":{"description":"Analog other input","n_sinks":1,"n_sources":1,"availability":"yes","priority":999}
          }
        }]"#;
        let cards = parse_cards(json).unwrap();
        let candidates = activation_profiles(&cards, &[]);
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].profile, "output:analog+input:mic");
    }

    fn sink(name: &str) -> Sink {
        Sink {
            index: 1,
            name: name.to_owned(),
            description: name.to_owned(),
            icon: DeviceIcon::Speaker,
        }
    }

    #[test]
    fn wpctl_volume_reads_percent_and_mute() {
        assert_eq!(parse_volume("Volume: 0.65").unwrap(), (65.0, false));
        assert_eq!(parse_volume("Volume: 0.65 [MUTED]").unwrap(), (65.0, true));
        assert_eq!(parse_volume("Volume: 1.20").unwrap(), (120.0, false));
        assert_eq!(parse_volume("Volume: 0.00").unwrap(), (0.0, false));
        assert!(parse_volume("garbage").is_err());
    }

    #[test]
    fn sink_json_carries_name_description_and_icon() {
        let json = r#"[
          {"index": 1, "name": "alsa_output.pci", "description": "Altavoces internos",
           "properties": {"device.form_factor": "internal", "device.icon_name": "audio-card-analog"}},
          {"index": 2, "name": "bluez_output.AC_12", "description": "Auriculares Bluetooth",
           "properties": {"device.form_factor": "headset", "device.icon_name": "audio-card"}},
          {"index": 3, "name": "alsa_output.pci.hdmi-stereo", "description": "HDMI / DisplayPort",
           "properties": {"device.form_factor": "internal", "device.icon_name": "audio-card-analog"}}
        ]"#;
        let sinks = parse_sinks(json).unwrap();
        assert_eq!(
            sinks.iter().map(|s| s.icon).collect::<Vec<_>>(),
            [
                DeviceIcon::Speaker,
                DeviceIcon::Headphones,
                DeviceIcon::Monitor
            ]
        );
        assert_eq!(sinks[1].description, "Auriculares Bluetooth");
        assert_eq!(sinks[2].name, "alsa_output.pci.hdmi-stereo");
    }

    #[test]
    fn an_hdmi_name_beats_the_internal_form_factor() {
        // Real machines label optical/HDMI outputs `internal` and `audio-card-analog`.
        assert_eq!(
            sink_icon(None, "alsa_output.pci.hdmi-stereo"),
            DeviceIcon::Monitor
        );
        assert_eq!(
            sink_icon(None, "bluez_output.xx"),
            DeviceIcon::Headphones
        );
        assert_eq!(sink_icon(None, "alsa_output.usb"), DeviceIcon::Speaker);
    }

    fn real_sinks(name: &str) -> String {
        std::fs::read_to_string(format!(
            "{}/tests/fixtures/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .expect("the real pactl sink fixture")
    }

    #[test]
    fn real_sources_drop_the_monitor_and_follow_the_active_port() {
        let sources = parse_sources(&real_sinks("sources-real.json")).expect("real sources parse");
        assert_eq!(sources.len(), 1, "the monitor is not a microphone");
        assert_eq!(
            sources[0].name,
            "alsa_input.pci-0000_00_1f.3.analog-stereo"
        );
        assert_eq!(
            sources[0].description, "Microphone",
            "two ports, the active one usable: the row speaks of the connector"
        );
    }

    #[test]
    fn a_monitor_is_dropped_by_its_name_or_by_its_device_class() {
        let json = r#"[
          {"index": 1, "name": "alsa_output.pci.hdmi.monitor",
           "description": "Monitor of Built-in Audio"},
          {"index": 2, "name": "odd-loopback", "description": "Loopback",
           "properties": {"device.class": "monitor"}},
          {"index": 3, "name": "alsa_input.usb.mic", "description": "USB Microphone"}
        ]"#;
        let sources = parse_sources(json).unwrap();
        assert_eq!(
            sources.iter().map(|source| source.index).collect::<Vec<_>>(),
            [3],
            "both monitors are gone, the real microphone stays"
        );
        assert_eq!(sources[0].description, "USB Microphone");
    }

    #[test]
    fn a_source_without_ports_keeps_its_description() {
        let json = r#"[{"index": 1, "name": "alsa_input.usb", "description": "Studio Microphone"}]"#;
        let sources = parse_sources(json).unwrap();
        assert_eq!(sources[0].description, "Studio Microphone");
    }

    #[test]
    fn a_multi_port_source_takes_the_active_port_even_when_its_availability_is_unknown() {
        let json = r#"[{
          "index": 1,
          "name": "alsa_input.pci",
          "description": "Built-in Audio Analog Stereo",
          "active_port": "analog-input-mic",
          "ports": [
            {"name": "analog-input-internal-mic", "description": "Internal Microphone",
             "availability": "not available"},
            {"name": "analog-input-mic", "description": "Microphone",
             "availability": "availability unknown"}
          ]
        }]"#;
        let sources = parse_sources(json).unwrap();
        assert_eq!(sources[0].description, "Microphone");
    }

    #[test]
    fn a_single_port_source_keeps_the_card_description() {
        let json = r#"[{
          "index": 1,
          "name": "alsa_input.usb",
          "description": "Mono Microphone",
          "active_port": "mic",
          "ports": [{"name": "mic", "description": "Microphone", "availability": "available"}]
        }]"#;
        let sources = parse_sources(json).unwrap();
        assert_eq!(sources[0].description, "Mono Microphone");
    }

    #[test]
    fn real_analog_sink_takes_the_speaker_icon_from_its_active_port() {
        let sinks = parse_sinks(&real_sinks("sinks-analog-speaker.json")).unwrap();
        assert_eq!(sinks[0].icon, DeviceIcon::Speaker);
        assert_eq!(sinks[0].description, "Built-in Audio Analog Stereo");
    }

    #[test]
    fn real_analog_sink_takes_the_headphones_icon_from_its_active_port() {
        let sinks = parse_sinks(&real_sinks("sinks-analog-headphones.json")).unwrap();
        assert_eq!(sinks[0].icon, DeviceIcon::Headphones);
        assert_eq!(sinks[0].description, "Headphones");
    }

    #[test]
    fn real_analog_sink_with_speaker_available_shows_speakers() {
        let sinks = parse_sinks(&real_sinks("sinks-analog-speaker-available.json")).unwrap();
        assert_eq!(sinks[0].icon, DeviceIcon::Speaker);
        assert_eq!(sinks[0].description, "Speakers");
    }

    #[test]
    fn a_multi_port_sink_shows_the_active_port_description() {
        let sinks = parse_sinks(&real_sinks("sinks-analog-both.json")).unwrap();
        assert_eq!(sinks[0].description, "Headphones");
        assert_eq!(sinks[0].icon, DeviceIcon::Headphones);
    }

    #[test]
    fn availability_unknown_ports_count_as_usable() {
        let sinks = parse_sinks(&real_sinks("sinks-analog-unknown.json")).unwrap();
        assert_eq!(sinks[0].description, "Headphones");
    }

    #[test]
    fn a_single_port_sink_keeps_its_current_icon() {
        let json = r#"[{
          "index": 1,
          "name": "alsa_output.usb.headset",
          "description": "Mono Headset",
          "active_port": "analog-output-headphones",
          "ports": [
            {"name": "analog-output-headphones", "description": "Headphones",
             "availability": "available"}
          ]
        }]"#;
        let sinks = parse_sinks(json).unwrap();
        assert_eq!(sinks[0].icon, DeviceIcon::Speaker);
        assert_eq!(sinks[0].description, "Mono Headset");
    }

    #[test]
    fn bluetooth_handsfree_does_not_drive_the_icon() {
        let json = r#"[{
          "index": 1,
          "name": "bluez_output.AC_12",
          "description": "Bluetooth Headset",
          "active_port": "handsfree-output",
          "properties": {"device.form_factor": "headset"},
          "ports": [
            {"name": "handsfree-output", "description": "Handsfree",
             "availability": "available"},
            {"name": "a2dp-output", "description": "High Fidelity Playback (A2DP)",
             "availability": "available"}
          ]
        }]"#;
        let sinks = parse_sinks(json).unwrap();
        assert_eq!(sinks[0].icon, DeviceIcon::Headphones);
    }

    #[test]
    fn broken_json_is_an_error_not_a_panic() {
        assert!(parse_sinks("{not json").is_err());
        assert!(parse_sinks("{}").is_err());
    }

    #[test]
    fn subscription_lines_that_matter_are_sink_source_card_and_server_changes() {
        assert!(parse_subscription("Event 'change' on sink #54"));
        assert!(parse_subscription("Event 'new' on sink #55"));
        assert!(parse_subscription("Event 'change' on source #2"));
        assert!(parse_subscription("Event 'new' on source #3"));
        assert!(parse_subscription("Event 'change' on card #0"));
        assert!(parse_subscription("Event 'new' on card #1"));
        assert!(parse_subscription("Event 'change' on server"));
        assert!(!parse_subscription("Event 'change' on sink-input #78"));
        assert!(!parse_subscription("Event 'change' on source-output #4"));
        assert!(!parse_subscription("Event 'new' on source-output #5"));
        assert!(!parse_subscription("Event 'new' on client #9"));
        assert!(!parse_subscription("Got SIGINT, exiting."));
    }

    #[test]
    fn the_backoff_doubles_up_to_ten_seconds() {
        assert_eq!(backoff(0).as_secs(), 1);
        assert_eq!(backoff(1).as_secs(), 2);
        assert_eq!(backoff(2).as_secs(), 4);
        assert_eq!(backoff(3).as_secs(), 8);
        assert_eq!(backoff(4).as_secs(), 10);
        assert_eq!(backoff(9).as_secs(), 10);
    }
}