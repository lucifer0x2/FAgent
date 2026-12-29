//! The FAgent mark: two hands that frame a view with two eyes. Here are its two small drawings,
//! made for the size they are shown in; the large one is an image for the Dock. Where they come
//! from: `assets/app-icon/README.md`.
use fagent_paint_vello::vello_common::{
    kurbo::{Affine, BezPath},
    peniko::{Color, Fill, Gradient},
};
use vello_cpu::{Pixmap, RenderContext, Resources};

/// Shapes over each other, first the one at the back.
pub struct Mark {
    /// Where the square that is shown begins, on both axes, and its side.
    square: (f64, f64),
    shapes: &'static [Shape],
}

struct Shape {
    /// SVG path data.
    path: &'static str,
    paint: Paint,
}

enum Paint {
    Solid(Color),
    /// From the top to the bottom of the square.
    Down(Color, Color),
}

const WHITE: Paint = Paint::Solid(Color::WHITE);
const BLACK: Paint = Paint::Solid(Color::BLACK);

/// The mark in the app. Its body fills the square, a unit for each of its 28 points in the tab
/// bar, so straight edges are on whole pixels there.
pub static SMALL: Mark = Mark {
    square: (2.0, 28.0),
    shapes: &[
        Shape {
            path: "M12.08 2H19.92c3.53 0 5.29 0 6.64 0.69a6.3 6.3 0 0 1 2.75 2.75c0.69 1.35 0.69 3.11 0.69 6.64V19.92c0 3.53 0 5.29 -0.69 6.64a6.3 6.3 0 0 1 -2.75 2.75c-1.35 0.69 -3.11 0.69 -6.64 0.69H12.08c-3.53 0 -5.29 0 -6.64 -0.69a6.3 6.3 0 0 1 -2.75 -2.75c-0.69 -1.35 -0.69 -3.11 -0.69 -6.64V12.08c0 -3.53 0 -5.29 0.69 -6.64a6.3 6.3 0 0 1 2.75 -2.75c1.35 -0.69 3.11 -0.69 6.64 -0.69Z",
            paint: Paint::Down(
                Color::from_rgb8(0x30, 0x35, 0x3f),
                Color::from_rgb8(0x1a, 0x1c, 0x23),
            ),
        },
        Shape {
            path: "M11 13H21A1 1 0 0 1 22 14V18A1 1 0 0 1 21 19H11A1 1 0 0 1 10 18V14A1 1 0 0 1 11 13Z",
            paint: Paint::Solid(Color::from_rgb8(0x3f, 0x7d, 0xff)),
        },
        Shape {
            path: "M22 12L6 12A1 1 0 0 1 6 10L19.5 10A0.5 0.5 0 0 0 19.5 9L14 9A1 1 0 0 1 14 7L19.5 7A0.5 0.5 0 0 0 19.5 6L16 6A1 1 0 0 1 16 4L21.5 4C24.8 4 27 6.31 27 9.5C27 11.425 26 12.25 26 14.725L26 17.5A1.5 1.5 0 0 1 23 17.5L23 13A1 1 0 0 0 22 12ZM10 20L26 20A1 1 0 0 1 26 22L12.5 22A0.5 0.5 0 0 0 12.5 23L18 23A1 1 0 0 1 18 25L12.5 25A0.5 0.5 0 0 0 12.5 26L16 26A1 1 0 0 1 16 28L10.5 28C7.2 28 5 25.69 5 22.5C5 20.575 6 19.75 6 17.275L6 14.5A1.5 1.5 0 0 1 9 14.5L9 19A1 1 0 0 0 10 20Z",
            paint: WHITE,
        },
        Shape {
            path: "M13 15H15V17H13ZM17 15H19V17H17Z",
            paint: WHITE,
        },
    ],
};

