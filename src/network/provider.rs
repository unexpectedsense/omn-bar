//! The provider thread, its commands and its messages.
//!
//! The provider owns the backend, the last snapshot and the in-flight attempt. A blocking signal
//! iterator forwards the few NetworkManager changes the bar and the panel care about; a second
//! tiny subscription reports when NetworkManager leaves or returns to the bus. Everything else is
//! event-driven: a resting bar blocks on its inbox and reads nothing.

use std::collections::HashMap;
use std::path::Path as FsPath;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use rune::OverlayHandle;
use zbus::blocking::{Connection, MessageIterator};
use zbus::message::Type;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue};
use zbus::MatchRule;

use crate::network::backend::{self, Backend, DnsOutcome, Progress, Tracked};
use crate::network::{Attempt, Bandwidth, Kind, Known, Network, Outcome, PanelData, Path, Snapshot, nm};

/// How often the interface counters are sampled while someone is looking.
const SAMPLE: Duration = Duration::from_secs(3);

/// How long to wait before retrying a read that failed on a vanishing object.
const RETRY: Duration = Duration::from_millis(250);

/// A scan that never reports `LastScan` stops showing its spinner after this long.
const SCAN_FALLBACK: Duration = Duration::from_secs(3);
/// How long an activation may stay in flight before the provider gives up on it.
const CONNECT_FALLBACK: Duration = Duration::from_secs(30);
/// Where the kernel exposes each interface's byte counters.
const SYSFS: &str = "/sys/class/net";

/// Everything the bar and the panel ask the provider to do.
pub enum Command {
    Wake,
    Interest,
    PanelOpened,
    PanelClosed,
    Scan,
    Connect {
        target: Network,
        secret: Option<String>,
    },
    ConnectSaved(Known),
    Forget {
        profile: Path,
    },
    Disconnect {
        active: Path,
        device: Path,
    },
    SetWireless(bool),
    SetDns {
        servers: Option<Vec<String>>,
    },
    Refresh,
}

/// Signals the subscription threads forward to the provider.
pub enum Event {
    Changed {
        path: Path,
        changed: Vec<String>,
    },
    AccessPointAdded(Path),
    AccessPointRemoved(Path),
    NamePresent(bool),
}

/// One inbox for commands and signals alike.
pub enum Message {
    Command(Command),
    Event(Event),
}

/// A cloneable handle the UI thread uses to enqueue commands.
#[derive(Clone)]
pub struct Commands(Sender<Message>);

impl Commands {
    pub fn command(&self, command: Command) {
        let _ = self.0.send(Message::Command(command));
    }

    /// A sender whose receiver is already gone, for headless scenes and tests.
    pub fn detached() -> Commands {
        let (sender, _receiver) = mpsc::channel();
        Commands(sender)
    }

    #[cfg(test)]
    pub fn test_sender() -> Commands {
        channel().0
    }
}

/// A count of current observers (hovering, open panel); every enter must be matched by a leave.
#[derive(Clone, Default)]
pub struct Interest(Arc<AtomicUsize>);

impl Interest {
    pub fn enter(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }

    pub fn leave(&self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }

    pub fn active(&self) -> bool {
        self.0.load(Ordering::SeqCst) > 0
    }
}

pub fn channel() -> (Commands, Receiver<Message>) {
    let (sender, receiver) = mpsc::channel();
    (Commands(sender), receiver)
}

/// Whether a message at `path` belongs to something the provider currently tracks.
///
/// The access-point add/remove signals carry the device in the header and the AP in the body, so
/// they only matter while a panel is open and the header is the tracked Wi-Fi device. The settings
/// add/remove signals arrive on the settings container, not on a profile, so they always pass.
pub fn tracked_wants(
    tracked: &Tracked,
    path: &ObjectPath<'_>,
    member: &str,
    panel: bool,
) -> bool {
    match member {
        "AccessPointAdded" | "AccessPointRemoved" => {
            panel
                && tracked
                    .device
                    .as_ref()
                    .is_some_and(|device| device.as_str() == path.as_str())
        }
        "NewConnection" | "ConnectionRemoved" => path.as_str() == backend::SETTINGS_PATH,
        _ => tracked.wants(path),
    }
}

/// A sample older than three cadences is an idle gap, not a rate: the delay between hover or
/// panel visits must not be charged to the bytes that moved while nobody was looking.
const STALE_AFTER: Duration = Duration::from_secs(9);

/// The byte rate between two counter samples, using their real elapsed time.
pub fn rate(
    previous: (u64, u64, Instant),
    now: (u64, u64),
    at: Instant,
) -> Bandwidth {
    let elapsed = at.saturating_duration_since(previous.2).as_secs_f64();
    if elapsed <= 0.0 || elapsed > STALE_AFTER.as_secs_f64() {
        return Bandwidth::default();
    }
    Bandwidth {
        rx: now.0.saturating_sub(previous.0) as f64 / elapsed,
        tx: now.1.saturating_sub(previous.1) as f64 / elapsed,
        known: true,
    }
}

/// The result of a finished attempt, or `None` while it is still connecting.
pub fn outcome(seq: u64, attempt: &Attempt, progress: Progress, typed: bool) -> Option<Outcome> {
    let ssid = attempt.ssid.clone().unwrap_or_default();
    outcome_for(seq, ssid, progress, typed)
}

