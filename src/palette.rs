//! The bar's colours: `~/.config/omynix/apps/omn-bar/colors.jsonc`, or `$OMN_BAR_COLORS`.
//!
//! The file holds sRGB colours, so a palette generator (matugen, pywal) can write it from the
//! rest of the desktop's theme and the bar follows without a rebuild. It is read as JSONC:
//! `//` and `/* */` comments and trailing commas are accepted, so the shipped file can document
//! each key where it sits:
//!
//! ```jsonc
//! {
//!   // Without alpha the tint takes the glass alpha (0.42 with blur, 0.78 without).
//!   "background": "#151619",
//!   "base": "#eff0f2",
//!   "accent": "#4392f7",
//!   "variant": "#a2a5aa",
//!   "heading": "#becdd4",
//!   "clock_fill": "#1c1d1f",
//!   "clock_border": "#909da3",
//!   "app_fill": "#121d23",
//!   "app_border": "#909da3",
//!   "app_fill_alone": "#909da3",
//!   "app_border_alone": "#909da3",
//!   "app_fill_empty": "#ffffff",
//!   "app_border_empty": "#ffffff",
//!   "app_ink": "#becdd4",
//!   "app_ink_alone": "#000000",
//!   "app_ink_empty": "#000000"
//! }
//! ```
//!
//! `background` is the bar's fill: a value without alpha takes the glass alpha for the current
//! mode, so the blur still shows through, while an eight-digit one keeps its own. `base` is the
//! primary ink (clock, icons, and items that name no other), `accent` the workspace lines and a
//! hovered item, and `variant` the secondary ink (the right-hand date, and the hairlines drawn
//! from it). `heading` is the centre date and, unless `app_ink` says otherwise, the title's ink.
//!
//! The centre pill's two halves have their own keys: `clock_fill` and `clock_border` for the time
//! side, `app_fill`, `app_border` and `app_ink` for the title side. The title side has three
//! states, each with the same trio: the plain `app_*` keys for an ordinary window, `app_*_alone`
//! when that window is the only one on its workspace, and `app_*_empty` when the workspace holds
//! no window at all (white with black ink by default). A state's border falls back to
//! `app_border` when it sets none; with no `app_border` either, the empty state's border is white.
//!
//! A missing key, or a colour that does not parse, keeps that part's built-in colour and prints
//! one warning: the bar never ends up without colours.
//!
//! The first run writes the file with the theme's own colours, so there is always something to
//! edit or for a generator to overwrite. After that it is read again whenever it changes (see
//! `main`'s watcher), and the bar keeps the last palette that parsed while a partial write lands.

use std::path::PathBuf;
use std::time::SystemTime;

use rune::tok;
use rune::{Color, oklcha};
use serde_json::Value;

use crate::jsonc;

/// The file the first run writes, the theme's colours as hex, with a note on where each key shows.
const FIRST_RUN: &str = r##"{
  // The bar's glass tint. A value without alpha takes the glass alpha for the current
  // mode (0.42 with blur, 0.78 without); an #rrggbbaa value keeps its own.
  "background": "#151619",

  // Primary ink: the clock, the menu and Walker icons, and items that name no other ink.
  "base": "#eff0f2",

  // The active workspace's line, and the ink of a hovered item.
  "accent": "#4392f7",

  // Secondary ink: the date on the right and the hairlines beside the workspace lines and the
  // right-hand clock (this colour at 35% alpha).
  "variant": "#a2a5aa",

  // The centre date and, unless app_ink says otherwise, the window title's ink. Falls back to
  // base when omitted.
  "heading": "#becdd4",

  // The pill's left half, behind the time, and its ring. The ring draws its top, left and
  // bottom sides only; the title half's thicker ring closes the seam.
  "clock_fill": "#1c1d1f",
  "clock_border": "#909da3",

  // The pill's right half when the focused window shares its workspace: fill, ring and name.
  // app_border is also the fallback ring for the two states below.
  "app_fill": "#121d23",
  "app_border": "#909da3",
  "app_ink": "#becdd4",

  // The title half when the focused window is the only one on its workspace: light slate with
  // a black name.
  "app_fill_alone": "#909da3",
  "app_border_alone": "#909da3",
  "app_ink_alone": "#000000",

  // The title half when the display's workspace holds no window: white, border included, and a
  // black "Hello".
  "app_fill_empty": "#ffffff",
  "app_border_empty": "#ffffff",
  "app_ink_empty": "#000000",

  // The drawn battery at the far right. `battery` is its normal ink and falls back to base;
  // `battery_warning` shows at 20% or less, `battery_critical` at 10% or less, and
  // `battery_charging` while charging or plugged in healthy. `battery_bolt` is the bolt's ink
  // and falls back to base, so it stays visible over both the filled and the empty body.
  "battery": "#eff0f2",
  "battery_warning": "#e5a000",
  "battery_critical": "#f53c3c",
  "battery_charging": "#26a65b",
  "battery_bolt": "#eff0f2"
}
"##;

