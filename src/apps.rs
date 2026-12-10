//! The title's names: `~/.config/omynix/apps/omn-bar/apps.jsonc`, or `$OMN_BAR_APPS`.
//!
//! The pill shows a window's `app_id` beside the time, and those ids are made for the desktop,
//! not for reading: `ai.opencode.desktop`, `org.gnome.Nautilus`. This file maps them to friendly
//! names with an ordered list of globs; the first rule that matches the whole id wins, `*` stands
//! for any run of characters, and matching ignores case. A rule may also ask for the italic
//! face with `"italic": true`; every other name stays upright. And a rule may name an SVG in
//! the `icons/` folder beside this file with `"icon": "opencode"`, which the title half paints
//! in its ink before the name.
//!
//! ```jsonc
//! {
//!   // Rules run top to bottom; put the specific ones before the general ones.
//!   "rules": [
//!     { "match": "ai.opencode.desktop", "name": "Opencode Desktop", "icon": "opencode" },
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

use std::path::{Path, PathBuf};

use rune::{Image, ImageCache, Waker};
use serde_json::Value;

use crate::theme::jsonc;

/// The file the first run writes: the shape of the rules, with the examples left as comments.
const FIRST_RUN: &str = r##"{
  // Friendly names for the centre pill's title. Rules run top to bottom and the first match
  // wins; `*` stands for any run of characters and matching ignores case, so `*firefox*`
  // covers `firefox`, `firefox-esr` and `org.mozilla.firefox`. Put a specific rule before a
  // general one. `italic` opts that name into the italic face; the rest stay upright.
  //
  // `icon` names an SVG in the `icons/` folder beside this file; it is tinted with the name.
  //
  // { "match": "ai.opencode.desktop", "name": "Opencode Desktop", "icon": "opencode" },
  // { "match": "*firefox*", "name": "Firefox", "italic": true }
  "rules": []
}
"##;

/// The side of a rule's icon in points: a touch larger than the title's 11.3 pt, so a themed
/// SVG reads at the same weight as the name beside it.
pub const ICON_SIZE: f32 = 13.0;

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

/// One translation: a glob over the whole `app_id`, the name it shows, whether that name takes
/// the italic face, and the SVG in `icons/` to put before it.
#[derive(Clone, Debug, PartialEq)]
struct Rule {
    pattern: String,
    name: String,
    italic: bool,
    icon: Option<String>,
}

/// A name as the title half draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub text: String,
    /// The rule that produced this name asked for italic.
    pub italic: bool,
    /// The rule's icon name, when it has one; the view resolves it against the loaded SVGs.
    pub icon: Option<String>,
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
                icon: None,
            };
        }
        for rule in &self.rules {
            if glob_matches(&rule.pattern, app_id) {
                return Label {
                    text: rule.name.clone(),
                    italic: rule.italic,
                    icon: rule.icon.clone(),
                };
            }
        }
        Label {
            text: derive(app_id),
            italic: false,
            icon: None,
        }
    }

    /// The SVGs the rules name, once each, as `(icon, path)` in rule order. The path is
    /// `icons/<icon>.svg` beside the configuration file, unless the name already ends in `.svg`.
    /// A missing file is not an error here: the view simply draws no icon for it.
    pub fn icons(&self) -> Vec<(String, PathBuf)> {
        icons_dir().map_or_else(Vec::new, |directory| self.icons_in(&directory))
    }

    /// [`Self::icons`] against an explicit folder, so the file names can be tested without a
    /// real configuration.
    fn icons_in(&self, directory: &Path) -> Vec<(String, PathBuf)> {
        let mut icons: Vec<(String, PathBuf)> = Vec::new();
        for rule in &self.rules {
            let Some(icon) = &rule.icon else {
                continue;
            };
            if icons.iter().any(|(name, _)| name == icon) {
                continue;
            }
            icons.push((icon.clone(), directory.join(icon_file(icon))));
        }
        icons
    }
}

