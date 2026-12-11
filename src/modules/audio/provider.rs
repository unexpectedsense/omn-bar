//! The provider thread: one owner of the audio backend, the debounced refresh and the throttled
//! volume stream.
//!
//! Every UI action arrives as a [`Command`] on one channel; `pactl subscribe` turns into
//! [`Message::Changed`] lines on the same channel, so the frame loop never runs a command and the
//! card is always showing what the server said last. The subscription reconnects with a fixed
//! backoff and is killed when the bar quits.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command as Process, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rune::OverlayHandle;

use crate::modules::audio::backend::{
    activate_profile, wheel_target, ActivationError, Backend, Error as BackendError, Pipewire,
};
use crate::modules::audio::{backoff, parse_subscription, Snapshot};
use crate::i18n::Msg;
use crate::{modules::audio::panel, Bar};
/// One user action, sent from the frame thread to the provider.
#[derive(Clone, Debug)]
pub enum Command {
    PanelOpened,
    PanelClosed,
    DragStarted,
    DragMoved(f32),
    DragReleased(f32),
    ToggleMute,
    InputDragStarted,
    InputDragMoved(f32),
    InputDragReleased(f32),
    ToggleInputMute,
    WheelUp,
    WheelDown,
    SetDefaultSink(String),
    SetDefaultSource(String),
    ActivateProfile {
        card: String,
        profile: String,
        inferred_sink: String,
    },
    Refresh,
}

/// What the provider's channel carries: an action, a subscription event, or the quit request.
pub enum Message {
    Command(Command),
    Changed,
    Stop,
}

/// The provider's inbox, cloned into every bar and every sound card.
#[derive(Clone)]
pub struct Commands(Sender<Message>);

impl Commands {
    pub fn command(&self, command: Command) {
        drop(self.0.send(Message::Command(command)));
    }

    /// An inbox with no provider behind it, for previews and headless scenes.
    pub fn detached() -> Commands {
        let (commands, rx) = mpsc::channel();
        thread::spawn(move || {
            for _message in rx {}
        });
        Commands(commands)
    }
}

pub fn channel() -> (Commands, Receiver<Message>) {
    let (commands, rx) = mpsc::channel();
    (Commands(commands), rx)
}

/// The provider's thread, so the bar can stop the subscription before the process exits.
pub struct Handle {
    commands: Sender<Message>,
    thread: Option<JoinHandle<()>>,
}

impl Handle {
    pub fn stop(mut self) {
        drop(self.commands.send(Message::Stop));
        if let Some(thread) = self.thread.take() {
            drop(thread.join());
        }
    }
}

