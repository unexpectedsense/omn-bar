//! The dock's state and drawing.

pub(crate) mod layout;
pub(crate) mod previews;
pub(crate) mod theme;
pub(crate) mod view;

#[cfg(test)]
mod tests;

/// The dock's whole state. Step 2 is static: the five placeholder squares never change and the
/// dock has no provider, clock, compositor query or configuration.
#[derive(Default)]
pub(crate) struct Dock {
    /// Set only by the headless scene: paint a fixed opaque backdrop behind the transparent
    /// headroom so the snapshot reads without a wallpaper. The live dock leaves it clear.
    pub(crate) backdrop: bool,
}

/// The state the live dock and every preview start from.
pub(crate) fn init() -> Dock {
    Dock::default()
}
