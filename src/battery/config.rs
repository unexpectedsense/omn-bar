//! The battery's signal settings: `~/.config/omynix/apps/omn-bar/battery.jsonc`, or
//! `$OMN_BAR_BATTERY`.
//!
//! The file picks the palette tokens that colour the battery and the rules that blink it while
//! discharging:
//!
//! ```jsonc
//! {
//!   "ink": "base",
//!   "fill": "accent",
//!   "ink_alpha": 0.75,
//!   "blink": [
//!     { "at": 20, "period": 2.0, "opacity": 0.35 },
//!     { "at": 10, "period": 1.0, "opacity": 0.18 }
//!   ]
//! }
//! ```
//!
//! It is read as JSONC through [`crate::jsonc::normalize`]. A missing key keeps its default, an
//! unknown token warns and keeps the default, and the first run writes the documented file.

// The loader is wired into `main` by the task that loads `battery.jsonc`; remove this then.
#![allow(dead_code)]

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rune::Color;
use serde_json::Value;

use crate::{jsonc, palette};

/// The ink's alpha multiplier when the file does not set one.
const DEFAULT_INK_ALPHA: f32 = 0.75;
/// The dim point of a blink rule when the file does not set one.
const DEFAULT_BLINK_OPACITY: f32 = 0.35;
/// Bounds that keep a typo from making the battery invisible or the blink a strobe.
const MIN_INK_ALPHA: f32 = 0.1;
const MAX_INK_ALPHA: f32 = 1.0;
const MIN_PERIOD: f32 = 0.3;
const MAX_PERIOD: f32 = 60.0;

/// The file the first run writes, with a note on every choice.
const FIRST_RUN: &str = r##"{
  // Palette token for the outline, the terminal and the bolt stroke:
  // "base", "accent", "variant" or "heading".
  "ink": "base",

  // Palette token for the capacity fill. Same tokens as "ink".
  "fill": "accent",

  // Multiplies the ink token's own alpha. 1.0 is fully opaque.
  "ink_alpha": 0.75,

  // While discharging, blink at or below each capacity. The lowest matching
  // threshold wins; "period" is seconds per cycle and "opacity" is the dim
  // point of the loop (and the static point under reduced motion).
  "blink": [
    { "at": 20, "period": 2.0, "opacity": 0.35 },
    { "at": 10, "period": 1.0, "opacity": 0.18 }
  ]
}
"##;

/// A colour named in `colors.jsonc`, resolved when the battery is drawn.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Token {
    Base,
    Accent,
    Variant,
    Heading,
}

impl Token {
    /// The token a file names, case-insensitively.
    pub fn parse(text: &str) -> Option<Token> {
        match text.to_ascii_lowercase().as_str() {
            "base" => Some(Token::Base),
            "accent" => Some(Token::Accent),
            "variant" => Some(Token::Variant),
            "heading" => Some(Token::Heading),
            _ => None,
        }
    }

    /// The token's colour in one resolved palette.
    pub fn color(self, colors: &palette::Colors) -> Color {
        match self {
            Token::Base => colors.base,
            Token::Accent => colors.accent,
            Token::Variant => colors.variant,
            Token::Heading => colors.heading,
        }
    }

    /// The token's file name, for a warning.
    fn name(self) -> &'static str {
        match self {
            Token::Base => "base",
            Token::Accent => "accent",
            Token::Variant => "variant",
            Token::Heading => "heading",
        }
    }
}

/// One low-charge rule: at or below `at` percent, loop between `opacity` and 1.0 with `period`
/// seconds per cycle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blink {
    pub at: u8,
    pub period: f32,
    pub opacity: f32,
}

/// The battery's signal settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub ink: Token,
    pub fill: Token,
    pub ink_alpha: f32,
    pub blink: Vec<Blink>,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            ink: Token::Base,
            fill: Token::Accent,
            ink_alpha: DEFAULT_INK_ALPHA,
            blink: vec![
                Blink { at: 20, period: 2.0, opacity: 0.35 },
                Blink { at: 10, period: 1.0, opacity: 0.18 },
            ],
        }
    }
}

