//! Covers without a picture: the ground behind a project's frames, and a small poster with
//! its name for a project whose picture is not there yet or has no frames.
use super::art::{at, circle, cut, fill, gradient, rounded, Outline};
use crate::ui::widgets;
use egui::{pos2, vec2, Align, Color32, Painter, Pos2, Rect, Shape, Stroke};

/// Corner radius of a cover.
pub const RADIUS: f32 = 10.0;

fn edge(rect: Rect) -> Outline {
    rounded(rect, [RADIUS; 4])
}

/// A pale ground in the hue of the project's colors.
pub fn ground(painter: &Painter, rect: Rect, project: &str) {
    let (surface, _) = widgets::project_colors(project);
    let colors = [tint(surface, 0.15, 0.91), tint(surface, 0.06, 0.94)];
    gradient(painter, edge(rect), rect, 135.0, colors);
}

/// The hue of `color` at another saturation and brightness.
fn tint(color: Color32, saturation: f32, value: f32) -> Color32 {
    let channels = [color.r(), color.g(), color.b()].map(f32::from);
    let high = channels.into_iter().fold(0.0, f32::max);
    let low = channels.into_iter().fold(255.0, f32::min);
    let range = (high - low).max(1.0);
    let [r, g, b] = channels.map(|channel| {
        let away = (high - channel) / range;
        (value * (1.0 - saturation * away) * 255.0).round() as u8
    });
    Color32::from_rgb(r, g, b)
}

/// The project's name set large beside one of four motifs, both picked by its ID.
pub fn poster(painter: &Painter, rect: Rect, project: &str, name: &str) {
    let (surface, glyph) = widgets::project_colors(project);
    let seed = seed(project);
    let art = Art {
        painter,
        rect,
        edge: edge(rect),
        surface,
        glyph,
    };
    // A pale surface stays flat: shaded, it looks dirty.
    let dark = is_dark(surface);
    let deep = surface.lerp_to_gamma(Color32::BLACK, if dark { 0.22 } else { 0.03 });
    let light = surface.lerp_to_gamma(Color32::WHITE, if dark { 0.1 } else { 0.06 });
    gradient(painter, art.edge.clone(), rect, 155.0, [light, deep]);
    let title = match seed % 4 {
        0 => art.tiles(),
        1 => art.moon(seed),
        2 => art.hills(),
        _ => art.bars(seed),
    };
    let ink = if dark { Color32::WHITE } else { glyph };
    title.paint(painter, name, ink);
}

/// Not the bits that pick the colors, so a motif comes in every color.
fn seed(project: &str) -> u64 {
    project.bytes().fold(7, |seed, byte| {
        seed.wrapping_mul(31).wrapping_add(u64::from(byte))
    })
}

fn is_dark(color: Color32) -> bool {
    let [r, g, b] = [color.r(), color.g(), color.b()].map(f32::from);
    0.299 * r + 0.587 * g + 0.114 * b < 140.0
}

/// Room for the name, its lines centered in the height, and its largest size.
struct Title {
    area: Rect,
    size: f32,
}

impl Title {
    const SMALLEST: f32 = 16.0;
    const LINE: f32 = 1.08;

    fn paint(&self, painter: &Painter, name: &str, color: Color32) {
        let (room, words) = (self.area.width(), name.split_whitespace());
        let words: Vec<&str> = words.collect();
        let mut size = self.size;
        let (style, lines) = loop {
            let style = widgets::bold(size, color).spacing(-0.04 * size);
            let width = |text: &str| widgets::width(painter, text, &style);
            let lines = wrap(&words, room, width);
            let height = lines.len() as f32 * size * Self::LINE;
            let fits = height <= self.area.height() && lines.iter().all(|l| width(l) <= room);
            if fits || size <= Self::SMALLEST {
                break (style, lines);
            }
            size = (size * 0.9).max(Self::SMALLEST);
        };
        let step = size * Self::LINE;
        // Only at the smallest size: the rows that fit, each cut at the width.
        let rows = lines.len().min((self.area.height() / step) as usize);
        let top = self.area.center().y - rows as f32 * step / 2.0;
        for (row, line) in lines.iter().take(rows).enumerate() {
            let from = pos2(self.area.left(), top + row as f32 * step);
            let rect = Rect::from_min_size(from, vec2(room, step));
            widgets::label(painter, rect, Align::Min, line, &style);
        }
    }
}

/// `words` in lines of at most `room`; a longer word has its own.
fn wrap(words: &[&str], room: f32, width: impl Fn(&str) -> f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in words {
        if let Some(line) = lines.last_mut() {
            let longer = format!("{line} {word}");
            if width(&longer) <= room {
                *line = longer;
                continue;
            }
        }
        lines.push((*word).to_owned());
    }
    lines
}

struct Art<'a> {
    painter: &'a Painter,
    rect: Rect,
    edge: Outline,
    surface: Color32,
    glyph: Color32,
}

