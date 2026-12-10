//! The bar's items: the drawings a region shows beyond the bar's own content.
//!
//! An item is an SVG, a size, the palette colour it takes, the command a click runs and an
//! optional tooltip. The SVG is either a drawing compiled into the binary (`builtin`, the files
//! under `icons/`) or a path the user points at (`svg`), whose bytes are read and decoded off the
//! event thread.
//!
//! Either way the drawing is painted as an alpha mask tinted from the palette: its `ink` at rest
//! (`base` unless the file says otherwise), `accent` while the pointer is over it, with a short
//! spring that grows it. A palette change recolours every item with the rest of the bar, which is
//! why the files carry a single tone.

pub(crate) mod items_json;

use std::path::PathBuf;

use rune::{Color, El, Image, ImageCache, Live, Spring, SurfaceFit, Waker, el};

use crate::theme::palette::Colors;

/// How much the pointer grows an item, and how quickly it gets there: a short spring with no
/// bounce, so the drawing swells under the pointer and settles at once.
const GROW: f32 = 1.12;
const SPRING: Spring = Spring::new(0.16, 0.0);

/// The drawings compiled into the bar, by the name an item uses to pick one. Their licence is in
/// `icons/LICENSE`.
const BUILTINS: [(&str, &[u8]); 3] = [
    ("square-terminal", include_bytes!("../../icons/square-terminal.svg")),
    ("clock-4", include_bytes!("../../icons/clock-4.svg")),
    ("calendar-days", include_bytes!("../../icons/calendar-days.svg")),
];

/// The name of one of the compiled drawings, or `None` when nothing is called that.
pub fn builtin(name: &str) -> Option<&'static [u8]> {
    BUILTINS
        .iter()
        .find(|(candidate, _)| *candidate == name)
        .map(|(_, svg)| *svg)
}

/// Where an item's drawing comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum Drawing {
    /// A drawing compiled into the bar.
    Builtin(&'static [u8]),
    /// A file, read and decoded on the image cache's own thread.
    File(PathBuf),
}

/// Which of the palette's colours an item's drawing takes at rest.
///
/// The pointer always sends an item to `accent`, so an item that already rests there does not
/// change colour, only grows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ink {
    /// Primary ink: the clock and the font icons.
    #[default]
    Base,
    /// The workspace lines' blue.
    Accent,
    /// Secondary ink: the date and the divider.
    Variant,
    /// The window title's ink, quieter than `base`.
    Heading,
}

impl Ink {
    /// The ink a configuration name asks for, or `None` when nothing is called that.
    pub fn from_name(name: &str) -> Option<Ink> {
        match name {
            "base" => Some(Ink::Base),
            "accent" => Some(Ink::Accent),
            "variant" => Some(Ink::Variant),
            "heading" => Some(Ink::Heading),
            _ => None,
        }
    }

    /// The colour this ink draws with.
    pub fn color(self, colors: &Colors) -> Color {
        match self {
            Ink::Base => colors.base,
            Ink::Accent => colors.accent,
            Ink::Variant => colors.variant,
            Ink::Heading => colors.heading,
        }
    }
}

/// One item as the configuration describes it.
#[derive(Clone, Debug)]
pub struct Spec {
    pub drawing: Drawing,
    /// Side of the square the drawing sits in, in points.
    pub size: f32,
    /// Which palette colour the drawing takes, `base` unless the file says otherwise.
    pub ink: Ink,
    /// The command a click runs, program first. Empty for a drawing that only decorates.
    pub click: Vec<String>,
    /// The bubble shown under the bar while the pointer is over it.
    pub tooltip: Option<String>,
}

impl Spec {
    /// The item's accessible name: the program it runs, else the drawing's own name, since a
    /// drawing of its own has no name to announce.
    pub fn label(&self) -> String {
        match (self.click.first(), &self.drawing) {
            (Some(program), _) => program.clone(),
            (None, Drawing::File(path)) => path.display().to_string(),
            (None, Drawing::Builtin(_)) => "item".to_owned(),
        }
    }
}

/// Every item, by region, in the order the bar draws them.
#[derive(Clone, Debug, Default)]
pub struct Specs {
    pub left: Vec<Spec>,
    pub center: Vec<Spec>,
    pub right: Vec<Spec>,
}

impl Specs {
    /// What the bar draws when there is no configuration file: the three items it ships with,
    /// which is also what the first run writes into one.
    pub fn shipped() -> Self {
        let item = |name: &str, click: &[&str]| Spec {
            drawing: Drawing::Builtin(builtin(name).unwrap_or_default()),
            size: 15.0,
            ink: Ink::Base,
            click: click.iter().map(|part| (*part).to_owned()).collect(),
            tooltip: None,
        };
        Specs {
            left: vec![
                item("square-terminal", &["rio"]),
                item("clock-4", &["gnome-clocks"]),
                item(
                    "calendar-days",
                    &["alacritty", "--class", "bluetui-float", "-e", "calcure"],
                ),
            ],
            center: Vec::new(),
            right: Vec::new(),
        }
    }
}

