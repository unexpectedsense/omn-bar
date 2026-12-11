//! The system side of audio: the [`Backend`] trait, its PipeWire implementation and the argument
//! builders the tests can read.
//!
//! Every process call lives behind the trait, so the provider's tests drive a fake and never run
//! `wpctl` or `pactl`. [`Pipewire::open`] resolves both programs in `PATH` once, at startup.

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::modules::audio::{parse_cards, parse_sinks, parse_sources, parse_volume, InputLevel, Status};

/// How a card profile activation can fail: the tool said no, the new sink never showed up, or
/// more than one new sink appeared and picking one would be a guess.
#[derive(Clone, Debug, PartialEq)]
pub enum ActivationError {
    Command(Error),
    NotFound,
    Ambiguous,
}

impl fmt::Display for ActivationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ActivationError::Command(error) => write!(f, "{error}"),
            ActivationError::NotFound => f.write_str("the new sink never appeared"),
            ActivationError::Ambiguous => f.write_str("more than one new sink appeared"),
        }
    }
}

impl std::error::Error for ActivationError {}

impl From<Error> for ActivationError {
    fn from(error: Error) -> ActivationError {
        ActivationError::Command(error)
    }
}

/// A failed command, with the text its own tool printed for the log.
#[derive(Clone, Debug, PartialEq)]
pub struct Error(pub String);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewSinkError {
    NotFound,
    Ambiguous,
}

