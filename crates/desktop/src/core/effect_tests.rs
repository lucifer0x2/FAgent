//! An image behind a blur needs its pixels in memory. The GPU alone may have it by then.
use super::{tests::App, *};
use crate::tab::fixture::{self, node};
use fagent_paint_core::DecodedImage;
use serde_json::{json, Value};

const RED: [u8; 4] = [200, 30, 40, 255];

/// A photo over the whole frame, as an image or as the paint of a box, perhaps under a bar.
fn photo(kind: &str, bar: bool) -> Value {
    let look = match kind {
        "image" => json!({"assetId":"photo","width":300,"height":200,"fit":"cover"}),
        _ => json!({"width":300,"height":200,"fill":{"type":"image","assetId":"photo"}}),
    };
    let glass = json!({"width":300,"height":80,"fill":"#ffffff40",
        "effects":[{"type":"backdrop-blur","radius":8}]});
    let mut nodes = vec![
        node("home", None, "page", json!({})),
        node(
            "card",
            Some("home"),
            "frame",
            json!({"width":300,"height":200}),
        ),
        node("image", Some("card"), kind, look),
    ];
    if bar {
        // Nodes of one sort key follow one another by their names.
        nodes.push(node("over", Some("card"), "frame", glass));
    }
    nodes.into()
}

/// Answers what the front tab asks for until it has all; the images that were asked for.
fn load(app: &mut App, gpu: &Gpu, painter: &mut Painter) -> Vec<String> {
    let mut asked = Vec::new();
    for _ in 0..50 {
        app.core.load();
        while let Ok(command) = app.commands.try_recv() {
            let Command::Fetch {
                project, resource, ..
            } = command
            else {
                continue;
            };
            asked.push(resource.id.clone());
            let image = Some(DecodedImage {
                width: 2,
                height: 2,
                rgba: RED.repeat(4),
                reversed: [false; 2],
            });
            let answer = Message::Image {
                project,
                resource,
                image,
            };
            app.core.receive(answer, Some((gpu, painter)));
        }
    }
    assert!(!app.core.tabs[0].has_work() && app.core.tabs[0].remaining() == 0);
    asked
}

fn draw(app: &mut App, gpu: &Gpu, painter: &mut Painter) {
    let canvas = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 300.0));
    let rests = |_| !app.core.draw_board(gpu, painter, canvas, 1.0, (400, 300));
    assert!((0..200).any(rests), "it never rests");
}

#[test]
fn an_image_that_comes_under_a_bar_is_asked_for_again_and_kept_once() {
    comes_under_a_bar("image");
    comes_under_a_bar("rectangle");
}

fn comes_under_a_bar(kind: &str) {
    let Some(gpu) = crate::render::tests::gpu() else {
        return;
    };
    let mut painter = Painter::new(&gpu, wgpu::TextureFormat::Rgba8Unorm);
    let mut app = App::new(&[]);
    app.core
        .tabs
        .push(fixture::named("p", "P", photo(kind, false)));
    app.core.active = Some(0);
    assert_eq!(load(&mut app, &gpu, &mut painter), ["photo"]);
    draw(&mut app, &gpu, &mut painter);
    assert!(
        !app.core.tabs[0].model.paint.has_copy("photo"),
        "nothing needs it"
    );

    fixture::receive(&mut app.core.tabs[0], 2, photo(kind, true));
    assert_eq!(load(&mut app, &gpu, &mut painter), ["photo"]);
    assert!(app.core.tabs[0].model.paint.has_copy("photo"));
    assert_eq!(app.core.images["p"].len(), 1, "it is on the GPU once");
    draw(&mut app, &gpu, &mut painter);
    // A blur of one color is that color; a placeholder has two others.
    let bar = app.core.tabs[0].model.frame("card").unwrap();
    assert!(bar.prepared.picture_bytes() > 0);

    // The next revision has all it needs. One without the bar drops nothing it still shows.
    fixture::receive(&mut app.core.tabs[0], 3, photo(kind, true));
    assert!(load(&mut app, &gpu, &mut painter).is_empty());

    app.core.act(Action::Unload("p".into()), Some(&mut painter));
    assert!(app.core.tabs.is_empty());
    painter.free_textures(Default::default());
    assert_eq!(
        painter.images(),
        0,
        "neither the photo nor pictures of it are left"
    );
}

/// Every value of a slider is another image, and only the one on the board is kept.
#[test]
fn an_adjusted_image_is_one_of_its_own_and_goes_with_its_value() {
    let Some(gpu) = crate::render::tests::gpu() else {
        return;
    };
    let mut painter = Painter::new(&gpu, wgpu::TextureFormat::Rgba8Unorm);
    let mut app = App::new(&[]);
    let with = |adjust: Value| -> Value {
        let mut nodes = photo("image", false);
        nodes[2]["props"]["adjust"] = adjust;
        nodes
    };
    app.core
        .tabs
        .push(fixture::named("p", "P", with(json!({"saturation":-1}))));
    app.core.active = Some(0);
    let gray = "photo?0,0,-1,0,0,0,0";
    assert_eq!(load(&mut app, &gpu, &mut painter), [gray]);
    draw(&mut app, &gpu, &mut painter);
    for (revision, adjust, asked) in [
        (2, json!({"exposure":0.5}), "photo?0.5,0,0,0,0,0,0"),
        (3, json!({"exposure":0}), "photo"),
    ] {
        fixture::receive(&mut app.core.tabs[0], revision, with(adjust));
        assert_eq!(load(&mut app, &gpu, &mut painter), [asked]);
        draw(&mut app, &gpu, &mut painter);
        let paint = &app.core.tabs[0].model.paint;
        assert!(paint.has_image(asked) && !paint.has_image(gray));
    }
    assert_eq!(painter.images(), 1, "the others are off the GPU");
}

#[test]
fn a_tab_that_is_not_in_front_gives_its_pictures_when_memory_is_short() {
    let Some(gpu) = crate::render::tests::gpu() else {
        return;
    };
    let mut painter = Painter::new(&gpu, wgpu::TextureFormat::Rgba8Unorm);
    let mut app = App::new(&[]);
    for (index, id) in ["p", "q"].into_iter().enumerate() {
        let tab = fixture::named(id, id, photo("image", true));
        app.core.tabs.push(tab);
        app.core.active = Some(index);
        load(&mut app, &gpu, &mut painter);
        draw(&mut app, &gpu, &mut painter);
    }
    let bytes = |app: &App| [0, 1].map(|index: usize| app.core.tabs[index].picture_bytes());
    let [first, second] = bytes(&app);
    assert!(first > 0 && second > 0);
    app.core.spare_pictures(first + second);
    assert_eq!(bytes(&app), [first, second], "there is room for both");
    app.core.spare_pictures(second);
    assert_eq!(bytes(&app), [0, second]);
    app.core.spare_pictures(0);
    assert_eq!(
        bytes(&app),
        [0, second],
        "the one in front has as much as it needs"
    );
    app.core.active = Some(0);
    draw(&mut app, &gpu, &mut painter);
    assert_eq!(bytes(&app), [first, second], "it is in front again");
}
