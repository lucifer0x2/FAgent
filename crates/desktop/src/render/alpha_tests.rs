//! Scenes with so much coverage that the GPU loses its place in it.
use super::{
    tests::{board, difference, gpu, read, Window, SCALE},
    vello_target::COVERAGE_MAX,
};
use crate::board::Camera;
use crate::tab::{
    fixture::{self, node},
    Tab,
};
use fagent_paint_vello::vello_common::{
    kurbo::{BezPath, Rect, Shape},
    peniko::Color,
};
use serde_json::json;

const WIDTH: u32 = 4096;
const HEIGHT: u32 = 256;
/// Rows from here on show what is compared.
const TOP: u32 = 204;

/// Bars over the lower rows, whose coverage comes after at least `padding` bytes of that of faint
/// lines over the upper ones. Returns the lower rows, and how much coverage there is.
fn draw(gpu: &super::Gpu, padding: usize) -> (Vec<u8>, usize) {
    let mut scene = vello_gpu::Scene::new(WIDTH as u16, HEIGHT as u16);
    let rects = |rects: &mut dyn Iterator<Item = Rect>| {
        let mut path = BezPath::new();
        rects.for_each(|rect| path.extend(rect.path_elements(0.1)));
        path
    };
    let lines = (0..TOP / 4 - 1).map(|row| f64::from(row * 4) + 1.0);
    let lines = rects(&mut lines.map(|y| Rect::new(0.0, y, WIDTH.into(), y + 1.5)));
    let bars = (0..WIDTH / 2).map(|bar| f64::from(bar * 2));
    let bars = rects(&mut bars.map(|x| Rect::new(x, TOP.into(), x + 1.0, HEIGHT.into())));
    scene.set_paint(Color::from_rgba8(0, 0, 0, 9));
    while scene.coverage_bytes() < padding {
        scene.fill_path(&lines);
    }
    scene.set_paint(Color::BLACK);
    scene.fill_path(&bars);
    let size = wgpu::Extent3d {
        width: WIDTH,
        height: HEIGHT,
        depth_or_array_layers: 1,
    };
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let config = vello_gpu::RenderTargetConfig {
        format,
        width: WIDTH as u16,
        height: HEIGHT as u16,
    };
    let (mut renderer, mut resources) = vello_gpu::Renderer::new(&gpu.device, &gpu.queue, &config);
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    renderer
        .render(
            &scene,
            &mut resources,
            &mut encoder,
            vello_gpu::RenderTarget {
                view: &texture.create_view(&Default::default()),
                depth_view: None,
            },
            &vello_gpu::TextureBindings::new(),
            vello_gpu::RenderOptions::default(),
        )
        .unwrap();
    gpu.queue.submit([encoder.finish()]);
    let lower = read(gpu, &texture).split_off((TOP * WIDTH * 4) as usize);
    (lower, scene.coverage_bytes())
}

#[test]
fn coverage_is_found_up_to_the_limit() {
    let Some(gpu) = gpu() else { return };
    let (expected, _) = draw(&gpu, 0);
    let (pixels, coverage) = draw(&gpu, COVERAGE_MAX);
    assert!(coverage > COVERAGE_MAX);
    assert!(pixels == expected, "bars are not where they should be");
}

#[test]
fn a_view_with_more_is_drawn_in_parts() {
    let Some(gpu) = gpu() else { return };
    let mut tab = board(true);
    let mut windows = [COVERAGE_MAX, 40_000].map(|max| {
        let mut window = Window::sized(&gpu, [1500, 1300]);
        window.painter.board.vello.coverage_max = max;
        window
    });
    let mut look = |tab: &mut Tab| {
        let [(whole, most), (parts, least)] = windows.each_mut().map(|window| {
            window.draw(tab);
            let coverage = window.painter.board.vello.coverage();
            (window.pixels(), coverage)
        });
        let (count, apart) = difference(&whole, &parts);
        // As a panned board and one that is drawn anew.
        assert!(apart <= 5, "{count} pixels, {apart} of 255");
        (most, least)
    };
    for zoom in [0.4, 1.0, 2.3] {
        tab.camera.zoom = zoom;
        let (most, least) = look(&mut tab);
        assert!(
            least < 40_000 && most > 40_000,
            "{zoom}: {least} of {most} bytes"
        );
        tab.pan(-90.0, -40.0);
        look(&mut tab);
    }
}