/// Finds the new sink after profile activation: prefer the inferred target if it appeared;
/// otherwise accept only a sole new sink.
pub fn select_new_sink(
    before: &[String],
    current: &[String],
    inferred: &str,
) -> Result<Option<String>, NewSinkError> {
    let before: std::collections::HashSet<&str> = before.iter().map(String::as_str).collect();
    let new: Vec<&str> = current
        .iter()
        .map(String::as_str)
        .filter(|name| !before.contains(name))
        .collect();
    if new.contains(&inferred) {
        return Ok(Some(inferred.to_owned()));
    }
    match new.as_slice() {
        [] => Err(NewSinkError::NotFound),
        [only] => Ok(Some((*only).to_owned())),
        _ => Err(NewSinkError::Ambiguous),
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// What the provider needs from the sound server.
pub trait Backend: Send {
    /// Whether the tools needed for the card exist at all.
    fn available(&self) -> bool;
    fn read(&mut self) -> Result<Status, Error>;
    fn set_volume(&mut self, percent: f32) -> Result<(), Error>;
    /// `None` toggles, `Some(true)` mutes and `Some(false)` unmutes.
    fn set_mute(&mut self, muted: Option<bool>) -> Result<(), Error>;
    fn set_default_sink(&mut self, name: &str) -> Result<(), Error>;
    fn set_card_profile(&mut self, card: &str, profile: &str) -> Result<(), Error>;
    fn sink_names(&mut self) -> Result<Vec<String>, Error>;
    fn set_input_volume(&mut self, percent: f32) -> Result<(), Error>;
    fn set_input_mute(&mut self, muted: Option<bool>) -> Result<(), Error>;
    fn set_default_source(&mut self, name: &str) -> Result<(), Error>;
}

/// How long the provider waits for the sink a profile switch creates.
pub const PROFILE_POLL_INTERVAL: Duration = Duration::from_millis(200);
/// Five seconds at [`PROFILE_POLL_INTERVAL`], counted instead of clocked so tests can run it fast.
pub const PROFILE_POLL_READS: usize = 25;
/// How long a default-source switch gives the server before it looks for streams to carry over:
/// the microphone's default and its inputs settle a beat after the command.
pub const SOURCE_SETTLE: Duration = Duration::from_millis(300);

/// Switches a card profile, waits for the sink it creates and makes it the default.
///
/// The inferred name is only a preference: a profile whose sink is named differently still wins
/// when it is the sole new sink. Zero or several new sinks are errors, never a guess.
pub fn activate_profile<B: Backend>(
    backend: &mut B,
    card: &str,
    profile: &str,
    inferred_sink: &str,
) -> Result<String, ActivationError> {
    activate_profile_with(backend, card, profile, inferred_sink, std::thread::sleep)
}

fn activate_profile_with<B: Backend>(
    backend: &mut B,
    card: &str,
    profile: &str,
    inferred_sink: &str,
    mut sleep: impl FnMut(Duration),
) -> Result<String, ActivationError> {
    let before = backend.sink_names()?;
    backend.set_card_profile(card, profile)?;
    for attempt in 0..PROFILE_POLL_READS {
        let current = backend.sink_names()?;
        match select_new_sink(&before, &current, inferred_sink) {
            Ok(Some(name)) => {
                backend.set_default_sink(&name)?;
                return Ok(name);
            }
            Ok(None) => unreachable!("select_new_sink always picks a name or errors"),
            Err(NewSinkError::Ambiguous) => return Err(ActivationError::Ambiguous),
            Err(NewSinkError::NotFound) => {
                if attempt + 1 < PROFILE_POLL_READS {
                    sleep(PROFILE_POLL_INTERVAL);
                }
            }
        }
    }
    Err(ActivationError::NotFound)
}

/// The real backend, holding the two programs resolved at startup.
pub struct Pipewire {
    wpctl: Option<PathBuf>,
    pactl: Option<PathBuf>,
}

impl Pipewire {
    pub fn open() -> Pipewire {
        Pipewire::with_path(rune::env::var("PATH").as_deref())
    }

    /// [`Pipewire::open`] with an injected `PATH`, so tests never look at the real environment.
    pub fn with_path(path: Option<&str>) -> Pipewire {
        let wpctl = find_in_path("wpctl", path);
        let pactl = find_in_path("pactl", path);
        if wpctl.is_none() {
            eprintln!("omn-bar: wpctl is not in PATH; the sound card is unavailable");
        }
        if pactl.is_none() {
            eprintln!("omn-bar: pactl is not in PATH; the sound card lists no outputs");
        }
        Pipewire { wpctl, pactl }
    }

    fn wpctl(&self) -> Result<&Path, Error> {
        self.wpctl
            .as_deref()
            .ok_or_else(|| Error("wpctl is not installed".to_owned()))
    }

    fn pactl(&self) -> Result<&Path, Error> {
        self.pactl
            .as_deref()
            .ok_or_else(|| Error("pactl is not installed".to_owned()))
    }

    /// The `pactl` path the subscription needs, resolved once at startup.
    pub fn pactl_path(&self) -> Option<PathBuf> {
        self.pactl.clone()
    }

    /// The default source's volume and mute, or `None` when `wpctl` could not read them. The
    /// failure is logged here, not turned into a card error: no input simply hides the section.
    fn input_level(&self) -> Option<InputLevel> {
        let wpctl = self.wpctl.as_deref()?;
        match run(wpctl, &["get-volume", "@DEFAULT_AUDIO_SOURCE@"]) {
            Ok(text) => parse_volume(&text)
                .ok()
                .map(|(volume, muted)| InputLevel { volume, muted }),
            Err(error) => {
                eprintln!("omn-bar: could not read the input: {error}");
                None
            }
        }
    }
}

impl Backend for Pipewire {
    fn available(&self) -> bool {
        self.wpctl.is_some()
    }

    fn read(&mut self) -> Result<Status, Error> {
        let text = run(
            self.wpctl()?,
            &["get-volume", "@DEFAULT_AUDIO_SINK@"],
        )?;
        let (volume, muted) = parse_volume(&text).map_err(|error| Error(error.0))?;
        let (sinks, default_sink) = match &self.pactl {
            Some(pactl) => {
                let json = run(pactl, &["-f", "json", "list", "sinks"])?;
                let sinks = parse_sinks(&json).map_err(|error| Error(error.0))?;
                let default = run(pactl, &["get-default-sink"])?;
                (sinks, default)
            }
            None => (Vec::new(), String::new()),
        };
        let cards = match &self.pactl {
            Some(pactl) => {
                let json = run(pactl, &["-f", "json", "list", "cards"])?;
                parse_cards(&json).map_err(|error| Error(error.0))?
            }
            None => Vec::new(),
        };
        let (sources, default_source) = match &self.pactl {
            Some(pactl) => {
                let json = run(pactl, &["-f", "json", "list", "sources"])?;
                let sources = parse_sources(&json).map_err(|error| Error(error.0))?;
                let default = run(pactl, &["get-default-source"])?;
                (sources, default)
            }
            None => (Vec::new(), String::new()),
        };
        // A machine with no microphone fails here, and that must not take the outputs down with
        // it: the card hides `Input` when there is no level to show.
        let input = self.input_level();
        Ok(Status {
            volume,
            muted,
            sinks,
            default_sink,
            cards,
            sources,
            default_source,
            input,
        })
    }

    fn set_volume(&mut self, percent: f32) -> Result<(), Error> {
        let wpctl = self.wpctl()?;
        run(
            wpctl,
            &[
                "set-volume",
                "-l",
                "1.0",
                "@DEFAULT_AUDIO_SINK@",
                &volume_arg(percent),
            ],
        )
        .map(|_| ())
    }

    fn set_mute(&mut self, muted: Option<bool>) -> Result<(), Error> {
        let wpctl = self.wpctl()?;
        let value = match muted {
            None => "toggle",
            Some(true) => "1",
            Some(false) => "0",
        };
        run(wpctl, &["set-mute", "@DEFAULT_AUDIO_SINK@", value]).map(|_| ())
    }

    fn set_input_volume(&mut self, percent: f32) -> Result<(), Error> {
        let wpctl = self.wpctl()?;
        run(
            wpctl,
            &[
                "set-volume",
                "-l",
                "1.0",
                "@DEFAULT_AUDIO_SOURCE@",
                &volume_arg(percent),
            ],
        )
        .map(|_| ())
    }

    fn set_input_mute(&mut self, muted: Option<bool>) -> Result<(), Error> {
        let wpctl = self.wpctl()?;
        let value = match muted {
            None => "toggle",
            Some(true) => "1",
            Some(false) => "0",
        };
        run(wpctl, &["set-mute", "@DEFAULT_AUDIO_SOURCE@", value]).map(|_| ())
    }

    /// Switches the default source and carries the streams the switch orphaned. The settle keeps
    /// the source-outputs listing from answering before the server has moved anything.
    fn set_default_source(&mut self, name: &str) -> Result<(), Error> {
        let pactl = self.pactl()?;
        let previous = run(pactl, &["get-default-source"]).unwrap_or_default();
        let previous = previous.trim();
        let previous_id = (!previous.is_empty() && previous != name)
            .then(|| {
                run(pactl, &["list", "short", "sources"])
                    .ok()
                    .and_then(|sources| sink_index(&sources, previous))
            })
            .flatten();
        run(pactl, &["set-default-source", name])?;
        std::thread::sleep(SOURCE_SETTLE);
        let live = run(pactl, &["list", "short", "sources"]).ok();
        let live_ids: Option<Vec<&str>> = live.as_deref().map(|listing| {
            listing
                .lines()
                .filter_map(|line| line.split('\t').next())
                .filter(|id| !id.is_empty())
                .collect()
        });
        if previous_id.is_none() && live_ids.is_none() {
            return Ok(());
        }
        let outputs = run(pactl, &["list", "short", "source-outputs"]).unwrap_or_default();
        let mut moved = 0;
        for id in inputs_to_move(&outputs, previous_id.as_deref(), live_ids.as_deref()) {
            match run(pactl, &["move-source-output", id, name]) {
                Ok(_) => moved += 1,
                Err(error) => eprintln!("omn-bar: could not move input stream {id}: {error}"),
            }
        }
        if moved > 0 {
            eprintln!("omn-bar: moved {moved} input stream(s) to {name}");
        }
        Ok(())
    }

    fn set_card_profile(&mut self, card: &str, profile: &str) -> Result<(), Error> {
        let pactl = self.pactl()?;
        run(pactl, &["set-card-profile", card, profile]).map(|_| ())
    }

    fn sink_names(&mut self) -> Result<Vec<String>, Error> {
        let pactl = self.pactl()?;
        let listing = run(pactl, &["list", "short", "sinks"])?;
        Ok(listing
            .lines()
            .filter_map(|line| line.split('\t').nth(1).map(str::to_owned))
            .collect())
    }

    fn set_default_sink(&mut self, name: &str) -> Result<(), Error> {
        let pactl = self.pactl()?;
        // Which sink is default now. Only the streams sitting on it should follow the switch;
        // a stream pinned to another sink is an explicit choice and stays there.
        let previous = run(pactl, &["get-default-sink"]).unwrap_or_default();
        let previous = previous.trim();
        let previous_id = (!previous.is_empty() && previous != name)
            .then(|| {
                run(pactl, &["list", "short", "sinks"])
                    .ok()
                    .and_then(|sinks| sink_index(&sinks, previous))
            })
            .flatten();
        run(pactl, &["set-default-sink", name])?;
        // PipeWire usually carries the streams along; where it does not, moving the ones the
        // switch orphaned makes it audible. A fresh sink listing tells a pinned stream from one
        // whose sink vanished with the old profile. A stream that vanished mid-move is not a
        // failure.
        let live = run(pactl, &["list", "short", "sinks"]).ok();
        let live_ids: Option<Vec<&str>> = live.as_deref().map(|listing| {
            listing
                .lines()
                .filter_map(|line| line.split('\t').next())
                .filter(|id| !id.is_empty())
                .collect()
        });
        if previous_id.is_none() && live_ids.is_none() {
            return Ok(());
        }
        let inputs = run(pactl, &["list", "short", "sink-inputs"]).unwrap_or_default();
        let mut moved = 0;
        for id in inputs_to_move(&inputs, previous_id.as_deref(), live_ids.as_deref()) {
            match run(pactl, &["move-sink-input", id, name]) {
                Ok(_) => moved += 1,
                Err(error) => eprintln!("omn-bar: could not move stream {id}: {error}"),
            }
        }
        if moved > 0 {
            eprintln!("omn-bar: moved {moved} stream(s) to {name}");
        }
        Ok(())
    }
}

/// Runs a program and returns its trimmed stdout, or the error with the tool's stderr.
fn run(program: &Path, args: &[&str]) -> Result<String, Error> {
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|error| Error(format!("{}: {error}", program.display())))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(Error(format!(
            "{} {}: {}",
            program.display(),
            args.join(" "),
            stderr.trim()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// The index `pactl list short sinks` lists under a name, or `None` when it is not there.
fn sink_index(listing: &str, name: &str) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    listing.lines().find_map(|line| {
        let mut columns = line.split('\t');
        let id = columns.next()?;
        let listed = columns.next()?;
        (!id.is_empty() && listed == name).then(|| id.to_owned())
    })
}

/// The stream ids a default change should carry: those on the old default and those whose sink
/// no longer exists. A stream on another live sink is an explicit choice and stays.
fn inputs_to_move<'a>(
    listing: &'a str,
    previous_id: Option<&str>,
    live_ids: Option<&[&str]>,
) -> Vec<&'a str> {
    listing
        .lines()
        .filter_map(|line| {
            let mut columns = line.split('\t');
            let id = columns.next()?;
            let sink = columns.next()?;
            let on_previous = previous_id == Some(sink);
            let orphaned = live_ids.is_some_and(|ids| !ids.contains(&sink));
            (!id.is_empty() && (on_previous || orphaned)).then_some(id)
        })
        .collect()
}

/// The fraction `wpctl set-volume` takes; the slider never sends above the cap.
pub fn volume_arg(percent: f32) -> String {
    format!("{:.2}", percent.clamp(0.0, 100.0) / 100.0)
}

/// One wheel step from the current value, kept inside what the slider can show.
pub fn wheel_target(volume: f32, delta: f32) -> f32 {
    (volume + delta).round().clamp(0.0, 100.0)
}

/// Walks a colon-separated `PATH` for a readable file. An empty entry (`::`) is skipped rather
/// than read as the current directory.
pub fn find_in_path(program: &str, path: Option<&str>) -> Option<PathBuf> {
    let path = path?;
    path.split(':')
        .filter(|dir| !dir.is_empty())
        .map(|dir| Path::new(dir).join(program))
        .find(|candidate| candidate.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_sink_selection_prefers_inferred_then_a_unique_actual_new_sink() {
        let before = ["alsa_output.old".to_owned()];
        let current = [
            "alsa_output.old".to_owned(),
            "alsa_output.card.analog".to_owned(),
            "alsa_output.card.hdmi".to_owned(),
        ];
        assert_eq!(
            select_new_sink(&before, &current, "alsa_output.card.analog"),
            Ok(Some("alsa_output.card.analog".to_owned()))
        );
        assert_eq!(
            select_new_sink(&before, &["alsa_output.old".to_owned(), "other-new".to_owned()], "not-it"),
            Ok(Some("other-new".to_owned()))
        );
    }

    #[test]
    fn new_sink_selection_rejects_no_or_multiple_new_sinks() {
        let before = ["old".to_owned()];
        assert_eq!(select_new_sink(&before, &before, "inferred"), Err(NewSinkError::NotFound));
        assert_eq!(
            select_new_sink(&before, &["old".to_owned(), "new-a".to_owned(), "new-b".to_owned()], "inferred"),
            Err(NewSinkError::Ambiguous)
        );
    }

    #[derive(Default)]
    struct Scripted {
        reads: Vec<Vec<String>>,
        calls: Vec<String>,
        fail: Option<&'static str>,
    }

    impl Scripted {
        fn with_reads(reads: &[&[&str]]) -> Scripted {
            Scripted {
                reads: reads
                    .iter()
                    .map(|names| names.iter().map(|name| (*name).to_owned()).collect())
                    .collect(),
                ..Scripted::default()
            }
        }

    }

    impl Backend for Scripted {
        fn available(&self) -> bool {
            true
        }

        fn read(&mut self) -> Result<Status, Error> {
            Err(Error("not used".to_owned()))
        }

        fn set_volume(&mut self, _percent: f32) -> Result<(), Error> {
            Err(Error("not used".to_owned()))
        }

        fn set_mute(&mut self, _muted: Option<bool>) -> Result<(), Error> {
            Err(Error("not used".to_owned()))
        }

        fn set_default_sink(&mut self, name: &str) -> Result<(), Error> {
            if let Some(error) = self.fail {
                return Err(Error(error.to_owned()));
            }
            self.calls.push(format!("default:{name}"));
            Ok(())
        }

        fn set_card_profile(&mut self, card: &str, profile: &str) -> Result<(), Error> {
            if let Some(error) = self.fail {
                return Err(Error(error.to_owned()));
            }
            self.calls.push(format!("profile:{card}:{profile}"));
            Ok(())
        }

        fn sink_names(&mut self) -> Result<Vec<String>, Error> {
            let names = if self.reads.len() > 1 {
                self.reads.remove(0)
            } else {
                self.reads.first().cloned().unwrap_or_default()
            };
            self.calls.push(format!("read:{}", names.join(",")));
            Ok(names)
        }

        fn set_input_volume(&mut self, _percent: f32) -> Result<(), Error> {
            Err(Error("not used".to_owned()))
        }

        fn set_input_mute(&mut self, _muted: Option<bool>) -> Result<(), Error> {
            Err(Error("not used".to_owned()))
        }

        fn set_default_source(&mut self, name: &str) -> Result<(), Error> {
            if let Some(error) = self.fail {
                return Err(Error(error.to_owned()));
            }
            self.calls.push(format!("source-default:{name}"));
            Ok(())
        }
    }

    fn activate(scripted: &mut Scripted) -> (Result<String, ActivationError>, Vec<Duration>) {
        let mut sleeps = Vec::new();
        let result = activate_profile_with(
            scripted,
            "alsa_card.test",
            "output:analog",
            "alsa_output.test.analog",
            |duration| sleeps.push(duration),
        );
        (result, sleeps)
    }

    #[test]
    fn activation_sets_the_profile_then_the_new_default_in_order() {
        let mut scripted = Scripted::with_reads(&[
            &["alsa_output.old"],
            &["alsa_output.old", "alsa_output.test.analog"],
        ]);
        let (result, sleeps) = activate(&mut scripted);
        assert_eq!(result, Ok("alsa_output.test.analog".to_owned()));
        assert_eq!(
            scripted.calls,
            [
                "read:alsa_output.old",
                "profile:alsa_card.test:output:analog",
                "read:alsa_output.old,alsa_output.test.analog",
                "default:alsa_output.test.analog",
            ]
        );
        assert!(sleeps.is_empty(), "the first poll already saw it");
    }

    #[test]
    fn activation_retries_at_two_hundred_milliseconds_until_the_sink_appears() {
        let mut scripted = Scripted::with_reads(&[
            &["alsa_output.old"],
            &["alsa_output.old"],
            &["alsa_output.old"],
            &["alsa_output.old", "alsa_output.test.analog"],
        ]);
        let (result, sleeps) = activate(&mut scripted);
        assert_eq!(result, Ok("alsa_output.test.analog".to_owned()));
        assert_eq!(
            sleeps,
            [Duration::from_millis(200), Duration::from_millis(200)],
            "two empty polls before the sink showed up"
        );
    }

    #[test]
    fn activation_prefers_the_inferred_sink_over_other_new_ones() {
        let mut scripted = Scripted::with_reads(&[
            &["alsa_output.old"],
            &[
                "alsa_output.old",
                "alsa_output.other",
                "alsa_output.test.analog",
            ],
        ]);
        let (result, _sleeps) = activate(&mut scripted);
        assert_eq!(result, Ok("alsa_output.test.analog".to_owned()));
    }

    #[test]
    fn activation_accepts_a_sole_new_sink_under_another_name() {
        let mut scripted = Scripted::with_reads(&[
            &["alsa_output.old"],
            &["alsa_output.old", "alsa_output.actual"],
        ]);
        let (result, _sleeps) = activate(&mut scripted);
        assert_eq!(result, Ok("alsa_output.actual".to_owned()));
    }

    #[test]
    fn activation_gives_up_after_five_seconds_without_a_new_sink() {
        let mut scripted = Scripted::with_reads(&[&["alsa_output.old"]]);
        let (result, sleeps) = activate(&mut scripted);
        assert_eq!(result, Err(ActivationError::NotFound));
        assert_eq!(
            sleeps,
            vec![Duration::from_millis(200); PROFILE_POLL_READS - 1],
            "polls for five seconds and never moves the default"
        );
        assert!(
            !scripted.calls.iter().any(|call| call.starts_with("default:")),
            "no default change when the new sink is unknown"
        );
    }

    #[test]
    fn activation_refuses_to_choose_between_two_new_sinks() {
        let mut scripted = Scripted::with_reads(&[
            &["alsa_output.old"],
            &["alsa_output.old", "alsa_output.one", "alsa_output.two"],
        ]);
        let (result, sleeps) = activate(&mut scripted);
        assert_eq!(result, Err(ActivationError::Ambiguous));
        assert!(
            !scripted.calls.iter().any(|call| call.starts_with("default:")),
            "ambiguity never changes the default"
        );
        assert!(sleeps.is_empty(), "ambiguity fails at once");
    }

    #[test]
    fn activation_surfaces_a_failed_profile_command() {
        let mut scripted = Scripted::with_reads(&[&["alsa_output.old"]]);
        scripted.fail = Some("pactl: no such profile");
        let (result, _sleeps) = activate(&mut scripted);
        assert_eq!(
            result,
            Err(ActivationError::Command(Error(
                "pactl: no such profile".to_owned()
            )))
        );
        assert_eq!(scripted.calls, ["read:alsa_output.old"]);
    }

    #[test]
    fn volume_arguments_are_fractions() {
        assert_eq!(volume_arg(65.0), "0.65");
        assert_eq!(volume_arg(100.0), "1.00");
        assert_eq!(volume_arg(0.0), "0.00");
        assert_eq!(volume_arg(120.0), "1.00", "never above the cap");
    }

    #[test]
    fn sink_lookup_uses_the_name_column() {
        let sinks = "54\talsa_output.old\tPipeWire\n1452\tomn-bar-test\tPipeWire\n";
        assert_eq!(sink_index(sinks, "alsa_output.old"), Some("54".to_owned()));
        assert_eq!(sink_index(sinks, "missing"), None);
    }

    #[test]
    fn streams_move_off_the_old_default_and_off_sinks_that_vanished() {
        // 54 is the previous default, 77 is a live pinned sink, 90 belonged to the old profile.
        let inputs =
            "1130\t54\t78\tPipeWire\n1415\t77\t78\tPipeWire\n1600\t90\t78\tPipeWire\n";
        assert_eq!(
            inputs_to_move(inputs, Some("54"), Some(&["54", "77", "100"])),
            ["1130", "1600"],
            "the old default and the vanished sink follow; the pinned live sink stays"
        );
        assert_eq!(
            inputs_to_move(inputs, None, None),
            Vec::<&str>::new(),
            "without a sink listing, only an explicit previous default is touched"
        );
    }

    #[test]
    fn source_outputs_follow_the_same_rule_as_sink_inputs() {
        // 7 is the previous default source, 9 is a live pinned one, 90 vanished with the profile.
        let outputs =
            "41\t7\t78\tPipeWire\n42\t9\t78\tPipeWire\n43\t90\t78\tPipeWire\n";
        assert_eq!(
            inputs_to_move(outputs, Some("7"), Some(&["7", "9"])),
            ["41", "43"],
            "a stream on the old default or on a gone source is carried; a pinned one is not"
        );
        assert_eq!(SOURCE_SETTLE, Duration::from_millis(300));
    }

    #[test]
    fn a_wheel_step_clamps_to_the_visible_range() {
        assert_eq!(wheel_target(98.0, 5.0), 100.0);
        assert_eq!(wheel_target(2.0, -5.0), 0.0);
        assert_eq!(wheel_target(120.0, -5.0), 100.0);
        assert_eq!(wheel_target(40.0, 5.0), 45.0);
    }

    #[test]
    fn find_in_path_walks_the_colon_list() {
        let dir = std::env::temp_dir().join(format!("omn-bar-path-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("pavucontrol"), b"#!/bin/sh\n").unwrap();
        let found = find_in_path("pavucontrol", Some(dir.to_str().unwrap()));
        assert_eq!(found, Some(dir.join("pavucontrol")));
        assert_eq!(
            find_in_path("missing", Some(dir.to_str().unwrap())),
            None
        );
        drop(std::fs::remove_dir_all(dir));
    }
}