/// The file's path: `$OMN_BAR_BATTERY` when set (a test or an experiment), else the suite's
/// `~/.config/omynix/apps/omn-bar/battery.jsonc`.
pub fn path() -> Option<PathBuf> {
    path_from(std::env::var_os("OMN_BAR_BATTERY"))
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
            .join("battery.jsonc")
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
                        "wrote the default battery settings to {}",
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
        .map_err(|err| format!("not valid JSON ({err}); keeping the last battery settings"))?;
    let Some(object) = value.as_object() else {
        return Err("the top level is not an object; keeping the last battery settings".to_owned());
    };

    let mut config = Config::default();
    let mut warnings = Vec::new();

    if let Some(value) = object.get("ink") {
        config.ink = token(value, "ink", config.ink, &mut warnings);
    }
    if let Some(value) = object.get("fill") {
        config.fill = token(value, "fill", config.fill, &mut warnings);
    }
    if let Some(value) = object.get("ink_alpha") {
        match value.as_f64() {
            Some(alpha) => {
                config.ink_alpha = (alpha as f32).clamp(MIN_INK_ALPHA, MAX_INK_ALPHA);
            }
            None => warnings.push("`ink_alpha` is not a number; keeping 0.75".to_owned()),
        }
    }
    match object.get("blink") {
        None => {}
        Some(Value::Array(entries)) => {
            let mut blink = Vec::with_capacity(entries.len());
            for entry in entries {
                if let Some(rule) = blink_entry(entry, &mut warnings) {
                    blink.push(rule);
                }
            }
            config.blink = blink;
        }
        Some(_) => warnings.push("`blink` is not a list; keeping the default rules".to_owned()),
    }

    Ok((config, warnings))
}

/// One token key, or `default` with a warning when the file's value is not a known token.
fn token(value: &Value, key: &str, default: Token, warnings: &mut Vec<String>) -> Token {
    let Some(text) = value.as_str() else {
        warnings.push(format!(
            "`{key}` is not a string; keeping `{}`",
            default.name()
        ));
        return default;
    };
    Token::parse(text).unwrap_or_else(|| {
        warnings.push(format!(
            "`{key}`: `{text}` is not base, accent, variant or heading; keeping `{}`",
            default.name()
        ));
        default
    })
}

/// One blink rule, or `None` with a warning when the entry cannot be used.
fn blink_entry(value: &Value, warnings: &mut Vec<String>) -> Option<Blink> {
    let Some(object) = value.as_object() else {
        warnings.push("a `blink` entry is not an object; skipping it".to_owned());
        return None;
    };
    let at = match object.get("at").and_then(Value::as_u64) {
        Some(at) if at <= 100 => at as u8,
        Some(_) => {
            warnings.push("a `blink` entry has an `at` outside 0..=100; skipping it".to_owned());
            return None;
        }
        None => {
            warnings.push("a `blink` entry has no integer `at`; skipping it".to_owned());
            return None;
        }
    };
    let period = match object.get("period").and_then(Value::as_f64) {
        Some(period) if period.is_finite() && period > 0.0 => {
            (period as f32).clamp(MIN_PERIOD, MAX_PERIOD)
        }
        Some(_) => {
            warnings.push("a `blink` entry has a non-positive `period`; skipping it".to_owned());
            return None;
        }
        None => {
            warnings.push("a `blink` entry has no numeric `period`; skipping it".to_owned());
            return None;
        }
    };
    let opacity = match object.get("opacity") {
        None => DEFAULT_BLINK_OPACITY,
        Some(value) => match value.as_f64() {
            Some(opacity) => (opacity as f32).clamp(0.0, 1.0),
            None => {
                warnings.push(
                    "a `blink` entry has a non-numeric `opacity`; using 0.35".to_owned(),
                );
                DEFAULT_BLINK_OPACITY
            }
        },
    };
    Some(Blink { at, period, opacity })
}

