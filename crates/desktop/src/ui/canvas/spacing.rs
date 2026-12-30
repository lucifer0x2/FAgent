//! The parts of a stack that hold nothing: its padding and the gaps between its children. Boxes
//! `[x, y, width, height]` in, boxes out, in px of the frame.
use fagent_engine_wasm::Stack;

/// Computed places are off by less, px.
const OFF: f64 = 0.05;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Band {
    pub rect: [f64; 4],
    /// How much of the way it takes: the padding, or the real space between two children.
    pub size: f64,
    pub is_gap: bool,
}

/// From one place to another along an axis.
type Way = [f64; 2];

fn long([from, to]: Way) -> f64 {
    (to - from).max(0.0)
}

/// The padding from the top on clockwise, then the gaps in the order of the children. Those that
/// take no space are left out.
pub fn bands(rule: &Stack, bounds: [f64; 4], children: &[[f64; 4]]) -> Vec<Band> {
    let [top, right, bottom, left] = rule.insets.map(f64::from);
    let [x, y, width, height] = bounds;
    // A stroke in the box is around the padding.
    let outer = [
        [x + left, x + width - right],
        [y + top, y + height - bottom],
    ];
    let sizes = rule.padding.map(f64::from);
    let [top, right, bottom, left] = sizes;
    let inner = [
        [outer[0][0] + left, outer[0][1] - right],
        [outer[1][0] + top, outer[1][1] - bottom],
    ];
    let band = |across: Way, down: Way, size: f64| Band {
        rect: [across[0], down[0], long(across), long(down)],
        size,
        is_gap: false,
    };
    // The corners belong to the upper and the lower one.
    let padding = [
        band(outer[0], [outer[1][0], inner[1][0]], top),
        band([inner[0][1], outer[0][1]], inner[1], right),
        band(outer[0], [inner[1][1], outer[1][1]], bottom),
        band([outer[0][0], inner[0][0]], inner[1], left),
    ];
    let mut bands = Vec::from(padding);
    bands.extend(gaps(rule, inner, children));
    bands.retain(|band| band.rect[2] > 0.0 && band.rect[3] > 0.0);
    bands
}

fn gaps(rule: &Stack, inner: [Way; 2], children: &[[f64; 4]]) -> Vec<Band> {
    // The index of the axis on which the children follow each other, and of the other one.
    let (main, cross) = if rule.is_row { (0, 1) } else { (1, 0) };
    let side = |child: &[f64; 4], axis: usize| [child[axis], child[axis] + child[axis + 2]];
    let band = |along: Way, across: Way, size: f64| {
        let [x, y] = match rule.is_row {
            true => [along, across],
            false => [across, along],
        };
        Band {
            rect: [x[0], y[0], long(x), long(y)],
            size,
            is_gap: true,
        }
    };
    let mut bands = Vec::new();
    // The end of the line before, across.
    let mut end = None;
    for line in lines(rule, children, |child| side(child, main)) {
        // One that does not wrap is as thick as there is room for, others as their largest child.
        let sides = line.iter().map(|child| side(child, cross));
        let largest = sides.reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])]);
        let thick = largest.filter(|_| rule.wrap).unwrap_or(inner[cross]);
        if let Some(end) = end.replace(thick[1]) {
            let between = [end, thick[0]];
            bands.push(band(inner[main], between, long(between)));
        }
        bands.extend(line.windows(2).map(|pair| {
            let between = [side(&pair[0], main)[1], side(&pair[1], main)[0]];
            band(between, thick, long(between))
        }));
    }
    bands
}

/// The children of each line. In a line every one begins after the one before it and the gap; the
/// first of the next line begins earlier, or it would have had its place there.
fn lines<'a>(
    rule: &Stack,
    children: &'a [[f64; 4]],
    side: impl Fn(&[f64; 4]) -> Way,
) -> Vec<&'a [[f64; 4]]> {
    let gap = f64::from(rule.gap);
    let follows =
        |last: &[f64; 4], next: &[f64; 4]| !rule.wrap || side(next)[0] >= side(last)[1] + gap - OFF;
    children.chunk_by(follows).collect()
}

#[cfg(test)]
#[path = "spacing_tests.rs"]
mod tests;
