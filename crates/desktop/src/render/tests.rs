//! The board as the window shows it, drawn on this machine's GPU. Without one these tests only
//! say that they did not run.
use super::*;
use crate::{
    board::Camera,
    tab::fixture::{self, node, FONT},
};
use egui::{pos2, vec2, Rect};
use serde_json::json;

mod look;

pub(super) const SCALE: f32 = 2.0;
const SIZE: [u32; 2] = [840, 600];
/// The canvas starts under a bar.
pub(super) const TOP: f32 = 30.0;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// Tests end without it, as nothing, unless `FAGENT_REQUIRE_GPU` is set.
pub(crate) fn gpu() -> Option<Gpu> {
    let gpu = Gpu::new(instance(), None);
    if std::env::var_os("FAGENT_REQUIRE_GPU").is_some() {
        return Some(gpu.expect("FAGENT_REQUIRE_GPU is set"));
    }
    gpu.inspect_err(|error| eprintln!("skipped, no GPU: {error}"))
        .ok()
}

/// Three frames with everything a patch could cut in two: text, round clips, strokes, gradients,
/// half transparent groups and `shadow` around and inside every card.
/// `shadow` is for shadows of the cards, which are computed, and of a text in each, which a filter draws.
pub(super) fn board(shadow: bool) -> Tab {
    let mut nodes = vec![node("home", None, "page", json!({}))];
    for (frame, fill) in [("one", "#ffffff"), ("two", "#f6efe2"), ("three", "#17324d")] {
        nodes.push(node(
            frame,
            Some("home"),
            "frame",
            json!({"width":600,"height":800,"radius":32,"clip":true,"fill":fill,
                "layout":{"mode":"free"}}),
        ));
        for card in 0..6 {
            let id = format!("{frame}-{card}");
            let (x, y) = (24 + card % 2 * 284, 24 + card / 2 * 256);
            let opacity = if card == 4 { 0.6 } else { 1.0 };
            let shadows = if shadow {
                json!([{"x":3,"y":9,"blur":24,"color":"#13182a33"},
                    {"x":0,"y":0,"blur":14,"inset":true,"color":"#c2562f55"}])
            } else {
                json!([])
            };
            nodes.push(node(
                &id,
                Some(frame),
                "frame",
                json!({"x":x,"y":y,"width":268,"height":232,"radius":20,"clip":card % 3 == 0,
                    "opacity":opacity,
                    "fill":{"type":"linear","angle":30,"stops":[[0,"#dbe8ff"],[1,"#fff1c4"]]},
                    "stroke":{"color":"#35507a","width":3,"align":"inside"},
                    "shadow":shadows,
                    "layout":{"mode":"free"}}),
            ));
            let glow = match shadow {
                true => json!([{"y":2,"blur":6,"color":"#c2562f99"}]),
                false => json!([]),
            };
            for (row, size) in [30, 17, 12, 9].into_iter().enumerate() {
                let glow = if row == 0 { &glow } else { &json!([]) };
                nodes.push(node(
                    &format!("{id}-{row}"),
                    Some(&id),
                    "text",
                    json!({"x":18,"y":16 + row * 50,"width":280,"height":44,"fontId":FONT,
                        "text":"Patches meet in the middle of words","fontSize":size,
                        "lineHeight":size + 4,"fill":"#1d2433","shadow":glow}),
                ));
            }
        }
    }
    fixture::with_text(nodes.into())
}

/// The canvas as the app draws it, over the same ground.
pub(super) struct Window<'a> {
    gpu: &'a Gpu,
    pub(super) painter: Painter,
    target: wgpu::Texture,
    size: [u32; 2],
    context: egui::Context,
    /// With text and the dots over the board, which egui keeps in textures of its own.
    shell: bool,
    /// `BoardView::collapse_below_px`.
    collapse: f64,
}

impl<'a> Window<'a> {
    pub(super) fn open(gpu: &'a Gpu) -> Self {
        Self::sized(gpu, SIZE)
    }

