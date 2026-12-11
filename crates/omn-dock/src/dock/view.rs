//! The dock's drawing: one bottom pill with five static placeholder squares.

use rune::{Cx, El, col, el, row};

use super::Dock;
use super::layout::{GAP, ITEM_BASE, ITEM_RADIUS, ITEMS, PAD, PILL_H, PILL_RADIUS, PILL_W};
use super::theme;

pub(crate) fn view(s: &Dock, _cx: &mut Cx<Dock>) -> El {
    // The root draws nothing in the live dock: the headroom above the pill stays transparent,
    // takes no input (no `.hit()`) and clips whatever a magnified icon will draw there later.
    let mut root = col().w_full().h_full().justify_end().items_center();
    if s.backdrop {
        root = root.fill(theme::snapshot_backdrop());
    }
    root.child(
        row()
            .key("dock-pill")
            .w(PILL_W)
            .h(PILL_H)
            .px(PAD)
            .items_center()
            .justify_center()
            .gap(GAP)
            .fill(theme::pill())
            .radius(PILL_RADIUS)
            .hit()
            .children((0..ITEMS).map(|i| {
                el().key(format!("dock-item-{i}"))
                    .w(ITEM_BASE)
                    .h(ITEM_BASE)
                    .radius(ITEM_RADIUS)
                    .fill(theme::item(i))
            })),
    )
}