/// The first part clears the whole texture and is the only one with depth.
#[test]
fn parts_show_what_the_whole_does_over_an_older_picture() {
    let Some(gpu) = gpu() else { return };
    let mut tab = board(true);
    let mut parts = Window::open(&gpu);
    parts.painter.board.vello.coverage_max = 0;
    // Full, then with content at one side only, then full again.
    for (zoom, x) in [
        (1.0, 0.0),
        (1.0, -560.0),
        (1.0, 620.0),
        (0.6, 0.0),
        (2.0, -90.0),
    ] {
        tab.camera = Camera { zoom, x, y: 7.77 };
        parts.draw(&mut tab);
        let shown = parts.pixels();
        let mut whole = Window::open(&gpu);
        whole.draw(&mut tab);
        let (count, apart) = difference(&whole.pixels(), &shown);
        println!("parts at {zoom}, {x}: {count} pixels, {apart} of 255");
        // As in `a_view_with_more_is_drawn_in_parts`.
        assert!(apart <= 5, "{zoom}, {x}: {count} pixels, {apart} of 255");
        // Depth hides nothing that belongs there.
        assert!(parts.painter.board.vello.depth.take().is_some());
        tab.camera.zoom *= 1.01;
        parts.draw(&mut tab);
        let without = parts.pixels();
        let mut parts_again = Window::open(&gpu);
        parts_again.painter.board.vello.coverage_max = 0;
        parts_again.draw(&mut tab);
        assert!(parts_again.pixels() == without, "{zoom}, {x}: depth");
        parts = parts_again;
    }
}

/// The label of an image that is not there yet is wider than the image: it reaches into the next
/// part of the view, and into what comes in when it is panned.
#[test]
fn labels_go_on_in_the_next_part() {
    let Some(gpu) = gpu() else { return };
    let mut nodes = vec![node("home", None, "page", json!({}))];
    nodes.push(node(
        "one",
        Some("home"),
        "frame",
        json!({"width":1600,"height":900,"fill":"#ffffff","layout":{"mode":"free"}}),
    ));
    nodes.extend((0..90).map(|i| {
        let look = json!({"x":10 + i % 9 * 130,"y":20 + i / 9 * 40,"width":12,"height":30,
            "assetId":"gone"});
        node(&format!("i{i}"), Some("one"), "image", look)
    }));
    let mut tab = fixture::tab(nodes.into());
    tab.set_pixels_per_point(SCALE.into());
    fixture::load(&mut tab);
    let mut windows = [Window::open(&gpu), Window::open(&gpu)];
    windows[1].painter.board.vello.coverage_max = 0;
    for zoom in [0.6, 1.0, 1.7] {
        tab.camera = Camera {
            zoom,
            x: 11.3,
            y: 7.77,
        };
        for pan in [(0.0, 0.0), (-64.0, 0.0), (90.0, 0.0), (-33.0, -21.0)] {
            tab.pan(pan.0, pan.1);
            let [whole, parts] = windows.each_mut().map(|window| {
                window.draw(&mut tab);
                window.pixels()
            });
            let mut fresh = Window::open(&gpu);
            fresh.draw(&mut tab);
            assert!(whole == fresh.pixels(), "{zoom}, {pan:?}: panned");
            assert!(parts == whole, "{zoom}, {pan:?}: in parts");
        }
    }
    assert!(windows[1].painter.board.vello.divided > 0);
}