/// The SVGs the rules name, decoded once per display so the title half can paint one without
/// reading a file on the event thread.
#[derive(Default)]
pub struct Icons {
    by_name: Vec<(String, Image)>,
    /// Keeps the waker and the decoded entries alive while a handle draws them.
    cache: Option<ImageCache>,
}

impl Icons {
    /// Decodes every icon `names` asks for at `scale`; [`read`] has already warned about any
    /// file that does not exist.
    pub fn load(&mut self, waker: Waker, scale: f32, names: &Names) {
        let cache = ImageCache::new(waker);
        self.by_name = names
            .icons()
            .into_iter()
            .filter(|(_, path)| path.is_file())
            .map(|(name, path)| (name, cache.file(path, ICON_SIZE, scale)))
            .collect();
        self.cache = Some(cache);
    }

    /// The drawing a rule named, if it loaded.
    pub fn get(&self, icon: Option<&str>) -> Option<&Image> {
        let icon = icon?;
        self.by_name
            .iter()
            .find(|(name, _)| name == icon)
            .map(|(_, image)| image)
    }
}

/// The file a rule's icon names: `<icon>.svg`, unless the name already carries the extension.
fn icon_file(icon: &str) -> String {
    if icon.ends_with(".svg") {
        icon.to_owned()
    } else {
        format!("{icon}.svg")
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

/// The folder beside the configuration file that holds the rules' SVGs.
fn icons_dir() -> Option<PathBuf> {
    path().and_then(|file| file.parent().map(|parent| parent.join("icons")))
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
    let (names, mut warnings) = from_jsonc(&text).map_err(|why| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("{}: {why}", path.display()),
        )
    })?;
    // One warning per rule read, not per display: every bar otherwise reports the same
    // missing drawing when it rasterizes its own copy.
    for (name, file) in names.icons() {
        if !file.is_file() {
            warnings.push(format!(
                "`{name}` names no icon; expected {}",
                file.display()
            ));
        }
    }
    Ok((names, warnings))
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
        let icon = match rule.get("icon") {
            None => None,
            Some(value) => match value.as_str() {
                Some(icon) if !icon.trim().is_empty() => Some(icon.to_owned()),
                Some(_) => {
                    warnings.push(format!("rule {number} has an empty `icon`; skipped it"));
                    None
                }
                None => {
                    warnings.push(format!("rule {number}: `icon` is not a string; skipped it"));
                    None
                }
            },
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
            icon,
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
    fn a_rule_carries_its_icon() {
        let names = with_rules(
            r##"{"rules":[
                {"match":"*firefox*","name":"Firefox","icon":"firefox"},
                {"match":"dev.zed.Zed","name":"Zed"}
            ]}"##,
        );
        assert_eq!(names.label("firefox").icon.as_deref(), Some("firefox"));
        assert_eq!(names.label("dev.zed.Zed").icon, None);
        assert_eq!(names.label("com.mitchellh.ghostty").icon, None);
    }

    #[test]
    fn each_icon_name_becomes_one_file_in_the_icons_folder() {
        let names = with_rules(
            r##"{"rules":[
                {"match":"*firefox*","name":"Firefox","icon":"firefox"},
                {"match":"*mozilla*","name":"Firefox again","icon":"firefox"},
                {"match":"dev.zed.Zed","name":"Zed","icon":"zed.svg"}
            ]}"##,
        );
        let icons = names.icons_in(Path::new("/cfg/icons"));
        assert_eq!(icons.len(), 2, "{icons:?}");
        assert_eq!(icons[0].0, "firefox");
        assert_eq!(icons[0].1, Path::new("/cfg/icons/firefox.svg"));
        assert_eq!(icons[1].1, Path::new("/cfg/icons/zed.svg"));
    }

    #[test]
    fn a_bad_icon_warns_and_is_ignored() {
        let (names, warnings) = from_jsonc(
            r##"{"rules":[
                {"match":"a","name":"A","icon":42},
                {"match":"b","name":"B","icon":"  "}
            ]}"##,
        )
        .expect("valid JSONC");
        assert_eq!(names.rules.len(), 2);
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(names.rules.iter().all(|rule| rule.icon.is_none()));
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
