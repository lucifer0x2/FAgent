//! The folder with a drawing in it on the first launch card, 260 × 152.
use super::art::{at, circle, cut, fill, gradient, rgb, rounded};
use crate::ui::widgets;
use egui::{vec2, Color32, Painter, Pos2, Shadow, Shape, Stroke, StrokeKind};

pub fn folder(painter: &Painter, origin: Pos2) {
    let place = |place| at(origin, place);
    let disc = |x: f32, y: f32, side: f32, color: u32| {
        let half = side / 2.0;
        painter.circle_filled(origin + vec2(x + half, y + half), half, rgb(color));
    };
    disc(62.0, 7.0, 136.0, 0xf1f6ff);
    for (x, y, side, color) in [
        (38.0, 71.0, 6.0, 0xf1bb55),
        (213.0, 91.0, 5.0, 0x8dabfb),
        (69.0, 26.0, 4.0, 0x93c3f8),
        (193.0, 29.0, 6.0, 0xffc570),
        (57.0, 112.0, 4.0, 0x95c9ff),
    ] {
        disc(x, y, side, color);
    }
    // Plus signs: the middle, the length and the width of their bars.
    for (x, y, long, wide, color) in [
        (50.0, 46.0, 14.0, 2.8, 0x7dadff),
        (217.0, 57.0, 18.0, 3.6, 0x387bfb),
    ] {
        for size in [vec2(wide, long), vec2(long, wide)] {
            let bar = egui::Rect::from_center_size(origin + vec2(x, y), size);
            painter.rect_filled(bar, wide / 2.0, rgb(color));
        }
    }

    // The back of the folder, with its tab.
    let back = place([69.0, 57.0, 122.0, 76.0]);
    painter.rect_filled(place([69.0, 46.0, 49.0, 24.0]), 7.0, rgb(0x1e5ad7));
    shadow(
        painter,
        back,
        7,
        14,
        Color32::from_rgba_unmultiplied(0x14, 0x57, 0xe5, 0x2e),
    );
    let blue = [rgb(0x1d60e8), rgb(0x2244aa)];
    gradient(painter, rounded(back, [9.0; 4]), back, 180.0, blue);

    let paper = place([86.0, 26.0, 90.0, 90.0]);
    shadow(
        painter,
        paper,
        4,
        10,
        Color32::from_rgba_unmultiplied(0x22, 0x48, 0x76, 0x1f),
    );
    let line = Stroke::new(1.0, rgb(0xacc8f8));
    painter.rect(paper, 9.0, Color32::WHITE, line, StrokeKind::Inside);
    let hills = place([92.0, 32.0, 78.0, 66.0]);
    let edge = rounded(hills, [5.0; 4]);
    let sky = [rgb(0xb5deff), rgb(0xfcf6d5)];
    gradient(painter, edge.clone(), hills, 180.0, sky);
    for (x, y, side, color) in [
        (46.0, 7.0, 20.0, 0xffbc51),
        (17.0, 28.0, 82.0, 0x83b0fc),
        (-26.0, 21.0, 79.0, 0x4279e9),
    ] {
        let half = side / 2.0;
        let shape = circle(hills.min + vec2(x + half, y + half), half);
        fill(painter, cut(&shape, &edge), rgb(color));
    }
    for (x, y, wing) in [(21.5, 14.0, 1.4), (26.0, 16.0, 1.8), (30.5, 14.0, 1.5)] {
        bird(painter, hills.min + vec2(x, y), wing);
    }

    let front = place([66.0, 82.0, 128.0, 51.0]);
    painter.rect_filled(front.translate(vec2(0.0, -2.0)), 9.0, rgb(0xddebff));
    let blue = [rgb(0x91beff), rgb(0x387bfb)];
    gradient(painter, rounded(front, [9.0; 4]), front, 180.0, blue);
    widgets::hash(
        painter,
        front.center() - vec2(0.0, 0.5),
        17.0,
        Color32::WHITE,
    );
}

fn shadow(painter: &Painter, rect: egui::Rect, down: i8, blur: u8, color: Color32) {
    let shadow = Shadow {
        offset: [0, down],
        // See `theme::card_shadows`.
        blur: blur + blur / 2,
        spread: 0,
        color,
    };
    painter.add(shadow.as_shape(rect, 9));
}

/// Two wings that meet at `body`.
fn bird(painter: &Painter, body: Pos2, wing: f32) {
    let points = [
        vec2(-wing, -0.5 * wing),
        vec2(-0.45 * wing, -0.55 * wing),
        vec2(0.0, 0.0),
        vec2(0.45 * wing, -0.55 * wing),
        vec2(wing, -0.5 * wing),
    ];
    let points = points.map(|offset| body + offset).to_vec();
    painter.add(Shape::line(points, Stroke::new(0.6, rgb(0x234eb6))));
}
