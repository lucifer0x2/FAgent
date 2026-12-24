//! The board on the GPU: a texture that is drawn anew when the zoom or the content changes, and
//! only where something comes into view while the camera pans (`sheet`).
use super::{
    picture::Picture,
    sheet::{Patch, Sheet},
    vello_target::VelloTarget,
    Gpu,
};
use crate::{board::Camera, tab::Tab};
use fagent_engine_wasm::View;
use std::time::{Duration, Instant};

/// While frames keep arriving, the board is drawn anew for them at most this often.
const LOADING_REDRAW: Duration = Duration::from_millis(100);

/// The longest side of a view: with the room for a pan it still fits a texture.
const MAX_SIDE: u32 = 8000;

/// How the active tab is drawn into the canvas.
#[derive(Clone, Copy, PartialEq)]
pub struct BoardView {
    pub camera: Camera,
    /// The canvas in device pixels of the window: its top left corner and its size.
    pub at: (i32, i32),
    pub size: (u32, u32),
    pub pixels_per_point: f64,
    /// `crate::lod::collapse_below_px`.
    pub collapse_below_px: f64,
}

impl BoardView {
    fn device(&self) -> View {
        self.camera
            .view(self.pixels_per_point, self.size, self.collapse_below_px)
    }

    /// How far this view is panned from `first`, in device pixels; `None` when something else
    /// changed, or the pan is not a whole number of pixels.
    fn panned(&self, first: &Self) -> Option<(i32, i32)> {
        let same = Self {
            camera: Camera {
                x: self.camera.x,
                y: self.camera.y,
                ..first.camera
            },
            at: self.at,
            ..*first
        };
        if *self != same {
            return None;
        }
        let whole = |now: f64, first: f64| {
            let pixels = (now - first) * self.pixels_per_point;
            let fits = (pixels - pixels.round()).abs() < 1e-3 && pixels.abs() < 1e6;
            fits.then_some(pixels.round() as i32)
        };
        Some((
            whole(self.camera.x, first.camera.x)?,
            whole(self.camera.y, first.camera.y)?,
        ))
    }
}

/// What the texture holds.
struct Shown {
    project: String,
    content: u64,
    /// The view the sheet's origin comes from.
    first: BoardView,
    sheet: Sheet,
    drawn_at: Instant,
}

/// How often the board was drawn since launch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Draws {
    /// The whole view.
    pub whole: usize,
    /// Parts that came into view.
    pub patches: usize,
}

pub struct BoardPainter {
    pub vello: VelloTarget,
    shown: Option<Shown>,
    pub draws: Draws,
}

impl BoardPainter {
    pub fn new(vello: VelloTarget) -> Self {
        Self {
            vello,
            shown: None,
            draws: Draws::default(),
        }
    }

    /// Frees the texture until the board is drawn again.
    pub fn release(&mut self, gpu: &Gpu, picture: &mut Picture) {
        self.shown = None;
        self.vello.release();
        self.resize(gpu, picture, (1, 1));
    }

    fn resize(&mut self, gpu: &Gpu, picture: &mut Picture, (width, height): (u32, u32)) {
        if self.vello.ensure_size(&gpu.device, width, height) {
            let view = self.vello.view().expect("a target was just created");
            picture.show(&gpu.device, view);
        }
    }

    /// Makes the texture hold what `tab` shows in `view`, and the picture show it. Returns true
    /// when new content was put off (see [`LOADING_REDRAW`]) and another frame is needed.
    pub fn draw(
        &mut self,
        gpu: &Gpu,
        picture: &mut Picture,
        tab: &mut Tab,
        view: BoardView,
    ) -> bool {
        let size = (view.size.0.min(MAX_SIDE), view.size.1.min(MAX_SIDE));
        let view = BoardView { size, ..view };
        if let Some(mut shown) = self.shown.take() {
            let pan = view
                .panned(&shown.first)
                .filter(|_| shown.project == tab.project);
            let new = shown.content != tab.content;
            let late = new && tab.has_work() && shown.drawn_at.elapsed() < LOADING_REDRAW;
            if let Some((dx, dy)) = pan.filter(|_| late || !new) {
                let window = Patch {
                    x: (-dx, size.0 as i32 - dx),
                    y: (-dy, size.1 as i32 - dy),
                };
                if let Some(patches) = shown.sheet.show(window) {
                    for patch in patches {
                        let at = shown.sheet.at(patch.x.0, patch.y.0);
                        self.render(gpu, tab, &shown.first, patch, Some(at));
                        self.draws.patches += 1;
                    }
                    picture.place(&gpu.queue, shown.sheet.at(-dx, -dy), view.at);
                    self.shown = Some(shown);
                    return late;
                }
            }
        }
        let sheet = Sheet::new(size);
        self.resize(gpu, picture, sheet.size());
        self.render(gpu, tab, &view, Sheet::first(size), None);
        self.draws.whole += 1;
        picture.place(&gpu.queue, (0, 0), view.at);
        self.shown = Some(Shown {
            project: tab.project.clone(),
            content: tab.content,
            first: view,
            sheet,
            drawn_at: Instant::now(),
        });
        false
    }

    /// Draws `patch` of the board as `first` sees it, over what the texture has `at` that point;
    /// without one the texture is cleared first.
    fn render(
        &mut self,
        gpu: &Gpu,
        tab: &mut Tab,
        first: &BoardView,
        patch: Patch,
        at: Option<(i32, i32)>,
    ) {
        let whole = first.device();
        let view = View {
            tx: whole.tx - f64::from(patch.x.0),
            ty: whole.ty - f64::from(patch.y.0),
            width: f64::from(patch.x.1 - patch.x.0),
            height: f64::from(patch.y.1 - patch.y.0),
            ..whole
        };
        let drawn = self
            .vello
            .render(&gpu.device, &gpu.queue, &mut tab.model, &view, at);
        if let Err(error) = drawn {
            // It is not tried again: the same scene would fail in every frame.
            eprintln!("board: {error}");
        }
    }
}