fn outcome_for(seq: u64, ssid: String, progress: Progress, typed: bool) -> Option<Outcome> {
    match progress {
        Progress::Connecting => None,
        Progress::Activated => Some(Outcome {
            seq,
            ssid,
            ok: true,
            no_secrets: false,
            typed,
        }),
        Progress::Failed { no_secrets } => Some(Outcome {
            seq,
            ssid,
            ok: false,
            no_secrets,
            typed,
        }),
    }
}

/// The interface's two byte counters, or `None` when the interface is gone.
fn read_counters(base: &FsPath, iface: &str) -> Option<(u64, u64)> {
    let statistics = base.join(iface).join("statistics");
    let read = |name: &str| -> Option<u64> {
        std::fs::read_to_string(statistics.join(name))
            .ok()?
            .trim()
            .parse()
            .ok()
    };
    Some((read("rx_bytes")?, read("tx_bytes")?))
}

/// The interface whose counters the tooltip shows, if there is one.
fn iface(snapshot: &Snapshot) -> Option<&str> {
    match &snapshot.kind {
        Kind::Wifi { iface, .. } => Some(iface),
        Kind::Ethernet { iface } => iface.as_deref(),
        Kind::Disconnected { .. } | Kind::Unavailable => None,
    }
}

fn owned(path: &ObjectPath<'_>) -> Option<Path> {
    Path::try_from(path.as_str()).ok()
}

/// A `PropertiesChanged` body names its properties in two places: the changed map and the
/// invalidated list. The provider only cares about the names, wherever they appear.
fn changed_keys(
    changed: HashMap<String, OwnedValue>,
    invalidated: Vec<String>,
) -> Vec<String> {
    let mut keys: Vec<String> = changed.into_keys().collect();
    keys.extend(invalidated);
    keys
}

/// The process-wide NetworkManager signal subscription.
fn watch_signals(commands: Commands, tracked: Arc<RwLock<Tracked>>) {
    std::thread::spawn(move || {
        let connection = match Connection::system() {
            Ok(connection) => connection,
            Err(err) => {
                eprintln!("omn-bar: network signals: {err}");
                return;
            }
        };
        let rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(backend::NM_NAME)
            .and_then(|builder| builder.path_namespace(backend::NM_PATH));
        let Ok(rule) = rule else {
            eprintln!("omn-bar: network signals: invalid match rule");
            return;
        };
        let iterator = match MessageIterator::for_match_rule(rule.build(), &connection, None) {
            Ok(iterator) => iterator,
            Err(err) => {
                eprintln!("omn-bar: network signals: {err}");
                return;
            }
        };
        // Anything that changed between the initial refresh and this subscription is now
        // invisible, so ask for one refresh once the rule is live.
        commands.command(Command::Refresh);

        for message in iterator.flatten() {
            let header = message.header();
            let Some(path) = header.path() else {
                continue;
            };
            let member = header
                .member()
                .map(|member| member.as_str().to_owned())
                .unwrap_or_default();

            let event = match member.as_str() {
                "PropertiesChanged" => {
                    let Ok((_interface, changed, invalidated)) = message
                        .body()
                        .deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>()
                    else {
                        continue;
                    };
                    match owned(path) {
                        Some(path) => Event::Changed {
                            path,
                            changed: changed_keys(changed, invalidated),
                        },
                        None => continue,
                    }
                }
                "AccessPointAdded" | "AccessPointRemoved" => {
                    let Ok((ap,)) = message.body().deserialize::<(OwnedObjectPath,)>() else {
                        continue;
                    };
                    if member == "AccessPointAdded" {
                        Event::AccessPointAdded(ap)
                    } else {
                        Event::AccessPointRemoved(ap)
                    }
                }
                "NewConnection" | "ConnectionRemoved" => {
                    match Path::try_from(backend::SETTINGS_PATH) {
                        Ok(path) => Event::Changed {
                            path,
                            changed: Vec::new(),
                        },
                        Err(_) => continue,
                    }
                }
                _ => continue,
            };

            {
                let guard = tracked.read().unwrap_or_else(|poison| poison.into_inner());
                let panel = guard.panel;
                if !tracked_wants(&guard, path, &member, panel) {
                    continue;
                }
            }
            let _ = commands.0.send(Message::Event(event));
        }
    });
}

/// A tiny subscription that reports NetworkManager appearing and disappearing.
fn watch_name(commands: Commands) {
    std::thread::spawn(move || {
        let connection = match Connection::system() {
            Ok(connection) => connection,
            Err(err) => {
                eprintln!("omn-bar: network name watch: {err}");
                return;
            }
        };
        let rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender("org.freedesktop.DBus")
            .and_then(|builder| builder.member("NameOwnerChanged"))
            .and_then(|builder| builder.arg(0, backend::NM_NAME));
        let Ok(rule) = rule else {
            eprintln!("omn-bar: network name watch: invalid match rule");
            return;
        };
        let iterator = match MessageIterator::for_match_rule(rule.build(), &connection, None) {
            Ok(iterator) => iterator,
            Err(err) => {
                eprintln!("omn-bar: network name watch: {err}");
                return;
            }
        };

        for message in iterator.flatten() {
            let Ok((_name, _old, new)) = message.body().deserialize::<(String, String, String)>()
            else {
                continue;
            };
            let _ = commands
                .0
                .send(Message::Event(Event::NamePresent(!new.is_empty())));
        }
    });
}

struct InFlight {
    attempt: Attempt,
    typed: bool,
    deadline: Instant,
}

/// The message the DNS section shows until the next write starts.
enum DnsMessage {
    Error(String),
    Notice(String),
}

