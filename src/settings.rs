//! The bar's own preferences: `~/.config/omynix/apps/omn-bar/settings.jsonc`, or
//! `$OMN_BAR_SETTINGS`.
//!
//! For now the file holds the popup border weight, flipped from the control card's
//! `Thick borders` switch:
//!
//! ```jsonc
//! {
//!   // Popup cards: a 2 pt border when true, the 1 pt one when false.
//!   "thick_borders": true
//! }
//! ```
//!
//! The file is read at start-up, written with the default on the first run, and rewritten by the
//! switch. Deleting it brings back the default, thick borders. One [`Borders`] handle is shared
//! by every display and both popup cards, so a flip shows everywhere at once without a channel.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::Value;

use crate::jsonc;

/// The border a popup card draws when the switch is on, and the thinner one when it is off.
pub const THICK_WIDTH: f32 = 2.0;
pub const THIN_WIDTH: f32 = 1.0;

/// The value a missing, unreadable or malformed file falls back to.
const DEFAULT_THICK: bool = true;

/// The shared border preference: one value for every display and both popup cards.
#[derive(Clone)]
pub struct Borders {
    thick: Arc<AtomicBool>,
    /// Where [`Borders::flip`] saves; `None` for previews and tests.
    path: Option<PathBuf>,
}

impl Borders {
    /// A handle with no file behind it, for previews and tests.
    pub fn detached(thick: bool) -> Borders {
        Borders::with_path(None, thick)
    }

    fn with_path(path: Option<PathBuf>, thick: bool) -> Borders {
        Borders {
            thick: Arc::new(AtomicBool::new(thick)),
            path,
        }
    }

    /// Whether the cards draw the thick border.
    pub fn thick(&self) -> bool {
        self.thick.load(Ordering::Relaxed)
    }

    /// The card border width this preference asks for.
    pub fn width(&self) -> f32 {
        if self.thick() {
            THICK_WIDTH
        } else {
            THIN_WIDTH
        }
    }

    /// Flips the preference, saving it when the handle has a file; returns the new value.
    pub fn flip(&self) -> bool {
        let next = !self.thick();
        self.thick.store(next, Ordering::Relaxed);
        if let Some(path) = &self.path {
            if let Err(err) = save_to(path, next) {
                eprintln!("omn-bar: settings: {}: {err}", path.display());
            }
        }
        next
    }
}

/// The file's path: `$OMN_BAR_SETTINGS` when set (a test or an experiment), else the suite's
/// `~/.config/omynix/apps/omn-bar/settings.jsonc`.
pub fn path() -> Option<PathBuf> {
    path_from(std::env::var_os("OMN_BAR_SETTINGS"))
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
            .join("settings.jsonc")
    })
}

/// Reads the preference at start-up, writing the default file first when there is none.
pub fn load() -> (Borders, Vec<String>) {
    let Some(path) = path() else {
        return (Borders::detached(DEFAULT_THICK), Vec::new());
    };
    match read_from(&path) {
        Ok((thick, warnings)) => (Borders::with_path(Some(path), thick), warnings),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let borders = Borders::with_path(Some(path.clone()), DEFAULT_THICK);
            match write_default(&path) {
                Ok(()) => (
                    borders,
                    vec![format!("wrote the default settings to {}", path.display())],
                ),
                Err(err) => (borders, vec![format!("{}: {err}", path.display())]),
            }
        }
        Err(err) => (
            Borders::with_path(Some(path), DEFAULT_THICK),
            vec![err.to_string()],
        ),
    }
}

/// Reads the setting, without writing anything.
fn read_from(path: &Path) -> std::io::Result<(bool, Vec<String>)> {
    let text = std::fs::read_to_string(path)
        .map_err(|err| std::io::Error::new(err.kind(), format!("{}: {err}", path.display())))?;
    from_json(&text).map_err(|why| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("{}: {why}", path.display()),
        )
    })
}

