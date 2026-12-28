//! The board looks the same whether other threads help the UI thread or not. The scenes themselves
//! are compared by `vello_gpu`'s own tests as well, with everything the board does not use.
use super::{
    tests::{board, gpu, Window},
    threads,
};
use crate::tab::Tab;
use fagent_engine_wasm::draw;

const SIZE: [u32; 2] = [2400, 1600];
/// From the whole page to letters taller than the screen.
const ZOOMS: [f64; 6] = [0.05, 0.16, 0.33, 0.8, 1.7, 21.0];

fn look(tab: &mut Tab, zoom: f64) {
    tab.camera.zoom = zoom;
    (tab.camera.x, tab.camera.y) = (-37.3 * zoom, -11.9 * zoom);
}

/// As many threads as the app has, but one at least: on a single core it has none.
fn some() -> usize {
    threads::count().max(1)
}

/// Needs no GPU.
#[test]
fn threads_record_what_one_does() {
    let mut scenes = [0, 1, some(), 9].map(|threads| {
        let mut scene = vello_gpu::Scene::new(SIZE[0] as u16, SIZE[1] as u16);
        scene.set_strip_threads(threads, || {});
        scene
    });
    // Batches the threads of each scene did.
    let mut by_threads = [0; 4];
    for shadow in [false, true] {
        let mut tab = board(shadow);
        for zoom in ZOOMS {
            look(&mut tab, zoom);
            // With and without the level of detail.
            for collapse in [0.0, 20.0] {
                let view = tab.camera.view(2.0, SIZE.into(), collapse);
                let recorded = scenes.each_mut().map(|scene| {
                    scene.reset();
                    draw(scene, &mut tab.model, &view);
                    scene.flush();
                    scene.recorded()
                });
                for (done, scene) in by_threads.iter_mut().zip(&scenes) {
                    *done += scene.strip_batches().0;
                }
                for other in &recorded[1..] {
                    assert!(*other == recorded[0], "zoom {zoom}, shadow {shadow}");
                }
            }
        }
    }
    let [none, some @ ..] = by_threads;
    assert!(none == 0 && some.iter().all(|&n| n > 0), "{by_threads:?}");
}

#[test]
fn threads_draw_the_same_pixels() {
    let Some(gpu) = gpu() else {
        // Every Mac has one: there this must not pass without having looked.
        if cfg!(target_os = "macos") {
            panic!("no GPU");
        }
        return;
    };
    let mut tab = board(true);
    let mut windows = [0, some()].map(|threads| {
        let mut window = Window::sized(&gpu, SIZE);
        window.painter.set_strip_threads(threads);
        window
    });
    let mut by_threads = 0;
    for zoom in ZOOMS {
        look(&mut tab, zoom);
        let [one, many] = windows.each_mut().map(|window| {
            window.draw(&mut tab);
            window.pixels()
        });
        by_threads += windows[1].painter.board.vello.strip_batches().0;
        assert!(one == many, "zoom {zoom}");
        let first = &one[..4];
        assert!(one.chunks(4).any(|pixel| pixel != first), "zoom {zoom}");
    }
    assert!(by_threads > 0, "the threads did nothing");
}
