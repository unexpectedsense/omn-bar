//! The title's names: `~/.config/omynix/apps/omn-bar/apps.jsonc`, or `$OMN_BAR_APPS`.
//!
//! The pill shows a window's `app_id` beside the time, and those ids are made for the desktop,
//! not for reading: `ai.opencode.desktop`, `org.gnome.Nautilus`. This file maps them to friendly
//! names with an ordered list of globs; the first rule that matches the whole id wins, `*` stands
//! for any run of characters, and matching ignores case. A rule may also ask for the italic
//! face with `"italic": true`; every other name stays upright.
//!
//! ```jsonc
//! {
//!   // Rules run top to bottom; put the specific ones before the general ones.
//!   "rules": [
//!     { "match": "ai.opencode.desktop", "name": "Opencode Desktop" },
//!     { "match": "*firefox*", "name": "Firefox", "italic": true }
//!   ]
//! }
//! ```
//!
//! Without a rule the name is derived from the id: a `.desktop` suffix, the domain-like segments
//! and a generic last word (`Client`, `Desktop`) drop, `-` and `_` become spaces, and each word
//! keeps its capitalisation. So `com.mitchellh.ghostty` reads `Ghostty`, `dev.zed.Zed` reads
//! `Zed`, and `ai.opencode.desktop` reads `Opencode`. A rule only needs to exist where that is
//! not the name the bar should show.

use std::path::PathBuf;

use serde_json::Value;

use crate::jsonc;

/// The file the first run writes: the shape of the rules, with the examples left as comments.
const FIRST_RUN: &str = r##"{
  // Friendly names for the centre pill's title. Rules run top to bottom and the first match
  // wins; `*` stands for any run of characters and matching ignores case, so `*firefox*`
  // covers `firefox`, `firefox-esr` and `org.mozilla.firefox`. Put a specific rule before a
  // general one. `italic` opts that name into the italic face; the rest stay upright.
  //
  // { "match": "ai.opencode.desktop", "name": "Opencode Desktop" },
  // { "match": "*firefox*", "name": "Firefox", "italic": true }
  "rules": []
}
"##;

/// Words a package id ends with that name the packaging, not the app: a rule or the segment
/// before them decides. Lowercase, since the comparison ignores case too.
const GENERIC: [&str; 7] = [
    "desktop",
    "client",
    "app",
    "application",
    "main",
    "gui",
    "bin",
];

/// One translation: a glob over the whole `app_id`, the name it shows, and whether that name
/// takes the italic face.
#[derive(Clone, Debug, PartialEq)]
struct Rule {
    pattern: String,
    name: String,
    italic: bool,
}

/// A name as the title half draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub text: String,
    /// The rule that produced this name asked for italic.
    pub italic: bool,
}

/// The rules from the file, in the order they are tried; empty until a file sets some.
#[derive(Clone, Debug, Default)]
pub struct Names {
    rules: Vec<Rule>,
}

impl Names {
    /// The name to show for `app_id`: the first matching rule, else one derived from the id.
    /// An empty id is the dash the half shows when no window has the focus.
    pub fn label(&self, app_id: &str) -> Label {
        let app_id = app_id.trim();
        if app_id.is_empty() {
            return Label {
                text: "—".to_owned(),
                italic: false,
            };
        }
        for rule in &self.rules {
            if glob_matches(&rule.pattern, app_id) {
                return Label {
                    text: rule.name.clone(),
                    italic: rule.italic,
                };
            }
        }
        Label {
            text: derive(app_id),
            italic: false,
        }
    }
}

/// `app_id` without the packaging around it: the domain-like segments, a `.desktop` suffix and
/// a generic final word go, then the remaining word is split on `-` and `_` and capitalised.
fn derive(app_id: &str) -> String {
    let without_desktop = app_id
        .len()
        .checked_sub(".desktop".len())
        .and_then(|cut| app_id.get(cut..).map(|suffix| (cut, suffix)))
        .filter(|(_, suffix)| suffix.eq_ignore_ascii_case(".desktop"))
        .map_or(app_id, |(cut, _)| &app_id[..cut]);
    let mut segments = without_desktop.rsplit('.');
    let last = segments.next().unwrap_or(without_desktop);
    let word = if GENERIC.iter().any(|word| last.eq_ignore_ascii_case(word)) {
        segments.find(|segment| !segment.is_empty()).unwrap_or(last)
    } else {
        last
    };
    let mut name = String::with_capacity(word.len());
    for part in word.split(['-', '_', ' ']).filter(|part| !part.is_empty()) {
        if !name.is_empty() {
            name.push(' ');
        }
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            name.extend(first.to_uppercase());
            name.push_str(chars.as_str());
        }
    }
    if name.is_empty() {
        "—".to_owned()
    } else {
        name
    }
}

