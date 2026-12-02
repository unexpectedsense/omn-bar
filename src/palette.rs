//! The bar's colours: `~/.config/omynix/apps/omn-bar/colors.json`, or `$OMN_BAR_COLORS`.
//!
//! The file holds four sRGB colours, so a palette generator (matugen, pywal) can write it from
//! the rest of the desktop's theme and the bar follows without a rebuild:
//!
//! ```json
//! {
//!   "background": "#151619",
//!   "base": "#eff0f2",
//!   "accent": "#4392f7",
//!   "variant": "#a2a5aa",
//!   "heading": "#becdd4"
//! }
//! ```
//!
//! `background` is the bar's fill: an eight-digit value keeps its own alpha, and a six-digit one
//! takes the glass alpha for the current mode, so the blur still shows through. `base` is the
//! primary ink (clock, icons), `accent` the workspace lines, and `variant` the secondary ink
//! (date, dividers). `heading`, when present, is the window title's own ink, so it can sit
//! quieter than the rest of the bar; without it the title uses `base`. A missing key, or a colour that does not parse, keeps that
//! part's built-in colour and prints one warning: the bar never ends up without colours.
//!
//! The first run writes the file with the theme's own colours, so there is always something to
//! edit or for a generator to overwrite. After that it is read again whenever it changes (see
//! `main`'s watcher), and the bar keeps the last palette that parsed while a partial write lands.

use std::path::PathBuf;
use std::time::SystemTime;

use rune::tok;
use rune::{Color, oklcha};
use serde_json::Value;

/// The file the first run writes, the theme's colours as hex.
const FIRST_RUN: &str = r##"{
  "background": "#151619",
  "base": "#eff0f2",
  "accent": "#4392f7",
  "variant": "#a2a5aa",
  "heading": "#becdd4"
}
"##;

/// The title ink when the file sets neither `heading` nor `base`: a slate that sits just above the
/// blur instead of shouting over it.
const HEADING_INK: &str = "#becdd4";

/// The colours the file sets; a `None` keeps the theme's own.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Palette {
    pub background: Option<Color>,
    pub base: Option<Color>,
    pub accent: Option<Color>,
    pub variant: Option<Color>,
    /// The window title's ink, when it should not be `base`.
    pub heading: Option<Color>,
}

/// The colours the view draws with: the file's values where it has them, the theme's where it
/// does not.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    /// The bar's fill, with its finishing alpha, or `None` for the built-in glass tint.
    pub background: Option<Color>,
    /// Primary ink: clock and icons.
    pub base: Color,
    /// The workspace lines' blue.
    pub accent: Color,
    /// Secondary ink: the date.
    pub variant: Color,
    /// The hairline between the groups, from `variant` when the file sets one.
    pub divider: Color,
    /// The window title's ink, and what an item asks for with `"ink": "heading"`.
    pub heading: Color,
}

impl Palette {
    /// The bar's fill: the file's colour, keeping an eight-digit alpha, giving a six-digit one
    /// the glass alpha for this mode, or the built-in tint when the file sets none.
    pub fn tint(&self, dark: bool, blur: bool) -> Color {
        let fallback = if dark {
            oklcha(0.2, 0.006, 265.0, if blur { 0.42 } else { 0.78 })
        } else {
            oklcha(0.985, 0.003, 265.0, if blur { 0.5 } else { 0.86 })
        };
        match self.background {
            Some(color) if color.a < 1.0 => color,
            Some(color) => color.alpha(if blur { 0.42 } else { 0.78 }),
            None => fallback,
        }
    }

    /// This palette's colours over the light or dark theme.
    pub fn colors(&self, dark: bool) -> Colors {
        let t = tok::theme(dark);
        Colors {
            background: self.background,
            base: self.base.unwrap_or(t.text),
            accent: self.accent.unwrap_or_else(|| tok::accent(0, dark)),
            variant: self.variant.unwrap_or(t.text_secondary),
            divider: self.variant.map_or(t.separator, |c| c.alpha(0.35)),
            heading: self
                .heading
                .or(self.base)
                .or_else(|| rune::color::hex(HEADING_INK))
                .unwrap_or(t.text),
        }
    }
}

/// The file's path: `$OMN_BAR_COLORS` when set (a test or an experiment), else the suite's
/// `~/.config/omynix/apps/omn-bar/colors.json`.
pub fn path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("OMN_BAR_COLORS").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(path));
    }
    rune::dirs::AppDirs::new("omynix").map(|dirs| {
        dirs.config()
            .join("apps")
            .join("omn-bar")
            .join("colors.json")
    })
}

/// Reads the palette at start-up, writing the default file first when there is none.
pub fn load() -> (Palette, Vec<String>) {
    let Some(path) = path() else {
        return (Palette::default(), Vec::new());
    };
    match read() {
        Ok(result) => result,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let palette = Palette::default();
            match write_default(&path) {
                Ok(()) => (
                    palette,
                    vec![format!("wrote the default colours to {}", path.display())],
                ),
                Err(err) => (palette, vec![format!("{}: {err}", path.display())]),
            }
        }
        Err(err) => (
            Palette::default(),
            vec![format!("{}: {err}", path.display())],
        ),
    }
}