/// Spawns the one provider for the whole process.
pub fn spawn(
    bars: Vec<OverlayHandle<Bar>>,
    panels: Vec<OverlayHandle<panel::State>>,
    commands: Commands,
    rx: Receiver<Message>,
) -> Handle {
    let backend = Pipewire::open();
    let subscriber = Subscriber::spawn(commands.0.clone(), backend.pactl_path());
    let mut provider = Provider {
        bars,
        panels,
        ..Provider::new(backend)
    };
    provider.refresh();
    let thread = thread::spawn(move || {
        let _subscriber = subscriber;
        loop {
            let wait = provider.timeout().unwrap_or(Duration::from_secs(3600));
            match rx.recv_timeout(wait) {
                Ok(Message::Command(command)) => provider.command(command),
                Ok(Message::Changed) => provider.changed(),
                Ok(Message::Stop) => break,
                Err(RecvTimeoutError::Timeout) => provider.tick(),
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    });
    Handle {
        commands: commands.0,
        thread: Some(thread),
    }
}

/// The state the provider owns and publishes.
struct Provider<B: Backend> {
    bars: Vec<OverlayHandle<Bar>>,
    panels: Vec<OverlayHandle<panel::State>>,
    backend: B,
    snapshot: Snapshot,
    dragging: bool,
    input_dragging: bool,
    throttle: Throttle,
    input_throttle: Throttle,
    debounce: Debounce,
    panels_open: usize,
    #[cfg(test)]
    snapshots: Vec<Snapshot>,
}

impl<B: Backend> Provider<B> {
    fn new(backend: B) -> Provider<B> {
        Provider {
            bars: Vec::new(),
            panels: Vec::new(),
            backend,
            snapshot: Snapshot::empty(),
            dragging: false,
            input_dragging: false,
            throttle: Throttle::default(),
            input_throttle: Throttle::default(),
            debounce: Debounce::default(),
            panels_open: 0,
            #[cfg(test)]
            snapshots: Vec::new(),
        }
    }

    fn command(&mut self, command: Command) {
        match command {
            Command::PanelOpened => {
                self.panels_open += 1;
                self.snapshot.error = None;
                self.refresh();
            }
            Command::PanelClosed => {
                self.panels_open = self.panels_open.saturating_sub(1);
            }
            Command::DragStarted => {
                self.dragging = true;
                self.throttle.reset();
                self.snapshot.error = None;
            }
            Command::DragMoved(value) => {
                if !self.dragging {
                    self.command(Command::DragStarted);
                }
                if let Some(value) = self.throttle.offer(value, rune::time::now()) {
                    self.set_volume(value);
                }
            }
            Command::DragReleased(value) => {
                self.dragging = false;
                self.snapshot.error = None;
                if let Some(value) = self.throttle.flush(value) {
                    self.set_volume(value);
                }
                self.refresh();
            }
            Command::ToggleMute => {
                self.snapshot.error = None;
                match self.backend.set_mute(None) {
                    Ok(()) => self.refresh(),
                    Err(error) => self.fail(Msg::AudioMute, "Couldn't mute the audio", &error),
                }
            }
            Command::InputDragStarted => {
                self.input_dragging = true;
                self.input_throttle.reset();
                self.snapshot.error = None;
            }
            Command::InputDragMoved(value) => {
                if !self.input_dragging {
                    self.command(Command::InputDragStarted);
                }
                if let Some(value) = self.input_throttle.offer(value, rune::time::now()) {
                    self.set_input_volume(value);
                }
            }
            Command::InputDragReleased(value) => {
                self.input_dragging = false;
                self.snapshot.error = None;
                if let Some(value) = self.input_throttle.flush(value) {
                    self.set_input_volume(value);
                }
                self.refresh();
            }
            Command::ToggleInputMute => {
                self.snapshot.error = None;
                match self.backend.set_input_mute(None) {
                    Ok(()) => self.refresh(),
                    Err(error) => self.fail(Msg::AudioMuteInput, "Couldn't mute the input", &error),
                }
            }
            Command::WheelUp => self.wheel(5.0),
            Command::WheelDown => self.wheel(-5.0),
            Command::SetDefaultSink(name) => {
                self.snapshot.error = None;
                match self.backend.set_default_sink(&name) {
                    Ok(()) => self.refresh(),
                    Err(error) => self.fail(Msg::AudioChangeOutput, "Couldn't change the output", &error),
                }
            }
            Command::SetDefaultSource(name) => {
                self.snapshot.error = None;
                match self.backend.set_default_source(&name) {
                    Ok(()) => self.refresh(),
                    Err(error) => self.fail(Msg::AudioChangeInput, "Couldn't change the input", &error),
                }
            }
            Command::ActivateProfile {
                card,
                profile,
                inferred_sink,
            } => self.activate_profile(&card, &profile, &inferred_sink),
            Command::Refresh => {
                self.snapshot.error = None;
                self.refresh();
            }
        }
    }

    /// Serialized on the provider thread: the panel sees `busy` before the first command runs and
    /// the real state again once the profile, the new default and the refresh are done.
    fn activate_profile(&mut self, card: &str, profile: &str, inferred_sink: &str) {
        self.snapshot.error = None;
        self.snapshot.busy = true;
        self.publish();
        match activate_profile(&mut self.backend, card, profile, inferred_sink) {
            Ok(_) => {}
            Err(error @ (ActivationError::NotFound | ActivationError::Ambiguous)) => {
                eprintln!("omn-bar: could not identify the new output for {profile}: {error}");
                self.snapshot.error = Some(Msg::AudioIdentifyOutput);
            }
            Err(ActivationError::Command(error)) => {
                eprintln!("omn-bar: could not change the profile {profile}: {error}");
                self.snapshot.error = Some(Msg::AudioChangeProfile);
            }
        }
        self.snapshot.busy = false;
        self.refresh();
    }

    fn set_volume(&mut self, value: f32) {
        if let Err(error) = self.backend.set_volume(value) {
            self.fail(Msg::AudioChangeVolume, "Couldn't change the volume", &error);
        }
    }

    fn set_input_volume(&mut self, value: f32) {
        if let Err(error) = self.backend.set_input_volume(value) {
            self.fail(Msg::AudioChangeInputVolume, "Couldn't change the input volume", &error);
        }
    }

    fn wheel(&mut self, delta: f32) {
        self.snapshot.error = None;
        let target = wheel_target(self.snapshot.level.volume, delta);
        if let Err(error) = self.backend.set_volume(target) {
            self.fail(Msg::AudioChangeVolume, "Couldn't change the volume", &error);
            return;
        }
        if self.snapshot.level.muted
            && let Err(error) = self.backend.set_mute(Some(false))
        {
            self.fail(Msg::AudioEnable, "Couldn't enable the audio", &error);
            return;
        }
        self.refresh();
    }

    fn changed(&mut self) {
        if self.dragging || self.input_dragging {
            return;
        }
        self.debounce.bump(rune::time::now());
    }

    fn tick(&mut self) {
        let now = rune::time::now();
        if self.debounce.take(now) {
            self.refresh();
        }
        if let Some(value) = self.throttle.take_pending(now) {
            self.set_volume(value);
        }
        if let Some(value) = self.input_throttle.take_pending(now) {
            self.set_input_volume(value);
        }
    }

    fn timeout(&self) -> Option<Duration> {
        let now = rune::time::now();
        [
            self.debounce.due(),
            self.throttle.due(),
            self.input_throttle.due(),
        ]
        .into_iter()
        .flatten()
        .map(|at| at.saturating_duration_since(now))
        .min()
    }

    fn refresh(&mut self) {
        match self.backend.read() {
            Ok(status) => {
                let available = self.backend.available();
                self.snapshot.level.volume = status.volume;
                self.snapshot.level.muted = status.muted;
                self.snapshot.level.available = available;
                self.snapshot.available = available;
                self.snapshot.sinks = status.sinks;
                self.snapshot.default_sink = status.default_sink;
                self.snapshot.cards = status.cards;
                self.snapshot.sources = status.sources;
                self.snapshot.default_source = status.default_source;
                self.snapshot.input = status.input;
            }
            Err(error) => {
                eprintln!("omn-bar: could not read the audio: {error}");
                self.snapshot.available = false;
                self.snapshot.level.available = false;
                self.snapshot.sinks.clear();
                self.snapshot.default_sink.clear();
                self.snapshot.cards.clear();
                self.snapshot.sources.clear();
                self.snapshot.default_source.clear();
                self.snapshot.input = None;
                self.snapshot.error = Some(Msg::AudioRead);
            }
        }
        self.publish();
    }

    fn fail(&mut self, message: Msg, log: &'static str, error: &BackendError) {
        eprintln!("omn-bar: {log}: {error}");
        self.snapshot.error = Some(message);
        self.refresh();
    }

    fn publish(&mut self) {
        #[cfg(test)]
        self.snapshots.push(self.snapshot.clone());
        let level = self.snapshot.level;
        for bar in &self.bars {
            bar.update_if(move |state: &mut Bar, _| {
                if state.audio == level {
                    false
                } else {
                    state.audio = level;
                    true
                }
            });
        }
        for panel in &self.panels {
            let snapshot = self.snapshot.clone();
            panel.update(move |state: &mut panel::State, _| state.apply(snapshot));
        }
    }
}

/// The 50 ms gate on `set-volume`: a drag sends its first value at once, at most one command per
/// interval after that, and the release always sends the final value.
pub struct Throttle {
    interval: Duration,
    last: Option<Instant>,
    pending: Option<f32>,
}

impl Default for Throttle {
    fn default() -> Throttle {
        Throttle {
            interval: Duration::from_millis(50),
            last: None,
            pending: None,
        }
    }
}

impl Throttle {
    pub fn reset(&mut self) {
        self.last = None;
        self.pending = None;
    }

    pub fn offer(&mut self, value: f32, now: Instant) -> Option<f32> {
        match self.last {
            Some(last) if now.saturating_duration_since(last) < self.interval => {
                self.pending = Some(value);
                None
            }
            _ => {
                self.last = Some(now);
                self.pending = None;
                Some(value)
            }
        }
    }

    /// The release: always the final value, whatever the gate last sent.
    pub fn flush(&mut self, value: f32) -> Option<f32> {
        self.last = Some(rune::time::now());
        self.pending = None;
        Some(value)
    }

    pub fn take_pending(&mut self, now: Instant) -> Option<f32> {
        let pending = self.pending?;
        let due = self
            .last
            .is_none_or(|last| now.saturating_duration_since(last) >= self.interval);
        if !due {
            return None;
        }
        self.pending = None;
        self.last = Some(now);
        Some(pending)
    }

    pub fn due(&self) -> Option<Instant> {
        self.pending?;
        self.last.map(|last| last + self.interval)
    }
}

/// The 100 ms window that coalesces a burst of `pactl subscribe` lines into one read.
pub struct Debounce {
    window: Duration,
    at: Option<Instant>,
}

impl Default for Debounce {
    fn default() -> Debounce {
        Debounce {
            window: Duration::from_millis(100),
            at: None,
        }
    }
}

impl Debounce {
    pub fn bump(&mut self, now: Instant) {
        self.at = Some(now + self.window);
    }

    pub fn due(&self) -> Option<Instant> {
        self.at
    }

    pub fn take(&mut self, now: Instant) -> bool {
        if self.at.is_some_and(|at| now >= at) {
            self.at = None;
            true
        } else {
            false
        }
    }
}

/// The one `pactl subscribe` child, restarted with a fixed backoff and killed on quit.
struct Subscriber {
    stop: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
    thread: Option<JoinHandle<()>>,
}

impl Subscriber {
    fn spawn(commands: Sender<Message>, pactl: Option<PathBuf>) -> Subscriber {
        let stop = Arc::new(AtomicBool::new(false));
        let child = Arc::new(Mutex::new(None));
        let thread = {
            let stop = Arc::clone(&stop);
            let slot = Arc::clone(&child);
            thread::spawn(move || run_subscription(&commands, pactl.as_deref(), &stop, &slot))
        };
        Subscriber {
            stop,
            child,
            thread: Some(thread),
        }
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Ok(mut slot) = self.child.lock()
            && let Some(mut child) = slot.take()
        {
            drop(child.kill());
            drop(child.wait());
        }
        if let Some(thread) = self.thread.take() {
            drop(thread.join());
        }
    }
}

impl Drop for Subscriber {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run_subscription(
    tx: &Sender<Message>,
    pactl: Option<&Path>,
    stop: &AtomicBool,
    slot: &Mutex<Option<Child>>,
) {
    let Some(pactl) = pactl else { return };
    let mut attempt = 0u32;
    loop {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        let mut child = match Process::new(pactl)
            .arg("subscribe")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => child,
            Err(error) => {
                eprintln!("omn-bar: could not launch pactl subscribe: {error}");
                if !wait(stop, backoff(attempt)) {
                    return;
                }
                attempt = attempt.saturating_add(1);
                continue;
            }
        };
        let Some(stdout) = child.stdout.take() else {
            drop(child.kill());
            drop(child.wait());
            return;
        };
        if let Ok(mut slot) = slot.lock() {
            *slot = Some(child);
        }
        // A (re)started subscription re-reads once: whatever changed during the gap was missed.
        if tx.send(Message::Command(Command::Refresh)).is_err() {
            return;
        }
        let mut send_failed = false;
        for line in BufReader::new(stdout).lines() {
            if stop.load(Ordering::SeqCst) {
                break;
            }
            let Ok(line) = line else { break };
            if parse_subscription(&line) && tx.send(Message::Changed).is_err() {
                send_failed = true;
                break;
            }
        }
        if let Ok(mut slot) = slot.lock()
            && let Some(mut child) = slot.take()
        {
            drop(child.kill());
            drop(child.wait());
        }
        if send_failed || stop.load(Ordering::SeqCst) {
            return;
        }
        if !wait(stop, backoff(attempt)) {
            return;
        }
        attempt = attempt.saturating_add(1);
    }
}

/// Sleeps in slices so a quit request never waits out a long backoff.
fn wait(stop: &AtomicBool, duration: Duration) -> bool {
    const STEP: Duration = Duration::from_millis(50);
    let mut left = duration;
    while !left.is_zero() {
        if stop.load(Ordering::SeqCst) {
            return false;
        }
        let slice = left.min(STEP);
        thread::sleep(slice);
        left = left.saturating_sub(slice);
    }
    !stop.load(Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use crate::modules::audio::backend::{Backend, Error};
    use crate::modules::audio::{Sink, Status};
    use crate::modules::icons::device_icon::DeviceIcon;

    use super::*;

    #[derive(Default)]
    struct Fake {
        volume: f32,
        muted: bool,
        sinks: Vec<Sink>,
        default_sink: String,
        fail: Option<&'static str>,
        cards: Vec<crate::modules::audio::Card>,
        sink_name_reads: Vec<Vec<String>>,
        calls: Vec<String>,
        sources: Vec<crate::modules::audio::Source>,
        default_source: String,
        input: Option<crate::modules::audio::InputLevel>,
        input_writes: Vec<f32>,
    }

    impl Fake {
        fn with_volume(volume: f32) -> Fake {
            Fake {
                volume,
                ..Fake::default()
            }
        }

        fn with(volume: f32, muted: bool) -> Fake {
            Fake {
                volume,
                muted,
                ..Fake::default()
            }
        }

        fn with_sinks() -> Fake {
            Fake {
                volume: 50.0,
                default_sink: "speakers".to_owned(),
                sinks: vec![sink("speakers"), sink("bluez")],
                ..Fake::default()
            }
        }

        fn with_input(volume: f32, muted: bool) -> Fake {
            Fake {
                sources: vec![source("internal"), source("usb")],
                default_source: "internal".to_owned(),
                input: Some(crate::modules::audio::InputLevel { volume, muted }),
                ..Fake::default()
            }
        }
    }

    fn source(name: &str) -> crate::modules::audio::Source {
        crate::modules::audio::Source {
            index: 1,
            name: name.to_owned(),
            description: name.to_owned(),
        }
    }

    fn sink(name: &str) -> Sink {
        Sink {
            index: 1,
            name: name.to_owned(),
            description: name.to_owned(),
            icon: DeviceIcon::Speaker,
        }
    }

    impl Backend for Arc<Mutex<Fake>> {
        fn available(&self) -> bool {
            true
        }

        fn read(&mut self) -> Result<Status, Error> {
            let fake = self.lock().unwrap();
            Ok(Status {
                volume: fake.volume,
                muted: fake.muted,
                sinks: fake.sinks.clone(),
                default_sink: fake.default_sink.clone(),
                cards: fake.cards.clone(),
                sources: fake.sources.clone(),
                default_source: fake.default_source.clone(),
                input: fake.input,
            })
        }

        fn set_volume(&mut self, percent: f32) -> Result<(), Error> {
            let mut fake = self.lock().unwrap();
            if let Some(error) = fake.fail {
                return Err(Error(error.to_owned()));
            }
            fake.volume = percent;
            Ok(())
        }

        fn set_mute(&mut self, muted: Option<bool>) -> Result<(), Error> {
            let mut fake = self.lock().unwrap();
            if let Some(error) = fake.fail {
                return Err(Error(error.to_owned()));
            }
            fake.muted = muted.unwrap_or(!fake.muted);
            Ok(())
        }

        fn set_default_sink(&mut self, name: &str) -> Result<(), Error> {
            let mut fake = self.lock().unwrap();
            if let Some(error) = fake.fail {
                return Err(Error(error.to_owned()));
            }
            fake.calls.push(format!("default:{name}"));
            fake.default_sink = name.to_owned();
            Ok(())
        }

        fn set_card_profile(&mut self, card: &str, profile: &str) -> Result<(), Error> {
            let mut fake = self.lock().unwrap();
            if let Some(error) = fake.fail {
                return Err(Error(error.to_owned()));
            }
            fake.calls.push(format!("profile:{card}:{profile}"));
            Ok(())
        }

        fn sink_names(&mut self) -> Result<Vec<String>, Error> {
            let mut fake = self.lock().unwrap();
            if fake.sink_name_reads.len() > 1 {
                Ok(fake.sink_name_reads.remove(0))
            } else if let Some(names) = fake.sink_name_reads.first() {
                Ok(names.clone())
            } else {
                Ok(fake.sinks.iter().map(|sink| sink.name.clone()).collect())
            }
        }

        fn set_input_volume(&mut self, percent: f32) -> Result<(), Error> {
            let mut fake = self.lock().unwrap();
            if let Some(error) = fake.fail {
                return Err(Error(error.to_owned()));
            }
            fake.input_writes.push(percent);
            if let Some(input) = &mut fake.input {
                input.volume = percent;
            }
            Ok(())
        }

        fn set_input_mute(&mut self, muted: Option<bool>) -> Result<(), Error> {
            let mut fake = self.lock().unwrap();
            if let Some(error) = fake.fail {
                return Err(Error(error.to_owned()));
            }
            if let Some(input) = &mut fake.input {
                input.muted = muted.unwrap_or(!input.muted);
            }
            Ok(())
        }

        fn set_default_source(&mut self, name: &str) -> Result<(), Error> {
            let mut fake = self.lock().unwrap();
            if let Some(error) = fake.fail {
                return Err(Error(error.to_owned()));
            }
            fake.calls.push(format!("source:{name}"));
            fake.default_source = name.to_owned();
            Ok(())
        }
    }

    fn provider(fake: Arc<Mutex<Fake>>) -> Provider<Arc<Mutex<Fake>>> {
        let mut provider = Provider::new(fake);
        provider.refresh();
        provider
    }

    #[test]
    fn a_burst_is_throttled_and_the_release_is_final() {
        let start = rune::time::now();
        let mut throttle = Throttle::default();
        let mut sent = Vec::new();
        for i in 0..20 {
            if let Some(v) = throttle.offer(i as f32, start + Duration::from_millis(i * 5)) {
                sent.push(v);
            }
        }
        if let Some(v) = throttle.flush(19.0) {
            sent.push(v);
        }
        assert!(sent.len() <= 3, "{sent:?}");
        assert_eq!(sent.last().copied(), Some(19.0));
    }

    #[test]
    fn the_pending_step_fires_once_the_interval_passes() {
        let start = rune::time::now();
        let mut throttle = Throttle::default();
        assert_eq!(throttle.offer(10.0, start), Some(10.0));
        assert_eq!(
            throttle.offer(20.0, start + Duration::from_millis(10)),
            None
        );
        assert_eq!(
            throttle.take_pending(start + Duration::from_millis(20)),
            None,
            "too soon"
        );
        assert_eq!(
            throttle.take_pending(start + Duration::from_millis(60)),
            Some(20.0)
        );
        assert_eq!(
            throttle.take_pending(start + Duration::from_millis(200)),
            None,
            "fired once"
        );
    }

    #[test]
    fn events_are_ignored_while_dragging_and_resync_on_release() {
        let fake = Arc::new(Mutex::new(Fake::with_volume(40.0)));
        let mut provider = provider(fake.clone());
        provider.command(Command::DragStarted);
        provider.command(Command::DragMoved(70.0));
        fake.lock().unwrap().volume = 55.0;
        provider.changed();
        provider.tick();
        assert_eq!(
            provider.snapshot.level.volume, 40.0,
            "the knob did not jump"
        );
        provider.command(Command::DragReleased(70.0));
        assert_eq!(
            provider.snapshot.level.volume, 70.0,
            "release sends and re-reads"
        );
    }

    #[test]
    fn wheel_up_unmutes_and_wheel_down_stops_at_zero() {
        let fake = Arc::new(Mutex::new(Fake::with(54.0, true)));
        let mut provider = provider(fake.clone());
        provider.command(Command::WheelUp);
        assert_eq!(fake.lock().unwrap().volume, 59.0);
        assert!(!fake.lock().unwrap().muted);
        fake.lock().unwrap().volume = 2.0;
        provider.command(Command::Refresh);
        provider.command(Command::WheelDown);
        assert_eq!(fake.lock().unwrap().volume, 0.0);
    }

    #[test]
    fn choosing_a_sink_moves_the_default_and_the_check() {
        let fake = Arc::new(Mutex::new(Fake::with_sinks()));
        let mut provider = provider(fake.clone());
        provider.command(Command::SetDefaultSink("bluez".to_owned()));
        assert_eq!(provider.snapshot.default_sink, "bluez");
        assert_eq!(fake.lock().unwrap().default_sink, "bluez");
    }

    fn card() -> crate::modules::audio::Card {
        crate::modules::audio::Card {
            name: "alsa_card.test".to_owned(),
            active_profile: "output:hdmi+input:mic".to_owned(),
            profiles: Vec::new(),
        }
    }

    fn activation() -> Command {
        Command::ActivateProfile {
            card: "alsa_card.test".to_owned(),
            profile: "output:analog".to_owned(),
            inferred_sink: "alsa_output.test.analog".to_owned(),
        }
    }

    #[test]
    fn every_refresh_takes_the_cards_together_with_the_sinks() {
        let fake = Arc::new(Mutex::new(Fake::with_sinks()));
        fake.lock().unwrap().cards = vec![card()];
        let mut provider = provider(fake.clone());
        assert_eq!(provider.snapshot.cards, vec![card()]);
        fake.lock().unwrap().cards.clear();
        provider.command(Command::Refresh);
        assert!(provider.snapshot.cards.is_empty());
        assert_eq!(provider.snapshot.sinks.len(), 2);
    }

    #[test]
    fn activation_sets_the_profile_first_then_the_new_default_and_reads_again() {
        let fake = Arc::new(Mutex::new(Fake::with_sinks()));
        fake.lock().unwrap().cards = vec![card()];
        fake.lock().unwrap().sink_name_reads = vec![
            vec!["speakers".to_owned()],
            vec![
                "speakers".to_owned(),
                "alsa_output.test.analog".to_owned(),
            ],
        ];
        let mut provider = provider(fake.clone());
        provider.command(activation());
        assert_eq!(
            fake.lock().unwrap().calls,
            [
                "profile:alsa_card.test:output:analog",
                "default:alsa_output.test.analog",
            ]
        );
        assert_eq!(provider.snapshot.default_sink, "alsa_output.test.analog");
        assert_eq!(provider.snapshot.cards, vec![card()]);
        assert_eq!(provider.snapshot.sinks.len(), 2);
    }

    #[test]
    fn activation_publishes_busy_before_the_commands_and_clears_it_after() {
        let fake = Arc::new(Mutex::new(Fake::with_sinks()));
        fake.lock().unwrap().sink_name_reads = vec![
            vec!["speakers".to_owned()],
            vec![
                "speakers".to_owned(),
                "alsa_output.test.analog".to_owned(),
            ],
        ];
        let mut provider = provider(fake);
        provider.snapshots.clear();
        provider.command(activation());
        let busy: Vec<bool> = provider.snapshots.iter().map(|snapshot| snapshot.busy).collect();
        assert_eq!(
            busy,
            [true, false],
            "one busy publish before the commands, one settled publish after"
        );
    }

    #[test]
    fn ambiguous_activation_never_changes_the_default_and_shows_the_short_error() {
        let fake = Arc::new(Mutex::new(Fake::with_sinks()));
        fake.lock().unwrap().sink_name_reads = vec![
            vec!["speakers".to_owned()],
            vec![
                "speakers".to_owned(),
                "alsa_output.one".to_owned(),
                "alsa_output.two".to_owned(),
            ],
        ];
        let mut provider = provider(fake.clone());
        provider.command(activation());
        assert!(
            !fake
                .lock()
                .unwrap()
                .calls
                .iter()
                .any(|call| call.starts_with("default:")),
            "no default change"
        );
        assert_eq!(provider.snapshot.default_sink, "speakers");
        assert_eq!(
            provider.snapshot.error,
            Some(Msg::AudioIdentifyOutput)
        );
        assert!(!provider.snapshot.busy);
    }

    #[test]
    fn a_failed_profile_command_shows_its_own_short_message() {
        let fake = Arc::new(Mutex::new(Fake::with_sinks()));
        fake.lock().unwrap().fail = Some("pactl: no such profile");
        fake.lock().unwrap().sink_name_reads = vec![vec!["speakers".to_owned()]];
        let mut provider = provider(fake.clone());
        provider.command(activation());
        assert_eq!(provider.snapshot.error, Some(Msg::AudioChangeProfile));
        assert!(!provider.snapshot.busy);
    }

    #[test]
    fn a_failed_command_returns_to_the_real_state_with_a_short_message() {
        let fake = Arc::new(Mutex::new(Fake::with_volume(42.0)));
        fake.lock().unwrap().fail = Some("wpctl: boom");
        let mut provider = provider(fake.clone());
        provider.command(Command::DragReleased(80.0));
        assert_eq!(provider.snapshot.level.volume, 42.0);
        assert_eq!(
            provider.snapshot.error,
            Some(Msg::AudioChangeVolume)
        );
        assert!(
            !format!("{:?}", provider.snapshot.error).contains("wpctl"),
            "the tool's text never reaches the card"
        );
    }

    #[test]
    fn a_debounce_coalesces_a_burst_of_events() {
        let start = rune::time::now();
        let mut debounce = Debounce::default();
        debounce.bump(start);
        assert!(!debounce.take(start + Duration::from_millis(50)));
        debounce.bump(start + Duration::from_millis(80));
        assert!(
            !debounce.take(start + Duration::from_millis(120)),
            "the second bump moved the deadline"
        );
        assert!(debounce.take(start + Duration::from_millis(200)));
        assert!(!debounce.take(start + Duration::from_millis(300)), "only once");
    }

    #[test]
    fn opening_a_panel_forces_a_read() {
        let fake = Arc::new(Mutex::new(Fake::with_volume(30.0)));
        let mut provider = provider(fake.clone());
        fake.lock().unwrap().volume = 66.0;
        fake.lock().unwrap().cards = vec![card()];
        provider.command(Command::PanelOpened);
        assert_eq!(provider.snapshot.level.volume, 66.0);
        assert_eq!(provider.snapshot.cards, vec![card()]);
        provider.command(Command::PanelClosed);
    }

    #[test]
    fn a_card_event_rereads_the_cards_after_the_debounce() {
        let fake = Arc::new(Mutex::new(Fake::with_sinks()));
        fake.lock().unwrap().cards = vec![card()];
        let mut provider = provider(fake.clone());
        assert_eq!(provider.snapshot.cards, vec![card()]);
        fake.lock().unwrap().cards.clear();
        provider.changed();
        provider
            .debounce
            .bump(rune::time::now() - Duration::from_millis(200));
        provider.tick();
        assert!(provider.snapshot.cards.is_empty());
    }

    fn sink_fixture(name: &str) -> Vec<Sink> {
        let json = std::fs::read_to_string(format!(
            "{}/tests/fixtures/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .expect("the real pactl sink fixture");
        crate::modules::audio::parse_sinks(&json).expect("real sinks parse")
    }

    #[test]
    fn a_plug_event_rereads_the_sink_port_after_the_debounce() {        let fake = Arc::new(Mutex::new(Fake::with_sinks()));
        fake.lock().unwrap().sinks = sink_fixture("sinks-analog-headphones.json");
        let mut provider = provider(fake.clone());
        assert_eq!(provider.snapshot.sinks[0].icon, DeviceIcon::Headphones);

        assert!(crate::modules::audio::parse_subscription(
            "Event 'change' on sink #1325"
        ));
        fake.lock().unwrap().sinks = sink_fixture("sinks-analog-speaker-available.json");
        provider.changed();
        provider
            .debounce
            .bump(rune::time::now() - Duration::from_millis(200));
        provider.tick();

        assert_eq!(provider.snapshot.sinks[0].icon, DeviceIcon::Speaker);
        assert_eq!(provider.snapshot.sinks[0].description, "Speakers");
    }

    #[test]
    fn choosing_a_source_moves_the_system_default_and_the_check() {
        let fake = Arc::new(Mutex::new(Fake::with_input(40.0, false)));
        let mut provider = provider(fake.clone());
        assert_eq!(provider.snapshot.default_source, "internal");
        provider.command(Command::SetDefaultSource("usb".to_owned()));
        assert_eq!(provider.snapshot.default_source, "usb");
        assert_eq!(fake.lock().unwrap().calls, ["source:usb"]);
    }

    #[test]
    fn the_input_knob_is_throttled_and_the_release_is_final() {
        let fake = Arc::new(Mutex::new(Fake::with_input(40.0, false)));
        let mut provider = provider(fake.clone());
        provider.command(Command::InputDragStarted);
        for value in 41..60 {
            provider.command(Command::InputDragMoved(value as f32));
        }
        let writes = fake.lock().unwrap().input_writes.clone();
        assert!(writes.len() <= 2, "a burst leaves a pending step: {writes:?}");
        assert_eq!(writes[0], 41.0, "the first move goes out at once");
        provider.command(Command::InputDragReleased(59.0));
        let fake = fake.lock().unwrap();
        assert_eq!(fake.input.unwrap().volume, 59.0);
        assert_eq!(
            fake.input_writes.last().copied(),
            Some(59.0),
            "the release is final"
        );
        assert!(fake.input_writes.len() <= 3);
    }

    #[test]
    fn an_event_does_not_move_the_input_knob_mid_drag() {
        let fake = Arc::new(Mutex::new(Fake::with_input(30.0, false)));
        let mut provider = provider(fake.clone());
        provider.command(Command::InputDragStarted);
        provider.command(Command::InputDragMoved(60.0));
        if let Some(input) = &mut fake.lock().unwrap().input {
            input.volume = 10.0;
        }
        provider.changed();
        provider.tick();
        assert_eq!(
            provider.snapshot.input.unwrap().volume,
            30.0,
            "the drag owns the knob"
        );
        provider.command(Command::InputDragReleased(60.0));
        assert_eq!(
            provider.snapshot.input.unwrap().volume,
            60.0,
            "the release syncs again"
        );
    }

    #[test]
    fn the_input_mute_toggles_the_default_source() {
        let fake = Arc::new(Mutex::new(Fake::with_input(50.0, false)));
        let mut provider = provider(fake.clone());
        provider.command(Command::ToggleInputMute);
        assert!(provider.snapshot.input.unwrap().muted);
        assert!(fake.lock().unwrap().input.unwrap().muted);
    }

    #[test]
    fn a_failed_input_command_returns_to_the_real_state_with_its_own_message() {
        let fake = Arc::new(Mutex::new(Fake::with_input(42.0, false)));
        fake.lock().unwrap().fail = Some("wpctl: boom");
        let mut provider = provider(fake.clone());
        provider.command(Command::InputDragReleased(80.0));
        assert_eq!(provider.snapshot.input.unwrap().volume, 42.0);
        assert_eq!(
            provider.snapshot.error,
            Some(Msg::AudioChangeInputVolume)
        );
        assert!(
            !format!("{:?}", provider.snapshot.error).contains("wpctl"),
            "the tool's text never reaches the card"
        );
    }

    #[test]
    fn a_profile_switch_that_takes_the_source_away_clears_the_input() {
        let fake = Arc::new(Mutex::new(Fake::with_input(50.0, false)));
        let mut provider = provider(fake.clone());
        assert!(provider.snapshot.input.is_some());
        {
            let mut fake = fake.lock().unwrap();
            fake.sources.clear();
            fake.default_source.clear();
            fake.input = None;
        }
        provider.command(Command::Refresh);
        assert!(provider.snapshot.input.is_none(), "no dangling level");
        assert!(provider.snapshot.sources.is_empty());
        {
            let mut fake = fake.lock().unwrap();
            fake.sources = vec![source("internal")];
            fake.default_source = "internal".to_owned();
            fake.input = Some(crate::modules::audio::InputLevel {
                volume: 33.0,
                muted: false,
            });
        }
        provider.command(Command::Refresh);
        assert_eq!(
            provider.snapshot.input.unwrap().volume,
            33.0,
            "the source came back and so did its level"
        );
        assert_eq!(provider.snapshot.default_source, "internal");
    }
}