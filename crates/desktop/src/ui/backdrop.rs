//! The dot grid behind the board and the library. It belongs to the window: it does not move
//! with the camera.
use super::theme;
use egui::{
    pos2, vec2, Color32, ColorImage, Context, Id, Mesh, Rect, Shape, TextureHandle, TextureOptions,
    TextureWrapMode, Ui,
};

/// Points between dots.
const STEP: f32 = 25.0;
/// Where the first dot is, from the top left of the area.
const FIRST: egui::Vec2 = vec2(7.0, 15.0);
const RADIUS: f32 = 0.91;

/// Paints the dots over `rect` as one quad: a repeated texture of one dot.
pub(crate) fn dots(ui: &Ui, rect: Rect) {
    let texture = texture(ui);
    // The dot is in the middle of its texture.
    let origin = rect.min + FIRST - vec2(STEP, STEP) / 2.0;
    let uv = |at: egui::Pos2| ((at - origin) / STEP).to_pos2();
    let mut mesh = Mesh::with_texture(texture.id());
    mesh.add_rect_with_uv(
        rect,
        Rect::from_min_max(uv(rect.min), uv(rect.max)),
        theme::DOT,
    );
    ui.painter().add(Shape::mesh(mesh));
}

/// Where the texture is kept.
fn kept() -> Id {
    Id::unique("backdrop-dot")
}

/// The texture is made again when it is next needed.
pub(super) fn forget(context: &Context) {
    context.data_mut(|data| data.remove::<TextureHandle>(kept()));
}

/// One dot at this window's pixel density, made again when the window moves to another screen.
fn texture(ui: &Ui) -> TextureHandle {
    let side = (STEP * ui.pixels_per_point()).round().max(1.0) as usize;
    let id = kept();
    if let Some(texture) = ui.data(|data| data.get_temp::<TextureHandle>(id)) {
        if texture.size()[0] == side {
            return texture;
        }
    }
    let options = TextureOptions {
        wrap_mode: TextureWrapMode::Repeat,
        ..TextureOptions::LINEAR
    };
    let texture = ui.load_texture("backdrop-dot", dot(side), options);
    ui.data_mut(|data| data.insert_temp(id, texture.clone()));
    texture
}

fn dot(side: usize) -> ColorImage {
    const SAMPLES: usize = 16;
    let radius = RADIUS / STEP * side as f32;
    let middle = pos2(side as f32, side as f32) / 2.0;
    let pixels = (0..side * side).map(|index| {
        let corner = pos2((index % side) as f32, (index / side) as f32);
        let sample = |n: usize| (n as f32 + 0.5) / SAMPLES as f32;
        let covered = (0..SAMPLES * SAMPLES)
            .filter(|n| {
                let at = corner + vec2(sample(n % SAMPLES), sample(n / SAMPLES));
                at.distance(middle) <= radius
            })
            .count();
        Color32::from_white_alpha((covered * 255 / (SAMPLES * SAMPLES)) as u8)
    });
    ColorImage::new([side, side], pixels.collect())
}