    pub(super) fn sized(gpu: &'a Gpu, size: [u32; 2]) -> Self {
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("window"),
            size: wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let context = egui::Context::default();
        crate::ui::install(&context);
        Self {
            gpu,
            painter: Painter::new(gpu, FORMAT),
            target,
            size,
            context,
            shell: false,
            collapse: 20.0,
        }
    }

    /// What a window that shows the board for the first time has on screen.
    fn first_look(gpu: &'a Gpu, tab: &mut Tab) -> Vec<u8> {
        let mut window = Self::open(gpu);
        window.draw(tab);
        window.pixels()
    }

    /// Whether another one would show more.
    pub(super) fn draw(&mut self, tab: &mut Tab) -> bool {
        let view = BoardView {
            camera: tab.camera,
            at: (0, (TOP * SCALE) as i32),
            size: (self.size[0], self.size[1] - (TOP * SCALE) as u32),
            pixels_per_point: SCALE.into(),
            collapse_below_px: self.collapse,
        };
        self.painter.draw_board(self.gpu, tab, view)
    }

    /// What the window shows, as RGBA rows.
    pub(super) fn pixels(&mut self) -> Vec<u8> {
        let points = self.size.map(|side| side as f32 / SCALE);
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), points.into())),
            ..Default::default()
        };
        let viewport = input.viewports.entry(egui::ViewportId::ROOT).or_default();
        viewport.native_pixels_per_point = Some(SCALE);
        let output = self.context.run_ui(input, |ui| {
            let canvas = Rect::from_min_size(pos2(0.0, TOP), vec2(points[0], points[1] - TOP));
            ui.painter().rect_filled(canvas, 0.0, egui::Color32::WHITE);
            ui.painter().add(board_picture(canvas));
            if self.shell {
                crate::ui::backdrop::dots(ui, canvas);
                ui.label("The shell");
            }
        });
        let jobs = self.context.tessellate(output.shapes, SCALE);
        self.painter.textures(self.gpu, &output.textures_delta);
        let view = self.target.create_view(&Default::default());
        self.painter.paint(self.gpu, &view, self.size, &jobs, SCALE);
        self.painter.free_textures(output.textures_delta);
        read(self.gpu, &self.target)
    }
}

/// A texture's RGBA rows.
pub(super) fn read(gpu: &Gpu, texture: &wgpu::Texture) -> Vec<u8> {
    let (width, height) = (texture.width(), texture.height());
    let row = (width * 4).next_multiple_of(256);
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("pixels"),
        size: u64::from(row * height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: None,
            },
        },
        texture.size(),
    );
    gpu.queue.submit([encoder.finish()]);
    buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    let wait = wgpu::PollType::wait_indefinitely();
    gpu.device.poll(wait).unwrap();
    let mapped = buffer.slice(..).get_mapped_range().unwrap();
    let rows = mapped.chunks_exact(row as usize);
    rows.flat_map(|line| &line[..width as usize * 4])
        .copied()
        .collect()
}

/// Which depth texture a scene is drawn with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Depth {
    None,
    Stored,
    /// Without memory. Panics where the GPU has no such textures.
    Transient,
}

/// `scene` in a texture of its own, as RGBA rows, and the bytes of the depth texture that the
/// renderer needed besides the given one.
pub(super) fn rendered(gpu: &Gpu, scene: &vello_gpu::Scene, depth: Depth) -> (Vec<u8>, u64) {
    let (width, height) = (scene.width(), scene.height());
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: width.into(),
            height: height.into(),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let config = vello_gpu::RenderTargetConfig {
        format: FORMAT,
        width,
        height,
    };
    let (mut renderer, mut resources) = vello_gpu::Renderer::new(&gpu.device, &gpu.queue, &config);
    let size = vello_gpu::RenderSize { width, height };
    let depth = match depth {
        Depth::None => None,
        Depth::Stored => Some(renderer.create_depth_texture_view(&size)),
        Depth::Transient => Some(
            renderer
                .create_transient_depth_texture_view(&size)
                .expect("the GPU has transient textures"),
        ),
    };
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    renderer
        .render(
            scene,
            &mut resources,
            &mut encoder,
            vello_gpu::RenderTarget {
                view: &texture.create_view(&Default::default()),
                depth_view: depth.as_ref(),
            },
            &vello_gpu::TextureBindings::new(),
            vello_gpu::RenderOptions::default(),
        )
        .unwrap();
    gpu.queue.submit([encoder.finish()]);
    (read(gpu, &texture), renderer.depth_memory().1)
}