struct Provider {
    bars: Vec<OverlayHandle<crate::Bar>>,
    panels: Vec<OverlayHandle<crate::network::panel::State>>,
    backend: Option<Box<dyn Backend>>,
    snapshot: Snapshot,
    panel: PanelData,
    /// How many displays' panels are open, so one closing does not starve the others.
    panel_opens: usize,
    tracked: Arc<RwLock<Tracked>>,
    interest: Interest,
    counters: Option<(u64, u64, Instant)>,
    scan_deadline: Option<Instant>,
    retry: Option<Instant>,
    in_flight: Option<InFlight>,
    outcome_seq: u64,
    warned: bool,
    dns_pending: bool,
    dns_message: Option<DnsMessage>,
}

impl Provider {
    fn new(
        bars: Vec<OverlayHandle<crate::Bar>>,
        panels: Vec<OverlayHandle<crate::network::panel::State>>,
        tracked: Arc<RwLock<Tracked>>,
        interest: Interest,
    ) -> Provider {
        Provider {
            bars,
            panels,
            backend: None,
            snapshot: Snapshot::default(),
            panel: PanelData::default(),
            panel_opens: 0,
            tracked,
            interest,
            counters: None,
            scan_deadline: None,
            retry: None,
            in_flight: None,
            outcome_seq: 0,
            warned: false,
            dns_pending: false,
            dns_message: None,
        }
    }

    /// Logs a backend failure once per run of failures, so a dead bus cannot flood the journal.
    fn warn(&mut self, err: backend::Error) {
        if !self.warned {
            eprintln!("omn-bar: network: {err}");
            self.warned = true;
        }
    }

    fn open(&mut self) {
        match nm::Nm::open() {
            Ok(backend) => {
                self.backend = Some(Box::new(backend));
                self.warned = false;
                self.refresh();
            }
            Err(err) => {
                self.warn(err);
                self.unavailable();
            }
        }
    }

    fn unavailable(&mut self) {
        self.backend = None;
        self.in_flight = None;
        self.counters = None;
        self.scan_deadline = None;
        self.retry = None;
        self.dns_pending = false;
        self.dns_message = None;
        let next = Snapshot {
            kind: Kind::Unavailable,
            attempt: None,
            bandwidth: Bandwidth::default(),
        };
        let repaint = self.snapshot.repaints(&next);
        self.snapshot = next;
        if repaint {
            self.publish_snapshot();
        }
        if self.panel_opens > 0 {
            self.panel = PanelData {
                unavailable: true,
                ..PanelData::default()
            };
            self.publish_panel();
        }
        if let Ok(mut guard) = self.tracked.write() {
            *guard = Tracked {
                manager: true,
                ..Tracked::default()
            };
        }
    }

    /// Re-reads the snapshot, and the panel list while the panel is open.
    fn refresh(&mut self) {
        self.refresh_with(None);
    }

    /// Refreshes and, when an attempt just finished, delivers its outcome exactly once.
    fn refresh_with(&mut self, outcome: Option<Outcome>) {
        let Some(backend) = self.backend.as_mut() else {
            self.unavailable();
            return;
        };
        let mut snapshot = match backend.snapshot() {
            Ok(snapshot) => snapshot,
            Err(err) => {
                // A connection object can vanish between NetworkManager's property update
                // and this read. That is a race, not NetworkManager going away, so keep the
                // backend and try again shortly; only the name watch may declare it gone.
                self.warn(err);
                self.retry = Some(Instant::now() + RETRY);
                return;
            }
        };
        self.warned = false;
        self.retry = None;

        let mut panel_error = None;
        let panel = if self.panel_opens > 0 {
            match backend.networks() {
                Ok(mut data) => {
                    data.scanning = self.scan_deadline.is_some();
                    data.attempt = snapshot.attempt.clone();
                    data.outcome = outcome;
                    Some(data)
                }
                Err(err) => {
                    panel_error = Some(err);
                    None
                }
            }
        } else {
            None
        };

        let mut tracked = backend.tracked();
        tracked.panel = self.panel_opens > 0;
        if let Ok(mut guard) = self.tracked.write() {
            *guard = tracked;
        }
        if let Some(err) = panel_error {
            self.warn(err);
        }

        let same_iface = iface(&self.snapshot) == iface(&snapshot);
        if same_iface {
            snapshot.bandwidth = self.snapshot.bandwidth;
        } else {
            self.counters = None;
        }
        let repaint = self.snapshot.repaints(&snapshot);
        self.snapshot = snapshot;
        if repaint {
            self.publish_snapshot();
        }
        if let Some(panel) = panel {
            let mut panel = panel;
            self.decorate_dns(&mut panel);
            self.panel = panel;
            self.publish_panel();
            // Delivered once: a later refresh or a panel opened later must not see it again.
            self.panel.outcome = None;
        }
    }

    /// Copies the provider's DNS pending flag and last message onto freshly read panel data.
    fn decorate_dns(&self, data: &mut PanelData) {
        data.dns.pending = self.dns_pending;
        match &self.dns_message {
            Some(DnsMessage::Error(text)) => {
                data.dns.error = Some(text.clone());
                data.dns.notice = None;
            }
            Some(DnsMessage::Notice(text)) => {
                data.dns.notice = Some(text.clone());
                data.dns.error = None;
            }
            None => {}
        }
    }