/// The mark in the menu bar or tray, in one color: a frame around the hands and the eyes. A unit
/// for each of its 18 points.
pub static MENU_BAR: Mark = Mark {
    square: (0.0, 18.0),
    shapes: &[
        Shape {
            path: "M5.25 0.5L12.75 0.5A4.75 4.75 0 0 1 17.5 5.25L17.5 12.75A4.75 4.75 0 0 1 12.75 17.5L5.25 17.5A4.75 4.75 0 0 1 0.5 12.75L0.5 5.25A4.75 4.75 0 0 1 5.25 0.5ZM5.25 1.5L12.75 1.5A3.75 3.75 0 0 1 16.5 5.25L16.5 12.75A3.75 3.75 0 0 1 12.75 16.5L5.25 16.5A3.75 3.75 0 0 1 1.5 12.75L1.5 5.25A3.75 3.75 0 0 1 5.25 1.5Z",
            paint: BLACK,
        },
        Shape {
            path: "M12.75 7L3.25 7A0.75 0.75 0 0 1 3.25 5.5L10.5 5.5A0.25 0.25 0 0 0 10.5 5L7 5A0.5 0.5 0 0 1 7 4L10.5 4A0.25 0.25 0 0 0 10.5 3.5L8.5 3.5A0.5 0.5 0 0 1 8.5 2.5L12.3 2.5C14.22 2.5 15.5 3.844 15.5 5.7C15.5 6.82 15 7.3 15 8.74L15 9.75A0.75 0.75 0 0 1 13.5 9.75L13.5 7.75A0.75 0.75 0 0 0 12.75 7ZM5.25 11L14.75 11A0.75 0.75 0 0 1 14.75 12.5L7.5 12.5A0.25 0.25 0 0 0 7.5 13L11 13A0.5 0.5 0 0 1 11 14L7.5 14A0.25 0.25 0 0 0 7.5 14.5L9.5 14.5A0.5 0.5 0 0 1 9.5 15.5L5.7 15.5C3.78 15.5 2.5 14.156 2.5 12.3C2.5 11.18 3 10.7 3 9.26L3 8.25A0.75 0.75 0 0 1 4.5 8.25L4.5 10.25A0.75 0.75 0 0 0 5.25 11ZM7.9 9A0.9 0.9 0 1 1 6.1 9A0.9 0.9 0 1 1 7.9 9ZM11.9 9A0.9 0.9 0 1 1 10.1 9A0.9 0.9 0 1 1 11.9 9Z",
            paint: BLACK,
        },
    ],
};

/// Draws it with `side` pixels.
pub fn draw(mark: &Mark, side: u16) -> Pixmap {
    let (start, length) = mark.square;
    let mut context = RenderContext::new(side, side);
    context.set_transform(Affine::translate((-start, -start)).then_scale(f64::from(side) / length));
    // The frame of the menu bar is a square with a hole. No other shape has overlaps.
    context.set_fill_rule(Fill::EvenOdd);
    for shape in mark.shapes {
        match shape.paint {
            Paint::Solid(color) => context.set_paint(color),
            Paint::Down(top, bottom) => context.set_paint(
                Gradient::new_linear((0.0, start), (0.0, start + length)).with_stops([top, bottom]),
            ),
        }
        context.fill_path(&BezPath::from_svg(shape.path).expect("an SVG path"));
    }
    context.flush();
    let mut pixels = Pixmap::new(side, side);
    context.render(&mut pixels, &mut Resources::new());
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Red, green, blue and alpha at a place of the drawing's own grid.
    fn at(mark: &Mark, scale: u16, x: f64, y: f64) -> [u8; 4] {
        let (start, length) = mark.square;
        let side = length as u16 * scale;
        let pixel = |at: f64| ((at - start) * f64::from(scale)) as usize;
        let pixels = draw(mark, side);
        let color = pixels.data()[pixel(y) * usize::from(side) + pixel(x)];
        [color.r, color.g, color.b, color.a]
    }

    #[test]
    fn the_small_one_shows_a_blue_view_with_two_eyes_between_white_hands() {
        for scale in [1, 2, 3] {
            let at = |x, y| at(&SMALL, scale, x, y);
            assert_eq!(at(2.1, 2.1)[3], 0, "round corners");
            assert_eq!(at(16.0, 2.1)[3], 255, "the body reaches the edge");
            assert_eq!(at(11.5, 16.5), [0x3f, 0x7d, 0xff, 255], "the view");
            assert_eq!(at(14.0, 16.0), [255; 4], "the left eye");
            assert_eq!(at(18.0, 16.0), [255; 4], "the right eye");
            assert_eq!(at(16.0, 16.0), [0x3f, 0x7d, 0xff, 255], "between them");
            assert_eq!(at(12.0, 11.0), [255; 4], "the upper hand");
            assert_eq!(at(20.0, 21.0), [255; 4], "the lower hand");
            let (top, bottom) = (at(16.0, 3.0), at(16.0, 29.0));
            assert!(top[0] > bottom[0], "lighter at the top");
        }
    }

    #[test]
    fn the_one_of_the_menu_bar_is_black_with_its_frame_on_whole_pixels() {
        let pixels = draw(&MENU_BAR, 36);
        let color = |pixel: &vello_cpu::color::PremulRgba8| [pixel.r, pixel.g, pixel.b];
        assert!(pixels.data().iter().all(|pixel| color(pixel) == [0; 3]));
        let alpha = |x: usize, y: usize| pixels.data()[y * 36 + x].a;
        // Through the middle: the frame on both sides, and nothing half covered next to it.
        for (from, to) in [(0, 4), (32, 36)] {
            let row: Vec<u8> = (from..to).map(|x| alpha(x, 18)).collect();
            let column: Vec<u8> = (from..to).map(|y| alpha(18, y)).collect();
            assert_eq!(row, [0, 255, 255, 0]);
            assert_eq!(column, row);
        }
        assert_eq!(alpha(0, 0), 0, "round corners");
        assert_eq!((alpha(14, 18), alpha(22, 18)), (255, 255), "the eyes");
        assert_eq!(alpha(18, 18), 0, "between them");
        assert_eq!((alpha(12, 12), alpha(20, 23)), (255, 255), "the hands");
    }
}