impl Art<'_> {
    fn blend(&self, t: f32) -> Color32 {
        self.surface.lerp_to_gamma(self.glyph, t)
    }

    fn at(&self, place: [f32; 4]) -> Rect {
        at(self.rect.min, place)
    }

    fn point(&self, x: f32, y: f32) -> Pos2 {
        self.rect.min + vec2(x, y)
    }

    fn shape(&self, outline: &[Pos2], color: Color32) {
        fill(self.painter, cut(outline, &self.edge), color);
    }

    fn disc(&self, x: f32, y: f32, radius: f32, color: Color32) {
        self.shape(&circle(self.point(x, y), radius), color);
    }

    fn title(&self, place: [f32; 4], size: f32) -> Title {
        Title {
            area: self.at(place),
            size,
        }
    }

    /// Six tiles at the right edge.
    fn tiles(&self) -> Title {
        let (strong, soft) = (self.glyph, self.blend(0.28));
        let tile = |x: f32, y: f32| self.at([211.0 + 65.0 * x, 64.0 * y, 65.0, 64.0]);
        let leaf = |rect: Rect| rounded(rect, [33.0, 0.0, 33.0, 0.0]);
        self.disc(243.5, 32.0, 32.0, self.blend(0.62));
        self.shape(&leaf(tile(1.0, 0.0)), soft);
        self.shape(&rounded(tile(0.0, 1.0), [0.0, 64.0, 0.0, 0.0]), strong);
        for (x, y) in [(293.5, 82.0), (322.5, 82.0), (293.5, 110.0), (322.5, 110.0)] {
            self.disc(x, y, 17.5, self.blend(0.62));
        }
        self.disc(308.0, 96.0, 12.0, strong);
        self.shape(&leaf(tile(0.0, 2.0)), soft);
        self.disc(308.5, 160.0, 32.0, self.blend(0.62));
        self.title([22.0, 20.0, 176.0, 152.0], 58.0)
    }

    /// A crescent with its orbits among stars.
    fn moon(&self, seed: u64) -> Title {
        let clip = self.painter.with_clip_rect(self.rect);
        let center = self.point(247.0, 96.0);
        for radius in [103.0, 127.0, 151.0] {
            // Whole circles: their cut corners fall outside the rounded edge.
            clip.circle_stroke(center, radius, Stroke::new(1.0, self.blend(0.22)));
        }
        for star in 0..18u64 {
            let x = (star * 47 + seed % 31) % 336 + 2;
            let y = (star * 73 + seed % 17) % 184 + 4;
            let radius = 0.5 + (star % 3) as f32 * 0.5;
            clip.circle_filled(self.point(x as f32, y as f32), radius, self.blend(0.6));
        }
        let (moon, night) = (
            circle(center, 66.0),
            circle(center + vec2(32.0, -16.0), 66.0),
        );
        let area = Rect::from_center_size(center, vec2(132.0, 132.0));
        gradient(
            self.painter,
            moon,
            area,
            140.0,
            [self.glyph, self.blend(0.7)],
        );
        let shade = self.surface.lerp_to_gamma(Color32::BLACK, 0.06);
        fill(self.painter, cut(&night, &self.edge), shade);
        self.title([26.0, 24.0, 152.0, 144.0], 51.0)
    }

    /// A sun over two hills and the sea.
    fn hills(&self) -> Title {
        self.disc(262.0, 66.0, 36.0, self.glyph);
        let sea = self.at([0.0, 128.0, 340.0, 64.0]);
        self.shape(&rounded(sea, [0.0; 4]), self.blend(0.2));
        self.disc(296.0, 238.0, 108.0, self.blend(0.42));
        self.disc(22.0, 262.0, 128.0, self.blend(0.58));
        self.title([22.0, 14.0, 190.0, 104.0], 54.0)
    }

    /// Bars around a middle line, the later ones paler.
    fn bars(&self, seed: u64) -> Title {
        let mut shapes = Vec::new();
        for bar in 0..44u32 {
            let x = 18.0 + 7.0 * bar as f32;
            let t = bar as f32 + (seed % 23) as f32;
            let wave = (t * 0.9).sin() * (t * 0.37).cos() + 0.35 * (t * 2.1).sin();
            let height = 10.0 + 58.0 * wave.abs().min(1.2);
            let color = if bar < 25 { 0.95 } else { 0.35 };
            let rect = self.at([x, 122.0 - height / 2.0, 4.0, height]);
            shapes.push(Shape::rect_filled(rect, 2.0, self.blend(color)));
        }
        self.painter.extend(shapes);
        self.title([22.0, 14.0, 296.0, 50.0], 32.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_wraps_between_words_only() {
        let wrap = |name: &str| {
            let words: Vec<&str> = name.split_whitespace().collect();
            wrap(&words, 8.0, |text| text.chars().count() as f32)
        };
        assert_eq!(wrap("Tide clock"), ["Tide", "clock"]);
        assert_eq!(wrap("a b  c Harbor"), ["a b c", "Harbor"]);
        assert_eq!(wrap("Guidelines x"), ["Guidelines", "x"]);
        assert!(wrap(" ").is_empty());
    }

    #[test]
    fn grounds_keep_the_hue_and_are_pale() {
        let green = tint(Color32::from_rgb(0x0d, 0x39, 0x2f), 0.15, 0.9);
        assert!(green.g() > green.b() && green.b() > green.r() && green.r() > 190);
        let gray = tint(Color32::from_gray(80), 0.15, 0.9);
        assert_eq!((gray.r(), gray.g()), (gray.b(), gray.b()));
    }
}
