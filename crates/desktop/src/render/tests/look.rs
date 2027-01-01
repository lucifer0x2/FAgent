//! What drawing without layers and with a depth texture may change: next to nothing. The board
//! of a window is compared with the exact drawing, layer by layer (level of detail off), and
//! with the same on the CPU.
use super::*;
use fagent_engine_wasm::{draw, Model};
use serde_json::Value;
use vello_cpu::{peniko::ImageAlphaType, Pixmap, RenderContext};

/// Frames with what a real page has and [`board`] does not: sections over the whole width, a
/// card with a picture over its round corners, one that sticks out of its frame, parts that
/// overlap at a corner, half transparent fills, and a shadow only the filter can draw.
fn pages() -> Tab {
    let mut nodes = vec![node("home", None, "page", json!({}))];
    let free = json!({"mode":"free"});
    for (page, radius) in [("one", 0), ("two", 40)] {
        let mut add = |id: &str, parent: &str, kind: &str, look: Value| {
            let parent = match parent {
                "" => page.to_owned(),
                parent => format!("{page}-{parent}"),
            };
            nodes.push(node(&format!("{page}-{id}"), Some(&parent), kind, look));
        };
        let soft = json!([{"x":0,"y":8,"blur":28,"color":"#13182a2e"}]);
        let ring = json!({"color":"#8a5a00","width":2,"align":"center"});
        let blend = json!({"type":"linear","angle":120,"stops":[[0,"#2456d6"],[1,"#d62456aa"]]});
        add(
            "hero",
            "",
            "frame",
            json!({"width":520,"height":180,"fill":"#17324d","layout":free}),
        );
        add(
            "glow",
            "hero",
            "rectangle",
            json!({"x":-60,"y":-60,"width":200,"height":200,
            "radius":100,"fill":"#ffc85788"}),
        );
        add(
            "title",
            "hero",
            "text",
            json!({"x":20,"y":60,"width":700,"height":70,"fontId":FONT,
            "text":"Sections reach both edges","fontSize":52,"lineHeight":60,"fill":"#ffffff"}),
        );
        for (index, x) in [20, 280, 440].into_iter().enumerate() {
            let card = format!("card{index}");
            add(
                &card,
                "",
                "frame",
                json!({"x":x,"y":210,"width":230,"height":210,"radius":18,
                "clip":true,"fill":"#fffaf0","shadow":soft,"layout":free}),
            );
            add(
                &format!("head{index}"),
                &card,
                "rectangle",
                json!({"width":230,"height":90,"fill":blend}),
            );
            add(
                &format!("text{index}"),
                &card,
                "text",
                json!({"x":16,"y":104,"width":300,
                "height":60,"fontId":FONT,"text":"A name that does not fit in here",
                "fontSize":18,"lineHeight":24,"fill":"#1d2433"}),
            );
        }
        add(
            "badge",
            "card1",
            "rectangle",
            json!({"x":180,"y":0,"width":50,"height":34,
            "fill":"#d62456"}),
        );
        add(
            "faded",
            "",
            "frame",
            json!({"x":20,"y":450,"width":230,"height":120,"radius":12,
            "opacity":0.55,"fill":"#2456d6","shadow":soft,"stroke":ring,"layout":free}),
        );
        add(
            "sheet",
            "",
            "frame",
            json!({"x":280,"y":450,"width":220,"height":120,
            "radius":[30,30,0,0],"fill":"#ffffff","shadow":soft,"layout":free}),
        );
        add(
            "bar",
            "",
            "rectangle",
            json!({"y":600,"width":520,"height":60,"fill":"#101418"}),
        );
        let look = json!({"width":520,"height":660,"radius":radius,"clip":true,"fill":"#f4f6fa",
            "layout":free});
        nodes.insert(1, node(page, Some("home"), "frame", look));
    }
    fixture::with_text(nodes.into())
}