/// The title ink when the file sets neither `heading` nor `base`: a slate that sits just above the
/// blur instead of shouting over it.
const HEADING_INK: &str = "#becdd4";

/// The pill's built-in colours, each used only when the file leaves that key out: the time half's
/// near-black slate, the title half's darker one and the outline both halves share, then the
/// title half's lone-window slate and its white empty state.
const CLOCK_FILL: &str = "#1c1d1f";
const CLOCK_BORDER: &str = "#909da3";
const APP_FILL: &str = "#121d23";
const APP_BORDER: &str = "#909da3";
const APP_FILL_ALONE: &str = "#909da3";
const APP_FILL_EMPTY: &str = "#ffffff";
const APP_BORDER_EMPTY: &str = "#ffffff";
/// Black ink for the two light title states, so the name stays readable on their fills.
const APP_INK_ALONE: &str = "#000000";
const APP_INK_EMPTY: &str = "#000000";

/// The battery's built-in warning, critical and charging inks, and the bolt's colour.
const BATTERY_WARNING: &str = "#e5a000";
const BATTERY_CRITICAL: &str = "#f53c3c";
const BATTERY_CHARGING: &str = "#26a65b";

/// The colours the file sets; a `None` keeps the theme's own.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Palette {
    pub background: Option<Color>,
    pub base: Option<Color>,
    pub accent: Option<Color>,
    pub variant: Option<Color>,
    /// The window title's ink, when it should not be `base`.
    pub heading: Option<Color>,
    /// The time half's fill and outline.
    pub clock_fill: Option<Color>,
    pub clock_border: Option<Color>,
    /// The title half's ordinary state: fill, outline and ink.
    pub app_fill: Option<Color>,
    pub app_border: Option<Color>,
    pub app_ink: Option<Color>,
    /// The title half when its window is alone on the workspace.
    pub app_fill_alone: Option<Color>,
    pub app_border_alone: Option<Color>,
    pub app_ink_alone: Option<Color>,
    /// The title half when its workspace holds no window.
    pub app_fill_empty: Option<Color>,
    pub app_border_empty: Option<Color>,
    pub app_ink_empty: Option<Color>,
    /// The drawn battery: normal ink, warning, critical, charging, and the bolt.
    pub battery: Option<Color>,
    pub battery_warning: Option<Color>,
    pub battery_critical: Option<Color>,
    pub battery_charging: Option<Color>,
    pub battery_bolt: Option<Color>,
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
    /// The time half's fill and outline.
    pub clock_fill: Color,
    pub clock_border: Color,
    /// The title half's ordinary fill, outline and ink.
    pub app_fill: Color,
    pub app_border: Color,
    pub app_ink: Color,
    /// The title half when its window is alone on the workspace.
    pub app_fill_alone: Color,
    pub app_border_alone: Color,
    pub app_ink_alone: Color,
    /// The title half when its workspace holds no window.
    pub app_fill_empty: Color,
    pub app_border_empty: Color,
    pub app_ink_empty: Color,
    /// The drawn battery: normal ink, warning, critical, charging, and the bolt.
    pub battery: Color,
    pub battery_warning: Color,
    pub battery_critical: Color,
    pub battery_charging: Color,
    pub battery_bolt: Color,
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
        let heading = self
            .heading
            .or(self.base)
            .or_else(|| rune::color::hex(HEADING_INK))
            .unwrap_or(t.text);
        let app_border = self
            .app_border
            .unwrap_or_else(|| hex_or(APP_BORDER, t.separator));
        let base = self.base.unwrap_or(t.text);
        let clock_fill = self
            .clock_fill
            .unwrap_or_else(|| hex_or(CLOCK_FILL, t.text));
        Colors {
            background: self.background,
            base,
            accent: self.accent.unwrap_or_else(|| tok::accent(0, dark)),
            variant: self.variant.unwrap_or(t.text_secondary),
            divider: self.variant.map_or(t.separator, |c| c.alpha(0.35)),
            heading,
            clock_fill,
            clock_border: self
                .clock_border
                .unwrap_or_else(|| hex_or(CLOCK_BORDER, t.separator)),
            app_fill: self
                .app_fill
                .unwrap_or_else(|| hex_or(APP_FILL, t.text)),
            app_border,
            app_ink: self.app_ink.unwrap_or(heading),
            app_fill_alone: self
                .app_fill_alone
                .unwrap_or_else(|| hex_or(APP_FILL_ALONE, heading)),
            app_border_alone: self.app_border_alone.unwrap_or(app_border),
            app_ink_alone: self
                .app_ink_alone
                .unwrap_or_else(|| hex_or(APP_INK_ALONE, Color::BLACK)),
            app_fill_empty: self
                .app_fill_empty
                .unwrap_or_else(|| hex_or(APP_FILL_EMPTY, Color::WHITE)),
            app_border_empty: self
                .app_border_empty
                .or(self.app_border)
                .unwrap_or_else(|| hex_or(APP_BORDER_EMPTY, Color::WHITE)),
            app_ink_empty: self
                .app_ink_empty
                .unwrap_or_else(|| hex_or(APP_INK_EMPTY, Color::BLACK)),
            battery: self.battery.unwrap_or(base),
            battery_warning: self
                .battery_warning
                .unwrap_or_else(|| hex_or(BATTERY_WARNING, t.text)),
            battery_critical: self
                .battery_critical
                .unwrap_or_else(|| hex_or(BATTERY_CRITICAL, t.text)),
            battery_charging: self
                .battery_charging
                .unwrap_or_else(|| hex_or(BATTERY_CHARGING, t.text)),
            battery_bolt: self.battery_bolt.unwrap_or(base),
        }
    }
}