    /// Saves the servers, applies them to the live device and records the result for the panel.
    fn set_dns(&mut self, servers: Option<Vec<String>>) {
        self.dns_pending = true;
        self.dns_message = None;
        self.panel.dns.pending = true;
        self.panel.dns.error = None;
        self.panel.dns.notice = None;
        self.publish_panel();
        let result = match self.backend.as_mut() {
            Some(backend) => backend.set_dns(servers.as_deref()),
            None => Err(backend::Error("NetworkManager no está disponible".to_owned())),
        };
        self.dns_pending = false;
        self.panel.dns.pending = false;
        self.panel.dns.error = None;
        self.panel.dns.notice = None;
        match result {
            Ok(DnsOutcome::Applied) => {}
            Ok(DnsOutcome::SavedOnly) => {
                let text = "Guardado; se aplicará en la próxima conexión".to_owned();
                self.panel.dns.notice = Some(text.clone());
                self.dns_message = Some(DnsMessage::Notice(text));
            }
            Err(err) => {
                eprintln!("omn-bar: network: dns: {}", err.0);
                let text = "No se pudo aplicar el DNS".to_owned();
                self.panel.dns.error = Some(text.clone());
                self.dns_message = Some(DnsMessage::Error(text));
            }
        }
        self.publish_panel();
        self.refresh();
    }

    /// Paints only the bars whose last snapshot differs in something the view draws.
    fn publish_snapshot(&self) {
        for bar in &self.bars {
            let next = self.snapshot.clone();
            bar.update_if(move |state, _| {
                if state.network.snapshot.repaints(&next) {
                    state.network.snapshot = next;
                    true
                } else {
                    false
                }
            });
        }
    }

    /// Updates every bar's counters but repaints only a bar whose tooltip is open.
    fn publish_bandwidth(&self) {
        for bar in &self.bars {
            let next = self.snapshot.clone();
            bar.update_if(move |state, _| {
                state.network.snapshot = next;
                state.network.hovered
            });
        }
    }

    /// Hands the latest panel data to every display's overlay.
    fn publish_panel(&self) {
        let next = self.panel.clone();
        for panel in &self.panels {
            let next = next.clone();
            panel.update(move |state, _| state.apply(next.clone()));
        }
    }

    fn scan(&mut self) {
        self.scan_deadline = Some(Instant::now() + SCAN_FALLBACK);
        let Some(backend) = self.backend.as_mut() else {
            self.unavailable();
            return;
        };
        match backend.scan() {
            Ok(mut data) => {
                data.scanning = true;
                data.attempt = self.snapshot.attempt.clone();
                self.decorate_dns(&mut data);
                self.panel = data;
                self.publish_panel();
            }
            Err(err) => self.warn(err),
        }
    }

    fn command(&mut self, command: Command) {
        match command {
            Command::Wake => {}
            Command::Interest => {
                if self.interest.active() {
                    self.sample();
                } else {
                    // Nothing is looking: the next hover starts a fresh interval rather than
                    // dividing the bytes moved during the idle gap by no time at all.
                    self.counters = None;
                }
            }
            Command::Refresh => self.refresh(),
            Command::PanelOpened => {
                self.panel_opens = self.panel_opens.saturating_add(1);
                self.refresh();
                self.panel.scanning = true;
                self.publish_panel();
                self.scan();
            }
            Command::PanelClosed => {
                self.panel_opens = self.panel_opens.saturating_sub(1);
                if let Some(backend) = self.backend.as_ref() {
                    let mut tracked = backend.tracked();
                    tracked.panel = self.panel_opens > 0;
                    if let Ok(mut guard) = self.tracked.write() {
                        *guard = tracked;
                    }
                }
            }
            Command::Scan => self.scan(),
            Command::SetWireless(on) => {
                if let Some(backend) = self.backend.as_mut() {
                    if let Err(err) = backend.set_wireless(on) {
                        self.warn(err);
                    }
                }
                self.refresh();
            }
            Command::SetDns { servers } => self.set_dns(servers),
            Command::Disconnect { active, device } => {
                if let Some(backend) = self.backend.as_mut() {
                    if let Err(err) = backend.disconnect(&active, &device) {
                        self.warn(err);
                    }
                }
                self.refresh();
            }
            Command::Connect { target, secret } => self.connect(target, secret),
            Command::ConnectSaved(target) => self.connect_saved(target),
            Command::Forget { profile } => {
                if let Some(backend) = self.backend.as_mut() {
                    if let Err(err) = backend.forget(&profile) {
                        self.warn(err);
                    }
                }
                self.refresh();
            }
        }
    }

    fn connect(&mut self, target: Network, secret: Option<String>) {
        let typed = secret.is_some();
        let Some(backend) = self.backend.as_mut() else {
            return;
        };
        let result = backend.connect(&target, secret.as_deref());
        // The secret has done its work; nothing below keeps it.
        drop(secret);
        self.started(result, &target.ssid, typed);
    }

    fn connect_saved(&mut self, target: Known) {
        let Some(backend) = self.backend.as_mut() else {
            return;
        };
        let result = backend.connect_saved(&target);
        self.started(result, &target.ssid, false);
    }