/// Frames whose sections reach both sides, each with a line of text that sticks out, so that the
/// clip of the frame has something to cut.
fn bleeds() -> Tab {
    let mut nodes = vec![node("home", None, "page", json!({}))];
    for page in ["one", "two", "three"] {
        let free = json!({"mode":"free"});
        let look = json!({"width":150,"height":500,"clip":true,"fill":"#ffffff","layout":free});
        nodes.push(node(page, Some("home"), "frame", look));
        for (index, fill) in ["#17324d", "#e8a15e", "#000000"].into_iter().enumerate() {
            let look = json!({"y":index * 160,"width":150,"height":120,"fill":fill});
            let id = format!("{page}-{index}");
            nodes.push(node(&id, Some(page), "rectangle", look));
        }
        let text = json!({"x":90,"y":126,"width":200,"height":24,"fontId":FONT,"fontSize":16,
            "lineHeight":24,"text":"Longer than that","fill":"#17324d"});
        nodes.push(node(&format!("{page}-text"), Some(page), "text", text));
    }
    fixture::with_text(nodes.into())
}

/// How far two pictures are apart, and the share of pixels further than 8 of 255.
struct Apart {
    pixels: usize,
    most: usize,
    far: f64,
}

fn apart(a: &[u8], b: &[u8]) -> Apart {
    let mut counts = [0; 256];
    for (a, b) in a.chunks(4).zip(b.chunks(4)) {
        let channels = a.iter().zip(b).map(|(a, b)| a.abs_diff(*b));
        counts[usize::from(channels.max().unwrap())] += 1;
    }
    let over = |limit: usize| counts[limit + 1..].iter().sum::<usize>();
    Apart {
        pixels: over(0),
        most: (0..256).rev().find(|&i| counts[i] > 0).unwrap(),
        far: over(8) as f64 / counts.iter().sum::<usize>() as f64,
    }
}

/// The board of `window` on the CPU, under the same bar and over the same ground.
fn on_the_cpu(model: &mut Model, camera: Camera) -> Vec<u8> {
    let bar = (TOP * SCALE) as u32;
    let (width, height) = (SIZE[0], SIZE[1] - bar);
    let view = camera.view(SCALE.into(), (width, height), 0.0);
    let mut context = RenderContext::new(width as u16, height as u16);
    draw(&mut context, model, &view);
    context.flush();
    let mut pixels = Pixmap::new(width as u16, height as u16);
    context.render(&mut pixels, &mut vello_cpu::Resources::new());
    let board = pixels.take_rgba8(ImageAlphaType::AlphaPremultiplied);
    let over = |pixel: &[u8]| {
        let ground = 255 - pixel[3];
        [pixel[0] + ground, pixel[1] + ground, pixel[2] + ground, 255]
    };
    board.chunks(4).flat_map(over).collect()
}

/// `pixels` of a window without its bar.
fn canvas(pixels: &[u8]) -> &[u8] {
    &pixels[(TOP * SCALE) as usize * SIZE[0] as usize * 4..]
}

#[test]
fn the_board_looks_as_its_layers_do() {
    let Some(gpu) = gpu() else { return };
    let boards = [
        ("cards", board(false)),
        ("shadows", board(true)),
        ("pages", pages()),
        ("bleeds", bleeds()),
    ];
    for (name, mut tab) in boards {
        tab.set_pixels_per_point(SCALE.into());
        // Below 25% the level of detail changes the picture itself.
        for zoom in [0.27, 0.5, 0.83, 1.0, 1.61, 3.3] {
            tab.camera = Camera {
                zoom,
                x: 11.3,
                y: 7.77,
            };
            let mut exact = Window::open(&gpu);
            exact.collapse = 0.0;
            exact.draw(&mut tab);
            let (exact, now) = (exact.pixels(), Window::first_look(&gpu, &mut tab));
            let cpu = on_the_cpu(&mut tab.model, tab.camera);
            let change = apart(canvas(&exact), canvas(&now));
            let [before, after] = [&exact, &now].map(|look| apart(canvas(look), &cpu));
            println!(
                "{name} at {zoom}: {} pixels, {} of 255 at most, {:.4} % by more than 8; \
                 to the CPU {:.4} % before ({}), {:.4} % now ({})",
                change.pixels,
                change.most,
                100.0 * change.far,
                100.0 * before.far,
                before.most,
                100.0 * after.far,
                after.most,
            );
            assert_eq!(change.far, 0.0, "{name} at {zoom}: {}", change.most);
            assert!(after.far < 0.005, "{name} at {zoom}: {:.4}", after.far);
        }
    }
}

