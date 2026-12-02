//! `items.jsonc`: the items each region draws, read from the suite's config folder.
//!
//! The file is the bar's extension point: a region (`left`, `center`, `right`) takes a list of
//! items, and each item names a drawing (`builtin` for one compiled into the bar, `svg` for a
//! path of your own), its size, the command a click runs and an optional tooltip. It is JSONC:
//! `//` and `/* */` comments and trailing commas are accepted, since it is meant to be edited.
//!
//! ```jsonc
//! {
//!   "left": [
//!     { "builtin": "clock-4", "on_click": ["gnome-clocks"], "tooltip": "Relojes" }
//!   ],
//!   "right": [
//!     { "svg": "~/icons/battery.svg", "size": 15, "ink": "accent",
//!       "on_click": ["gnome-power-statistics"] }
//!   ]
//! }
//! ```
//!
//! The first run writes the file with the three items the bar ships with, so there is always
//! something to edit; without the file the bar draws exactly those three, so deleting it never
//! leaves the bar without its own items. A bad item is skipped with one warning and the rest of
//! the region still draws.

use std::path::PathBuf;

use serde_json::Value;

use crate::items::{self, Drawing, Spec, Specs};

/// The file the first run writes, and a test keeps it in step with [`Specs::shipped`].
const FIRST_RUN: &str = r##"{
  // Items drawn at the end of each region, after the bar's own content: the menu, the
  // workspaces, Walker and its icons on the left, the window title in the middle, the clock on
  // the right. `builtin` picks one of the drawings compiled into the bar; `svg` takes a path to
  // your own (`~` is your home). `on_click` runs a program, `size` is in points and 15 when left
  // out, `ink` is the palette colour it takes (`base`, `accent`, `variant` or `heading`; `base`
  // when left out) and `tooltip` is the bubble shown under the bar while the pointer is over it.
  "left": [
    { "builtin": "square-terminal", "on_click": ["rio"] },
    { "builtin": "clock-4", "on_click": ["gnome-clocks"] },
    {
      "builtin": "calendar-days",
      "on_click": ["alacritty", "--class", "bluetui-float", "-e", "calcure"]
    }
  ],
  "center": [],
  "right": [
    // Every item takes `accent` while the pointer is over it, so `ink` is what it rests at:
    // { "svg": "~/icons/battery.svg", "ink": "heading", "on_click": ["gnome-power-statistics"] }
  ]
}
"##;

/// The file's path: `$OMN_BAR_ITEMS` when set (a test or an experiment), else the suite's
/// `~/.config/omynix/apps/omn-bar/items.jsonc`.
pub fn path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("OMN_BAR_ITEMS").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(path));
    }
    rune::dirs::AppDirs::new("omynix").map(|dirs| {
        dirs.config()
            .join("apps")
            .join("omn-bar")
            .join("items.jsonc")
    })
}

/// Reads the items at start-up, writing the shipped ones first when there is no file.
pub fn load() -> (Specs, Vec<String>) {
    let Some(path) = path() else {
        return (Specs::shipped(), Vec::new());
    };
    match read() {
        Ok(result) => result,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => match write_default(&path) {
            Ok(()) => (
                Specs::shipped(),
                vec![format!("wrote the shipped items to {}", path.display())],
            ),
            Err(err) => (
                Specs::shipped(),
                vec![format!("{}: {err}", path.display())],
            ),
        },
        Err(err) => (Specs::shipped(), vec![format!("{}: {err}", path.display())]),
    }
}