    /// Follows an attempt that just started, or reports that it never reached the bus.
    fn started(&mut self, result: Result<Attempt, backend::Error>, ssid: &str, typed: bool) {
        match result {
            Ok(attempt) => {
                self.in_flight = Some(InFlight {
                    attempt: attempt.clone(),
                    typed,
                    deadline: Instant::now() + CONNECT_FALLBACK,
                });
                self.snapshot.attempt = Some(attempt.clone());
                self.publish_snapshot();
                self.panel.attempt = Some(attempt.clone());
                // Follow the activation itself, not just whatever is primary right now.
                if let Ok(mut guard) = self.tracked.write() {
                    guard.active = Some(attempt.active.clone());
                }
                self.publish_panel();
            }
            Err(err) => {
                self.warn(err);
                self.fail_before_connect(ssid, typed);
            }
        }
    }

    /// Publishes a failure for an attempt that never reached the bus.
    fn fail_before_connect(&mut self, ssid: &str, typed: bool) {
        let seq = self.outcome_seq + 1;
        let Some(outcome) = outcome_for(
            seq,
            ssid.to_owned(),
            Progress::Failed { no_secrets: false },
            typed,
        ) else {
            return;
        };
        self.outcome_seq = seq;
        self.snapshot.attempt = None;
        self.panel.attempt = None;
        self.refresh_with(Some(outcome));
    }

    /// Consumes one attempt's result and publishes it with the refreshed data.
    fn complete(&mut self, attempt: &Attempt, progress: Progress, typed: bool) {
        // A failed attempt that added a profile leaves it behind, including a rejected key.
        // Delete it so it cannot shadow a retry; the profile only persists once it activates.
        if matches!(progress, Progress::Failed { .. })
            && let Some(created) = attempt.created.as_ref()
            && let Some(backend) = self.backend.as_mut()
        {
            let _ = backend.forget(created);
        }
        let seq = self.outcome_seq + 1;
        let Some(outcome) = outcome(seq, attempt, progress, typed) else {
            return;
        };
        self.outcome_seq = seq;
        self.in_flight = None;
        self.snapshot.attempt = None;
        self.panel.attempt = None;
        self.refresh_with(Some(outcome));
    }

    /// Follows the active connection's own state, which the bus reports as `State` changes.
    fn progress(&mut self) {
        let Some((active, typed, attempt)) = self.in_flight.as_ref().map(|flight| {
            (
                flight.attempt.active.clone(),
                flight.typed,
                flight.attempt.clone(),
            )
        }) else {
            return;
        };
        let result = match self.backend.as_mut() {
            Some(backend) => backend.progress(&active),
            None => return,
        };
        match result {
            Ok(Progress::Connecting) => {
                // Keep the row's spinner visible while the activation climbs.
                self.publish_snapshot();
                self.panel.attempt = self.snapshot.attempt.clone();
                self.publish_panel();
            }
            Ok(progress) => self.complete(&attempt, progress, typed),
            Err(err) => {
                self.warn(err);
                self.complete(&attempt, Progress::Failed { no_secrets: false }, typed);
            }
        }
    }

    fn event(&mut self, event: Event) {
        match event {
            Event::Changed { path, changed } => {
                if changed.iter().any(|key| key == "LastScan") {
                    self.scan_deadline = None;
                    self.panel.scanning = false;
                }
                if self
                    .in_flight
                    .as_ref()
                    .is_some_and(|flight| flight.attempt.active == path)
                {
                    self.progress();
                } else {
                    self.refresh();
                }
            }
            Event::AccessPointAdded(_) | Event::AccessPointRemoved(_) => {
                if self.panel_opens > 0 {
                    self.refresh();
                }
            }
            Event::NamePresent(true) => self.open(),
            Event::NamePresent(false) => self.unavailable(),
        }
    }

    /// How long the loop may block before the next bandwidth sample or scan fallback.
    fn timeout(&self) -> Option<Duration> {
        if !self.interest.active()
            && self.scan_deadline.is_none()
            && self.in_flight.is_none()
            && self.retry.is_none()
        {
            return None;
        }
        let now = Instant::now();
        let mut timeout = SAMPLE;
        if let Some(deadline) = self.scan_deadline {
            timeout = timeout.min(deadline.saturating_duration_since(now));
        }
        if let Some(deadline) = self.retry {
            timeout = timeout.min(deadline.saturating_duration_since(now));
        }
        if let Some(flight) = &self.in_flight {
            timeout = timeout
                .min(Duration::from_secs(1))
                .min(flight.deadline.saturating_duration_since(now));
        }
        Some(timeout)
    }

    fn tick(&mut self) {
        let now = Instant::now();
        if self.retry.is_some_and(|deadline| now >= deadline) {
            self.retry = None;
            self.refresh();
        }
        if self.scan_deadline.is_some_and(|deadline| now >= deadline) {
            self.scan_deadline = None;
            if self.panel_opens > 0 {
                self.panel.scanning = false;
                self.publish_panel();
            }
        }
        if let Some((deadline, attempt, typed)) = self
            .in_flight
            .as_ref()
            .map(|flight| (flight.deadline, flight.attempt.clone(), flight.typed))
        {
            if now >= deadline {
                eprintln!(
                    "omn-bar: network: the connection to {} timed out",
                    attempt.ssid.as_deref().unwrap_or("the network")
                );
                self.complete(&attempt, Progress::Failed { no_secrets: false }, typed);
            } else {
                self.progress();
            }
        }
        if self.interest.active() {
            self.sample();
        }
    }