/// How many pixels differ, and the largest difference of a channel.
pub(super) fn difference(a: &[u8], b: &[u8]) -> (usize, u8) {
    let pixel = |(a, b): (&[u8], &[u8])| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max();
    let apart = a.chunks(4).zip(b.chunks(4)).filter_map(pixel);
    apart.fold((0, 0), |(count, most), apart| {
        (count + usize::from(apart > 0), most.max(apart))
    })
}

/// Draws the board in many places at several zooms, panning between them by `Tab::pan`, and
/// compares each with a first look at the same place. Returns the largest difference.
fn walk(gpu: &Gpu, tab: &mut Tab, zooms: &[f64]) -> u8 {
    let mut window = Window::open(gpu);
    let mut most = 0;
    for &zoom in zooms {
        tab.camera = Camera {
            zoom,
            x: 31.3,
            y: 17.77,
        };
        let before = window.painter.draws();
        window.draw(tab);
        // Out over the board and its edges and back, in points: whole and broken steps.
        let out = [
            (0.0, -3.5),
            (-1.7, -30.3),
            (-50.0, -60.0),
            (-32.2, 2.6),
            (45.0, -55.0),
        ];
        let steps = (0..4).flat_map(|turn| {
            let way = if turn % 2 == 0 { 1.0 } else { -1.0 };
            out.map(|(x, y): (f64, f64)| (x * way, y * way))
        });
        for (index, (x, y)) in steps.enumerate() {
            tab.pan(x, y);
            window.draw(tab);
            if index % 4 == 3 {
                let (_, apart) = difference(&window.pixels(), &Window::first_look(gpu, tab));
                most = most.max(apart);
            }
        }
        let draws = window.painter.draws();
        assert_eq!(draws.whole, before.whole + 1, "only the new zoom");
        assert!(draws.patches > before.patches);
    }
    most
}

#[test]
fn a_panned_board_shows_what_a_first_look_would() {
    let Some(gpu) = gpu() else { return };
    let mut tab = board(false);
    tab.set_pixels_per_point(SCALE.into());
    // Small text as bars, then as outlines. A few edge pixels round the other way.
    let most = walk(&gpu, &mut tab, &[0.11, 0.23, 0.5, 1.0, 1.37]);
    assert!(most <= 2, "{most} of 255");
}

/// Vello blurs on a coarse grid that starts at each shadow's own edge, or where the drawn area
/// cuts it. So shadows differ a little between any two places of the camera, with or without
/// patches; a patch must not add to that.
#[test]
fn shadows_of_a_panned_board_are_as_close_as_two_first_looks() {
    let Some(gpu) = gpu() else { return };
    let mut tab = board(true);
    tab.set_pixels_per_point(SCALE.into());
    let most = walk(&gpu, &mut tab, &[0.23, 0.5, 1.0]);
    assert!(most <= 5, "{most} of 255");
}

