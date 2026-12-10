//! The sound card's settings: `~/.config/omynix/apps/omn-bar/sound.jsonc`, or `$OMN_BAR_SOUND`.
//!
//! ```jsonc
//! {
//!   "settings_command": ["pavucontrol"]
//! }
//! ```
//!
//! `settings_command` is what the card's "Sound settings…" footer runs. An empty list
//! hides the footer; a program that is not on `PATH` hides it too, since a press that cannot run
//! anything would be a dead control. The file is read as JSONC through [`crate::theme::jsonc::normalize`]
//! and the first run writes it with the default.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::modules::audio::backend::find_in_path;
use crate::theme::jsonc;

/// The command the footer runs when the file does not replace it.
const DEFAULT_COMMAND: [&str; 1] = ["pavucontrol"];

/// The file the first run writes, with a note on the one choice.
const FIRST_RUN: &str = r##"{
  // The command the "Sound settings…" footer runs. An empty list hides it.
  "settings_command": ["pavucontrol"]
}
"##;

/// The card's settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub settings_command: Vec<String>,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            settings_command: DEFAULT_COMMAND.iter().map(|arg| (*arg).to_owned()).collect(),
        }
    }
}

impl Config {
    /// The configured command with `$HOME` expanded, or `None` when the list is empty.
    pub fn command(&self) -> Option<Vec<String>> {
        if self.settings_command.is_empty() {
            return None;
        }
        let home = rune::env::var("HOME");
        Some(
            self.settings_command
                .iter()
                .map(|arg| expand(arg, home.as_deref()))
                .collect(),
        )
    }

    /// The footer's program resolved through the given `PATH`, or `None` when it is missing;
    /// the caller hides the footer then.
    pub fn settings_program(&self, path: Option<&str>) -> Option<PathBuf> {
        let command = self.command()?;
        let program = command.first()?;
        find_in_path(program, path)
    }
}

/// The file's path: `$OMN_BAR_SOUND` when set, else the suite's
/// `~/.config/omynix/apps/omn-bar/sound.jsonc`.
pub fn path() -> Option<PathBuf> {
    path_from(std::env::var_os("OMN_BAR_SOUND"))
}

/// [`path`] with the environment override injected, so it is testable without mutating the
/// process environment.
fn path_from(env: Option<OsString>) -> Option<PathBuf> {
    if let Some(path) = env.filter(|path| !path.is_empty()) {
        return Some(PathBuf::from(path));
    }
    rune::dirs::AppDirs::new("omynix").map(|dirs| {
        dirs.config()
            .join("apps")
            .join("omn-bar")
            .join("sound.jsonc")
    })
}

/// Reads the settings at start-up, writing the default file first when there is none.
pub fn load() -> (Config, Vec<String>) {
    let Some(path) = path() else {
        return (Config::default(), Vec::new());
    };
    match read() {
        Ok(result) => result,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let config = Config::default();
            match write_default(&path) {
                Ok(()) => (
                    config,
                    vec![format!(
                        "wrote the default sound settings to {}",
                        path.display()
                    )],
                ),
                Err(err) => (config, vec![format!("{}: {err}", path.display())]),
            }
        }
        Err(err) => (Config::default(), vec![err.to_string()]),
    }
}

/// Reads the settings, without writing anything.
pub fn read() -> std::io::Result<(Config, Vec<String>)> {
    let Some(path) = path() else {
        return Ok((Config::default(), Vec::new()));
    };
    let text = std::fs::read_to_string(&path)
        .map_err(|err| std::io::Error::new(err.kind(), format!("{}: {err}", path.display())))?;
    from_json(&text).map_err(|why| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("{}: {why}", path.display()),
        )
    })
}

fn write_default(path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, FIRST_RUN)
}