/// Whether `pattern` matches all of `text`, ignoring case, with `*` matching any run of
/// characters. Classic backtracking: remember the last `*` and how much it had eaten, and let it
/// eat one more character whenever the rest stops matching.
fn glob_matches(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.to_lowercase().chars().collect();
    let text: Vec<char> = text.to_lowercase().chars().collect();
    let (mut p, mut t) = (0, 0);
    let (mut star, mut resume) = (None, 0);
    while t < text.len() {
        if p < pattern.len() && pattern[p] == text[t] {
            p += 1;
            t += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some(p);
            resume = t;
            p += 1;
        } else if let Some(at) = star {
            p = at + 1;
            resume += 1;
            t = resume;
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|c| *c == '*')
}

/// The rules' path: `$OMN_BAR_APPS` when set (a test or an experiment), else the suite's
/// `~/.config/omynix/apps/omn-bar/apps.jsonc`.
pub fn path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("OMN_BAR_APPS").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(path));
    }
    rune::dirs::AppDirs::new("omynix").map(|dirs| {
        dirs.config()
            .join("apps")
            .join("omn-bar")
            .join("apps.jsonc")
    })
}

/// Reads the rules at start-up, writing the default file first when there is none.
pub fn load() -> (Names, Vec<String>) {
    let Some(path) = path() else {
        return (Names::default(), Vec::new());
    };
    match read() {
        Ok(result) => result,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => match write_default(&path) {
            Ok(()) => (
                Names::default(),
                vec![format!("wrote the default app names to {}", path.display())],
            ),
            Err(err) => (
                Names::default(),
                vec![format!("{}: {err}", path.display())],
            ),
        },
        Err(err) => (
            Names::default(),
            vec![format!("{}: {err}", path.display())],
        ),
    }
}

/// Reads the rules again, without writing anything: a file removed while the bar runs falls
/// back to the derived names and is not recreated behind the user's back.
pub fn read() -> std::io::Result<(Names, Vec<String>)> {
    let Some(path) = path() else {
        return Ok((Names::default(), Vec::new()));
    };
    let text = std::fs::read_to_string(&path)
        .map_err(|err| std::io::Error::new(err.kind(), format!("{}: {err}", path.display())))?;
    from_jsonc(&text).map_err(|why| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("{}: {why}", path.display()),
        )
    })
}

fn write_default(path: &std::path::Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, FIRST_RUN)
}

