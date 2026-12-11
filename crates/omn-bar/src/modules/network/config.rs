//! The network panel's settings: `~/.config/omynix/apps/omn-bar/network.jsonc`, or
//! `$OMN_BAR_NETWORK`.
//!
//! Right now the file only names a command reserved for a future "Advanced…" link; the
//! panel's footer opens the built-in details view instead.
//!
//! ```jsonc
//! {
//!   "advanced_command": ["rio", "-e", "wifitui", "--theme=$HOME/.config/wifitui/theme.toml"]
//! }
//! ```
//!
//! It is read as JSONC through [`crate::theme::jsonc::normalize`]. An unknown key is ignored, a bad
//! command shape warns and keeps the default, and the first run writes the documented file.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::Value;

use crate::theme::jsonc;

/// The command a future "Advanced…" link runs when the file does not replace it.
const DEFAULT_COMMAND: [&str; 4] = [
    "rio",
    "-e",
    "wifitui",
    "--theme=$HOME/.config/wifitui/theme.toml",
];

/// The file the first run writes, with a note on the one choice.
const FIRST_RUN: &str = r##"{
  // A command reserved for a future "Advanced…" link. The footer no longer runs it;
  // an empty list simply leaves no command. "$HOME" expands when it runs.
  "advanced_command": ["rio", "-e", "wifitui", "--theme=$HOME/.config/wifitui/theme.toml"]
}
"##;

/// The panel's settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub advanced_command: Vec<String>,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            advanced_command: DEFAULT_COMMAND.iter().map(|arg| (*arg).to_owned()).collect(),
        }
    }
}

impl Config {
    /// The configured command with `$HOME` expanded, or `None` when the list is empty.
    pub fn command(&self) -> Option<Vec<String>> {
        if self.advanced_command.is_empty() {
            return None;
        }
        let home = std::env::var("HOME").ok();
        Some(
            self.advanced_command
                .iter()
                .map(|arg| expand(arg, home.as_deref()))
                .collect(),
        )
    }
}

/// The file's path: `$OMN_BAR_NETWORK` when set (a test or an experiment), else the suite's
/// `~/.config/omynix/apps/omn-bar/network.jsonc`.
pub fn path() -> Option<PathBuf> {
    path_from(std::env::var_os("OMN_BAR_NETWORK"))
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
            .join("network.jsonc")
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
                        "wrote the default network settings to {}",
                        path.display()
                    )],
                ),
                Err(err) => (config, vec![format!("{}: {err}", path.display())]),
            }
        }
        Err(err) => (Config::default(), vec![err.to_string()]),
    }
}

/// Reads the settings, without writing anything. A missing file is `NotFound`, so the caller
/// decides whether that means "write the defaults" (start-up) or "use the built-in settings"
/// (the watcher, which never recreates a file the user removed).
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

/// What the watcher compares to notice a write: the file's modification time and length, or
/// `None` while it is missing.
pub fn stamp(path: Option<&Path>) -> Option<(SystemTime, u64)> {
    let meta = std::fs::metadata(path?).ok()?;
    Some((meta.modified().ok()?, meta.len()))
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
        .map_err(|err| format!("not valid JSON ({err}); keeping the last network settings"))?;
    let Some(object) = value.as_object() else {
        return Err("the top level is not an object; keeping the last network settings".to_owned());
    };

    let mut config = Config::default();
    let mut warnings = Vec::new();

    if let Some(value) = object.get("advanced_command") {
        match command_list(value) {
            Some(command) => config.advanced_command = command,
            None => warnings.push(
                "`advanced_command` is not a list of non-empty strings; keeping the default command"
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
    fn the_default_runs_the_advanced_tui() {
        let config = Config::default();
        assert_eq!(config.advanced_command, [
            "rio",
            "-e",
            "wifitui",
            "--theme=$HOME/.config/wifitui/theme.toml",
        ]);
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
            from_json(r#"{"advanced_command":["kitty","wifitui"],"other":true}"#)
                .expect("valid JSONC");
        assert!(warnings.is_empty());
        assert_eq!(config.advanced_command, ["kitty", "wifitui"]);
    }

    #[test]
    fn an_empty_array_leaves_no_command() {
        let (config, warnings) = from_json(r#"{"advanced_command":[]}"#).expect("valid JSONC");
        assert!(warnings.is_empty());
        assert!(config.command().is_none());
    }

    #[test]
    fn a_bad_shape_warns_and_keeps_the_default() {
        for text in [
            r#"{"advanced_command":"rio"}"#,
            r#"{"advanced_command":["rio",2]}"#,
            r#"{"advanced_command":[""]}"#,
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
    fn home_expands_in_each_argument() {
        let expanded = expand(
            "--theme=$HOME/.config/wifitui/theme.toml",
            Some("/home/person"),
        );
        assert_eq!(expanded, "--theme=/home/person/.config/wifitui/theme.toml");
        assert_eq!(expand("literal", None), "literal");
        assert_eq!(expand("$HOME/bin", None), "$HOME/bin");
    }

    #[test]
    fn the_first_run_file_parses_cleanly() {
        let (config, warnings) = from_json(FIRST_RUN).expect("the default file is valid JSONC");
        assert!(warnings.is_empty());
        assert_eq!(config, Config::default());
    }
}
