//! The icons that are not in the symbol font, and the FAgent mark. They are drawn into textures,
//! once for each size in pixels.
use crate::mark;
use egui::{
    pos2, Color32, ColorImage, Context, Id, Painter, Pos2, Rect, TextureHandle, TextureOptions,
};
use fagent_paint_vello::vello_common::{
    kurbo::{Affine, BezPath},
    peniko::Color,
};
use std::collections::HashMap;
use vello_cpu::{Pixmap, RenderContext, Resources};

/// Where they come from and their licenses: `assets/icons/README.md`.
#[derive(Debug, PartialEq, Eq)]
pub struct Outline {
    name: &'static str,
    /// SVG path data.
    path: &'static str,
    /// Left, top, width and height of what an icon of its size shows.
    view_box: [i16; 4],
}

/// `hand-paper`, solid, of Font Awesome Free 5 (CC BY 4.0).
pub static HAND: Outline = Outline {
    name: "hand",
    path: "M408.781 128.007C386.356 127.578 368 146.36 368 168.79V256h-8V79.79c0-22.43-18.356-41.212-40.781-40.783C297.488 39.423 280 57.169 280 79v177h-8V40.79C272 18.36 253.644-.422 231.219.007 209.488.423 192 18.169 192 40v216h-8V80.79c0-22.43-18.356-41.212-40.781-40.783C121.488 40.423 104 58.169 104 80v235.992l-31.648-43.519c-12.993-17.866-38.009-21.817-55.877-8.823-17.865 12.994-21.815 38.01-8.822 55.877l125.601 172.705A48 48 0 0 0 172.073 512h197.59c22.274 0 41.622-15.324 46.724-37.006l26.508-112.66a192.011 192.011 0 0 0 5.104-43.975V168c.001-21.831-17.487-39.577-39.218-39.993z",
    view_box: [0, 0, 448, 512],
};

/// `shapes` of Material Symbols in the style of the bundled font: Rounded, filled, weight 400,
/// optical size 24 (Apache 2.0).
pub static SHAPES: Outline = Outline {
    name: "shapes",
    path: "M360-320q-117 0-198.5-81.5T80-600q0-117 81.5-198.5T360-880q117 0 198.5 81.5T640-600q0 117-81.5 198.5T360-320Zm40 240q-33 0-56.5-23.5T320-160v-46q0-14 10.5-24.5T356-241q75 0 140-25t119-79q54-54 79-119t25-140q0-15 10.5-25.5T754-640h46q33 0 56.5 23.5T880-560v400q0 33-23.5 56.5T800-80H400Z",
    view_box: [0, -960, 960, 960],
};

/// A layer that masks others: what is seen through a hole.
pub static MASK: Outline = Outline {
    name: "mask",
    path: "M5.5 3h13A2.5 2.5 0 0 1 21 5.5v13a2.5 2.5 0 0 1-2.5 2.5h-13A2.5 2.5 0 0 1 3 18.5v-13A2.5 2.5 0 0 1 5.5 3zM12 7a5 5 0 1 0 0 10 5 5 0 1 0 0-10z",
    view_box: [0, 0, 24, 24],
};

/// `</>`, with lines as thick as those of the symbols beside it.
pub static CODE: Outline = Outline {
    name: "code",
    path: "M6.49 6.19A1 1 0 0 1 7.91 7.61L2.81 12.71A1 1 0 0 1 1.39 11.29zM1.39 12.71A1 1 0 0 1 2.81 11.29L7.91 16.39A1 1 0 0 1 6.49 17.81zM16.09 7.61A1 1 0 0 1 17.51 6.19L22.61 11.29A1 1 0 0 1 21.19 12.71zM21.19 11.29A1 1 0 0 1 22.61 12.71L17.51 17.81A1 1 0 0 1 16.09 16.39zM12.52 4.79A1 1 0 0 1 14.48 5.21L11.48 19.21A1 1 0 0 1 9.52 18.79z",
    view_box: [0, 0, 24, 24],
};

/// Paints it `size` points high, or wide where it is wider.
pub fn show(painter: &Painter, outline: &Outline, center: Pos2, size: f32, color: Color32) {
    let side = (size * painter.pixels_per_point()).round().max(1.0) as u16;
    let texture = texture(painter.ctx(), outline.name, side, || draw(outline, side));
    image(painter, &texture, center, color);
}

/// Paints the FAgent mark `size` points wide.
pub fn show_mark(painter: &Painter, center: Pos2, size: f32) {
    let side = (size * painter.pixels_per_point()).round().max(1.0) as u16;
    let texture = texture(painter.ctx(), "mark", side, || {
        let pixels = mark::draw(&mark::SMALL, side);
        let colors = pixels.data().iter();
        let colors = colors.map(|c| Color32::from_rgba_premultiplied(c.r, c.g, c.b, c.a));
        ColorImage::new([usize::from(side); 2], colors.collect())
    });
    image(painter, &texture, center, Color32::WHITE);
}

fn image(painter: &Painter, texture: &TextureHandle, center: Pos2, color: Color32) {
    let pixels = painter.pixels_per_point();
    let side = texture.size_vec2() / pixels;
    // On whole pixels, as the texture was drawn.
    let corner = ((center - side / 2.0).to_vec2() * pixels).round() / pixels;
    let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let place = Rect::from_min_size(corner.to_pos2(), side);
    painter.image(texture.id(), place, whole, color);
}