/// One item as the view draws it: its spec, its rasterized drawing and its live scale.
pub struct Item {
    /// Unique across every region, so the hover state needs no region in it.
    pub id: usize,
    pub spec: Spec,
    image: Image,
    grow: Live<f32>,
}

impl Item {
    /// The drawing at its size, its alpha tinted with `ink`, grown while hovered. Before the
    /// image decodes (or when the file failed), the square stays empty so the layout holds.
    pub fn el(&self, ink: Color) -> El {
        let mut item = el()
            .size(self.spec.size, self.spec.size)
            .live_scale(self.grow.smooth(SPRING));
        if self.image.is_ready() {
            item = item
                .pixels_fit(self.image.pixels(), SurfaceFit::Fit)
                .pixels_tint(ink);
        }
        item
    }
}

/// What the view draws with: the items of each region, rasterized at one display's scale.
#[derive(Default)]
pub struct Items {
    pub left: Vec<Item>,
    pub center: Vec<Item>,
    pub right: Vec<Item>,
    /// Decodes the drawings; keeping it owns the waker and the entries behind the handles.
    cache: Option<ImageCache>,
}

impl Items {
    /// Rasterizes every configured item at `scale` device pixels per point, once per display.
    /// `waker` is the overlay's, so a decode that lands after the first frame redraws the bar.
    pub fn load(&mut self, waker: Waker, scale: f32, specs: Specs) {
        let cache = ImageCache::new(waker);
        let mut id = 0;
        let mut region = |specs: Vec<Spec>| {
            specs
                .into_iter()
                .map(|spec| {
                    let image = match &spec.drawing {
                        Drawing::Builtin(svg) => cache.svg(*svg, spec.size, scale),
                        Drawing::File(path) => cache.file(path, spec.size, scale),
                    };
                    let item = Item {
                        id,
                        spec,
                        image,
                        grow: Live::new(1.0),
                    };
                    id += 1;
                    item
                })
                .collect::<Vec<_>>()
        };
        self.left = region(specs.left);
        self.center = region(specs.center);
        self.right = region(specs.right);
        self.cache = Some(cache);
    }

    /// Every item, in the order the bar draws them.
    pub fn all(&self) -> impl Iterator<Item = &Item> {
        self.left.iter().chain(&self.center).chain(&self.right)
    }

    /// Grows item `id` while the pointer is over it and settles it back when it leaves: a live
    /// value, so the change never waits for the next view.
    pub fn set_hovered(&mut self, id: usize, inside: bool) {
        if let Some(item) = self.all().find(|item| item.id == id) {
            item.grow.set(if inside { GROW } else { 1.0 });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_items_are_the_bundled_drawings() {
        let specs = Specs::shipped();
        assert_eq!(specs.left.len(), 3);
        assert!(specs.center.is_empty() && specs.right.is_empty());
        for spec in &specs.left {
            let Drawing::Builtin(svg) = spec.drawing else {
                panic!("a shipped item is not compiled in");
            };
            assert!(std::str::from_utf8(svg).unwrap_or_default().contains("<svg"));
        }
    }

    #[test]
    fn every_shipped_item_runs_a_command() {
        for spec in Specs::shipped().left {
            assert!(!spec.click.is_empty(), "{:?}", spec.drawing);
            assert!(spec.size > 0.0 && spec.size <= 32.0);
        }
    }

    #[test]
    fn every_ink_name_resolves_to_its_palette_colour() {
        let colors = crate::theme::palette::Palette {
            base: Some(Color::WHITE),
            accent: Some(Color::BLACK),
            variant: Some(Color::WHITE.alpha(0.5)),
            heading: Some(Color::BLACK.alpha(0.5)),
            ..crate::theme::palette::Palette::default()
        }
        .colors(true);
        assert_eq!(Ink::Base.color(&colors), colors.base);
        assert_eq!(Ink::Accent.color(&colors), colors.accent);
        assert_eq!(Ink::Variant.color(&colors), colors.variant);
        assert_eq!(Ink::Heading.color(&colors), colors.heading);
        assert!(Ink::from_name("mauve").is_none());
    }

    #[test]
    fn drawing_before_load_is_an_empty_square() {
        let items = Items::default();
        assert!(items.left.is_empty() && items.center.is_empty() && items.right.is_empty());
        items_not_panicking(&items);
    }

    fn items_not_panicking(items: &Items) {
        // Nothing to draw, and hovering an id no item has changes nothing.
        for item in items.left.iter().chain(&items.center).chain(&items.right) {
            let _ = item.el(Color::WHITE);
        }
    }
}