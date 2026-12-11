//! The network indicator's headless states and the Wi-Fi panel's snapshot scenes.

use super::panel::{DetailsState, PanelView, State as PanelState};
use super::{
    Attempt, Connectivity, Current, DnsInfo, Kind, Known, Network, PanelData, Path, State,
};
use crate::theme::palette;
use crate::theme::settings;

fn network_wifi(bars: u8, connectivity: Connectivity) -> Kind {
    Kind::Wifi {
        ssid: "AGUIBAL-5.8Ghz".to_owned(),
        iface: "wlo1".to_owned(),
        mhz: 5180,
        bars,
        secured: true,
        connectivity,
    }
}

pub(crate) fn scene_wifi_3(state: &mut State) {
    state.snapshot.kind = network_wifi(3, Connectivity::Full);
}

pub(crate) fn scene_wifi_2(state: &mut State) {
    state.snapshot.kind = network_wifi(2, Connectivity::Full);
}

pub(crate) fn scene_wifi_1(state: &mut State) {
    state.snapshot.kind = network_wifi(1, Connectivity::Full);
}

pub(crate) fn scene_wifi_0(state: &mut State) {
    state.snapshot.kind = network_wifi(0, Connectivity::Full);
}

pub(crate) fn scene_wifi_connecting(state: &mut State) {
    state.snapshot.kind = network_wifi(2, Connectivity::Full);
    state.snapshot.attempt = Some(Attempt {
        active: Path::try_from("/org/freedesktop/NetworkManager/ActiveConnection/1")
            .expect("a valid object path"),
        ssid: Some("AGUIBAL-5.8Ghz".to_owned()),
        mhz: Some(5180),
        bars: Some(2),
        secured: true,
        created: None,
    });
}

pub(crate) fn scene_wifi_off(state: &mut State) {
    state.snapshot.kind = Kind::Disconnected { wireless: false };
}

pub(crate) fn scene_wifi_ethernet(state: &mut State) {
    state.snapshot.kind = Kind::Ethernet {
        iface: Some("enp1s0".to_owned()),
    };
}

pub(crate) fn scene_wifi_limited(state: &mut State) {
    state.snapshot.kind = network_wifi(3, Connectivity::Limited);
}

pub(crate) fn scene_wifi_unavailable(state: &mut State) {
    state.snapshot.kind = Kind::Unavailable;
}

/// A demo access point path for the headless panel scenes.
fn ap(n: u8) -> Path {
    Path::try_from(format!("/org/freedesktop/NetworkManager/AccessPoint/{n}").as_str())
        .expect("a literal object path")
}

/// What the headless panel draws before a scene changes it: the connected network and three
/// others, one of them locked.
fn panel_demo() -> PanelData {
    let current = Network {
        ssid: "AGUIBAL-5.8Ghz".to_owned(),
        ap: ap(1),
        strength: 51,
        bars: 2,
        mhz: 5260,
        secured: true,
        profile: Some(
            Path::try_from("/org/freedesktop/NetworkManager/Settings/2")
                .expect("a literal object path"),
        ),
    };
    PanelData {
        networks: vec![
            current.clone(),
            Network {
                ssid: "Casa".to_owned(),
                ap: ap(2),
                strength: 88,
                bars: 3,
                mhz: 2437,
                secured: true,
                profile: Some(
                    Path::try_from("/org/freedesktop/NetworkManager/Settings/3")
                        .expect("a literal object path"),
                ),
            },
            Network {
                ssid: "Cafe-Guest".to_owned(),
                ap: ap(3),
                strength: 60,
                bars: 2,
                mhz: 5180,
                secured: true,
                profile: None,
            },
            Network {
                ssid: "Plaza".to_owned(),
                ap: ap(4),
                strength: 30,
                bars: 1,
                mhz: 2412,
                secured: false,
                profile: None,
            },
        ],
        known: vec![
            Known {
                ssid: current.ssid.clone(),
                profile: Path::try_from("/org/freedesktop/NetworkManager/Settings/2")
                    .expect("a literal object path"),
                secured: true,
            },
            Known {
                ssid: "Casa".to_owned(),
                profile: Path::try_from("/org/freedesktop/NetworkManager/Settings/3")
                    .expect("a literal object path"),
                secured: true,
            },
            Known {
                ssid: "Oficina".to_owned(),
                profile: Path::try_from("/org/freedesktop/NetworkManager/Settings/4")
                    .expect("a literal object path"),
                secured: true,
            },
        ],
        current: Some(Current {
            ssid: current.ssid.clone(),
            mhz: current.mhz,
            bars: current.bars,
            secured: current.secured,
            active: Path::try_from("/org/freedesktop/NetworkManager/ActiveConnection/2")
                .expect("a literal object path"),
            device: Path::try_from("/org/freedesktop/NetworkManager/Devices/3")
                .expect("a literal object path"),
        }),
        dns: DnsInfo {
            servers: vec!["192.168.1.1".to_owned()],
            automatic: true,
            editable: true,
            ..DnsInfo::default()
        },
        scanning: false,
        unavailable: false,
        wireless: true,
        attempt: None,
        outcome: None,
    }
}

