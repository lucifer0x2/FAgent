//! The board looks the same whether other threads help the UI thread or not. The scenes themselves
//! are compared by `vello_gpu`'s own tests as well, with everything the board does not use.
use super::{
    tests::{board, gpu, Window},
    threads,
};
use crate::tab::Tab;
use fagent_engine_wasm::{draw, DrawStats};
use fagent_paint_vello::{GpuPainter, GpuText};

const SIZE: [u32; 2] = [2400, 1600];
/// From the whole page to letters taller than the screen.
const ZOOMS: [f64; 6] = [0.05, 0.16, 0.33, 0.8, 1.7, 21.0];

fn look(tab: &mut Tab, zoom: f64) {
    tab.camera.zoom = zoom;
    (tab.camera.x, tab.camera.y) = (-37.3 * zoom, -11.9 * zoom);
}

#[test]
fn threads_record_what_one_does() {
    let Some(gpu) = gpu() else { return };
    // Only for the resources a painter wants.
    let target = vello_gpu::RenderTargetConfig {
        format: wgpu::TextureFormat::Rgba8Unorm,
        width: 1,
        height: 1,
    };
    let (_, mut resources) = vello_gpu::Renderer::new(&gpu.device, &gpu.queue, &target);
    let mut scenes = [0, 1, threads::count(), 9].map(|threads| {
        let mut scene = vello_gpu::Scene::new(SIZE[0] as u16, SIZE[1] as u16);
        scene.set_strip_threads(threads, || {});
        scene
    });
    let mut most = 0;
    for shadow in [false, true] {
        let mut tab = board(shadow);
        for zoom in ZOOMS {
            look(&mut tab, zoom);
            // With and without the level of detail.
            for collapse in [0.0, 20.0] {
                let view = tab.camera.view(2.0, SIZE.into(), collapse);
                let recorded = scenes.each_mut().map(|scene| {
                    scene.reset();
                    let mut painter = GpuPainter {
                        scene,
                        resources: &mut resources,
                        text: GpuText::Outlines,
                    };
                    let stats: DrawStats = draw(&mut painter, &mut tab.model, &view);
                    scene.flush();
                    most = most.max(stats.glyphs);
                    scene.recorded()
                });
                for other in &recorded[1..] {
                    assert!(*other == recorded[0], "zoom {zoom}, shadow {shadow}");
                }
            }
        }
    }
    assert!(most > 1500, "{most} glyphs are too few for threads");
}

#[test]
fn threads_draw_the_same_pixels() {
    let Some(gpu) = gpu() else { return };
    let mut tab = board(true);
    let mut windows = [0, threads::count()].map(|threads| {
        let mut window = Window::sized(&gpu, SIZE);
        window.painter.set_strip_threads(threads);
        window
    });
    for zoom in ZOOMS {
        look(&mut tab, zoom);
        let [one, many] = windows.each_mut().map(|window| {
            window.draw(&mut tab);
            window.pixels()
        });
        assert!(one == many, "zoom {zoom}");
        let first = &one[..4];
        assert!(one.chunks(4).any(|pixel| pixel != first), "zoom {zoom}");
    }
}