/// The textures by the name of their outline and their size: one icon is shown at several.
type Textures = HashMap<(&'static str, u16), TextureHandle>;

/// Where the textures are kept.
fn kept() -> Id {
    Id::unique("outline-icons")
}

/// The textures are made again when they are next needed.
pub(super) fn forget(context: &Context) {
    context.data_mut(|data| data.remove::<Textures>(kept()));
}

fn texture(
    context: &Context,
    name: &'static str,
    side: u16,
    draw: impl FnOnce() -> ColorImage,
) -> TextureHandle {
    let key = (name, side);
    let textures = |add: &dyn Fn(&mut Textures) -> Option<TextureHandle>| {
        context.data_mut(|data| add(data.get_temp_mut_or_default(kept())))
    };
    if let Some(texture) = textures(&|textures| textures.get(&key).cloned()) {
        return texture;
    }
    let texture = context.load_texture(name, draw(), TextureOptions::LINEAR);
    textures(&|textures| textures.insert(key, texture.clone()));
    texture
}

/// White, as large as the square allows and in the middle of it.
fn draw(outline: &Outline, side: u16) -> ColorImage {
    let path = BezPath::from_svg(outline.path).expect("an SVG path");
    let [x, y, width, height] = outline.view_box.map(f64::from);
    let most = width.max(height);
    let corner = ((most - width) / 2.0 - x, (most - height) / 2.0 - y);
    let mut context = RenderContext::new(side, side);
    context.set_transform(Affine::translate(corner).then_scale(f64::from(side) / most));
    context.set_paint(Color::WHITE);
    context.fill_path(&path);
    context.flush();
    let mut pixels = Pixmap::new(side, side);
    context.render(&mut pixels, &mut Resources::new());
    let coverage = pixels.data().iter().map(|pixel| pixel.a);
    let size = [usize::from(side); 2];
    ColorImage::new(size, coverage.map(Color32::from_white_alpha).collect())
}

/// The rows of pixels with ink in them.
#[cfg(test)]
pub(super) fn height(outline: &Outline, side: u16) -> u16 {
    let image = draw(outline, side);
    let rows = image.pixels.chunks(usize::from(side));
    let inked = rows.filter(|row| row.iter().any(|pixel| pixel.a() > 0));
    inked.count() as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hand_fills_its_height_and_shows_five_fingers() {
        let image = draw(&HAND, 64);
        let alpha = |x: usize, y: usize| image.pixels[y * 64 + x].a();
        let rows = |y: usize| (0..64).map(move |x| (x, y));
        let is_inked = |y: usize| rows(y).any(|(x, y)| alpha(x, y) > 128);
        assert!(is_inked(1) && is_inked(62));
        assert!(rows(30)
            .filter(|(x, _)| *x < 4 || *x > 59)
            .all(|(x, y)| alpha(x, y) == 0));
        // Four fingers side by side near their middle; the thumb starts further down.
        let inked: Vec<bool> = rows(24).map(|(x, y)| alpha(x, y) > 128).collect();
        let fingers = inked.windows(2).filter(|pair| !pair[0] && pair[1]).count();
        assert_eq!(fingers, 4);
        assert_eq!(alpha(35, 45), 255, "the palm");
    }

    #[test]
    fn the_shapes_are_a_disc_and_a_square_with_a_gap_between_them() {
        let image = draw(&SHAPES, 96);
        // In units of the drawing, a tenth of its view box.
        let alpha = |x: usize, y: usize| image.pixels[y * 96 + x].a();
        assert_eq!((alpha(36, 36), alpha(76, 76)), (255, 255));
        assert_eq!(alpha(60, 60), 0, "the gap");
        // Nothing around them, as around the symbols of the font.
        let edge = |at: usize| !(7..=88).contains(&at);
        let mut pixels = (0..96).flat_map(|y| (0..96).map(move |x| (x, y)));
        assert!(pixels.all(|(x, y)| !(edge(x) || edge(y)) || alpha(x, y) == 0));
    }

    #[test]
    fn a_mask_is_a_square_with_a_hole() {
        let image = draw(&MASK, 96);
        let alpha = |x: usize, y: usize| image.pixels[y * 96 + x].a();
        assert_eq!((alpha(18, 18), alpha(78, 48)), (255, 255));
        assert_eq!((alpha(48, 48), alpha(4, 48)), (0, 0));
    }

    #[test]
    fn the_code_is_two_brackets_around_a_slash() {
        let image = draw(&CODE, 96);
        let alpha = |x: usize, y: usize| image.pixels[y * 96 + x].a();
        // Through the middle: a tip, the slash and the other tip, each a line of its own.
        let lines = |y: usize| {
            let inked: Vec<bool> = (0..96).map(|x| alpha(x, y) > 128).collect();
            inked.windows(2).filter(|pair| !pair[0] && pair[1]).count()
        };
        assert_eq!((lines(48), lines(34), lines(62)), (3, 3, 3));
        assert_eq!((lines(20), lines(76)), (1, 1), "the slash is the highest");
        assert_eq!(
            (alpha(8, 48), alpha(48, 48), alpha(87, 48)),
            (255, 255, 255)
        );
    }

    #[test]
    fn a_texture_is_made_once_for_an_icon_and_a_size() {
        let texture = |context: &Context, outline: &Outline, side| {
            super::texture(context, outline.name, side, || draw(outline, side))
        };
        let context = Context::default();
        let first = texture(&context, &HAND, 20);
        let others = [
            texture(&context, &HAND, 40),
            texture(&context, &SHAPES, 20),
            texture(&context, &SHAPES, 40),
        ];
        assert!(others.iter().all(|other| other.id() != first.id()));
        // The other sizes are on show in the same pass.
        assert_eq!(texture(&context, &HAND, 20).id(), first.id());
        forget(&context);
        assert_ne!(texture(&context, &HAND, 20).id(), first.id());
    }
}