/// A depth texture that takes memory, as a GPU without other ones gives the board.
fn stored_depth(gpu: &Gpu, (width, height): (u32, u32)) -> wgpu::TextureView {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth24Plus,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    texture.create_view(&Default::default())
}

#[test]
fn a_depth_texture_changes_no_pixel() {
    let Some(gpu) = gpu() else { return };
    for mut tab in [board(true), pages()] {
        tab.set_pixels_per_point(SCALE.into());
        let mut without = Window::open(&gpu);
        // Makes the textures, which stay while the size does.
        without.draw(&mut tab);
        assert!(without.painter.board.vello.depth.take().is_some());
        let mut stored = Window::open(&gpu);
        stored.draw(&mut tab);
        let vello = &mut stored.painter.board.vello;
        vello.depth = Some(stored_depth(&gpu, vello.size().unwrap()));
        for zoom in [0.09, 0.3, 1.0, 2.7] {
            tab.camera = Camera {
                zoom,
                x: 11.3,
                y: 7.77,
            };
            without.draw(&mut tab);
            stored.draw(&mut tab);
            let now = Window::first_look(&gpu, &mut tab);
            assert!(without.pixels() == now, "{zoom}");
            assert!(stored.pixels() == now, "{zoom}, stored");
        }
    }
}

/// Filtered shadows make Vello draw into the board's texture several times.
#[test]
fn a_depth_texture_takes_memory_only_while_it_has_to() {
    let Some(gpu) = gpu() else { return };
    let mut window = Window::open(&gpu);
    let mut shadows = board(true);
    let mut plain = board(false);
    for tab in [&mut shadows, &mut plain] {
        tab.set_pixels_per_point(SCALE.into());
    }
    window.draw(&mut plain);
    let vello = &window.painter.board.vello;
    let usage = vello.depth.as_ref().unwrap().texture().usage();
    let saves = gpu.adapter.get_info().transient_saves_memory == Some(true);
    assert_eq!(
        usage.contains(wgpu::TextureUsages::TRANSIENT_ATTACHMENT),
        saves
    );
    assert_eq!(vello.depth_bytes(), 0);
    if !saves {
        return;
    }
    for frame in 0..35 {
        shadows.camera.zoom = 1.0 + 0.001 * f64::from(frame);
        window.draw(&mut shadows);
    }
    let (width, height) = window.painter.board.vello.size().unwrap();
    let whole = u64::from(width) * u64::from(height) * 4;
    assert_eq!(window.painter.board.vello.depth_bytes(), whole);
    // It stays for a while, so that a pinch does not make it again and again.
    for frame in 1..=40 {
        plain.camera.zoom = 1.0 + 0.001 * f64::from(frame);
        window.draw(&mut plain);
        let bytes = window.painter.board.vello.depth_bytes();
        assert_eq!(bytes, if frame <= 30 { whole } else { 0 }, "frame {frame}");
    }
    window.draw(&mut shadows);
    assert_eq!(window.painter.board.vello.depth_bytes(), whole);
    window.painter.release_board(&gpu);
    assert_eq!(window.painter.board.vello.depth_bytes(), 0, "hidden");
}

/// The GPU refuses a depth texture of another size than the board's, if it gets one.
#[test]
fn only_whole_draws_use_the_depth_texture() {
    let Some(gpu) = gpu() else { return };
    let mut tab = pages();
    tab.set_pixels_per_point(SCALE.into());
    tab.camera = Camera {
        zoom: 1.0,
        x: 11.3,
        y: 7.77,
    };
    let mut window = Window::open(&gpu);
    window.draw(&mut tab);
    window.painter.board.vello.depth = Some(stored_depth(&gpu, (8, 8)));
    let refused = |window: &mut Window<'_>, tab: &mut Tab| {
        let errors = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
        window.draw(tab);
        pollster::block_on(errors.pop()).is_some()
    };
    tab.pan(-40.0, 0.0);
    let patches = window.painter.draws().patches;
    assert!(!refused(&mut window, &mut tab), "a strip has none");
    assert!(window.painter.draws().patches > patches);
    tab.camera.zoom = 1.1;
    assert!(refused(&mut window, &mut tab), "a whole draw has one");
}