/// Parses the file, ignoring unknown keys so a richer file still loads.
pub fn from_json(text: &str) -> Result<(Config, Vec<String>), String> {
    let normalized = jsonc::normalize(text);
    let value: Value = serde_json::from_str(&normalized)
        .map_err(|err| format!("not valid JSON ({err}); keeping the last sound settings"))?;
    let Some(object) = value.as_object() else {
        return Err("the top level is not an object; keeping the last sound settings".to_owned());
    };

    let mut config = Config::default();
    let mut warnings = Vec::new();

    if let Some(value) = object.get("settings_command") {
        match command_list(value) {
            Some(command) => config.settings_command = command,
            None => warnings.push(
                "`settings_command` is not a list of non-empty strings; keeping the default command"
                    .to_owned(),
            ),
        }
    }

    Ok((config, warnings))
}

/// A command argument list, or `None` when any entry is not a non-empty string.
fn command_list(value: &Value) -> Option<Vec<String>> {
    let entries = value.as_array()?;
    let mut command = Vec::with_capacity(entries.len());
    for entry in entries {
        let text = entry.as_str()?;
        if text.is_empty() {
            return None;
        }
        command.push(text.to_owned());
    }
    Some(command)
}

/// Expands every `$HOME` in one argument, or leaves it alone when there is no home.
fn expand(arg: &str, home: Option<&str>) -> String {
    match home {
        Some(home) => arg.replace("$HOME", home),
        None => arg.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_runs_pavucontrol() {
        let config = Config::default();
        assert_eq!(config.settings_command, ["pavucontrol"]);
    }

    #[test]
    fn a_partial_file_keeps_the_default_command() {
        let (config, warnings) = from_json("{}").expect("valid JSONC");
        assert!(warnings.is_empty());
        assert_eq!(config, Config::default());
    }

    #[test]
    fn a_full_file_replaces_the_command_and_unknown_keys_are_ignored() {
        let (config, warnings) =
            from_json(r#"{"settings_command":["pavucontrol","--tab=output"],"other":true}"#)
                .expect("valid JSONC");
        assert!(warnings.is_empty());
        assert_eq!(config.settings_command, ["pavucontrol", "--tab=output"]);
    }

    #[test]
    fn an_empty_array_leaves_no_command() {
        let (config, warnings) = from_json(r#"{"settings_command":[]}"#).expect("valid JSONC");
        assert!(warnings.is_empty());
        assert!(config.command().is_none());
    }

    #[test]
    fn a_bad_shape_warns_and_keeps_the_default() {
        for text in [
            r#"{"settings_command":"pavucontrol"}"#,
            r#"{"settings_command":["pavucontrol",2]}"#,
            r#"{"settings_command":[""]}"#,
        ] {
            let (config, warnings) = from_json(text).expect("valid JSONC");
            assert_eq!(config, Config::default());
            assert_eq!(warnings.len(), 1, "{text}");
        }
    }

    #[test]
    fn a_malformed_file_is_an_error() {
        assert!(from_json("[").is_err());
        assert!(from_json("[]").is_err());
    }

    #[test]
    fn the_first_run_file_parses_cleanly() {
        let (config, warnings) = from_json(FIRST_RUN).expect("the default file is valid JSONC");
        assert!(warnings.is_empty());
        assert_eq!(config, Config::default());
    }

    #[test]
    fn home_expands_in_each_argument() {
        assert_eq!(
            expand("--config=$HOME/sound.conf", Some("/home/person")),
            "--config=/home/person/sound.conf"
        );
        assert_eq!(expand("literal", None), "literal");
    }

    #[test]
    fn the_program_is_resolved_through_the_given_path() {
        let dir = std::env::temp_dir().join(format!("omn-bar-sound-path-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("pavucontrol"), b"#!/bin/sh\n").unwrap();
        let config = Config::default();
        assert_eq!(
            config.settings_program(Some(dir.to_str().unwrap())),
            Some(dir.join("pavucontrol"))
        );
        assert!(config.settings_program(Some("/nope")).is_none());
        let (empty, _) = from_json(r#"{"settings_command":[]}"#).expect("valid JSONC");
        assert!(empty.settings_program(Some(dir.to_str().unwrap())).is_none());
        drop(std::fs::remove_dir_all(dir));
    }
}