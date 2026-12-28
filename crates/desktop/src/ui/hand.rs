//! The hand tool's icon. It is not in the symbol font, so its outline is drawn into a texture,
//! once for each size in pixels.
use egui::{
    pos2, Color32, ColorImage, Context, Id, Painter, Pos2, Rect, TextureHandle, TextureOptions,
};
use fagent_paint_vello::vello_common::{
    kurbo::{Affine, BezPath},
    peniko::Color,
};
use vello_cpu::{Pixmap, RenderContext, Resources};

/// `hand-paper`, solid, of Font Awesome Free 5 (CC BY 4.0, `assets/icons/README.md`).
const OUTLINE: &str = "M408.781 128.007C386.356 127.578 368 146.36 368 168.79V256h-8V79.79c0-22.43-18.356-41.212-40.781-40.783C297.488 39.423 280 57.169 280 79v177h-8V40.79C272 18.36 253.644-.422 231.219.007 209.488.423 192 18.169 192 40v216h-8V80.79c0-22.43-18.356-41.212-40.781-40.783C121.488 40.423 104 58.169 104 80v235.992l-31.648-43.519c-12.993-17.866-38.009-21.817-55.877-8.823-17.865 12.994-21.815 38.01-8.822 55.877l125.601 172.705A48 48 0 0 0 172.073 512h197.59c22.274 0 41.622-15.324 46.724-37.006l26.508-112.66a192.011 192.011 0 0 0 5.104-43.975V168c.001-21.831-17.487-39.577-39.218-39.993z";
/// Its view box.
const WIDTH: f64 = 448.0;
const HEIGHT: f64 = 512.0;

/// Paints it `size` points high.
pub fn show(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let pixels = painter.pixels_per_point();
    let texture = texture(painter.ctx(), (size * pixels).round().max(1.0) as u16);
    let side = texture.size_vec2() / pixels;
    // On whole pixels, as the texture was drawn.
    let corner = ((center - side / 2.0).to_vec2() * pixels).round() / pixels;
    let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let place = Rect::from_min_size(corner.to_pos2(), side);
    painter.image(texture.id(), place, whole, color);
}

/// Where the texture is kept.
fn kept() -> Id {
    Id::unique("hand-icon")
}

/// The texture is made again when it is next needed.
pub(super) fn forget(context: &Context) {
    context.data_mut(|data| data.remove::<TextureHandle>(kept()));
}

fn texture(context: &Context, side: u16) -> TextureHandle {
    let made: Option<TextureHandle> = context.data(|data| data.get_temp(kept()));
    if let Some(texture) = made.filter(|made| made.size()[0] == usize::from(side)) {
        return texture;
    }
    let texture = context.load_texture("hand-icon", draw(side), TextureOptions::LINEAR);
    context.data_mut(|data| data.insert_temp(kept(), texture.clone()));
    texture
}

/// White, as high as the square and in the middle of it.
fn draw(side: u16) -> ColorImage {
    let path = BezPath::from_svg(OUTLINE).expect("an SVG path");
    let scale = f64::from(side) / HEIGHT;
    let mut context = RenderContext::new(side, side);
    context.set_transform(Affine::translate(((HEIGHT - WIDTH) / 2.0, 0.0)).then_scale(scale));
    context.set_paint(Color::WHITE);
    context.fill_path(&path);
    context.flush();
    let mut pixels = Pixmap::new(side, side);
    context.render(&mut pixels, &mut Resources::new());
    let coverage = pixels.data().iter().map(|pixel| pixel.a);
    let size = [usize::from(side); 2];
    ColorImage::new(size, coverage.map(Color32::from_white_alpha).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_fills_its_height_and_shows_five_fingers() {
        let image = draw(64);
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
    fn its_texture_is_made_once_for_a_size() {
        let context = Context::default();
        let first = texture(&context, 20);
        assert_eq!(texture(&context, 20).id(), first.id());
        assert_ne!(texture(&context, 40).id(), first.id());
        forget(&context);
        assert_ne!(texture(&context, 40).id(), first.id());
    }
}