#[test]
fn pages_panned_show_what_a_first_look_would() {
    let Some(gpu) = gpu() else { return };
    let mut tab = bleeds();
    tab.set_pixels_per_point(SCALE.into());
    let most = walk(&gpu, &mut tab, &[0.31, 0.77, 1.0, 2.2]);
    println!("bleeds panned: {most} of 255");
    assert!(most <= 2, "{most} of 255");
    let mut tab = pages();
    tab.set_pixels_per_point(SCALE.into());
    let most = walk(&gpu, &mut tab, &[0.13, 0.31, 0.77, 1.0, 2.2]);
    // One shadow is still filtered: see `shadows_of_a_panned_board_are_as_close_as_two_first_looks`.
    assert!(most <= 5, "{most} of 255");
}

/// This one is computed. A filter would need a layer larger than the view.
#[test]
fn a_strong_shadow_far_zoomed_in_does_not_empty_the_board() {
    let Some(gpu) = gpu() else { return };
    let look = json!({"x":40,"y":40,"width":900,"height":500,"radius":16,"fill":"#ffffff",
        "shadow":[{"x":0,"y":6,"blur":20,"color":"#1d2433"}]});
    let mut tab = fixture::tab(json!([
        node("home", None, "page", json!({})),
        node(
            "one",
            Some("home"),
            "frame",
            json!({"width":1000,"height":600,"fill":"#ff0000",
            "layout":{"mode":"free"}})
        ),
        node("card", Some("one"), "frame", look),
    ]));
    tab.set_pixels_per_point(SCALE.into());
    fixture::load(&mut tab);
    tab.camera = Camera {
        zoom: 8.0,
        x: -200.0,
        y: -400.0,
    };
    let size = [3840, 1200];
    let mut window = Window::sized(&gpu, size);
    window.draw(&mut tab);
    let pixels = window.pixels();
    let at = |x: u32, y: u32| &pixels[((y * size[0] + x) * 4) as usize..][..4];
    assert_eq!(at(3000, 1000), [255; 4], "the card");
    let shadow = at(200, 1000);
    assert!(shadow[0] < 200 && shadow[1] < 60, "{shadow:?}");
}

/// Sixty-four fills too faint to show one by one, over the edge of the frame that clips them.
#[test]
fn a_pan_inside_a_clip_keeps_what_many_faint_fills_add_up_to() {
    let Some(gpu) = gpu() else { return };
    let mut nodes = vec![
        node("home", None, "page", json!({})),
        node(
            "one",
            Some("home"),
            "frame",
            json!({"width":900,"height":900,"clip":true,
            "fill":"#646464","layout":{"mode":"free"}}),
        ),
    ];
    nodes.extend((0..64).map(|i| {
        let look = json!({"x":-20,"y":-20,"width":940,"height":940,"fill":"#00000001"});
        node(&format!("f{i}"), Some("one"), "rectangle", look)
    }));
    let mut tab = fixture::tab(nodes.into());
    tab.set_pixels_per_point(SCALE.into());
    fixture::load(&mut tab);
    tab.camera = Camera {
        zoom: 1.0,
        x: 60.0,
        y: -100.0,
    };
    let mut window = Window::open(&gpu);
    window.draw(&mut tab);
    // The left edge stays in view, but not in what comes in on the right.
    tab.pan(-40.0, 0.0);
    window.draw(&mut tab);
    let (count, most) = difference(&window.pixels(), &Window::first_look(&gpu, &mut tab));
    println!("faint fills panned: {count} pixels, {most} of 255");
    assert!(most <= 2, "{count} pixels, {most} of 255");
}

/// The outline of a box as a vector: its shadow goes through the filter, and that of the box does not.
fn outline(at: [u32; 4], more: serde_json::Value) -> serde_json::Value {
    let [x, y, width, height] = at;
    let mut look = json!({"x":x,"y":y,"width":width,"height":height,"viewBox":[width, height],
        "path":format!("M0 0H{width}V{height}H0Z"),"fill":"#ffffff"});
    let more = more.as_object().unwrap().clone();
    look.as_object_mut().unwrap().extend(more);
    look
}