/// The rules a JSONC document describes, with a warning for each one it had to skip.
fn from_jsonc(text: &str) -> Result<(Names, Vec<String>), String> {
    let normalized = jsonc::normalize(text);
    let value: Value = serde_json::from_str(&normalized)
        .map_err(|err| format!("not valid JSON ({err}); keeping the last names"))?;
    let Some(object) = value.as_object() else {
        return Err("the top level is not an object; keeping the last names".to_owned());
    };
    let Some(rules) = object.get("rules") else {
        return Ok((Names::default(), Vec::new()));
    };
    let Some(rules) = rules.as_array() else {
        return Ok((
            Names::default(),
            vec!["`rules` is not a list; keeping the derived names".to_owned()],
        ));
    };
    let mut names = Names::default();
    let mut warnings = Vec::new();
    for (index, rule) in rules.iter().enumerate() {
        let number = index + 1;
        let Some(rule) = rule.as_object() else {
            warnings.push(format!("rule {number} is not an object; skipped"));
            continue;
        };
        let Some(pattern) = rule.get("match").and_then(Value::as_str) else {
            warnings.push(format!("rule {number} has no `match` string; skipped"));
            continue;
        };
        let Some(name) = rule.get("name").and_then(Value::as_str) else {
            warnings.push(format!("rule {number} has no `name` string; skipped"));
            continue;
        };
        let italic = match rule.get("italic") {
            None => false,
            Some(value) => match value.as_bool() {
                Some(italic) => italic,
                None => {
                    warnings.push(format!(
                        "rule {number}: `italic` is not true or false; keeping it upright"
                    ));
                    false
                }
            },
        };
        if pattern.trim().is_empty() {
            warnings.push(format!("rule {number} has an empty `match`; skipped"));
            continue;
        }
        names.rules.push(Rule {
            pattern: pattern.to_owned(),
            name: name.to_owned(),
            italic,
        });
    }
    Ok((names, warnings))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_rules(text: &str) -> Names {
        from_jsonc(text).expect("valid JSONC").0
    }

    #[test]
    fn a_rule_matches_its_glob() {
        let names = with_rules(
            r##"{"rules":[
                {"match":"ai.opencode.desktop","name":"Opencode Desktop"},
                {"match":"*firefox*","name":"Firefox"},
                {"match":"*CHROMIUM*","name":"Chromium"}
            ]}"##,
        );
        assert_eq!(names.label("ai.opencode.desktop").text, "Opencode Desktop");
        assert_eq!(names.label("firefox-esr").text, "Firefox");
        assert_eq!(names.label("org.mozilla.firefox").text, "Firefox");
        // Globs ignore case, like the ids' own capitalisation varies.
        assert_eq!(names.label("chromium-browser").text, "Chromium");
    }

    #[test]
    fn the_first_matching_rule_wins() {
        let names = with_rules(
            r##"{"rules":[
                {"match":"*opencode*","name":"Opencode Desktop"},
                {"match":"*code*","name":"Visual Studio Code"}
            ]}"##,
        );
        assert_eq!(names.label("ai.opencode.desktop").text, "Opencode Desktop");
        assert_eq!(names.label("com.visualstudio.code").text, "Visual Studio Code");
    }

    #[test]
    fn a_rule_can_ask_for_italic() {
        let names = with_rules(r##"{"rules":[{"match":"*firefox*","name":"Firefox","italic":true}]}"##);
        assert!(names.label("firefox").italic);
        assert!(with_rules("{}").label("firefox").text == "Firefox");
        assert!(!with_rules("{}").label("firefox").italic);
    }

    #[test]
    fn an_unmatched_id_is_tidied_up() {
        let names = Names::default();
        assert_eq!(names.label("com.mitchellh.ghostty").text, "Ghostty");
        assert_eq!(names.label("org.gnome.Nautilus").text, "Nautilus");
        assert_eq!(names.label("dev.zed.Zed").text, "Zed");
        assert_eq!(names.label("ai.opencode.desktop").text, "Opencode");
        assert_eq!(names.label("com.spotify.Client").text, "Spotify");
        assert_eq!(names.label("google-chrome").text, "Google Chrome");
        assert_eq!(names.label("firefox").text, "Firefox");
    }

    #[test]
    fn no_window_is_a_dash() {
        let label = Names::default().label("  ");
        assert_eq!(label.text, "—");
        assert!(!label.italic);
    }

    #[test]
    fn a_bad_rule_warns_and_is_skipped() {
        let (names, warnings) = from_jsonc(
            r##"{"rules":[
                {"match":"*broken"},
                {"name":"No pattern"},
                {"match":"firefox","name":"Firefox","italic":"yes"},
                42
            ]}"##,
        )
        .expect("valid JSONC");
        assert_eq!(names.rules.len(), 1);
        assert_eq!(warnings.len(), 4, "{warnings:?}");
        assert!(!names.rules[0].italic);
    }

    #[test]
    fn a_missing_rules_list_means_derived_names() {
        let (names, warnings) = from_jsonc(r##"{}"##).expect("valid JSONC");
        assert!(names.rules.is_empty());
        assert!(warnings.is_empty());
    }

    #[test]
    fn comments_and_trailing_commas_are_accepted() {
        let names = with_rules(
            "{\n  // a note\n  \"rules\": [\n    { \"match\": \"*firefox*\", \"name\": \"Firefox\", },\n  ],\n}",
        );
        assert_eq!(names.label("firefox").text, "Firefox");
    }

    #[test]
    fn broken_json_is_an_error() {
        let why = from_jsonc("{").expect_err("not JSON");
        assert!(why.contains("not valid JSON"), "{why}");
    }

    #[test]
    fn the_path_sits_under_the_suite() {
        let path = path().expect("a config folder");
        assert!(path.ends_with("omynix/apps/omn-bar/apps.jsonc"), "{}", path.display());
    }

    #[test]
    fn the_first_run_file_parses_cleanly() {
        let (names, warnings) = from_jsonc(FIRST_RUN).expect("the default file is valid JSONC");
        assert!(warnings.is_empty());
        assert!(names.rules.is_empty());
    }
}