/// The file's body with `thick` as the saved value, comment included so the file explains itself
/// even after the switch rewrites it.
fn file_text(thick: bool) -> String {
    format!(
        "{{\n  // Popup cards: a 2 pt border when true, the 1 pt one when false.\n  \"thick_borders\": {thick}\n}}\n"
    )
}

fn write_default(path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, file_text(DEFAULT_THICK))
}

fn save_to(path: &Path, thick: bool) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, file_text(thick))
}

/// Every key read, unknown ones ignored so a richer settings file still loads.
fn from_json(text: &str) -> Result<(bool, Vec<String>), String> {
    let normalized = jsonc::normalize(text);
    let value: Value = serde_json::from_str(&normalized)
        .map_err(|err| format!("not valid JSON ({err}); keeping thick borders"))?;
    let Some(object) = value.as_object() else {
        return Err("not a JSON object; keeping thick borders".to_owned());
    };
    let mut warnings = Vec::new();
    let thick = match object.get("thick_borders") {
        None => DEFAULT_THICK,
        Some(Value::Bool(thick)) => *thick,
        Some(_) => {
            warnings.push("\"thick_borders\" is not a boolean; keeping the default".to_owned());
            DEFAULT_THICK
        }
    };
    Ok((thick, warnings))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_run_file_parses_cleanly() {
        let (thick, warnings) = from_json(&file_text(true)).expect("the default file is valid");
        assert!(warnings.is_empty());
        assert!(thick);
    }

    #[test]
    fn a_saved_false_round_trips() {
        let (thick, warnings) = from_json(&file_text(false)).expect("a valid file");
        assert!(warnings.is_empty());
        assert!(!thick);
    }

    #[test]
    fn comments_and_trailing_commas_are_accepted() {
        let (thick, warnings) =
            from_json("{ // the cards\n  \"thick_borders\": false,\n}").expect("JSONC");
        assert!(warnings.is_empty());
        assert!(!thick);
    }

    #[test]
    fn a_missing_key_keeps_thick_borders() {
        assert_eq!(from_json("{}"), Ok((true, Vec::new())));
    }

    #[test]
    fn a_non_boolean_keeps_the_default_and_warns() {
        let (thick, warnings) = from_json("{ \"thick_borders\": \"yes\" }").expect("valid JSON");
        assert!(thick);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("not a boolean"), "{}", warnings[0]);
    }

    #[test]
    fn broken_json_is_an_error() {
        let why = from_json("{").expect_err("not JSON");
        assert!(why.contains("not valid JSON"), "{why}");
    }

    #[test]
    fn the_width_follows_the_handle() {
        assert_eq!(Borders::detached(true).width(), THICK_WIDTH);
        assert_eq!(Borders::detached(false).width(), THIN_WIDTH);
    }

    #[test]
    fn flipping_a_detached_handle_only_stores_the_value() {
        let borders = Borders::detached(true);
        assert!(!borders.flip());
        assert!(!borders.thick());
        assert!(borders.flip());
        assert!(borders.thick());
    }

    #[test]
    fn flipping_a_handle_with_a_path_writes_it() {
        let path = std::env::temp_dir().join(format!("omn-bar-settings-{}.jsonc", std::process::id()));
        std::fs::write(&path, file_text(true)).expect("a temporary file");
        let borders = Borders::with_path(Some(path.clone()), true);
        assert!(!borders.flip());
        let text = std::fs::read_to_string(&path).expect("the saved file");
        assert!(text.contains("\"thick_borders\": false"), "{text}");
        assert_eq!(read_from(&path).expect("the saved file parses").0, false);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn the_env_override_wins_when_not_empty() {
        use std::ffi::OsString;

        assert_eq!(
            path_from(Some(OsString::from("/tmp/settings.jsonc"))),
            Some(PathBuf::from("/tmp/settings.jsonc"))
        );
        let fallback = path_from(Some(OsString::new())).expect("a config folder");
        assert!(
            fallback.ends_with("omynix/apps/omn-bar/settings.jsonc"),
            "{}",
            fallback.display()
        );
    }
}
