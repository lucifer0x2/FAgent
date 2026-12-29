//! Blurs and made textures on the board: their pictures are made while it is drawn, a few milliseconds per frame.
use super::{
    tests::{difference, gpu, Window, SCALE},
    *,
};
use crate::{
    board::Camera,
    tab::fixture::{self, node, FONT},
};
use serde_json::{json, Value};

/// Three phone screens with cards and text, each under a bar at the top and one at the bottom edge; one
/// card is blurred, one has noise, one the dot of another as its pattern, and one a rough edge.
fn screens(effects: bool, title: &str) -> Value {
    let glass = |radius: f32| match effects {
        true => json!([{"type":"backdrop-blur","radius":radius}]),
        false => json!([]),
    };
    let mut nodes = vec![node("home", None, "page", json!({}))];
    for frame in ["one", "two", "three"] {
        let fill = json!({"type":"linear","angle":160,"stops":[[0,"#fff1c4"],[1,"#3d6bd9"]]});
        let look =
            json!({"width":390,"height":700,"radius":32,"fill":fill,"layout":{"mode":"free"}});
        nodes.push(node(frame, Some("home"), "frame", look));
        for card in 0..7 {
            let id = format!("{frame}-{card}");
            let blur = json!([{"type":"blur","radius":3}]);
            let (fill, own) = match card {
                3 => (json!("#ffffff"), blur),
                4 => (
                    json!(["#ffffff", {"type":"noise","size":2,"opacity":0.2}]),
                    json!([]),
                ),
                5 => (
                    json!({"type":"pattern","nodeId":format!("{frame}-0-d"),"scale":0.3}),
                    json!([]),
                ),
                6 => (
                    json!("#ffcc00"),
                    json!([{"type":"texture","size":4,"radius":6}]),
                ),
                _ => (json!("#ffffff"), json!([])),
            };
            let (fill, own) = match effects {
                true => (fill, own),
                false => (json!("#ffffff"), json!([])),
            };
            let look = json!({"x":16,"y":16 + card * 96,"width":358,"height":84,"radius":16,
                "fill":fill,"clip":true,"layout":{"mode":"free"},"effects":own});
            nodes.push(node(&id, Some(frame), "frame", look));
            let text = json!({"x":90,"y":12,"width":250,"height":60,"fontId":FONT,"text":title,
                "fontSize":17,"lineHeight":22,"fill":"#13182a"});
            nodes.push(node(&format!("{id}-t"), Some(&id), "text", text));
            let dot = json!({"x":14,"y":14,"width":56,"height":56,"radius":12,"fill":"#ff2d55"});
            nodes.push(node(&format!("{id}-d"), Some(&id), "rectangle", dot));
        }
        for (bar, y, height, radius) in [("top", 0, 88, 10.0), ("bottom", 616, 84, 20.0)] {
            let look = json!({"x":0,"y":y,"width":390,"height":height,"fill":"#ffffff60",
                "effects":glass(radius),"layout":{"mode":"free"}});
            nodes.push(node(&format!("{frame}-{bar}"), Some(frame), "frame", look));
        }
    }
    nodes.into()
}

const TITLE: &str = "Swim lanes open at noon and close when they are full";

/// Draws until nothing is left to do; how many frames that took.
fn settle(window: &mut Window<'_>, tab: &mut Tab) -> usize {
    let mut frames = 1;
    while window.draw(tab) {
        frames += 1;
        assert!(frames < 200, "it never rests");
    }
    frames
}

fn first_look(gpu: &Gpu, tab: &mut Tab) -> Vec<u8> {
    let mut window = Window::open(gpu);
    settle(&mut window, tab);
    window.pixels()
}

#[test]
fn a_board_with_blurs_shows_the_same_wherever_it_was_panned_from() {
    let Some(gpu) = gpu() else { return };
    let mut tab = fixture::with_text(screens(true, TITLE));
    tab.set_pixels_per_point(SCALE.into());
    let mut window = Window::open(&gpu);
    for zoom in [0.3, 0.55, 1.0, 1.6] {
        tab.camera = Camera {
            zoom,
            x: 21.3,
            y: 13.7,
        };
        window.draw(&mut tab);
        let way = [
            (-60.0, -40.5),
            (-90.0, 3.0),
            (-40.0, -75.0),
            (33.0, -60.0),
            (70.0, 90.0),
        ];
        for (step, (x, y)) in way.into_iter().cycle().take(12).enumerate() {
            tab.pan(x, y);
            // Some pictures may still be missing when the board is panned on.
            window.draw(&mut tab);
            if step % 4 == 3 {
                settle(&mut window, &mut tab);
                let (_, apart) = difference(&window.pixels(), &first_look(&gpu, &mut tab));
                assert!(apart <= 2, "zoom {zoom}, step {step}: {apart} of 255");
            }
        }
    }
}

#[test]
fn a_board_whose_blurs_are_done_rests() {
    let Some(gpu) = gpu() else { return };
    let mut tab = fixture::with_text(screens(true, TITLE));
    let mut window = Window::open(&gpu);
    settle(&mut window, &mut tab);
    let shown = window.pixels();
    let draws = window.painter.draws();
    assert_eq!(
        draws.whole, 1,
        "the others only drew where pictures came in"
    );
    assert!(!window.draw(&mut tab), "no other frame is wanted");
    assert_eq!(window.painter.draws(), draws, "and none draws anything");
    let mut plain = fixture::with_text(screens(false, TITLE));
    let (apart, _) = difference(&shown, &first_look(&gpu, &mut plain));
    assert!(apart > 20_000, "there are blurs: {apart}");
}

#[test]
fn textures_of_pictures_are_freed_with_their_frames() {
    let Some(gpu) = gpu() else { return };
    let mut tab = fixture::with_text(screens(true, TITLE));
    tab.camera.zoom = 0.4;
    let mut window = Window::open(&gpu);
    settle(&mut window, &mut tab);
    // Of all there are: three blurs in each frame, and noise, a tile and a rough edge in several sizes.
    const ALL: usize = 3 * (3 + 4 + 5 + 9);
    let bin = |window: &mut Window<'_>| window.painter.board.vello.freed();
    assert_eq!(bin(&mut window), 0);
    fixture::receive(&mut tab, 2, screens(true, "Other words behind it all"));
    fixture::load(&mut tab);
    settle(&mut window, &mut tab);
    assert_eq!(bin(&mut window), ALL, "of the frames before");
    assert_ne!(window.pixels(), {
        let mut old = fixture::with_text(screens(true, TITLE));
        old.camera = tab.camera;
        first_look(&gpu, &mut old)
    });
    // The project is closed. No board is drawn any more, but the shell is.
    drop(tab);
    window.painter.free_textures(Default::default());
    assert_eq!(bin(&mut window), 2 * ALL);
    assert_eq!(window.painter.board.vello.drain_images(), 0);
}

#[test]
fn a_new_gpu_gets_pictures_of_its_own() {
    let Some(gpu) = gpu() else { return };
    let mut tab = fixture::with_text(screens(true, TITLE));
    let mut window = Window::open(&gpu);
    settle(&mut window, &mut tab);
    let before = window.pixels();
    gpu.device.destroy();
    let again = Gpu::new(instance(), None).unwrap();
    let mut window = Window::open(&again);
    tab.forget_images();
    fixture::load(&mut tab);
    settle(&mut window, &mut tab);
    assert_eq!(window.pixels(), before);
}
