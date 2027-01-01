//! A page of liquid glass, the one that `pan_bench --sheet glass` measures: what it costs the GPU.
use super::{
    tests::{gpu, Window},
    *,
};
use crate::{
    board::{Camera, ResourceKind},
    tab::fixture::{self, node, FONT, FONT_BYTES},
};
use fagent_paint_vello::small_copy;
use serde_json::{json, Value};

#[path = "../../examples/pan_bench/glass.rs"]
#[allow(dead_code)]
mod glass;
#[path = "../../examples/support/passes.rs"]
mod passes;

/// Its windows, with the fonts and images of fixtures.
fn page() -> Value {
    let mut nodes = vec![node("home", None, "page", json!({}))];
    nodes.extend(glass::operations().into_iter().map(|mut operation| {
        let props = &mut operation["props"];
        if props.get("fontId").is_some() {
            props["fontId"] = json!(FONT);
        }
        let text = |key: &str| operation[key].as_str().unwrap().to_owned();
        let (id, parent, kind) = (text("id"), text("parentId"), text("kind"));
        node(&id, Some(&parent), &kind, operation["props"].take())
    }));
    nodes.into()
}

/// Computes the page and answers what it asks for.
fn load(gpu: &Gpu, window: &mut Window<'_>, tab: &mut Tab) {
    let photo = DecodedImage {
        width: 3,
        height: 2,
        rgba: [[210, 120, 60, 255], [60, 120, 210, 255]]
            .concat()
            .repeat(3),
        reversed: [false; 2],
    };
    while tab.has_work() {
        fixture::step(tab);
        for resource in tab.take_requests() {
            if resource.kind == ResourceKind::Font {
                tab.font(resource, Some(FONT_BYTES));
                continue;
            }
            let copy = small_copy(&photo.rgba, photo.width, photo.height).unwrap();
            tab.copy(&resource, copy);
            let (image, _) = window.painter.upload(gpu, &photo, u32::MAX);
            tab.image(resource, Some(image));
        }
    }
    assert_eq!(tab.remaining(), 0);
}

/// It was up to 860 when shadows went through filters and every fill that blends had a layer. Passes are only counted
/// on Metal, layers everywhere: there were 2,700 at just over 25 %, and 670 with the shadows computed.
#[test]
fn a_page_of_glass_takes_few_render_passes_at_any_zoom() {
    let Some(gpu) = gpu() else { return };
    passes::watch(&gpu.queue);
    let mut window = Window::sized(&gpu, [3840, 2160]);
    let mut tab = fixture::tab(page());
    load(&gpu, &mut window, &mut tab);
    assert_eq!(tab.board().frames.len(), 18);
    // The middle of the seventh window.
    let at = &tab.board().frames[6];
    let (x, y) = (at.x + at.width / 2.0, at.y + at.height / 2.0);
    let mut counted = Vec::new();
    // With the most layers that it may take there.
    for (zoom, most) in [
        (0.12, 170),
        (0.2, 120),
        (0.249, 70),
        (0.251, 390),
        (0.35, 350),
        (0.5, 90),
        (0.75, 50),
        (1.0, 30),
        (2.0, 10),
        (4.0, 10),
    ] {
        tab.camera = Camera {
            zoom,
            x: 960.0 - x * zoom,
            y: 525.0 - y * zoom,
        };
        while window.draw(&mut tab) {}
        // Once more, as in a pinch: with all pictures there.
        tab.camera.zoom *= 1.001;
        let (before, layers) = (passes::count(), window.painter.draws().layers);
        window.draw(&mut tab);
        counted.push((
            zoom,
            (window.painter.draws().layers - layers, most),
            passes::count().zip(before).map(|(now, then)| now - then),
        ));
    }
    println!("{counted:?}");
    for (zoom, (layers, most), passes) in counted {
        assert!((1..=most).contains(&layers), "{layers} layers at {zoom}");
        // From there the light along the smoothed corners is as wide as what they differ by from round ones, and has
        // its filter.
        let most = if zoom < 4.0 { 20 } else { 30 };
        assert!(
            passes.is_none_or(|passes| passes <= most),
            "{passes:?} at {zoom}"
        );
    }
}