/// Reads the items again, without writing anything: a file removed while the bar runs leaves it
/// on the shipped items and is not recreated behind the user's back.
pub fn read() -> std::io::Result<(Specs, Vec<String>)> {
    let Some(path) = path() else {
        return Ok((Specs::shipped(), Vec::new()));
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

/// The items a JSONC document describes, with a warning for each one it had to skip.
fn from_jsonc(text: &str) -> Result<(Specs, Vec<String>), String> {
    let normalized = strip_trailing_commas(&strip_comments(text));
    let value: Value = serde_json::from_str(&normalized)
        .map_err(|err| format!("not valid JSON ({err}); keeping the shipped items"))?;
    let Some(object) = value.as_object() else {
        return Err("the top level is not an object; keeping the shipped items".to_owned());
    };
    let mut specs = Specs::default();
    let mut warnings = Vec::new();
    for (key, region) in [
        ("left", &mut specs.left),
        ("center", &mut specs.center),
        ("right", &mut specs.right),
    ] {
        let Some(list) = object.get(key) else { continue };
        let Some(list) = list.as_array() else {
            warnings.push(format!("`{key}` is not an array; skipped"));
            continue;
        };
        for (index, value) in list.iter().enumerate() {
            match item(value, key, index) {
                Ok(spec) => region.push(spec),
                Err(why) => warnings.push(why),
            }
        }
    }
    Ok((specs, warnings))
}

/// One item, or the warning saying why it cannot be drawn.
fn item(value: &Value, key: &str, index: usize) -> Result<Spec, String> {
    let Some(object) = value.as_object() else {
        return Err(format!("`{key}[{index}]` is not an object; skipped"));
    };
    let drawing = match (object.get("builtin"), object.get("svg")) {
        (Some(_), Some(_)) => {
            return Err(format!(
                "`{key}[{index}]` has both `builtin` and `svg`; skipped"
            ));
        }
        (Some(name), None) => {
            let Some(name) = name.as_str() else {
                return Err(format!("`{key}[{index}]`: `builtin` is not a string; skipped"));
            };
            match items::builtin(name) {
                Some(svg) => Drawing::Builtin(svg),
                None => {
                    return Err(format!(
                        "`{key}[{index}]`: no builtin called `{name}`; skipped"
                    ));
                }
            }
        }
        (None, Some(path)) => {
            let Some(path) = path.as_str().filter(|path| !path.is_empty()) else {
                return Err(format!("`{key}[{index}]`: `svg` is not a path; skipped"));
            };
            Drawing::File(expand(path))
        }
        (None, None) => {
            return Err(format!(
                "`{key}[{index}]` has neither `builtin` nor `svg`; skipped"
            ));
        }
    };
    let size = match object.get("size") {
        None => 15.0,
        Some(value) => match value.as_f64() {
            Some(size) if (8.0..=48.0).contains(&size) => size as f32,
            _ => {
                return Err(format!(
                    "`{key}[{index}]`: `size` is not between 8 and 48; skipped"
                ));
            }
        },
    };
    let click = match object.get("on_click") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::String(command)) if !command.is_empty() => vec![command.clone()],
        Some(Value::Array(parts)) => {
            let mut command = Vec::with_capacity(parts.len());
            for part in parts {
                match part.as_str() {
                    Some(part) => command.push(part.to_owned()),
                    None => {
                        return Err(format!(
                            "`{key}[{index}]`: `on_click` has a part that is not a string; skipped"
                        ));
                    }
                }
            }
            command
        }
        Some(_) => {
            return Err(format!(
                "`{key}[{index}]`: `on_click` is not a string or an array; skipped"
            ));
        }
    };
    let ink = match object.get("ink") {
        None | Some(Value::Null) => items::Ink::Base,
        Some(Value::String(name)) => match items::Ink::from_name(name) {
            Some(ink) => ink,
            None => {
                return Err(format!(
                    "`{key}[{index}]`: no palette colour called `{name}` (base, accent, variant, heading); skipped"
                ));
            }
        },
        Some(_) => {
            return Err(format!("`{key}[{index}]`: `ink` is not a string; skipped"));
        }
    };
    let tooltip = match object.get("tooltip") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        Some(_) => {
            return Err(format!(
                "`{key}[{index}]`: `tooltip` is not a non-empty string; skipped"
            ));
        }
    };
    Ok(Spec {
        drawing,
        size,
        ink,
        click,
        tooltip,
    })
}

/// `~/notes/icon.svg` as the user's home, which is how a config file writes a path.
fn expand(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/")
        && let Some(home) = std::env::var_os("HOME").filter(|home| !home.is_empty())
    {
        return PathBuf::from(home).join(rest);
    }
    PathBuf::from(path)
}

/// `text` without its `//` and `/* */` comments; both are only comments outside strings, and a
/// newline is kept in place of a removed one so line numbers still mean something.
fn strip_comments(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let mut in_string = false;
    while i < bytes.len() {
        let byte = bytes[i];
        if in_string {
            out.push(byte as char);
            match byte {
                b'\\' if i + 1 < bytes.len() => {
                    out.push(bytes[i + 1] as char);
                    i += 2;
                    continue;
                }
                b'"' => in_string = false,
                _ => {}
            }
            i += 1;
            continue;
        }
        match byte {
            b'"' => {
                in_string = true;
                out.push('"');
                i += 1;
            }
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    if bytes[i] == b'\n' {
                        out.push('\n');
                    }
                    i += 1;
                }
                i = (i + 2).min(bytes.len());
            }
            _ => {
                out.push(byte as char);
                i += 1;
            }
        }
    }
    out
}