    /// Reads the active interface's counters and publishes a rate when one is known.
    fn sample(&mut self) {
        let Some(name) = iface(&self.snapshot).map(str::to_owned) else {
            self.counters = None;
            if self.snapshot.bandwidth.known {
                self.snapshot.bandwidth = Bandwidth::default();
                self.publish_bandwidth();
            }
            return;
        };
        let now = Instant::now();
        let Some(counters) = read_counters(FsPath::new(SYSFS), &name) else {
            self.counters = None;
            if self.snapshot.bandwidth.known {
                self.snapshot.bandwidth = Bandwidth::default();
                self.publish_bandwidth();
            }
            return;
        };
        let bandwidth = match self.counters {
            Some(previous) => rate(previous, counters, now),
            None => Bandwidth::default(),
        };
        self.counters = Some((counters.0, counters.1, now));
        if self.snapshot.bandwidth != bandwidth {
            self.snapshot.bandwidth = bandwidth;
            self.publish_bandwidth();
        }
    }
}

/// Starts the NetworkManager provider and both signal subscriptions, once per process.
pub fn spawn(
    bars: Vec<OverlayHandle<crate::Bar>>,
    panels: Vec<OverlayHandle<crate::network::panel::State>>,
    commands: Commands,
    rx: Receiver<Message>,
    interest: Interest,
) {
    let tracked = Arc::new(RwLock::new(Tracked {
        manager: true,
        ..Tracked::default()
    }));
    watch_signals(commands.clone(), tracked.clone());
    watch_name(commands.clone());

    std::thread::spawn(move || {
        let mut provider = Provider::new(bars, panels, tracked, interest);
        provider.open();
        loop {
            let message = match provider.timeout() {
                Some(timeout) => match rx.recv_timeout(timeout) {
                    Ok(message) => Some(message),
                    Err(RecvTimeoutError::Timeout) => {
                        provider.tick();
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                },
                None => match rx.recv() {
                    Ok(message) => Some(message),
                    Err(_) => break,
                },
            };
            match message {
                Some(Message::Command(command)) => provider.command(command),
                Some(Message::Event(event)) => provider.event(event),
                None => break,
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::Attempt;
    use std::time::{Duration, Instant};

    fn path(text: &str) -> Path {
        Path::try_from(text).expect("a valid path")
    }

    #[test]
    fn tracked_filters_manager_device_ap_and_settings_paths() {
        let tracked = Tracked {
            manager: true,
            device: Some(path("/org/freedesktop/NetworkManager/Devices/2")),
            access_point: Some(path("/org/freedesktop/NetworkManager/AccessPoint/10")),
            active: Some(path("/org/freedesktop/NetworkManager/ActiveConnection/2")),
            settings: vec![path("/org/freedesktop/NetworkManager/Settings/1")],
            panel: false,
        };
        assert!(tracked_wants(
            &tracked,
            &ObjectPath::from_static_str(backend::NM_PATH).unwrap(),
            "PropertiesChanged",
            false
        ));
        assert!(tracked_wants(
            &tracked,
            &ObjectPath::from_static_str("/org/freedesktop/NetworkManager/Devices/2").unwrap(),
            "PropertiesChanged",
            false
        ));
        assert!(tracked_wants(
            &tracked,
            &ObjectPath::from_static_str("/org/freedesktop/NetworkManager/AccessPoint/10").unwrap(),
            "PropertiesChanged",
            false
        ));
        assert!(tracked_wants(
            &tracked,
            &ObjectPath::from_static_str("/org/freedesktop/NetworkManager/Settings/1").unwrap(),
            "PropertiesChanged",
            false
        ));
        assert!(!tracked_wants(
            &tracked,
            &ObjectPath::from_static_str("/org/freedesktop/NetworkManager/Settings/2").unwrap(),
            "PropertiesChanged",
            false
        ));
        assert!(!tracked_wants(
            &tracked,
            &ObjectPath::from_static_str("/org/freedesktop/NetworkManager/Devices/2").unwrap(),
            "AccessPointAdded",
            false
        ));
        assert!(tracked_wants(
            &tracked,
            &ObjectPath::from_static_str("/org/freedesktop/NetworkManager/Devices/2").unwrap(),
            "AccessPointAdded",
            true
        ));
    }

    fn attempt() -> Attempt {
        Attempt {
            active: path("/org/freedesktop/NetworkManager/ActiveConnection/1"),
            ssid: Some("Home".to_owned()),
            mhz: Some(5180),
            bars: Some(3),
            secured: true,
            created: None,
        }
    }

    #[test]
    fn a_typed_failure_builds_a_typed_outcome() {
        let result = outcome(
            1,
            &attempt(),
            Progress::Failed { no_secrets: false },
            true,
        )
        .expect("a finished attempt has an outcome");
        assert_eq!(result.ssid, "Home");
        assert!(!result.ok);
        assert!(result.typed);
        assert!(!result.no_secrets);
    }

    #[test]
    fn an_untyped_no_secrets_failure_asks_for_the_password() {
        let result = outcome(
            2,
            &attempt(),
            Progress::Failed { no_secrets: true },
            false,
        )
        .expect("a finished attempt has an outcome");
        assert!(!result.ok);
        assert!(result.no_secrets);
        assert!(!result.typed);
    }

    #[test]
    fn a_connecting_attempt_has_no_outcome_yet() {
        assert!(outcome(1, &attempt(), Progress::Connecting, false).is_none());
    }

    #[test]
    fn changed_keys_reads_both_halves_of_properties_changed() {
        let mut changed = HashMap::new();
        changed.insert("LastScan".to_owned(), OwnedValue::from(1u64));
        let keys = changed_keys(changed, vec!["Ip4Address".to_owned()]);
        assert!(keys.iter().any(|key| key == "LastScan"));
        assert!(keys.iter().any(|key| key == "Ip4Address"));
    }

    #[test]
    fn a_rate_uses_the_real_elapsed_time() {
        let start = Instant::now();
        let bandwidth = rate(
            (0, 1_000_000, start),
            (1_500_000, 1_001_000),
            start + Duration::from_secs(2),
        );
        assert!(bandwidth.known);
        assert!((bandwidth.rx - 750_000.0).abs() < 1e-6);
        assert!((bandwidth.tx - 500.0).abs() < 1e-6);
    }

    #[test]
    fn a_rate_after_a_long_gap_starts_over() {
        let start = Instant::now();
        let bandwidth = rate(
            (0, 0, start),
            (30_000_000, 30_000),
            start + Duration::from_secs(60),
        );
        assert!(!bandwidth.known, "an idle gap must not become a rate");
    }

    #[test]
    fn counters_read_the_sysfs_interface() {
        let root = std::env::temp_dir().join(format!("omn-bar-network-{}", std::process::id()));
        let stats = root.join("wlo1").join("statistics");
        std::fs::create_dir_all(&stats).unwrap();
        std::fs::write(stats.join("rx_bytes"), "1200\n").unwrap();
        std::fs::write(stats.join("tx_bytes"), "34\n").unwrap();
        assert_eq!(read_counters(&root, "wlo1"), Some((1200, 34)));
        assert_eq!(read_counters(&root, "missing"), None);
        drop(std::fs::remove_dir_all(root));
    }

    struct Flaky {
        failures: usize,
        snapshot: Snapshot,
    }

    impl Backend for Flaky {
        fn snapshot(&mut self) -> Result<Snapshot, backend::Error> {
            if self.failures > 0 {
                self.failures -= 1;
                return Err(backend::Error(
                    "org.freedesktop.DBus.Error.UnknownMethod: Object does not exist".to_owned(),
                ));
            }
            Ok(self.snapshot.clone())
        }

        fn networks(&mut self) -> Result<PanelData, backend::Error> {
            Ok(PanelData::default())
        }

        fn scan(&mut self) -> Result<PanelData, backend::Error> {
            Ok(PanelData::default())
        }

        fn connect(&mut self, _: &Network, _: Option<&str>) -> Result<Attempt, backend::Error> {
            Err(backend::Error("unused".to_owned()))
        }

        fn connect_saved(&mut self, _: &Known) -> Result<Attempt, backend::Error> {
            Err(backend::Error("unused".to_owned()))
        }

        fn forget(&mut self, _: &ObjectPath<'_>) -> Result<(), backend::Error> {
            Ok(())
        }

        fn progress(&mut self, _: &ObjectPath<'_>) -> Result<Progress, backend::Error> {
            Ok(Progress::Connecting)
        }

        fn disconnect(
            &mut self,
            _: &ObjectPath<'_>,
            _: &ObjectPath<'_>,
        ) -> Result<(), backend::Error> {
            Ok(())
        }

        fn set_wireless(&mut self, _: bool) -> Result<(), backend::Error> {
            Ok(())
        }

        fn set_dns(&mut self, _: Option<&[String]>) -> Result<DnsOutcome, backend::Error> {
            Ok(DnsOutcome::Applied)
        }

        fn tracked(&self) -> Tracked {
            Tracked::default()
        }
    }

    #[test]
    fn a_transient_read_error_keeps_the_provider_alive() {
        let mut provider = Provider::new(
            Vec::new(),
            Vec::new(),
            Arc::new(RwLock::new(Tracked::default())),
            Interest::default(),
        );
        provider.backend = Some(Box::new(Flaky {
            failures: 1,
            snapshot: Snapshot {
                kind: Kind::Disconnected { wireless: false },
                attempt: None,
                bandwidth: Bandwidth::default(),
            },
        }));

        provider.refresh();
        assert!(
            provider.backend.is_some(),
            "a raced read must not drop the backend"
        );
        assert!(provider.retry.is_some(), "the provider should retry the read");

        // The retry deadline fires without waiting on the wall clock.
        provider.retry = Some(Instant::now());
        provider.tick();
        assert!(provider.backend.is_some());
        assert_eq!(
            provider.snapshot.kind,
            Kind::Disconnected { wireless: false }
        );
        assert!(provider.retry.is_none());
    }

    #[test]
    fn interest_counts_balance() {
        let interest = Interest::default();
        assert!(!interest.active());
        interest.enter();
        interest.enter();
        assert!(interest.active());
        interest.leave();
        assert!(interest.active());
        interest.leave();
        assert!(!interest.active());
    }

    /// A backend that records the calls the provider makes, so command paths can be asserted.
    struct Stub {
        log: Arc<RwLock<Vec<&'static str>>>,
        fail_forget: bool,
        fail_connect_saved: bool,
        fail_dns: bool,
        saved_only: bool,
    }

    impl Stub {
        fn note(&self, call: &'static str) {
            self.log.write().unwrap().push(call);
        }
    }

    impl Backend for Stub {
        fn snapshot(&mut self) -> Result<Snapshot, backend::Error> {
            self.note("snapshot");
            Ok(Snapshot {
                kind: Kind::Disconnected { wireless: true },
                attempt: None,
                bandwidth: Bandwidth::default(),
            })
        }

        fn networks(&mut self) -> Result<PanelData, backend::Error> {
            self.note("networks");
            Ok(PanelData::default())
        }

        fn scan(&mut self) -> Result<PanelData, backend::Error> {
            self.note("scan");
            Ok(PanelData::default())
        }

        fn connect(&mut self, _: &Network, _: Option<&str>) -> Result<Attempt, backend::Error> {
            Err(backend::Error("unused".to_owned()))
        }

        fn connect_saved(&mut self, _: &Known) -> Result<Attempt, backend::Error> {
            self.note("connect_saved");
            if self.fail_connect_saved {
                return Err(backend::Error("the activation never started".to_owned()));
            }
            Ok(attempt())
        }

        fn forget(&mut self, _: &ObjectPath<'_>) -> Result<(), backend::Error> {
            self.note("forget");
            if self.fail_forget {
                return Err(backend::Error("the profile is gone".to_owned()));
            }
            Ok(())
        }

        fn progress(&mut self, _: &ObjectPath<'_>) -> Result<Progress, backend::Error> {
            Ok(Progress::Connecting)
        }

        fn disconnect(
            &mut self,
            _: &ObjectPath<'_>,
            _: &ObjectPath<'_>,
        ) -> Result<(), backend::Error> {
            Ok(())
        }

        fn set_wireless(&mut self, _: bool) -> Result<(), backend::Error> {
            Ok(())
        }

        fn set_dns(&mut self, _: Option<&[String]>) -> Result<DnsOutcome, backend::Error> {
            self.note("set_dns");
            if self.fail_dns {
                return Err(backend::Error("the profile refused the write".to_owned()));
            }
            Ok(if self.saved_only {
                DnsOutcome::SavedOnly
            } else {
                DnsOutcome::Applied
            })
        }

        fn tracked(&self) -> Tracked {
            Tracked::default()
        }
    }

    fn stub(log: &Arc<RwLock<Vec<&'static str>>>) -> Stub {
        Stub {
            log: log.clone(),
            fail_forget: false,
            fail_connect_saved: false,
            fail_dns: false,
            saved_only: false,
        }
    }

    fn provider_with(backend: Stub) -> Provider {
        let mut provider = Provider::new(
            Vec::new(),
            Vec::new(),
            Arc::new(RwLock::new(Tracked::default())),
            Interest::default(),
        );
        provider.backend = Some(Box::new(backend));
        provider
    }

    #[test]
    fn a_failed_forget_keeps_the_provider_alive_and_refreshes() {
        let log = Arc::new(RwLock::new(Vec::new()));
        let mut provider = provider_with(Stub {
            fail_forget: true,
            ..stub(&log)
        });

        provider.command(Command::Forget {
            profile: path("/org/freedesktop/NetworkManager/Settings/1"),
        });

        assert_eq!(
            *log.read().unwrap(),
            ["forget", "snapshot"],
            "the failed delete is still followed by a refresh"
        );
        assert!(
            provider.backend.is_some(),
            "a failed delete must not drop the backend"
        );
    }

    #[test]
    fn a_saved_connect_that_never_starts_reports_an_outcome() {
        let log = Arc::new(RwLock::new(Vec::new()));
        let mut provider = provider_with(Stub {
            fail_connect_saved: true,
            ..stub(&log)
        });
        provider.panel_opens = 1;

        provider.command(Command::ConnectSaved(Known {
            ssid: "Casa".to_owned(),
            profile: path("/org/freedesktop/NetworkManager/Settings/2"),
            secured: true,
        }));

        assert_eq!(
            *log.read().unwrap(),
            ["connect_saved", "snapshot", "networks"],
            "a failure that never reached the bus still refreshes the panel"
        );
        assert!(provider.in_flight.is_none());
        assert!(provider.snapshot.attempt.is_none());
        assert_eq!(
            provider.outcome_seq, 1,
            "the failure must produce an outcome for the panel"
        );
    }

    #[test]
    fn a_dns_write_is_followed_by_a_refresh() {
        let log = Arc::new(RwLock::new(Vec::new()));
        let mut provider = provider_with(stub(&log));

        provider.command(Command::SetDns {
            servers: Some(vec!["1.1.1.1".to_owned()]),
        });

        assert_eq!(*log.read().unwrap(), ["set_dns", "snapshot"]);
        assert!(!provider.panel.dns.pending, "the write is finished");
        assert!(provider.panel.dns.error.is_none());
        assert!(provider.panel.dns.notice.is_none());
    }

    #[test]
    fn a_refused_dns_write_lands_in_the_panel_error() {
        let log = Arc::new(RwLock::new(Vec::new()));
        let mut provider = provider_with(Stub {
            fail_dns: true,
            ..stub(&log)
        });

        provider.command(Command::SetDns { servers: None });

        assert!(!provider.panel.dns.pending);
        assert_eq!(
            provider.panel.dns.error.as_deref(),
            Some("No se pudo aplicar el DNS"),
            "the section gets a short message, not the D-Bus text"
        );
        assert!(provider.panel.dns.notice.is_none());
    }

    #[test]
    fn a_saved_but_unapplied_dns_write_shows_a_notice() {
        let log = Arc::new(RwLock::new(Vec::new()));
        let mut provider = provider_with(Stub {
            saved_only: true,
            ..stub(&log)
        });

        provider.command(Command::SetDns {
            servers: Some(vec!["9.9.9.9".to_owned()]),
        });

        assert!(provider.panel.dns.error.is_none());
        assert!(
            provider.panel.dns.notice.is_some(),
            "a refused Reapply keeps the saved profile and says so"
        );
    }
}