#[test]
fn an_image_nothing_uses_any_more_leaves_the_gpu_and_the_board_goes_on() {
    let Some(gpu) = gpu() else { return };
    let mut window = Window::open(&gpu);
    let card = |asset: &str| {
        let look = json!({"width":300,"height":200,"fill":"#ff0000"});
        let image = json!({"assetId":asset,"x":100,"y":50,"width":90,"height":60});
        json!([
            node("home", None, "page", json!({})),
            node("card", Some("home"), "frame", look),
            node("image", Some("card"), "image", image)
        ])
    };
    let blue = DecodedImage {
        width: 1,
        height: 1,
        rgba: vec![0, 0, 255, 255],
        reversed: [false; 2],
    };
    let mut tab = fixture::tab(card("photo"));
    let mut uploaded = Vec::new();
    for (revision, asset) in [(1, "photo"), (2, "logo")] {
        fixture::receive(&mut tab, revision, card(asset));
        while tab.has_work() {
            fixture::step(&mut tab);
        }
        for request in tab.take_requests() {
            let (image, id) = window.painter.upload(&gpu, &blue, u32::MAX);
            uploaded.push(id);
            tab.image(request, Some(image));
        }
        fixture::load(&mut tab);
        window.draw(&mut tab);
        let pixels = window.pixels();
        let frame = &tab.board().frames[0];
        let at = |x: f64, y: f64| {
            let (x, y) = (frame.x + x, frame.y + y + f64::from(TOP));
            let [x, y] = [x, y].map(|at| (at * f64::from(SCALE)) as usize);
            pixels[4 * (y * SIZE[0] as usize + x)..][..3].to_vec()
        };
        assert_eq!(
            (at(20.0, 20.0), at(140.0, 80.0)),
            (vec![255, 0, 0], vec![0, 0, 255])
        );
    }
    let there = uploaded
        .iter()
        .map(|&id| window.painter.board.vello.take_image(id));
    assert_eq!(there.collect::<Vec<_>>(), [false, true]);
}

#[test]
fn new_content_a_new_size_and_a_new_window_are_drawn_whole() {
    let Some(gpu) = gpu() else { return };
    let mut tab = board(false);
    tab.set_pixels_per_point(SCALE.into());
    (tab.camera.x, tab.camera.y) = (-40.0, -30.0);
    let mut window = Window::open(&gpu);
    window.draw(&mut tab);
    tab.pan(-90.5, -41.0);
    window.draw(&mut tab);
    window.draw(&mut tab);
    assert_eq!(
        window.painter.draws().whole,
        1,
        "the same board is not drawn again"
    );

    tab.retry();
    fixture::load(&mut tab);
    window.draw(&mut tab);
    assert_eq!(
        window.painter.draws().whole,
        2,
        "it may show something else"
    );
    assert_eq!(window.pixels(), Window::first_look(&gpu, &mut tab));

    tab.pan(-13.0, 22.0);
    window.draw(&mut tab);
    window.painter.release_board(&gpu);
    window.draw(&mut tab);
    assert_eq!(window.pixels(), Window::first_look(&gpu, &mut tab));

    let mut other = board(true);
    other.project = "other".into();
    other.camera = tab.camera;
    window.draw(&mut other);
    assert_eq!(window.pixels(), Window::first_look(&gpu, &mut other));
}

/// A project closed and opened again, or the same one on another server: its counters start
/// over and may match those of the pixels that are still there.
#[test]
fn a_tab_never_shows_the_pixels_of_another_one_with_its_project() {
    let Some(gpu) = gpu() else { return };
    let filled = |fill: &str| {
        let mut tab = fixture::tab(json!([
            node("home", None, "page", json!({})),
            node(
                "one",
                Some("home"),
                "frame",
                json!({"width":300,"height":200,"fill":fill}),
            ),
        ]));
        fixture::load(&mut tab);
        tab
    };
    let mut window = Window::open(&gpu);
    window.draw(&mut filled("#ff0000"));
    let mut again = filled("#0000ff");
    window.draw(&mut again);
    assert_eq!(window.pixels(), Window::first_look(&gpu, &mut again));
}