/// `text` without the comma that may sit before a closing `]` or `}`, which JSONC allows and JSON
/// does not. Only commas outside strings count.
fn strip_trailing_commas(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut in_string = false;
    let mut i = 0;
    while i < bytes.len() {
        let byte = bytes[i];
        if in_string {
            out.push(byte as char);
            match byte {
                b'\\' if i + 1 < bytes.len() => {
                    out.push(bytes[i + 1] as char);
                    i += 2;
                    continue;
                }
                b'"' => in_string = false,
                _ => {}
            }
            i += 1;
            continue;
        }
        if byte == b'"' {
            in_string = true;
            out.push('"');
            i += 1;
            continue;
        }
        if byte == b',' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if matches!(bytes.get(j), Some(b']') | Some(b'}')) {
                i += 1;
                continue;
            }
        }
        out.push(byte as char);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_run_file_is_the_shipped_items() {
        let (specs, warnings) = from_jsonc(FIRST_RUN).expect("the shipped file is valid");
        assert!(warnings.is_empty(), "{warnings:?}");
        let shipped = Specs::shipped();
        assert_eq!(specs.left.len(), shipped.left.len());
        for (written, shipped) in specs.left.iter().zip(&shipped.left) {
            assert_eq!(written.click, shipped.click);
            assert_eq!(written.size, shipped.size);
            assert!(matches!(written.drawing, Drawing::Builtin(_)));
        }
        assert!(specs.center.is_empty() && specs.right.is_empty());
    }

    #[test]
    fn comments_and_trailing_commas_are_accepted() {
        let text = r##"{
            // a line comment
            /* a block
               comment */
            "right": [
                { "builtin": "clock-4", "on_click": "gnome-clocks", },
            ],
        }"##;
        let (specs, warnings) = from_jsonc(text).expect("valid JSONC");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(specs.right.len(), 1);
        assert_eq!(specs.right[0].click, ["gnome-clocks"]);
        assert_eq!(specs.right[0].size, 15.0);
        assert!(specs.right[0].tooltip.is_none());
    }

    #[test]
    fn a_double_slash_inside_a_string_survives() {
        let text = r##"{ "right": [ { "svg": "/opt/icons/a//b.svg" } ] }"##;
        let (specs, _) = from_jsonc(text).expect("valid JSONC");
        assert_eq!(
            specs.right[0].drawing,
            Drawing::File(PathBuf::from("/opt/icons/a//b.svg"))
        );
    }

    #[test]
    fn every_part_of_an_item_is_read() {
        let text = r##"{
            "center": [
                { "svg": "/tmp/x.svg", "size": 20, "on_click": ["a", "-b"],
                  "tooltip": "Hola" }
            ]
        }"##;
        let (specs, warnings) = from_jsonc(text).expect("valid JSONC");
        assert!(warnings.is_empty(), "{warnings:?}");
        let item = &specs.center[0];
        assert_eq!(item.size, 20.0);
        assert_eq!(item.click, ["a", "-b"]);
        assert_eq!(item.tooltip.as_deref(), Some("Hola"));
    }

    #[test]
    fn a_bad_item_is_skipped_and_the_rest_draws() {
        let text = r##"{
            "left": [
                { "builtin": "no-such-drawing" },
                { "builtin": "clock-4", "svg": "/tmp/x.svg" },
                { "builtin": "clock-4" }
            ]
        }"##;
        let (specs, warnings) = from_jsonc(text).expect("valid JSONC");
        assert_eq!(specs.left.len(), 1);
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(warnings[0].contains("no builtin called"), "{warnings:?}");
        assert!(warnings[1].contains("both"), "{warnings:?}");
    }

    #[test]
    fn an_out_of_range_size_is_skipped() {
        let (specs, warnings) =
            from_jsonc(r##"{ "left": [ { "builtin": "clock-4", "size": 3 } ] }"##)
                .expect("valid JSONC");
        assert!(specs.left.is_empty());
        assert!(warnings[0].contains("`size`"), "{warnings:?}");
    }

    #[test]
    fn a_region_that_is_not_a_list_is_skipped() {
        let (specs, warnings) =
            from_jsonc(r##"{ "left": { "svg": "x.svg" } }"##).expect("valid JSONC");
        assert!(specs.left.is_empty());
        assert!(warnings[0].contains("`left`"), "{warnings:?}");
    }

    #[test]
    fn an_ink_names_a_palette_colour() {
        let (specs, warnings) = from_jsonc(
            r##"{ "left": [ { "builtin": "clock-4", "ink": "accent" } ],
                 "right": [ { "builtin": "clock-4", "ink": "heading" } ] }"##,
        )
        .expect("valid JSONC");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(specs.left[0].ink, items::Ink::Accent);
        assert_eq!(specs.right[0].ink, items::Ink::Heading);
    }

    #[test]
    fn an_item_leaves_ink_at_base() {
        let (specs, warnings) =
            from_jsonc(r##"{ "left": [ { "builtin": "clock-4" } ] }"##).expect("valid JSONC");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(specs.left[0].ink, items::Ink::Base);
    }

    #[test]
    fn an_unknown_ink_is_skipped() {
        let (specs, warnings) =
            from_jsonc(r##"{ "left": [ { "builtin": "clock-4", "ink": "mauve" } ] }"##)
                .expect("valid JSONC");
        assert!(specs.left.is_empty());
        assert!(warnings[0].contains("no palette colour"), "{warnings:?}");
    }

    #[test]
    fn broken_json_is_one_error() {
        let why = from_jsonc("{").expect_err("not JSON");
        assert!(why.contains("not valid JSON"), "{why}");
    }

    #[test]
    fn a_tilde_path_starts_at_home() {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        assert_eq!(expand("~/icons/a.svg"), home.join("icons/a.svg"));
        assert_eq!(expand("/opt/a.svg"), PathBuf::from("/opt/a.svg"));
    }
}