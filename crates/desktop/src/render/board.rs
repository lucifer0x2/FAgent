//! The board on the GPU: a texture that is drawn anew when the zoom or the content changes, and
//! only where something comes into view while the camera pans (`sheet`).
use super::{
    picture::Picture,
    pictures::Pictures,
    sheet::{Patch, Sheet},
    vello_target::{Failure, VelloTarget},
    Gpu,
};
use crate::{board::Camera, tab::Tab};
use fagent_engine_wasm::{order_pictures, View, PICTURES_KEPT};
use fagent_paint_vello::vello_common::kurbo::Rect;

/// Bytes of pictures for effects that one frame may bring to the GPU: about a millisecond.
const PICTURES: usize = 8 << 20;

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

    /// `rect`, in scene px of the board, in device pixels from this view's top left corner.
    fn patch(&self, rect: Rect) -> Patch {
        let shown = self.device().camera().transform_rect_bbox(rect);
        let side = |from: f64, to: f64| (from.floor() as i32, to.ceil() as i32);
        Patch {
            x: side(shown.x0, shown.x1),
            y: side(shown.y0, shown.y1),
        }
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
    /// [`Tab::id`] and [`Tab::content`].
    tab: u64,
    content: u64,
    /// The view the sheet's origin comes from.
    first: BoardView,
    sheet: Sheet,
}

/// How often the board was drawn since launch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Draws {
    /// The whole view.
    pub whole: usize,
    /// Parts that came into view.
    pub patches: usize,
    /// Layers in all of these.
    pub layers: usize,
    /// Pictures that were made for effects.
    pub pictures: usize,
}

pub struct BoardPainter {
    pub vello: VelloTarget,
    /// What effects need, made on a thread.
    pub pictures: Pictures,
    /// Bytes of those that tabs have which are not in front: all together share [`PICTURES_KEPT`].
    pub elsewhere: usize,
    /// The longest side of a view whose sheet fits a texture. What a canvas has beyond it stays
    /// empty.
    pub max_side: u32,
    shown: Option<Shown>,
    pub draws: Draws,
    /// The last one that was reported, until a view is drawn whole again.
    failure: Option<Failure>,
}

impl BoardPainter {
    pub fn new(device: &wgpu::Device, vello: VelloTarget) -> Self {
        Self {
            vello,
            pictures: Pictures::default(),
            elsewhere: 0,
            max_side: Sheet::largest_view(device.limits().max_texture_dimension_2d),
            shown: None,
            draws: Draws::default(),
            failure: None,
        }
    }

    /// Frees the texture until the board is drawn again.
    pub fn release(&mut self, gpu: &Gpu, picture: &mut Picture) {
        self.shown = None;
        self.pictures.clear();
        self.vello.release();
        if !gpu.is_lost() {
            self.vello.shrink();
        }
        self.resize(gpu, picture, (1, 1));
    }

    fn resize(&mut self, gpu: &Gpu, picture: &mut Picture, (width, height): (u32, u32)) {
        if self.vello.ensure_size(&gpu.device, width, height) {
            let view = self.vello.view().expect("a target was just created");
            picture.show(&gpu.device, view);
        }
    }