#[test]
fn a_pan_while_frames_change_never_mixes_two_revisions() {
    let Some(gpu) = gpu() else { return };
    // Frames next to each other, all larger than the window.
    let nodes = |fill: &str| {
        let mut nodes = vec![node("home", None, "page", json!({}))];
        nodes.extend((0..12).map(|index| {
            let look = json!({"width":900,"height":700,"fill":fill});
            node(&format!("f{index}"), Some("home"), "frame", look)
        }));
        json!(nodes)
    };
    let mut tab = fixture::tab(nodes("#ff0000"));
    tab.set_pixels_per_point(SCALE.into());
    fixture::load(&mut tab);
    let mut window = Window::open(&gpu);
    tab.pan(-100.0, -100.0);
    window.draw(&mut tab);
    let start = window.painter.draws();
    fixture::receive(&mut tab, 2, nodes("#0000ff"));
    for step in 1.. {
        if !tab.has_work() {
            break;
        }
        fixture::step(&mut tab);
        // Further than a patch reaches, so every step needs one.
        tab.pan(if step % 8 < 4 { -40.0 } else { 40.0 }, 0.0);
        window.draw(&mut tab);
        // A look takes so long that the next step would be drawn whole.
        if step % 3 == 0 {
            let seen = window.pixels() == Window::first_look(&gpu, &mut tab);
            assert!(seen, "step {step}");
        }
    }
    let draws = window.painter.draws();
    assert!(draws.patches > start.patches, "{draws:?}");
}

/// `pixels` of a window `width` wide, from `left` on.
fn columns(pixels: &[u8], width: u32, left: u32) -> Vec<u8> {
    let (row, skip) = (width as usize * 4, left as usize * 4);
    let rows = pixels.chunks_exact(row);
    rows.flat_map(|line| &line[skip..]).copied().collect()
}

#[test]
fn a_window_over_several_screens_shows_the_board_to_its_edge() {
    let Some(gpu) = gpu() else { return };
    let side = gpu.device.limits().max_texture_dimension_2d;
    let width = side.min(9000);
    if width <= SIZE[0] {
        return;
    }
    // One frame wider than the window, in stripes that are all different.
    let look = json!({"width":6000,"height":300,"layout":{"mode":"free"}});
    let mut nodes = vec![
        node("home", None, "page", json!({})),
        node("wide", Some("home"), "frame", look),
    ];
    nodes.extend((0..60).map(|index| {
        let fill = format!("#{:02x}40{:02x}", index * 4, 255 - index * 4);
        let look = json!({"x":index * 100,"width":80,"height":300,"fill":fill});
        node(&format!("s{index}"), Some("wide"), "rectangle", look)
    }));
    let mut tab = fixture::tab(nodes.into());
    tab.set_pixels_per_point(SCALE.into());
    fixture::load(&mut tab);
    tab.camera.y = -tab.board().frames[0].y;
    let mut window = Window::sized(&gpu, [width, 200]);
    window.draw(&mut tab);
    let left = width - SIZE[0];
    let edge = columns(&window.pixels(), width, left);
    let mut near = Window::sized(&gpu, [SIZE[0], 200]);
    tab.pan(-f64::from(left) / f64::from(SCALE), 0.0);
    near.draw(&mut tab);
    let near = near.pixels();
    let (count, most) = difference(&edge, &near);
    assert!(most <= 2, "{count} pixels, {most} of 255");
    let colors: std::collections::HashSet<_> = near.chunks(4).collect();
    assert!(colors.len() > 4, "there is something to see");
}

#[test]
fn what_a_texture_cannot_hold_stays_empty() {
    let Some(gpu) = gpu() else { return };
    let mut tab = board(false);
    tab.set_pixels_per_point(SCALE.into());
    let full = Window::first_look(&gpu, &mut tab);
    let mut window = Window::open(&gpu);
    window.painter.board.max_side = 400;
    for pan in [0.0, -30.0, 30.0] {
        tab.pan(pan, 0.0);
        window.draw(&mut tab);
    }
    let mut expected = full;
    for (index, pixel) in expected.chunks_mut(4).enumerate() {
        let (x, y) = (index as u32 % SIZE[0], index as u32 / SIZE[0]);
        if y >= (TOP * SCALE) as u32 && (x >= 400 || y >= (TOP * SCALE) as u32 + 400) {
            pixel.fill(255);
        }
    }
    let (count, most) = difference(&window.pixels(), &expected);
    assert!(most <= 2, "{count} pixels, {most} of 255");
}