/// The panel's demo state for `--window omn-bar-panel`; the live bar never creates it.
pub(crate) fn panel_init() -> PanelState {
    let mut state = PanelState::for_display(
        palette::Palette::default(),
        super::config::Config::default(),
        super::provider::Commands::detached(),
        super::provider::Interest::default(),
        None,
        settings::Borders::detached(true),
    );
    state.data = panel_demo();
    state
}

fn scene_panel_list(state: &mut PanelState) {
    state.data = panel_demo();
}

fn scene_panel_secret(state: &mut PanelState) {
    state.data = panel_demo();
    state.expanded = Some(ap(3));
    state.secret = rune::TextEdit::new("hunter2!");
}

fn scene_panel_connecting(state: &mut PanelState) {
    state.data = panel_demo();
    state.data.attempt = Some(Attempt {
        active: Path::try_from("/org/freedesktop/NetworkManager/ActiveConnection/9")
            .expect("a literal object path"),
        ssid: Some("Cafe-Guest".to_owned()),
        mhz: Some(5180),
        bars: Some(2),
        secured: true,
        created: None,
    });
}

fn scene_panel_error(state: &mut PanelState) {
    state.data = panel_demo();
    state.error = Some((
        ap(3),
        "Couldn't connect; check the password".to_owned(),
    ));
}

fn scene_panel_scanning(state: &mut PanelState) {
    state.data = panel_demo();
    state.data.scanning = true;
}

fn scene_panel_details(state: &mut PanelState) {
    state.data = panel_demo();
    state.view = PanelView::Details;
    state.details = DetailsState::Connected;
}

fn scene_panel_details_portal(state: &mut PanelState) {
    state.data = panel_demo();
    state.view = PanelView::Details;
    state.details = DetailsState::Portal;
}

fn scene_panel_details_custom(state: &mut PanelState) {
    state.data = panel_demo();
    state.view = PanelView::Details;
    state.details = DetailsState::Connected;
    state.dns_editing = true;
    state.dns_custom = rune::TextEdit::new("1.1.1.1, 1.0.0.1");
}

/// The panel's headless scenes; `--window omn-bar-panel --scene panel-*` renders one.
pub(crate) const PANEL_SCENES: &[(&str, fn(&mut PanelState))] = &[
    ("panel-list", scene_panel_list),
    ("panel-secret", scene_panel_secret),
    ("panel-connecting", scene_panel_connecting),
    ("panel-error", scene_panel_error),
    ("panel-scanning", scene_panel_scanning),
    ("panel-details", scene_panel_details),
    ("panel-details-portal", scene_panel_details_portal),
    ("panel-details-custom", scene_panel_details_custom),
];
