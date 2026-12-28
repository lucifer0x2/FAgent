//! The icon in the menu bar or tray: the `#` of the FAgent mark in a rounded frame. macOS takes
//! it as a template, so only its alpha counts there.
use fagent_paint_vello::vello_common::{
    kurbo::{Affine, BezPath, Cap, Line, RoundedRect, Shape, Stroke},
    peniko::Color,
};
use tray_icon::Icon;
use vello_cpu::{Pixmap, RenderContext, Resources};

/// Points of a side.
const SIDE: u16 = 18;
/// Pixels of a point: every straight edge below is on a whole one.
const SCALE: u16 = 2;

/// Left and top, right and bottom, and the corners' radius.
const FRAME: (f64, f64, f64) = (2.0, 16.0, 3.75);
const FRAME_WIDTH: f64 = 1.0;
/// The lines of the `#`, across and down, and their ends.
const LINES: [f64; 2] = [6.75, 11.25];
const ENDS: (f64, f64) = (5.25, 12.75);
const LINE_WIDTH: f64 = 1.5;

pub fn icon() -> Result<Icon, String> {
    let side = u32::from(SIDE * SCALE);
    Icon::from_rgba_with_scale(draw(SCALE), side, side, SCALE.into())
        .map_err(|error| error.to_string())
}

/// Black on nothing, as RGBA.
fn draw(scale: u16) -> Vec<u8> {
    let side = SIDE * scale;
    let mut context = RenderContext::new(side, side);
    context.set_transform(Affine::scale(scale.into()));
    context.set_paint(Color::BLACK);
    context.set_stroke(Stroke::new(FRAME_WIDTH));
    let (start, end, radius) = FRAME;
    let frame = RoundedRect::new(start, start, end, end, radius);
    context.stroke_path(&frame.to_path(0.01));
    let (from, to) = ENDS;
    let lines = LINES.iter().flat_map(|at| {
        let across = Line::new((from, *at), (to, *at));
        let down = Line::new((*at, from), (*at, to));
        [across, down].map(|line| line.to_path(0.01))
    });
    context.set_stroke(Stroke::new(LINE_WIDTH).with_caps(Cap::Round));
    context.stroke_path(&lines.flatten().collect::<BezPath>());
    context.flush();
    let mut pixels = Pixmap::new(side, side);
    context.render(&mut pixels, &mut Resources::new());
    let alpha = pixels.data().iter().map(|pixel| pixel.a);
    alpha.flat_map(|alpha| [0, 0, 0, alpha]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_straight_edges_are_on_whole_pixels() {
        let rgba = draw(SCALE);
        let side = usize::from(SIDE * SCALE);
        let middle = side / 2;
        // Through the middle: frame, line, line, frame, and nothing half covered between them.
        let row: Vec<u8> = (0..side)
            .map(|x| rgba[(middle * side + x) * 4 + 3])
            .collect();
        let inked: Vec<usize> = (0..side).filter(|x| row[*x] == 255).collect();
        assert_eq!(inked, [3, 4, 12, 13, 14, 21, 22, 23, 31, 32]);
        assert_eq!(row.iter().filter(|alpha| **alpha > 0).count(), inked.len());
        let down = (0..side).map(|y| rgba[(y * side + middle) * 4 + 3]);
        assert!(down.eq(row), "the same from top to bottom");
        assert!(icon().is_ok());
    }
}
