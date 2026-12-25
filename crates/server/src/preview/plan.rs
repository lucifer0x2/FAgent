//! Where each node goes on a preview and which of its files it is drawn from.
use fagent_paint_core::Cell;
use serde_json::Value;

/// One exported PNG: its pixels per design pixel and its size in pixels.
#[derive(Clone, Copy, Debug)]
pub struct File {
    pub scale: f64,
    pub width: u32,
    pub height: u32,
}

impl File {
    /// From metadata with `scale`, `width` and `height`; `None` when one is missing.
    pub fn of(meta: &Value) -> Option<Self> {
        let side = |key: &str| meta[key].as_u64().and_then(|n| u32::try_from(n).ok());
        Some(Self {
            scale: meta["scale"].as_f64()?,
            width: side("width")?,
            height: side("height")?,
        })
    }
}

/// One node on the preview, drawn from its file number `file`.
#[derive(Debug, PartialEq, Eq)]
pub struct Place {
    pub file: usize,
    pub cell: Cell,
}

#[derive(Debug)]
pub struct Plan {
    pub width: u32,
    pub height: u32,
    /// Preview pixels per design pixel, one for all nodes so their sizes compare.
    pub scale: f64,
    pub places: Vec<Place>,
}

impl Plan {
    /// Nodes left to right with tops aligned, the longest edge at most `edge`. The scale never
    /// passes a node's largest file, so nothing is upscaled; each node is then drawn from its
    /// smallest file that is large enough. `nodes` and every node's files must not be empty.
    pub fn new(nodes: &[Vec<File>], edge: u32) -> Self {
        let largest: Vec<File> = nodes
            .iter()
            .filter_map(|files| {
                files
                    .iter()
                    .copied()
                    .max_by(|a, b| a.scale.total_cmp(&b.scale))
            })
            .collect();
        let gap = edge / 64;
        let gaps = gap * (nodes.len() as u32).saturating_sub(1);
        let wide: f64 = largest.iter().map(|f| f64::from(f.width) / f.scale).sum();
        let tall = largest
            .iter()
            .map(|f| f64::from(f.height) / f.scale)
            .fold(0.0, f64::max);
        let scale = largest
            .iter()
            .map(|f| f.scale)
            .fold(f64::INFINITY, f64::min)
            .min(f64::from(edge - gaps) / wide)
            .min(f64::from(edge) / tall);

        let mut places: Vec<Place> = nodes
            .iter()
            .zip(&largest)
            .map(|(files, largest)| {
                let (file, source) = files
                    .iter()
                    .enumerate()
                    .filter(|(_, f)| f.scale >= scale)
                    .min_by(|a, b| a.1.scale.total_cmp(&b.1.scale))
                    .unwrap_or((0, largest));
                let side = |of_largest: u32, of_source: u32| {
                    let length = f64::from(of_largest) / largest.scale * scale;
                    // The tolerance keeps an exact fit from losing a pixel to float rounding.
                    ((length + 1e-6) as u32).clamp(1, of_source)
                };
                let cell = Cell {
                    x: 0,
                    y: 0,
                    width: side(largest.width, source.width),
                    height: side(largest.height, source.height),
                };
                Place { file, cell }
            })
            .collect();

        // Slivers are kept one pixel wide; the widest node gives those pixels back.
        let total = places.iter().map(|p| p.cell.width).sum::<u32>() + gaps;
        if let Some(widest) = places.iter_mut().max_by_key(|p| p.cell.width) {
            widest.cell.width -= total.saturating_sub(edge);
        }
        let mut x = 0;
        for place in &mut places {
            place.cell.x = x;
            x += place.cell.width + gap;
        }
        Self {
            width: x - gap,
            height: places.iter().map(|p| p.cell.height).max().unwrap_or(1),
            scale,
            places,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(scale: f64, width: u32, height: u32) -> File {
        File {
            scale,
            width,
            height,
        }
    }
    fn cells(plan: &Plan) -> Vec<(u32, u32, u32)> {
        let cell = |p: &Place| (p.cell.x, p.cell.width, p.cell.height);
        plan.places.iter().map(cell).collect()
    }

    #[test]
    fn nodes_stand_side_by_side_at_one_scale_within_the_edge() {
        let phone = || vec![png(1.0, 390, 844)];
        let plan = Plan::new(&[phone(), phone(), phone()], 1024);
        assert_eq!((plan.width, plan.height), (1022, 715));
        assert_eq!(
            cells(&plan),
            [(0, 330, 715), (346, 330, 715), (692, 330, 715)]
        );
        assert!((plan.scale - 992.0 / 1170.0).abs() < 1e-9);
        // The same frames exported at other scales give the same picture.
        let mixed = [
            vec![png(2.0, 780, 1688)],
            phone(),
            vec![png(4.0, 1560, 3376)],
        ];
        assert_eq!(cells(&Plan::new(&mixed, 1024)), cells(&plan));
    }

    #[test]
    fn an_exact_fit_uses_the_whole_edge() {
        for (width, height) in [(1440, 900), (393, 852), (1000, 3), (7, 999)] {
            for edge in [256, 1000, 1023, 2048] {
                let plan = Plan::new(&[vec![png(4.0, width * 4, height * 4)]], edge);
                let largest = (width * 4).max(height * 4);
                assert_eq!(plan.width.max(plan.height), edge.min(largest));
            }
        }
    }

    #[test]
    fn nothing_is_upscaled() {
        let small = Plan::new(&[vec![png(1.0, 40, 30)]], 2048);
        assert_eq!((small.width, small.height, small.scale), (40, 30, 1.0));
        // One low-resolution file bounds the common scale.
        let pair = [vec![png(0.25, 100, 50)], vec![png(1.0, 400, 200)]];
        let plan = Plan::new(&pair, 2048);
        assert_eq!(plan.scale, 0.25);
        assert_eq!(cells(&plan), [(0, 100, 50), (132, 100, 50)]);
    }

    #[test]
    fn each_node_uses_its_smallest_file_that_is_large_enough() {
        let sizes = vec![png(3.0, 1200, 2400), png(1.0, 400, 800), png(0.5, 200, 400)];
        let file = |edge| Plan::new(std::slice::from_ref(&sizes), edge).places[0].file;
        assert_eq!([file(256), file(400), file(800), file(801)], [2, 2, 1, 0]);
    }

    #[test]
    fn slivers_and_the_largest_exports_stay_within_the_edge() {
        let mut nodes = vec![vec![png(4.0, 65_535, 976)]];
        nodes.extend((0..7).map(|_| vec![png(4.0, 1, 976)]));
        let plan = Plan::new(&nodes, 256);
        assert_eq!(plan.width, 256);
        assert!(plan.places.iter().all(|p| p.cell.width >= 1));
        let tower = Plan::new(&[vec![png(1.0, 1, 64_000_000)]], 2048);
        assert_eq!((tower.width, tower.height), (1, 2048));
    }
}
