//! Where the floating cards sit over the board. Their size follows the window, never their
//! content: content that does not fit scrolls inside its card.
use egui::{pos2, vec2, Rect};

pub const TOP_BAR: f32 = 58.0;
pub const STATUS_BAR: f32 = 36.0;
/// From the window's edge to the cards.
pub const SIDE: f32 = 18.0;
const MARGIN: f32 = 20.0;
const GAP: f32 = 16.0;
const LEFT_WIDTH: f32 = 260.0;
const INSPECTOR_WIDTH: f32 = 280.0;
/// The pill under the board, as wide as in the design and as it gets between the side cards of the
/// smallest window.
pub const CONTROLS: egui::Vec2 = vec2(408.0, 48.0);
pub const LEAST_CONTROLS: f32 = 372.0;
const CONTROLS_BOTTOM: f32 = 35.0;
/// The pages card takes this part of the left column, the layers card the rest.
const PAGES_SHARE: f32 = 238.0 / 750.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cards {
    pub pages: Rect,
    pub layers: Rect,
    /// `None` while the inspector is put away.
    pub inspector: Option<Rect>,
    pub controls: Rect,
    /// The part of the board no side card covers; Fit and focus aim at it.
    pub free: Rect,
}

pub fn cards(board: Rect, inspector_open: bool) -> Cards {
    let height = (board.height() - 2.0 * MARGIN).max(0.0);
    let top = board.top() + MARGIN;
    let pages_height = ((height - GAP) * PAGES_SHARE).max(0.0).round();
    let pages = Rect::from_min_size(
        pos2(board.left() + SIDE, top),
        vec2(LEFT_WIDTH, pages_height),
    );
    let layers = Rect::from_min_max(
        pos2(pages.left(), pages.bottom() + GAP),
        pos2(pages.right(), top + height),
    );
    let inspector = inspector_open.then(|| {
        Rect::from_min_size(
            pos2(board.right() - SIDE - INSPECTOR_WIDTH, top),
            vec2(INSPECTOR_WIDTH, height),
        )
    });
    let right = inspector.map_or(board.right(), |card| card.left());
    let free = Rect::from_min_max(
        pos2(pages.right(), board.top()),
        pos2(right, board.bottom()),
    );
    // In the middle of the window, unless a narrow one would put it under a side card.
    let width = (free.width() - 2.0 * GAP).floor();
    let width = width.clamp(LEAST_CONTROLS, CONTROLS.x);
    let middle = board.center().x - width / 2.0;
    let from = free.left() + GAP;
    let controls = Rect::from_min_size(
        pos2(
            middle.min(free.right() - GAP - width).max(from).round(),
            board.bottom() - CONTROLS_BOTTOM - CONTROLS.y,
        ),
        vec2(width, CONTROLS.y),
    );
    Cards {
        pages,
        layers,
        inspector,
        controls,
        free,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board(width: f32, height: f32) -> Rect {
        Rect::from_min_max(pos2(0.0, TOP_BAR), pos2(width, height - STATUS_BAR))
    }

    #[test]
    fn the_design_window_gives_the_design_cards() {
        let cards = cards(board(1440.0, 900.0), true);
        let at =
            |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(pos2(x, y + TOP_BAR), vec2(w, h));
        assert_eq!(cards.pages, at(18.0, 20.0, 260.0, 238.0));
        assert_eq!(cards.layers, at(18.0, 274.0, 260.0, 512.0));
        assert_eq!(cards.inspector, Some(at(1142.0, 20.0, 280.0, 766.0)));
        assert_eq!(cards.controls, at(516.0, 723.0, 408.0, 48.0));
    }

    #[test]
    fn the_pill_stays_between_the_side_cards() {
        for (width, inspector, expected) in [
            // The smallest window: as narrow as it gets, with as much room beside it as ever.
            (980.0, true, 372.0),
            (1000.0, true, 392.0),
            (1016.0, true, 408.0),
            (1440.0, true, 408.0),
            (980.0, false, 408.0),
        ] {
            let cards = cards(board(width, 600.0), inspector);
            let (pill, free) = (cards.controls, cards.free);
            assert_eq!(pill.width(), expected, "{width}");
            let room = [pill.left() - free.left(), free.right() - pill.right()];
            assert!(room.iter().all(|room| *room >= GAP), "{room:?} at {width}");
        }
    }

    #[test]
    fn cards_keep_their_share_of_every_window() {
        for height in [600.0, 900.0, 1400.0] {
            let board = board(1200.0, height);
            let cards = cards(board, false);
            assert!((cards.pages.height() / (cards.layers.height()) - 238.0 / 512.0).abs() < 0.01);
            assert_eq!(cards.layers.bottom(), board.bottom() - MARGIN);
            assert!(cards.inspector.is_none() && cards.free.right() == board.right());
        }
    }
}
