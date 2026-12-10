//! The bar's own preferences: `~/.config/omynix/apps/omn-bar/settings.jsonc`, or
//! `$OMN_BAR_SETTINGS`.
//!
//! The file holds the popup border weight (the control card's `Thick borders` switch) and the
//! language (`"auto"` or a catalog code):
//!
//! ```jsonc
//! {
//!   // Popup cards: a 2 pt border when true, the 1 pt one when false.
//!   "thick_borders": true,
//!   // "auto" follows the system locale; any code in lang/ selects that catalog.
//!   "language": "auto"
//! }
//! ```
//!
//! The file is read at start-up, written with the defaults on the first run, and rewritten by the
//! switch or the selector. Deleting it brings back both defaults. One [`Borders`] handle is
//! shared by every display and both popup cards, so a flip shows everywhere at once without a
//! channel; [`Language`] shares the same file and the same value.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::Value;

use crate::theme::jsonc;

/// The border a popup card draws when the switch is on, and the thinner one when it is off.
pub const THICK_WIDTH: f32 = 2.0;
pub const THIN_WIDTH: f32 = 1.0;

/// The value a missing, unreadable or malformed file falls back to.
const DEFAULT_THICK: bool = true;
/// Following the system locale is the default language setting.
pub const DEFAULT_LANGUAGE: &str = "auto";

/// The shared border preference: one value for every display and both popup cards.
#[derive(Clone)]
pub struct Borders {
    thick: Arc<AtomicBool>,
    /// The language setting shared with [`Borders::language`].
    language: Arc<RwLock<String>>,
    /// Where [`Borders::flip`] and [`Language::set`] save; `None` for previews and tests.
    path: Option<PathBuf>,
}

impl Borders {
    /// A handle with no file behind it, for previews and tests.
    pub fn detached(thick: bool) -> Borders {
        Borders::with_path(None, thick, DEFAULT_LANGUAGE)
    }

    fn with_path(path: Option<PathBuf>, thick: bool, language: &str) -> Borders {
        Borders {
            thick: Arc::new(AtomicBool::new(thick)),
            language: Arc::new(RwLock::new(language.to_owned())),
            path,
        }
    }

    /// The language setting, sharing this handle's saved value.
    pub fn language(&self) -> Language {
        Language {
            setting: Arc::clone(&self.language),
            thick: Arc::clone(&self.thick),
            path: self.path.clone(),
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
            let language = self
                .language
                .read()
                .unwrap_or_else(|err| err.into_inner())
                .clone();
            if let Err(err) = save_to(path, next, &language) {
                eprintln!("omn-bar: settings: {}: {err}", path.display());
            }
        }
        next
    }
}

/// The saved language: `"auto"` follows the locale, any other code names a catalog.
#[derive(Clone)]
pub struct Language {
    setting: Arc<RwLock<String>>,
    /// The border weight to keep when [`Language::set`] rewrites the shared file.
    thick: Arc<AtomicBool>,
    path: Option<PathBuf>,
}

impl Language {
    /// A handle with no file behind it, for tests.
    #[cfg(test)]
    pub fn detached(setting: &str) -> Language {
        Language {
            setting: Arc::new(RwLock::new(setting.to_owned())),
            thick: Arc::new(AtomicBool::new(DEFAULT_THICK)),
            path: None,
        }
    }

    /// The saved setting: `"auto"` or a catalog code.
    pub fn setting(&self) -> String {
        self.setting
            .read()
            .unwrap_or_else(|err| err.into_inner())
            .clone()
    }

    /// Saves a new setting, keeping the border weight in the same file.
    pub fn set(&self, code: &str) {
        *self
            .setting
            .write()
            .unwrap_or_else(|err| err.into_inner()) = code.to_owned();
        if let Some(path) = &self.path {
            let thick = self.thick.load(Ordering::Relaxed);
            if let Err(err) = save_to(path, thick, code) {
                eprintln!("omn-bar: settings: {}: {err}", path.display());
            }
        }
    }

    /// Takes a value read from the file without writing it back, so an external edit shows.
    pub fn remember(&self, code: &str) {
        *self
            .setting
            .write()
            .unwrap_or_else(|err| err.into_inner()) = code.to_owned();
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
        Ok((thick, language, warnings)) => {
            (Borders::with_path(Some(path), thick, &language), warnings)
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let borders =
                Borders::with_path(Some(path.clone()), DEFAULT_THICK, DEFAULT_LANGUAGE);
            match write_default(&path) {
                Ok(()) => (
                    borders,
                    vec![format!("wrote the default settings to {}", path.display())],
                ),
                Err(err) => (borders, vec![format!("{}: {err}", path.display())]),
            }
        }
        Err(err) => (
            Borders::with_path(Some(path), DEFAULT_THICK, DEFAULT_LANGUAGE),
            vec![err.to_string()],
        ),
    }
}

/// The saved language, read without writing anything; `None` when there is no file yet.
pub fn read_language() -> Option<String> {
    path().and_then(|path| read_from(&path).ok().map(|(_, language, _)| language))
}

/// Reads the setting, without writing anything.
fn read_from(path: &Path) -> std::io::Result<(bool, String, Vec<String>)> {
    let text = std::fs::read_to_string(path)
        .map_err(|err| std::io::Error::new(err.kind(), format!("{}: {err}", path.display())))?;
    from_json(&text).map_err(|why| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("{}: {why}", path.display()),
        )
    })
}