    /// Makes the texture hold what `tab` shows in `view`, and the picture show it. True when some
    /// effects are left out, or are not as sharp as they could be, because there was no time to bring the pictures
    /// they need to the GPU: the next frame draws them where they show. One that is still being made
    /// wakes the window when it is done ([`Pictures::wake_with`]).
    pub fn draw(
        &mut self,
        gpu: &Gpu,
        picture: &mut Picture,
        tab: &mut Tab,
        view: BoardView,
    ) -> bool {
        let size = (
            view.size.0.min(self.max_side),
            view.size.1.min(self.max_side),
        );
        let view = BoardView { size, ..view };
        self.vello.trim();
        let (made, left) = self.take_pictures(gpu, tab, &view);
        if let Some(mut shown) = self.shown.take() {
            // A patch of other content would not fit what is there.
            let same = (shown.tab, shown.content) == (tab.id(), tab.content);
            if let Some((dx, dy)) = view.panned(&shown.first).filter(|_| same) {
                let window = Patch {
                    x: (-dx, size.0 as i32 - dx),
                    y: (-dy, size.1 as i32 - dy),
                };
                // What just came into view has its pictures already; what was there gets them.
                let patches = shown.sheet.show(window).and_then(|mut patches| {
                    let made = made.iter().map(|&rect| shown.first.patch(rect));
                    patches.extend(shown.sheet.again(made)?);
                    Some(patches)
                });
                let drawn = patches.is_some_and(|patches| {
                    patches.into_iter().all(|patch| {
                        let at = shown.sheet.at(patch.x.0, patch.y.0);
                        self.draws.patches += 1;
                        self.render(gpu, tab, &shown.first, patch, Some(at))
                    })
                });
                if drawn {
                    picture.place(&gpu.queue, shown.sheet.at(-dx, -dy), view.at, size);
                    self.shown = Some(shown);
                    return left;
                }
            }
        }
        let sheet = Sheet::new(size);
        self.resize(gpu, picture, sheet.size());
        let drawn = self.render(gpu, tab, &view, Sheet::first(size), None);
        self.draws.whole += 1;
        picture.place(&gpu.queue, (0, 0), view.at, size);
        if drawn {
            self.failure = None;
        }
        // A picture that is not complete is not kept: the next frame tries again.
        self.shown = drawn.then_some(Shown {
            tab: tab.id(),
            content: tab.content,
            first: view,
            sheet,
        });
        left
    }

    /// Takes the pictures that were made for `view` and what a pan soon adds to it, as many as a frame has time for,
    /// and orders those that it still needs. Returns where new ones show, in scene px, and whether some are left.
    fn take_pictures(&mut self, gpu: &Gpu, tab: &mut Tab, view: &BoardView) -> (Vec<Rect>, bool) {
        let (device, around) = (view.device(), f64::from(Sheet::AHEAD));
        let view = View {
            tx: device.tx + around,
            ty: device.ty + around,
            width: device.width + 2.0 * around,
            height: device.height + 2.0 * around,
            ..device
        };
        /// Without a window each turn has what the one before ordered, and one is enough for that.
        const TURNS: usize = 8;
        let mut shown = Vec::new();
        let mut left = false;
        let is_woken = self.pictures.wakes();
        for _ in 0..TURNS {
            let bytes = if is_woken { PICTURES } else { usize::MAX };
            let making =
                (self.vello).take_pictures(&gpu.device, &gpu.queue, &mut tab.model, &view, bytes);
            if let Some(error) = making.failed {
                eprintln!("board: a picture was not made: {error}");
            }
            self.draws.pictures += making.shown.len();
            shown.extend(making.shown);
            left = making.left;
            // What is ordered already is not in what there is.
            let ahead = (is_woken && self.pictures.is_idle())
                .then(|| PICTURES_KEPT.saturating_sub(self.elsewhere + tab.picture_bytes()));
            let (orders, is_there) = order_pictures(&mut tab.model, &view, ahead);
            left |= is_there;
            let is_done = orders.is_empty();
            self.pictures.order(orders, || tab.model.paint.sources());
            if is_woken || is_done {
                break;
            }
            self.pictures.rest();
        }
        (shown, left)
    }

    /// Draws `patch` of the board as `first` sees it, over what the texture has `at` that point;
    /// without one the texture is cleared first. False when some of it is missing.
    fn render(
        &mut self,
        gpu: &Gpu,
        tab: &mut Tab,
        first: &BoardView,
        patch: Patch,
        at: Option<(i32, i32)>,
    ) -> bool {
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
        self.draws.layers = self.vello.layers;
        let Err(failure) = drawn else {
            return true;
        };
        if self.failure.as_ref() != Some(&failure) {
            eprintln!("board: {failure:?}");
        }
        self.failure = Some(failure);
        false
    }
}
