//! Shapes egui's painter does not have: linear gradients on rounded shapes, and circles cut
//! at a rounded edge. Everything is a convex outline, clockwise on the screen.
use egui::{pos2, vec2, Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, Vec2};
use std::f32::consts::{FRAC_PI_2, TAU};

pub type Outline = Vec<Pos2>;

/// `rect` with its corner radii from the top left on, clockwise.
pub fn rounded(rect: Rect, radii: [f32; 4]) -> Outline {
    let corners = [
        (rect.left_top(), vec2(1.0, 1.0)),
        (rect.right_top(), vec2(-1.0, 1.0)),
        (rect.right_bottom(), vec2(-1.0, -1.0)),
        (rect.left_bottom(), vec2(1.0, -1.0)),
    ];
    let mut points = Vec::new();
    for (index, ((corner, inward), radius)) in corners.into_iter().zip(radii).enumerate() {
        if radius <= 0.0 {
            points.push(corner);
            continue;
        }
        let center = corner + inward * radius;
        let steps = (radius.sqrt() * 3.0).ceil().max(3.0);
        for step in 0..=steps as usize {
            let angle = FRAC_PI_2 * (index as f32 + 2.0 + step as f32 / steps);
            points.push(center + Vec2::angled(angle) * radius);
        }
    }
    points
}

pub fn circle(center: Pos2, radius: f32) -> Outline {
    let steps = (radius.sqrt() * 10.0).ceil().max(12.0);
    (0..steps as usize)
        .map(|step| center + Vec2::angled(TAU * step as f32 / steps) * radius)
        .collect()
}

/// The part of `shape` inside `edge`.
pub fn cut(shape: &[Pos2], edge: &[Pos2]) -> Outline {
    let mut points = shape.to_vec();
    for (index, from) in edge.iter().enumerate() {
        let along = edge[(index + 1) % edge.len()] - *from;
        // Positive on the inner side of a clockwise edge.
        let side = |point: Pos2| along.x * (point.y - from.y) - along.y * (point.x - from.x);
        let before = std::mem::take(&mut points);
        for (index, &point) in before.iter().enumerate() {
            let next = before[(index + 1) % before.len()];
            let (a, b) = (side(point), side(next));
            if a >= 0.0 {
                points.push(point);
            }
            if (a > 0.0 && b < 0.0) || (a < 0.0 && b > 0.0) {
                points.push(point + (next - point) * (a / (a - b)));
            }
        }
    }
    points
}

pub fn fill(painter: &Painter, outline: Outline, color: Color32) {
    if outline.len() > 2 {
        painter.add(Shape::convex_polygon(outline, color, Stroke::NONE));
    }
}

/// Fills `outline` with a gradient over `area`: `angle` as in CSS (180° runs down, 135° to the
/// bottom right).
pub fn gradient(
    painter: &Painter,
    mut outline: Outline,
    area: Rect,
    angle: f32,
    colors: [Color32; 2],
) {
    outline.dedup_by(|a, b| a.distance_sq(*b) < 1e-4);
    if outline.len() < 3 {
        return;
    }
    let (sin, cos) = angle.to_radians().sin_cos();
    let axis = vec2(sin, -cos);
    let length = (area.width() * sin).abs() + (area.height() * cos).abs();
    let color = |point: Pos2| {
        let t = 0.5 + (point - area.center()).dot(axis) / length;
        colors[0].lerp_to_gamma(colors[1], t.clamp(0.0, 1.0))
    };
    // Colors are linear over the plane, so any triangles show them right. The edge fades out
    // over one pixel, as egui does for its own shapes.
    let feather = 0.5 / painter.pixels_per_point();
    let count = outline.len();
    let mut mesh = Mesh::default();
    for (index, &point) in outline.iter().enumerate() {
        let before = (point - outline[(index + count - 1) % count]).normalized();
        let after = (outline[(index + 1) % count] - point).normalized();
        let normal = (before + after).normalized();
        let outward = vec2(normal.y, -normal.x) * feather;
        mesh.colored_vertex(point - outward, color(point));
        mesh.colored_vertex(point + outward, Color32::TRANSPARENT);
    }
    let count = count as u32;
    for index in 0..count {
        let (a, b) = (2 * index, 2 * ((index + 1) % count));
        if index > 0 && index + 1 < count {
            mesh.add_triangle(0, a, b);
        }
        mesh.add_triangle(a, a + 1, b);
        mesh.add_triangle(b, a + 1, b + 1);
    }
    painter.add(mesh);
}

/// A rectangle placed as the design does: `[x, y, width, height]` from `origin`.
pub fn at(origin: Pos2, [x, y, width, height]: [f32; 4]) -> Rect {
    Rect::from_min_size(pos2(origin.x + x, origin.y + y), vec2(width, height))
}

pub const fn rgb(value: u32) -> Color32 {
    Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(outline: &[Pos2]) -> f32 {
        let next = outline.iter().cycle().skip(1);
        let cross = |(a, b): (&Pos2, &Pos2)| a.x * b.y - b.x * a.y;
        outline.iter().zip(next).map(cross).sum::<f32>() / 2.0
    }

    #[test]
    fn outlines_are_clockwise_and_cut_to_their_common_part() {
        let square = rounded(Rect::from_min_size(Pos2::ZERO, vec2(10.0, 10.0)), [0.0; 4]);
        assert_eq!(area(&square), 100.0);
        let round = rounded(Rect::from_min_size(Pos2::ZERO, vec2(10.0, 10.0)), [5.0; 4]);
        assert!((area(&round) - area(&circle(pos2(5.0, 5.0), 5.0))).abs() < 0.8);
        let half = cut(&circle(pos2(10.0, 5.0), 4.0), &square);
        assert!((area(&half) / area(&circle(Pos2::ZERO, 4.0)) - 0.5).abs() < 0.02);
        assert!(half.iter().all(|point| point.x <= 10.001));
        assert!(cut(&circle(pos2(30.0, 5.0), 4.0), &square).is_empty());
    }
}