/// A built-in literal as a colour; a bad one keeps `fallback` rather than panicking.
fn hex_or(text: &str, fallback: Color) -> Color {
    rune::color::hex(text).unwrap_or(fallback)
}

/// The file's path: `$OMN_BAR_COLORS` when set (a test or an experiment), else the suite's
/// `~/.config/omynix/apps/omn-bar/colors.jsonc`.
pub fn path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("OMN_BAR_COLORS").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(path));
    }
    rune::dirs::AppDirs::new("omynix").map(|dirs| {
        dirs.config()
            .join("apps")
            .join("omn-bar")
            .join("colors.jsonc")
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
    let normalized = jsonc::normalize(text);
    let value: Value = serde_json::from_str(&normalized)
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
    read("clock_fill", &mut palette.clock_fill);
    read("clock_border", &mut palette.clock_border);
    read("app_fill", &mut palette.app_fill);
    read("app_border", &mut palette.app_border);
    read("app_ink", &mut palette.app_ink);
    read("app_fill_alone", &mut palette.app_fill_alone);
    read("app_border_alone", &mut palette.app_border_alone);
    read("app_ink_alone", &mut palette.app_ink_alone);
    read("app_fill_empty", &mut palette.app_fill_empty);
    read("app_border_empty", &mut palette.app_border_empty);
    read("app_ink_empty", &mut palette.app_ink_empty);
    read("battery", &mut palette.battery);
    read("battery_warning", &mut palette.battery_warning);
    read("battery_critical", &mut palette.battery_critical);
    read("battery_charging", &mut palette.battery_charging);
    read("battery_bolt", &mut palette.battery_bolt);
    Ok((palette, warnings))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_is_read() {
        let (palette, warnings) = from_json(
            r##"{
                "background":"#101418bf","base":"#e6edf3","accent":"#4a9eff",
                "variant":"#7d8b96","heading":"#becdd4",
                "clock_fill":"#1c1d1f","clock_border":"#909da3",
                "app_fill":"#ffffff0d","app_border":"#909da3","app_ink":"#becdd4",
                "app_fill_alone":"#909da3","app_border_alone":"#909da3","app_ink_alone":"#000000",
                "app_fill_empty":"#ffffff","app_border_empty":"#909da3","app_ink_empty":"#000000",
                "battery":"#112233","battery_warning":"#445566","battery_critical":"#778899",
                "battery_charging":"#aabbcc","battery_bolt":"#ddeeff"
            }"##,
        )
        .expect("valid JSON");
        assert!(warnings.is_empty());
        assert!(palette.background.is_some_and(|c| (c.a - 0xbf as f32 / 255.0).abs() < 1e-6));
        assert_eq!(palette.base, Some(rune::color::hex("#e6edf3").unwrap()));
        assert_eq!(palette.accent, Some(rune::color::hex("#4a9eff").unwrap()));
        assert_eq!(palette.variant, Some(rune::color::hex("#7d8b96").unwrap()));
        assert_eq!(palette.heading, Some(rune::color::hex("#becdd4").unwrap()));
        assert_eq!(palette.clock_fill, Some(rune::color::hex("#1c1d1f").unwrap()));
        assert_eq!(palette.clock_border, Some(rune::color::hex("#909da3").unwrap()));
        assert_eq!(palette.app_fill, Some(rune::color::hex("#ffffff0d").unwrap()));
        assert_eq!(palette.app_border, Some(rune::color::hex("#909da3").unwrap()));
        assert_eq!(palette.app_ink, Some(rune::color::hex("#becdd4").unwrap()));
        assert_eq!(palette.app_fill_alone, Some(rune::color::hex("#909da3").unwrap()));
        assert_eq!(palette.app_border_alone, Some(rune::color::hex("#909da3").unwrap()));
        assert_eq!(palette.app_ink_alone, Some(rune::color::hex("#000000").unwrap()));
        assert_eq!(palette.app_fill_empty, Some(rune::color::hex("#ffffff").unwrap()));
        assert_eq!(palette.app_border_empty, Some(rune::color::hex("#909da3").unwrap()));
        assert_eq!(palette.app_ink_empty, Some(rune::color::hex("#000000").unwrap()));
        assert_eq!(palette.battery, Some(rune::color::hex("#112233").unwrap()));
        assert_eq!(palette.battery_warning, Some(rune::color::hex("#445566").unwrap()));
        assert_eq!(palette.battery_critical, Some(rune::color::hex("#778899").unwrap()));
        assert_eq!(palette.battery_charging, Some(rune::color::hex("#aabbcc").unwrap()));
        assert_eq!(palette.battery_bolt, Some(rune::color::hex("#ddeeff").unwrap()));
    }

    #[test]
    fn the_battery_colours_are_read_and_defaulted() {
        let (palette, warnings) = from_json(
            r##"{
                "battery":"#112233","battery_warning":"#445566",
                "battery_critical":"#778899","battery_charging":"#aabbcc",
                "battery_bolt":"#ddeeff"
            }"##,
        )
        .expect("valid JSON");
        assert!(warnings.is_empty());
        let colors = palette.colors(true);
        assert_eq!(colors.battery, rune::color::hex("#112233").unwrap());
        assert_eq!(colors.battery_warning, rune::color::hex("#445566").unwrap());
        assert_eq!(colors.battery_critical, rune::color::hex("#778899").unwrap());
        assert_eq!(colors.battery_charging, rune::color::hex("#aabbcc").unwrap());
        assert_eq!(colors.battery_bolt, rune::color::hex("#ddeeff").unwrap());

        let defaults = Palette::default().colors(true);
        assert_eq!(defaults.battery, defaults.base);
        assert_eq!(defaults.battery_bolt, defaults.base);
    }

    #[test]
    fn a_state_border_falls_back_to_the_plain_one() {
        let (palette, warnings) = from_json(r##"{"app_border":"#112233"}"##).expect("valid JSON");
        assert!(warnings.is_empty());
        let colors = palette.colors(true);
        let plain = rune::color::hex("#112233").expect("a colour");
        assert_eq!(colors.app_border, plain);
        assert_eq!(colors.app_border_alone, plain);
        assert_eq!(colors.app_border_empty, plain);
    }

    #[test]
    fn the_plain_title_fill_is_the_dark_slate() {
        let colors = Palette::default().colors(true);
        assert_eq!(colors.app_fill, rune::color::hex("#121d23").expect("a colour"));
    }

    #[test]
    fn the_empty_title_state_is_white_with_black_ink() {
        let colors = Palette::default().colors(true);
        assert_eq!(colors.app_fill_empty, Color::WHITE);
        assert_eq!(colors.app_border_empty, Color::WHITE);
        assert_eq!(colors.app_ink_empty, Color::BLACK);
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
    fn comments_are_accepted() {
        let (palette, warnings) = from_json(
            "{\n  // the bar's glass\n  \"background\": \"#101418\", /* the rest\n  stays built-in */\n  \"accent\": \"#ff0000\",\n}",
        )
        .expect("valid JSONC");
        assert!(warnings.is_empty());
        assert!(palette.background.is_some());
        assert_eq!(palette.accent, rune::color::hex("#ff0000"));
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
        assert!(path.ends_with("omynix/apps/omn-bar/colors.jsonc"), "{}", path.display());
    }

    #[test]
    fn the_first_run_file_parses_cleanly() {
        let (palette, warnings) = from_json(FIRST_RUN).expect("the default file is valid JSONC");
        assert!(warnings.is_empty());
        assert!(palette.base.is_some() && palette.accent.is_some() && palette.variant.is_some());
        assert_eq!(palette.heading, rune::color::hex("#becdd4"));
        assert!(palette.background.is_some_and(|c| c.a == 1.0));
        assert!(palette.clock_fill.is_some() && palette.clock_border.is_some());
        assert_eq!(palette.app_fill, rune::color::hex("#121d23"));
        assert!(palette.app_border.is_some());
        assert!(palette.app_ink.is_some());
        assert!(palette.app_fill_alone.is_some() && palette.app_ink_alone.is_some());
        assert_eq!(palette.app_fill_empty, rune::color::hex("#ffffff"));
        assert_eq!(palette.app_border_empty, rune::color::hex("#ffffff"));
        assert_eq!(palette.app_ink_empty, rune::color::hex("#000000"));
        assert_eq!(palette.battery, rune::color::hex("#eff0f2"));
        assert_eq!(palette.battery_warning, rune::color::hex("#e5a000"));
        assert_eq!(palette.battery_critical, rune::color::hex("#f53c3c"));
        assert_eq!(palette.battery_charging, rune::color::hex("#26a65b"));
        assert_eq!(palette.battery_bolt, rune::color::hex("#eff0f2"));
    }
}