/// The rule that applies at `capacity`: the smallest matching `at`, or the first listed on a tie.
pub fn blink_rule(capacity: u8, config: &Config) -> Option<Blink> {
    let mut best = None;
    for rule in &config.blink {
        if capacity <= rule.at && best.is_none_or(|best: Blink| rule.at < best.at) {
            best = Some(*rule);
        }
    }
    best
}

/// Warns when the two tokens resolve to the same colour in either theme, since the bolt stroke
/// would disappear over the capacity fill. The configuration is still used.
pub fn contrast_warning(config: &Config, palette: &palette::Palette) -> Option<String> {
    for (name, dark) in [("light", false), ("dark", true)] {
        let colors = palette.colors(dark);
        if config.ink.color(&colors) == config.fill.color(&colors) {
            return Some(format!(
                "the battery's `ink` and `fill` both resolve to the same colour in the {name} theme; the bolt may vanish over the fill"
            ));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::Palette;
    use rune::Color;

    #[test]
    fn the_defaults_are_base_accent_and_two_blink_rules() {
        let config = Config::default();
        assert_eq!(config.ink, Token::Base);
        assert_eq!(config.fill, Token::Accent);
        assert_eq!(config.ink_alpha, 0.75);
        assert_eq!(config.blink, vec![
            Blink { at: 20, period: 2.0, opacity: 0.35 },
            Blink { at: 10, period: 1.0, opacity: 0.18 },
        ]);
    }

    #[test]
    fn a_full_file_sets_every_field_and_tokens_ignore_case() {
        let (config, warnings) = from_json(r#"{
            "ink": "Heading", "fill": "variant", "ink_alpha": 0.5,
            "blink": [{ "at": 30, "period": 4.0, "opacity": 0.4 }]
        }"#).expect("valid JSONC");
        assert!(warnings.is_empty());
        assert_eq!(config.ink, Token::Heading);
        assert_eq!(config.fill, Token::Variant);
        assert_eq!(config.ink_alpha, 0.5);
        assert_eq!(config.blink, vec![Blink { at: 30, period: 4.0, opacity: 0.4 }]);
    }

    #[test]
    fn a_partial_file_keeps_its_defaults_and_empty_blink_disables_it() {
        let (config, warnings) = from_json(r#"{"fill":"variant"}"#).expect("valid JSONC");
        assert!(warnings.is_empty());
        assert_eq!(config.ink, Token::Base);
        assert_eq!(config.fill, Token::Variant);
        assert_eq!(config.blink, Config::default().blink);

        let (config, warnings) = from_json(r#"{"blink":[]}"#).expect("valid JSONC");
        assert!(warnings.is_empty());
        assert!(config.blink.is_empty());

        let (config, warnings) = from_json(r#"{"blink":"often"}"#).expect("valid JSONC");
        assert_eq!(config.blink, Config::default().blink);
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn ink_alpha_is_clamped() {
        let (config, warnings) = from_json(r#"{"ink_alpha":0.0}"#).expect("valid JSONC");
        assert_eq!(config.ink_alpha, 0.1);
        assert!(warnings.is_empty());

        let (config, warnings) = from_json(r#"{"ink_alpha":2.0}"#).expect("valid JSONC");
        assert_eq!(config.ink_alpha, 1.0);
        assert!(warnings.is_empty());
    }

    #[test]
    fn a_bad_token_or_alpha_warns_and_keeps_the_default() {
        let (config, warnings) =
            from_json(r#"{"ink":"teal","fill":3,"ink_alpha":"half"}"#).expect("valid JSONC");
        assert_eq!(config, Config::default());
        assert_eq!(warnings.len(), 3);
    }

    #[test]
    fn invalid_blink_entries_are_skipped_and_values_are_clamped() {
        let (config, warnings) = from_json(r#"{"blink":[
            {"at":101,"period":2.0},
            {"at":10},
            {"at":10,"period":-1},
            {"at":10,"period":0.1,"opacity":-1},
            {"at":20,"period":100,"opacity":2},
            {"at":30,"period":3.0,"opacity":"dim"},
            {"at":40,"period":3.0}
        ]}"#).expect("valid JSONC");
        assert_eq!(config.blink, vec![
            Blink { at: 10, period: 0.3, opacity: 0.0 },
            Blink { at: 20, period: 60.0, opacity: 1.0 },
            Blink { at: 30, period: 3.0, opacity: 0.35 },
            Blink { at: 40, period: 3.0, opacity: 0.35 },
        ]);
        assert_eq!(warnings.len(), 4);
    }

    #[test]
    fn the_lowest_matching_threshold_wins() {
        let config = Config::default();
        assert_eq!(blink_rule(21, &config), None);
        assert_eq!(blink_rule(20, &config), Some(Blink { at: 20, period: 2.0, opacity: 0.35 }));
        assert_eq!(blink_rule(11, &config), Some(Blink { at: 20, period: 2.0, opacity: 0.35 }));
        assert_eq!(blink_rule(10, &config), Some(Blink { at: 10, period: 1.0, opacity: 0.18 }));
        assert_eq!(blink_rule(0, &config), Some(Blink { at: 10, period: 1.0, opacity: 0.18 }));

        let tied = Config {
            blink: vec![
                Blink { at: 10, period: 1.0, opacity: 0.1 },
                Blink { at: 10, period: 2.0, opacity: 0.2 },
            ],
            ..Config::default()
        };
        assert_eq!(blink_rule(5, &tied), Some(Blink { at: 10, period: 1.0, opacity: 0.1 }));
    }

    #[test]
    fn each_token_resolves_to_its_palette_colour() {
        let palette = Palette {
            base: Some(Color::WHITE),
            accent: Some(Color::BLACK),
            variant: Some(Color::WHITE.alpha(0.5)),
            heading: Some(Color::BLACK.alpha(0.5)),
            ..Palette::default()
        };
        let colors = palette.colors(true);
        assert_eq!(Token::Base.color(&colors), colors.base);
        assert_eq!(Token::Accent.color(&colors), colors.accent);
        assert_eq!(Token::Variant.color(&colors), colors.variant);
        assert_eq!(Token::Heading.color(&colors), colors.heading);
    }

    #[test]
    fn contrast_compares_resolved_colours_in_both_themes() {
        let palette = Palette { base: Some(Color::WHITE), ..Palette::default() };
        let heading = Config { ink: Token::Base, fill: Token::Heading, ..Config::default() };
        assert!(contrast_warning(&heading, &palette).is_some(), "heading falls back to base");

        let palette = Palette {
            base: Some(Color::WHITE),
            accent: Some(Color::WHITE),
            ..Palette::default()
        };
        assert!(contrast_warning(&Config::default(), &palette).is_some());

        let palette = Palette {
            base: Some(Color::WHITE),
            accent: Some(Color::BLACK),
            ..Palette::default()
        };
        assert!(contrast_warning(&Config::default(), &palette).is_none());
    }

    #[test]
    fn the_first_run_file_parses_cleanly() {
        let (config, warnings) = from_json(FIRST_RUN).expect("the default file is valid JSONC");
        assert!(warnings.is_empty());
        assert_eq!(config, Config::default());
    }

    #[test]
    fn the_env_override_wins_when_not_empty() {
        use std::ffi::OsString;

        assert_eq!(
            path_from(Some(OsString::from("/tmp/battery.jsonc"))),
            Some(PathBuf::from("/tmp/battery.jsonc"))
        );
        let fallback = path_from(Some(OsString::new())).expect("a config folder");
        assert!(fallback.ends_with("omynix/apps/omn-bar/battery.jsonc"), "{}", fallback.display());
    }

    #[test]
    fn the_path_sits_under_the_suite() {
        let path = path().expect("a config folder");
        assert!(path.ends_with("omynix/apps/omn-bar/battery.jsonc"), "{}", path.display());
    }

    #[test]
    fn broken_json_is_an_error() {
        let why = from_json("{").expect_err("not JSON");
        assert!(why.contains("not valid JSON"), "{why}");
    }
}