/// The file's body with `thick` and `language` as the saved values, comments included so the
/// file explains itself even after the switch or the selector rewrites it.
fn file_text(thick: bool, language: &str) -> String {
    let language = serde_json::to_string(language).unwrap_or_else(|_| "\"auto\"".to_owned());
    format!(
        "{{\n  // Popup cards: a 2 pt border when true, the 1 pt one when false.\n  \"thick_borders\": {thick},\n  // \"auto\" follows the system locale; any code in lang/ selects that catalog.\n  \"language\": {language}\n}}\n"
    )
}

fn write_default(path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, file_text(DEFAULT_THICK, DEFAULT_LANGUAGE))
}

fn save_to(path: &Path, thick: bool, language: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, file_text(thick, language))
}

/// Every key read, unknown ones ignored so a richer settings file still loads.
fn from_json(text: &str) -> Result<(bool, String, Vec<String>), String> {
    let normalized = jsonc::normalize(text);
    let value: Value = serde_json::from_str(&normalized)
        .map_err(|err| format!("not valid JSON ({err}); keeping the settings"))?;
    let Some(object) = value.as_object() else {
        return Err("not a JSON object; keeping the settings".to_owned());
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
    let language = match object.get("language") {
        None => DEFAULT_LANGUAGE.to_owned(),
        Some(Value::String(code)) if !code.trim().is_empty() => code.trim().to_owned(),
        Some(_) => {
            warnings.push(format!(
                "\"language\" is not a non-empty string; using \"{DEFAULT_LANGUAGE}\""
            ));
            DEFAULT_LANGUAGE.to_owned()
        }
    };
    Ok((thick, language, warnings))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_run_file_parses_cleanly() {
        let (thick, language, warnings) =
            from_json(&file_text(true, DEFAULT_LANGUAGE)).expect("the default file is valid");
        assert!(warnings.is_empty());
        assert!(thick);
        assert_eq!(language, DEFAULT_LANGUAGE);
    }

    #[test]
    fn a_saved_false_round_trips() {
        let (thick, _language, warnings) =
            from_json(&file_text(false, DEFAULT_LANGUAGE)).expect("a valid file");
        assert!(warnings.is_empty());
        assert!(!thick);
    }

    #[test]
    fn comments_and_trailing_commas_are_accepted() {
        let (thick, language, warnings) =
            from_json("{ // the cards\n  \"thick_borders\": false,\n}").expect("JSONC");
        assert!(warnings.is_empty());
        assert!(!thick);
        assert_eq!(language, DEFAULT_LANGUAGE);
    }

    #[test]
    fn a_missing_key_keeps_thick_borders() {
        assert_eq!(
            from_json("{}"),
            Ok((true, DEFAULT_LANGUAGE.to_owned(), Vec::new()))
        );
    }

    #[test]
    fn a_non_boolean_keeps_the_default_and_warns() {
        let (thick, _language, warnings) =
            from_json("{ \"thick_borders\": \"yes\" }").expect("valid JSON");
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
        std::fs::write(&path, file_text(true, DEFAULT_LANGUAGE)).expect("a temporary file");
        let borders = Borders::with_path(Some(path.clone()), true, DEFAULT_LANGUAGE);
        assert!(!borders.flip());
        let text = std::fs::read_to_string(&path).expect("the saved file");
        assert!(text.contains("\"thick_borders\": false"), "{text}");
        assert!(!read_from(&path).expect("the saved file parses").0);
        drop(std::fs::remove_file(&path));
    }

    #[test]
    fn the_default_language_is_auto() {
        assert_eq!(
            from_json("{}"),
            Ok((true, DEFAULT_LANGUAGE.to_owned(), Vec::new()))
        );
    }

    #[test]
    fn a_saved_language_round_trips() {
        let (thick, language, warnings) =
            from_json(&file_text(true, "es")).expect("a valid file");
        assert!(thick);
        assert_eq!(language, "es");
        assert!(warnings.is_empty());
    }

    #[test]
    fn a_non_string_language_keeps_auto_and_warns() {
        let (_thick, language, warnings) =
            from_json("{ \"language\": 3 }").expect("valid JSON");
        assert_eq!(language, DEFAULT_LANGUAGE);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("language"), "{}", warnings[0]);
    }

    #[test]
    fn flipping_borders_keeps_the_saved_language() {
        let path = std::env::temp_dir().join(format!(
            "omn-bar-settings-lang-flip-{}.jsonc",
            std::process::id()
        ));
        std::fs::write(&path, file_text(true, "es")).expect("a temporary file");
        let borders = Borders::with_path(Some(path.clone()), true, "es");
        assert!(!borders.flip());
        let (thick, language, _warnings) = read_from(&path).expect("the saved file parses");
        assert!(!thick);
        assert_eq!(language, "es");
        drop(std::fs::remove_file(&path));
    }

    #[test]
    fn changing_the_language_keeps_thick_borders() {
        let path = std::env::temp_dir().join(format!(
            "omn-bar-settings-lang-set-{}.jsonc",
            std::process::id()
        ));
        std::fs::write(&path, file_text(false, DEFAULT_LANGUAGE)).expect("a temporary file");
        let borders = Borders::with_path(Some(path.clone()), false, DEFAULT_LANGUAGE);
        let language = borders.language();
        assert_eq!(language.setting(), DEFAULT_LANGUAGE);
        language.set("es");
        assert_eq!(language.setting(), "es");
        let (thick, saved, _warnings) = read_from(&path).expect("the saved file parses");
        assert!(!thick, "the language must not reset the border weight");
        assert_eq!(saved, "es");
        drop(std::fs::remove_file(&path));
    }

    #[test]
    fn a_detached_language_only_stores_the_value() {
        let language = Language::detached(DEFAULT_LANGUAGE);
        language.set("es");
        assert_eq!(language.setting(), "es");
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
