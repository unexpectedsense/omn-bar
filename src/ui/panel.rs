//! The chrome every popup card shares: its click-through holes and its check mark.

use rune::{El, LineCap, OutsideArea, Shape, canvas};

use crate::theme::palette;

/// The check mark's three points, on the card's 8 pt box.
const CHECK: [[f32; 2]; 3] = [[0.6, 3.8], [2.9, 6.1], [7.2, 1.2]];

/// The click-through holes: the given bar rects first, then the card itself, so `holes[1]` stays
/// the card when only the trigger is passed through.
pub(crate) fn outside_area(
    origin: (f32, f32),
    card: [f32; 4],
    pass_through: &[[f32; 4]],
) -> OutsideArea {
    let mut holes = Vec::with_capacity(pass_through.len() + 1);
    holes.extend_from_slice(pass_through);
    holes.push([origin.0 + card[0], origin.1 + card[1], card[2], card[3]]);
    OutsideArea { holes }
}

pub(crate) fn check(colors: &palette::Colors) -> El {
    canvas(
        Shape::new().stroke_with(CHECK.to_vec(), false, 1.6, LineCap::Round, colors.accent),
    )
    .size(8.0, 8.0)
}

#[cfg(test)]
mod tests {
    use super::outside_area;

    #[test]
    fn outside_area_leaves_the_trigger_and_card_clickable() {
        let area = outside_area(
            (100.0, 39.0),
            [0.0, 0.0, 320.0, 240.0],
            &[[120.0, 0.0, 20.0, 33.0]],
        );
        assert_eq!(area.holes.len(), 2);
        assert_eq!(area.holes[0], [120.0, 0.0, 20.0, 33.0]);
        assert_eq!(area.holes[1], [100.0, 39.0, 320.0, 240.0]);
    }
}