/// Reads the palette, without writing anything. A missing file is `NotFound`, so the caller
/// decides whether that means "write the defaults" (start-up) or "use the theme's colours"
/// (the watcher, which never recreates a file the user removed).
pub fn read() -> std::io::Result<(Palette, Vec<String>)> {
    let Some(path) = path() else {
        return Ok((Palette::default(), Vec::new()));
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
pub fn stamp(path: Option<&std::path::Path>) -> Option<(SystemTime, u64)> {
    let meta = std::fs::metadata(path?).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

fn write_default(path: &std::path::Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, FIRST_RUN)
}

/// Every key read, unknown ones ignored so a richer palette file still loads.
fn from_json(text: &str) -> Result<(Palette, Vec<String>), String> {
    let value: Value = serde_json::from_str(text)
        .map_err(|err| format!("not valid JSON ({err}); keeping the last colours"))?;
    let Some(object) = value.as_object() else {
        return Err("the top level is not an object; keeping the last colours".to_owned());
    };
    let mut palette = Palette::default();
    let mut warnings = Vec::new();
    let mut read = |key: &str, slot: &mut Option<Color>| {
        let Some(value) = object.get(key) else {
            return;
        };
        let Some(text) = value.as_str() else {
            warnings.push(format!("`{key}` is not a string; keeping the built-in colour"));
            return;
        };
        match rune::color::hex(text) {
            Some(color) => *slot = Some(color),
            None => warnings.push(format!(
                "`{key}`: `{text}` is not #rgb, #rrggbb or #rrggbbaa; keeping the built-in colour"
            )),
        }
    };
    read("background", &mut palette.background);
    read("base", &mut palette.base);
    read("accent", &mut palette.accent);
    read("variant", &mut palette.variant);
    read("heading", &mut palette.heading);
    Ok((palette, warnings))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_is_read() {
        let (palette, warnings) = from_json(
            r##"{"background":"#101418bf","base":"#e6edf3","accent":"#4a9eff","variant":"#7d8b96","heading":"#becdd4"}"##,
        )
        .expect("valid JSON");
        assert!(warnings.is_empty());
        assert!(palette.background.is_some_and(|c| (c.a - 0xbf as f32 / 255.0).abs() < 1e-6));
        assert_eq!(palette.base, Some(rune::color::hex("#e6edf3").unwrap()));
        assert_eq!(palette.accent, Some(rune::color::hex("#4a9eff").unwrap()));
        assert_eq!(palette.variant, Some(rune::color::hex("#7d8b96").unwrap()));
        assert_eq!(palette.heading, Some(rune::color::hex("#becdd4").unwrap()));
    }

    #[test]
    fn a_partial_file_keeps_the_rest() {
        let (palette, warnings) = from_json(r##"{"accent":"#ff0000"}"##).expect("valid JSON");
        assert!(warnings.is_empty());
        assert!(palette.base.is_none() && palette.background.is_none() && palette.heading.is_none());
        assert_eq!(palette.accent, rune::color::hex("#ff0000"));
    }

    #[test]
    fn a_bad_colour_warns_and_is_skipped() {
        let (palette, warnings) = from_json(r##"{"accent":"teal"}"##).expect("valid JSON");
        assert_eq!(palette, Palette::default());
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("`accent`"), "{warnings:?}");
    }

    #[test]
    fn a_non_string_warns() {
        let (_, warnings) = from_json(r##"{"base":42}"##).expect("valid JSON");
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn broken_json_is_an_error() {
        let why = from_json("{").expect_err("not JSON");
        assert!(why.contains("not valid JSON"), "{why}");
    }

    #[test]
    fn a_six_digit_background_takes_the_glass_alpha() {
        let (palette, _) = from_json(r##"{"background":"#101418"}"##).expect("valid JSON");
        let blur = palette.tint(true, true);
        let solid = palette.tint(true, false);
        assert!((blur.a - 0.42).abs() < 1e-6);
        assert!((solid.a - 0.78).abs() < 1e-6);
        assert_eq!(rune::color::hex("#101418"), Some(blur.alpha(1.0)));
    }

    #[test]
    fn an_eight_digit_background_keeps_its_alpha() {
        let (palette, _) = from_json(r##"{"background":"#10141880"}"##).expect("valid JSON");
        assert!((palette.tint(false, true).a - 0x80 as f32 / 255.0).abs() < 1e-6);
    }

    #[test]
    fn the_path_sits_under_the_suite() {
        let path = path().expect("a config folder");
        assert!(path.ends_with("omynix/apps/omn-bar/colors.json"), "{}", path.display());
    }

    #[test]
    fn the_first_run_file_parses_cleanly() {
        let (palette, warnings) = from_json(FIRST_RUN).expect("the default file is valid JSON");
        assert!(warnings.is_empty());
        assert!(palette.base.is_some() && palette.accent.is_some() && palette.variant.is_some());
        assert_eq!(palette.heading, rune::color::hex("#becdd4"));
        assert!(palette.background.is_some_and(|c| c.a == 1.0));
    }
}