/// A filter needs more than a layer texture may have for a wide blur, or is not asked for it.
#[test]
fn a_wide_blur_over_a_4k_view_is_drawn_whole_and_panned() {
    let Some(gpu) = gpu() else { return };
    // Device px per scene px, and where the upper left corner of the card is in the window.
    const DEVICE: f64 = 16.0;
    const CORNER: (f64, f64) = (240.0, 300.0);
    for (kind, blur, divides) in [
        ("vector", 40.0, true),
        ("vector", 64.0, false),
        ("frame", 40.0, false),
        ("frame", 64.0, false),
    ] {
        let shadow = json!([{"x":0,"y":6,"blur":blur,"color":"#1d2433"}]);
        let look = match kind {
            "vector" => outline([40, 40, 900, 500], json!({ "shadow": shadow })),
            _ => json!({"x":40,"y":40,"width":900,"height":500,"fill":"#ffffff","shadow":shadow}),
        };
        let mut tab = fixture::tab(json!([
            node("home", None, "page", json!({})),
            node(
                "one",
                Some("home"),
                "frame",
                json!({"width":1000,"height":600,"fill":"#ff0000",
                "layout":{"mode":"free"}})
            ),
            node("card", Some("one"), kind, look),
        ]));
        tab.set_pixels_per_point(SCALE.into());
        fixture::load(&mut tab);
        let frame = &tab.board().frames[0];
        let scale = f64::from(SCALE);
        let place = |frame: f64, corner: f64| corner / scale - (frame + 40.0) * DEVICE / scale;
        tab.camera = Camera {
            zoom: DEVICE / scale,
            x: place(frame.x, CORNER.0),
            y: place(frame.y, CORNER.1 - f64::from(TOP * SCALE)),
        };
        let size = [3840, 1200];
        let mut window = Window::sized(&gpu, size);
        window.draw(&mut tab);
        let divided = window.painter.board.vello.divided;
        assert_eq!(
            divided > 0,
            divides,
            "{kind}, blur {blur}: divided {divided} times"
        );
        let first = window.pixels();
        let at = |x: u32, y: u32| {
            let pixel = &first[((y * size[0] + x) * 4) as usize..][..4];
            [pixel[0], pixel[1], pixel[2]].map(f64::from)
        };
        assert_eq!(at(3000, 1000), [255.0; 3], "the card");
        // Left of the card its shadow is as strong as the Gaussian is there, over the red ground.
        let sigma = blur / 2.0 * DEVICE;
        let part = |distance: f64| {
            let (steps, from) = (2000, -6.0);
            let dt = (distance / sigma - from) / f64::from(steps);
            let bell = |i: i32| (-(from + (f64::from(i) + 0.5) * dt).powi(2) / 2.0).exp();
            (0..steps).map(bell).sum::<f64>() * dt / (2.0 * std::f64::consts::PI).sqrt()
        };
        for (x, y) in [(230, 900), (120, 1100), (20, 700)] {
            let top = CORNER.1 + 6.0 * DEVICE;
            let shown = part(f64::from(x) + 0.5 - CORNER.0) * part(f64::from(y) + 0.5 - top);
            let mixed = [(255.0, 29.0), (0.0, 36.0), (0.0, 51.0)]
                .map(|(ground, shadow)| ground + shown * (shadow - ground));
            let pixel = at(x, y);
            println!("{kind}, blur {blur} at {x}, {y}: {pixel:?}, expected {mixed:.0?}");
            let most = if kind == "vector" { 12.0 } else { 2.0 };
            let near = |(a, b): (f64, f64)| (a - b).abs() <= most;
            assert!(
                pixel.into_iter().zip(mixed).all(near),
                "blur {blur} at {x}, {y}: {pixel:?}, not {mixed:.0?}"
            );
        }
        tab.pan(-40.0, 0.0);
        window.draw(&mut tab);
        let mut again = Window::sized(&gpu, size);
        again.draw(&mut tab);
        let (count, most) = difference(&window.pixels(), &again.pixels());
        println!("blur {blur}, panned: {count} pixels, {most} of 255");
        assert!(most <= 5, "{count} pixels, {most} of 255");
    }
}

