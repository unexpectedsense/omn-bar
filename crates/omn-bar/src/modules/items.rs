//! The bar's items: the drawings a region shows beyond the bar's own content.
//!
//! An item is an SVG, a size, the palette colour it takes, the command a click runs and an
//! optional tooltip. [`drawing`] holds the model and the tinted image cache; [`config`] reads and
//! writes `items.jsonc`, the file that names the items each region draws.

pub(crate) mod config;
pub(crate) mod drawing;

pub(crate) use drawing::{Item, Items, Specs};