#[test]
fn an_image_too_wide_for_a_texture_is_drawn_without_an_error() {
    let Some(gpu) = gpu() else { return };
    let limit = gpu.device.limits().max_texture_dimension_2d;
    // Red, then blue.
    let (width, height) = (limit + limit / 8, 64);
    let pixel = |index: u32| match index % width < width / 2 {
        true => [255, 0, 0, 255],
        false => [0, 0, 255, 255],
    };
    let image = DecodedImage {
        width,
        height,
        rgba: (0..width * height).flat_map(pixel).collect(),
        reversed: [false; 2],
    };
    let mut tab = fixture::tab(json!([
        node("home", None, "page", json!({})),
        node(
            "one",
            Some("home"),
            "frame",
            json!({"width":400,"height":240})
        ),
        node(
            "image",
            Some("one"),
            "image",
            json!({"assetId":"photo","width":400,"height":240,"fit":"fill"}),
        ),
    ]));
    fixture::step(&mut tab);
    tab.camera.y = -tab.board().frames[0].y;
    let mut window = Window::open(&gpu);
    let errors = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    for resource in tab.take_requests() {
        let (source, _) = window.painter.upload(&gpu, &image, u32::MAX);
        tab.image(resource, Some(source));
    }
    fixture::load(&mut tab);
    window.draw(&mut tab);
    let pixels = window.pixels();
    assert!(pollster::block_on(errors.pop()).is_none());
    let at = |x: usize| &pixels[(300 * SIZE[0] as usize + x) * 4..][..4];
    assert_eq!(
        (at(200), at(600)),
        (&[255, 0, 0, 255][..], &[0, 0, 255, 255][..])
    );
}

#[test]
fn a_lost_gpu_is_noticed_and_a_new_one_shows_the_same() {
    let Some(gpu) = gpu() else { return };
    let image = DecodedImage {
        width: 1,
        height: 1,
        rgba: vec![20, 120, 220, 255],
        reversed: [false; 2],
    };
    let mut tab = fixture::tab(json!([
        node("home", None, "page", json!({})),
        node(
            "one",
            Some("home"),
            "frame",
            json!({"width":300,"height":240})
        ),
        node(
            "image",
            Some("one"),
            "image",
            json!({"assetId":"photo","width":200,"height":200}),
        ),
    ]));
    let mut look = |window: &mut Window<'_>| {
        tab.forget_images();
        while tab.has_work() {
            fixture::step(&mut tab);
            for resource in tab.take_requests() {
                let (source, _) = window.painter.upload(window.gpu, &image, u32::MAX);
                tab.image(resource, Some(source));
            }
        }
        window.shell = true;
        window.draw(&mut tab);
        window.pixels()
    };
    let mut window = Window::open(&gpu);
    let before = look(&mut window);
    assert!(!gpu.is_lost());
    assert!(gpu.draw(|| panic!("a bug")).is_err(), "it is no loss");
    gpu.device.destroy();
    assert!(gpu
        .draw(|| look(&mut window))
        .is_ok_and(|drawn| drawn.is_none()));
    assert!(gpu.is_lost());
    // Until the next frame the app may still do these.
    let (_, id) = window.painter.upload(&gpu, &image, u32::MAX);
    window.painter.release_image(id);
    window.painter.release_board(&gpu);

    let again = Gpu::new(instance(), None).unwrap();
    let context = window.context;
    // What the shell keeps in egui, the fonts among it, was sent to the lost one.
    crate::ui::resend_textures(&context);
    let mut window = Window::open(&again);
    window.context = context;
    assert_eq!(look(&mut window), before);
}