/// A card with a photo, over the shadow of an outline of the same size, which the filter draws.
fn photo(gpu: &Gpu, window: &mut Window<'_>) -> (Tab, fagent_paint_vello::vello_common::TextureId) {
    let mut tab = fixture::tab(json!([
        node("home", None, "page", json!({})),
        node(
            "one",
            Some("home"),
            "frame",
            json!({"width":1000,"height":600,"fill":"#ff0000",
            "layout":{"mode":"free"}})
        ),
        node(
            "a-shade",
            Some("one"),
            "vector",
            outline(
                [40, 40, 900, 500],
                json!({"shadow":[{"x":0,"y":6,"blur":50,"color":"#1d2433"}]})
            )
        ),
        node(
            "card",
            Some("one"),
            "frame",
            json!({"x":40,"y":40,"width":900,"height":500,
            "fill":"#ffffff","layout":{"mode":"free"}})
        ),
        node(
            "image",
            Some("card"),
            "image",
            json!({"x":10,"y":10,"assetId":"photo",
            "width":400,"height":300,"fit":"fill"})
        ),
    ]));
    tab.set_pixels_per_point(SCALE.into());
    fixture::step(&mut tab);
    let image = DecodedImage {
        width: 1,
        height: 1,
        rgba: vec![20, 120, 220, 255],
        reversed: [false; 2],
    };
    let mut id = None;
    for resource in tab.take_requests() {
        let (source, texture) = window.painter.upload(gpu, &image, u32::MAX);
        tab.image(resource, Some(source));
        id = Some(texture);
    }
    fixture::load(&mut tab);
    (tab, id.expect("the photo was asked for"))
}

const BLUE: [u8; 4] = [20, 120, 220, 255];

fn has(pixels: &[u8], color: [u8; 4]) -> bool {
    pixels.chunks(4).any(|pixel| pixel == color)
}

#[test]
fn large_layers_are_let_go_and_images_are_not() {
    let Some(gpu) = gpu() else { return };
    let size = [3840, 1200];
    let mut window = Window::sized(&gpu, size);
    let (mut tab, _) = photo(&gpu, &mut window);
    let close = Camera {
        zoom: 8.0,
        x: -200.0,
        y: -200.0,
    };
    let far = Camera {
        zoom: 0.5,
        x: 10.0,
        y: 10.0,
    };
    tab.camera = close;
    window.draw(&mut tab);
    let grown = window.painter.board.vello.layer_bytes();
    println!("{} MB of layers at 800 %", grown >> 20);
    assert!(grown > 128 << 20);
    // Zooming on, or resting: they go after a while, not at once.
    for step in 0..40 {
        tab.camera = Camera {
            zoom: far.zoom + 0.001 * f64::from(step),
            ..far
        };
        window.draw(&mut tab);
        assert!(step > 5 || window.painter.board.vello.layer_bytes() == grown);
    }
    let kept = window.painter.board.vello.layer_bytes();
    println!("{} MB after 40 frames at 50 %", kept >> 20);
    assert!(kept <= 128 << 20);
    tab.camera = far;
    window.draw(&mut tab);
    let shown = window.pixels();
    assert!(has(&shown, BLUE), "the photo");

    window.painter.release_board(&gpu);
    assert_eq!(window.painter.board.vello.layer_bytes(), 0);
    window.draw(&mut tab);
    assert!(window.pixels() == shown, "the same after hiding");
}

#[test]
fn a_failed_draw_is_not_taken_for_the_board() {
    let Some(gpu) = gpu() else { return };
    let mut window = Window::open(&gpu);
    let (mut tab, texture) = photo(&gpu, &mut window);
    tab.camera = Camera {
        zoom: 0.5,
        x: 10.0,
        y: 10.0,
    };
    window.draw(&mut tab);
    assert!(has(&window.pixels(), BLUE));
    // What the scene refers to is gone.
    window.painter.release_image(texture);
    let before = window.painter.draws();
    tab.camera.zoom = 0.6;
    for frame in 1..4 {
        window.draw(&mut tab);
        let draws = window.painter.draws();
        assert_eq!(draws.whole, before.whole + frame, "it tries again");
        assert_eq!(draws.patches, before.patches, "and adds nothing to it");
        tab.pan(-30.0, 0.0);
    }
}
