//! One open project: its engine model and everything that must look the same after the window
//! was hidden or another tab was in front (page, camera, selection). No GPU types here.
use crate::{
    backend::Live,
    board::{
        fit_frame_board, Arrange, Board, Camera, Document, FrameSpec, Loader, Page, Pass, Resource,
    },
    lately::Lately,
    layers::Layers,
    session::SavedTab,
};
use fagent_engine_wasm::{Model, NodeBounds, Placement, Quad};
use fagent_paint_vello::{vello_common::TextureId as ImageId, Image};
use fagent_server::embed::Selection;
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Instant,
};

mod broken;
#[cfg(test)]
pub(crate) mod fixture;
#[cfg(test)]
#[path = "tab/loading_tests.rs"]
mod loading_tests;
#[cfg(test)]
#[path = "tab/order_tests.rs"]
mod order_tests;
#[cfg(test)]
#[path = "tab/revision_tests.rs"]
mod revision_tests;
mod steering;

use broken::Broken;
pub use steering::LABEL_ROOM;
use steering::{Grid, Steering};

/// Packing frames into free space, as the web viewer does, is off for now (owner's decision).
const ARRANGE: Arrange = Arrange::Rows;

/// Where a node is drawn on the board, scene px.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    /// `[x, y, width, height]`: of the box around it, when it is turned.
    pub rect: [f64; 4],
    /// Corner radii, clockwise from the top left.
    pub radii: [f64; 4],
    /// `cornerSmoothing`.
    pub smoothing: f64,
    /// Its corners, when it or something around it is turned (`rotate`, `flip`).
    pub quad: Option<Quad>,
}

pub struct Tab {
    /// No other tab of this launch has it, not even a later one of the same project.
    id: u64,
    pub project: String,
    /// The list's name until the document is loaded.
    name: String,
    pub model: Model,
    loader: Loader,
    document: Option<Arc<Document>>,
    /// The newest snapshot, not yet handed to the engine.
    incoming: Option<Arc<Document>>,
    page: String,
    board: Board,
    pub camera: Camera,
    /// The camera shows this page: set by a session or the first Fit.
    pub placed: bool,
    /// The selected node; may be a virtual instance child.
    selection: Option<String>,
    /// The node to go to once the newest revision is on the board.
    sought: Option<String>,
    /// What the layers card shows of the page.
    pub layers: Layers,
    /// The inspector card is put away.
    pub inspector_hidden: bool,
    steering: Steering,
    grid: Grid,
    /// What the user's pans still owe, less than a pixel.
    owed: (f64, f64),
    /// GPU images the model has no more.
    released: Vec<ImageId>,
    pub live: Live,
    /// The latest revision could not be read, or the project made the app panic.
    pub error: Option<String>,
    broken: Option<Broken>,
    /// Its panics since the user last tried it again.
    panics: Lately,
    /// Grows whenever the board shows something else at the same camera: the pixels of the same
    /// `content` always fit together.
    pub content: u64,
    /// `compute` calls since the tab opened.
    pub computes: usize,
    /// Its page was on screen once, complete, or what is in its way was.
    pub was_shown: bool,
}

impl Tab {
    pub fn new(project: String, name: String) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            project,
            name,
            model: Model::new(),
            loader: Loader::default(),
            document: None,
            incoming: None,
            page: String::new(),
            board: Board::default(),
            camera: Camera::default(),
            placed: false,
            selection: None,
            sought: None,
            layers: Layers::default(),
            inspector_hidden: false,
            steering: Steering::default(),
            grid: Grid::default(),
            owed: (0.0, 0.0),
            released: Vec::new(),
            live: Live::On,
            error: None,
            broken: None,
            panics: Lately::default(),
            content: 0,
            computes: 0,
            was_shown: false,
        }
    }

    /// A tab of the last session, as it was.
    pub fn restored(saved: SavedTab) -> Self {
        let mut tab = Self::new(saved.project, saved.name);
        tab.page = saved.page;
        if let Some(camera) = saved.camera.filter(Camera::is_valid) {
            tab.camera = camera;
            tab.placed = true;
        }
        tab.selection = saved.selection;
        tab
    }

    pub fn saved(&self) -> SavedTab {
        SavedTab {
            project: self.project.clone(),
            name: self.name().to_owned(),
            page: self.page.clone(),
            camera: self.placed.then_some(self.camera),
            selection: self.selection.clone(),
        }
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn name(&self) -> &str {
        match &self.document {
            Some(document) => &document.name,
            None => &self.name,
        }
    }

    pub fn document(&self) -> Option<&Document> {
        self.document.as_deref()
    }

    /// The newest revision that has arrived. The board shows it from its next frame on.
    pub fn latest_revision(&self) -> Option<u64> {
        let newest = self.incoming.as_ref().or(self.document.as_ref());
        newest.map(|document| document.revision)
    }

    pub fn page(&self) -> Option<&Page> {
        self.document.as_ref()?.page(&self.page)
    }

    pub fn board(&self) -> &Board {
        &self.board
    }

    pub fn selection(&self) -> Option<&str> {
        self.selection.as_deref()
    }

    /// The window's scale, before the camera moves in it.
    pub fn set_pixels_per_point(&mut self, pixels_per_point: f64) {
        self.grid.pixels_per_point = Some(pixels_per_point);
    }

    /// A newer snapshot; [`Tab::run`] hands it to the engine when the tab is next drawn.
    pub fn receive(&mut self, document: Arc<Document>) {
        let Some(document) = self.put_by(document) else {
            return;
        };
        self.incoming = Some(document);
        self.error = None;
        // It may be a revision that repairs the project.
        self.mend();
    }

    /// There is a newer revision that cannot be shown; the last one that can stays, or is shown
    /// when the tab is next drawn.
    pub fn refuse(&mut self, error: String) {
        self.error = Some(error);
    }

    fn accept(&mut self) {
        let Some(document) = self.incoming.take() else {
            return;
        };
        self.model.load_view(Arc::clone(document.view()));
        if document.page(&self.page).is_none() {
            self.page = first_page(&document);
            self.placed = false;
            // What was asked for before the first document is still to come.
            if self.document.is_some() {
                self.steering.stop();
            }
        }
        self.document = Some(document);
        let gone = |selected: &String| !self.has(selected);
        if self.selection.as_ref().is_some_and(gone) {
            self.selection = None;
        }
        self.load_page();
        if let Some(node) = self.sought.take() {
            self.reveal(&node);
        }
    }

    /// Whether the page on show has the node; `id` may be a virtual instance child.
    fn has(&self, id: &str) -> bool {
        self.document.as_ref().is_some_and(|document| {
            let place = document.locate(id);
            place.is_some_and(|(page, _)| page.id == self.page) && document.has(id)
        })
    }

    fn load_page(&mut self) {
        // What is computed but not shown yet: most of it is still right at the next revision.
        self.loader.show(&mut self.model, &mut Pass::default());
        self.place();
        let Some(document) = self.document.clone() else {
            return;
        };
        self.layers.load(document.clone(), &self.page);
        let frames = document
            .page(&self.page)
            .map_or(&[][..], |page| &page.frames);
        self.loader.begin(&mut self.model, frames);
        self.content += 1;
    }

    /// Puts the page's frames on the board at their shown sizes.
    fn place(&mut self) {
        let frames = self.page().map_or(&[][..], |page| &page.frames);
        self.board = fit_frame_board(frames, ARRANGE, |frame| self.loader.height(frame));
        self.model.set_layout(self.board.frames.clone());
        self.content += 1;
    }

    pub fn show_page(&mut self, page: &str) {
        self.sought = None;
        if self.page == page {
            return;
        }
        self.page = page.to_owned();
        self.placed = false;
        self.steering.stop();
        self.selection = None;
        self.load_page();
    }

    /// The user asks for everything that failed again.
    pub fn retry(&mut self) {
        self.panics = Lately::default();
        self.mend();
        self.guard(|tab| {
            tab.loader.retry_failed();
            tab.load_page();
        });
    }

    /// The GPU's images are gone; they are fetched again when the tab is next drawn.
    pub fn forget_images(&mut self) {
        self.guard(|tab| {
            tab.loader.forget_images(&mut tab.model);
            tab.load_page();
        });
        self.released.clear();
    }

    /// There is a revision of the project to show.
    pub fn has_arrived(&self) -> bool {
        self.document.is_some() || self.incoming.is_some()
    }

    /// Nothing has come of the project yet, and nobody has said why.
    pub fn is_awaited(&self) -> bool {
        let is_known = self.has_arrived() || self.error.is_some();
        !is_known && !matches!(self.live, Live::Failed(_) | Live::Lost(_))
    }

    /// There is no more to come: the page is complete, or the board says why there is none. A
    /// server that is away for now may still send it.
    pub fn is_settled(&self) -> bool {
        match self.has_arrived() {
            true => !self.has_work() && self.remaining() == 0,
            false => self.error.is_some() || matches!(self.live, Live::Lost(_)),
        }
    }

    /// Work [`Tab::run`] can do now.
    pub fn has_work(&self) -> bool {
        self.incoming.is_some() || self.loader.has_work()
    }

    /// Frames of the page not shown at the latest revision yet.
    pub fn remaining(&self) -> usize {
        self.loader.remaining()
    }

    /// Computes frames until `deadline`; at least one step when there is work.
    pub fn run(&mut self, deadline: Instant) {
        self.guard(|tab| tab.work(deadline));
    }

    fn work(&mut self, deadline: Instant) {
        self.accept();
        let pass = self.loader.run(&mut self.model, deadline);
        self.computes += pass.computed;
        if pass.shown + pass.images > 0 {
            self.content += 1;
        }
        if pass.resized {
            self.place();
        }
        if let Some(document) = self.document.as_ref().filter(|_| self.remaining() == 0) {
            // An agent that works with images brings more and more of them. Those of pages that
            // were left stay, so coming back takes no time.
            let is_used = |image: &str| document.uses_asset(image);
            let released = self.loader.release(&mut self.model, is_used);
            self.released.extend(released);
        }
    }

    /// What failed while the connection was lost is asked for again once it is back.
    pub fn set_live(&mut self, live: Live) {
        let back = self.live != Live::On && live == Live::On;
        self.live = live;
        if back && self.loader.retry_failed() {
            self.guard(Self::load_page);
        }
    }

    pub fn take_requests(&mut self) -> Vec<Resource> {
        self.loader.take_requests()
    }

    pub fn font(&mut self, font: Resource, bytes: Option<&[u8]>) {
        self.guard(|tab| {
            // It may have failed for a closed tab of the project, whose answer came here.
            if tab.loader.font(&mut tab.model, font, bytes) {
                tab.load_page();
            }
        });
    }

    pub fn image(&mut self, image: Resource, source: Option<Image>) {
        self.guard(|tab| tab.loader.image(&tab.model, image, source));
    }

    /// The pixels that [`Tab::wants_copy`] asks for, before [`Tab::image`] of the same one.
    pub fn copy(&mut self, image: &Resource, copy: Image) {
        self.guard(|tab| tab.loader.copy(image, copy));
    }

    /// Whether the GPU has `image` already and only its pixels are missing.
    pub fn has_image(&self, image: &Resource) -> bool {
        self.loader.has_image(image)
    }

    /// Whether effects need the pixels of `image`. One that is brought again loses those it had.
    pub fn wants_copy(&self, image: &Resource) -> bool {
        self.model.copies_image(&image.id)
    }

    /// The longest side that `image` of `width` × `height` px may have on the GPU.
    pub fn longest_side(&mut self, image: &Resource, width: u32, height: u32) -> u32 {
        self.model.longest_side(&image.id, width, height)
    }

    /// GPU images the project does not use any more, to be freed.
    pub fn take_released(&mut self) -> Vec<ImageId> {
        std::mem::take(&mut self.released)
    }

    pub fn frame_error(&self, frame: &str) -> Option<&str> {
        self.loader.error(frame)
    }

    pub fn select(&mut self, node: Option<String>) {
        self.sought = None;
        self.selection = node;
    }

    /// [`Tab::reveal`] for a tab that was not in front, outside of a pass: what is not on the
    /// board yet is revealed once it is, unless the user goes elsewhere first.
    pub fn go_to(&mut self, id: &str) {
        self.guard(|tab| {
            if tab.incoming.is_some() || tab.document.is_none() {
                tab.sought = Some(id.to_owned());
            } else {
                tab.reveal(id);
            }
        });
    }

    /// Selects a node on whichever page it is and moves the camera to it. An ID that is nowhere
    /// changes nothing.
    pub fn reveal(&mut self, id: &str) {
        let place = self
            .document
            .as_ref()
            .and_then(|document| document.locate(id));
        let Some(page) = place.map(|(page, _)| page.id.clone()) else {
            return;
        };
        self.show_page(&page);
        self.select(Some(id.to_owned()));
        self.focus(id.to_owned());
    }

    /// Opens the layers around a selection that was made outside their card. Returns the row to
    /// bring into view.
    pub fn reveal_layer(&mut self) -> Option<usize> {
        self.layers.follow(self.selection.as_deref())
    }

    /// Selects the node of a row in the layers card and moves the camera to it. The card, where
    /// the pointer is, stays as it is.
    pub fn select_layer(&mut self, row: usize) {
        let Some(id) = self.layers.rows().get(row).map(|row| row.id.clone()) else {
            return;
        };
        self.layers.keep(Some(&id));
        self.select(Some(id.clone()));
        self.focus(id);
    }

    /// Selects what is drawn at a canvas point: the topmost node, else the frame there, else
    /// nothing.
    pub fn select_at(&mut self, px: f64, py: f64) {
        let hit = self.guard(|tab| tab.hit(px, py)).flatten();
        self.select(hit);
    }

    fn hit(&self, px: f64, py: f64) -> Option<String> {
        let (x, y) = self.camera.scene(px, py);
        // Not `Model::hit_test`: it passes over frames that still show an earlier revision.
        let drawn = self.board.frames.iter().rev().find_map(|at| {
            let frame = self.model.frame(&at.id)?;
            frame.hit_test(x - at.x, y - at.y)
        });
        // What an earlier revision had there may be gone.
        let node = drawn.filter(|node| self.has(node));
        node.or_else(|| self.frame_at(px, py)).map(str::to_owned)
    }

    /// The root frame at a canvas point.
    pub fn frame_at(&self, px: f64, py: f64) -> Option<&str> {
        let (x, y) = self.camera.scene(px, py);
        let inside = |from: f64, side: f64, at: f64| at >= from && at <= from + side;
        let mut frames = self.board.frames.iter().rev();
        let hit = frames.find(|at| inside(at.x, at.width, x) && inside(at.y, at.height, y))?;
        Some(&hit.id)
    }

    /// Computed geometry of the selected node, frame-local, once its frame is shown.
    pub fn selected_bounds(&self) -> Option<NodeBounds> {
        let selected = self.selection.clone()?;
        let frame = self.holder(&selected)?;
        self.model.bounds(frame, None, &[selected]).pop()
    }

    /// The placed frame to read `node` from. Two can have it after it moved from one to the other,
    /// while the old one still shows an earlier revision.
    fn holder(&self, node: &str) -> Option<&str> {
        let holds = self.model.placed().filter(|at| at.node(node).is_some());
        let holders: Vec<&str> = holds.map(|at| at.id()).collect();
        let place = self.document().and_then(|document| document.locate(node));
        let newest = place.filter(|(_, frame)| holders.contains(&frame.id.as_str()));
        newest.map_or(holders.first().copied(), |(_, frame)| Some(&frame.id))
    }

    /// Where a node of the page is drawn; `None` when its frame is not computed or draws
    /// nothing for it. `node` may be a virtual instance child.
    pub fn shape(&self, node: &str) -> Option<Shape> {
        let frame = self.model.frame(self.holder(node)?)?;
        let quad = frame.quad(node);
        let node = frame.node(node).filter(|node| !node.hidden)?;
        let (bounds, at) = (&node.bounds, &frame.placement);
        let (width, height) = (f64::from(bounds.width), f64::from(bounds.height));
        let most = width.min(height) / 2.0;
        let quad = quad.map(|quad| quad.map(|[x, y]| [at.x + x, at.y + y]));
        let upright = [
            at.x + f64::from(bounds.x),
            at.y + f64::from(bounds.y),
            width,
            height,
        ];
        Some(Shape {
            rect: quad.map_or(upright, around),
            radii: node.radius.each().map(|radius| f64::from(radius).min(most)),
            smoothing: node.corner_smoothing.into(),
            quad,
        })
    }

    /// Where a root frame is on the board, computed or not.
    pub fn frame_shape(&self, frame: &str) -> Option<Shape> {
        if let Some(shape) = self.shape(frame) {
            return Some(shape);
        }
        let at = self.board.frames.iter().find(|at| at.id == frame)?;
        Some(self.empty_shape(at))
    }

    /// Where a root frame is as long as it is not computed.
    pub fn empty_shape(&self, at: &Placement) -> Shape {
        let node = self.document().and_then(|document| document.node(&at.id));
        let number = |key: &str| node.and_then(|node| node.props().get(key)?.as_f64());
        let radius = number("radius").unwrap_or(0.0);
        Shape {
            rect: [at.x, at.y, at.width, at.height],
            radii: [radius.min(at.width.min(at.height) / 2.0); 4],
            smoothing: number("cornerSmoothing").unwrap_or(0.0),
            quad: None,
        }
    }

    /// What an agent is told is selected here: nothing before the project is loaded.
    pub fn told(&self) -> Selection {
        let mut told = Selection {
            project_id: Some(self.project.clone()),
            project_name: Some(self.name().to_owned()),
            ..Selection::default()
        };
        let Some(document) = self.document() else {
            return told;
        };
        told.revision = Some(document.revision);
        told.page_id = self.page().map(|page| page.id.clone());
        let node = self.selection().filter(|id| self.has(id));
        if let Some((id, node)) = node.and_then(|id| Some((id, document.node(id)?))) {
            told.frame_id = self.selected_frame().map(|frame| frame.id.clone());
            told.node_id = Some(id.to_owned());
            told.name = Some(node.name().to_owned());
        }
        told
    }

    /// The page frame that holds the selection.
    pub fn selected_frame(&self) -> Option<&FrameSpec> {
        let (_, frame) = self.document()?.locate(self.selection()?)?;
        Some(frame)
    }
}

/// `[x, y, width, height]` of the box around `corners`.
fn around(corners: Quad) -> [f64; 4] {
    let range = |k: usize| {
        let side = corners.iter().map(|corner| corner[k]);
        let low = side.clone().fold(f64::INFINITY, f64::min);
        (low, side.fold(f64::NEG_INFINITY, f64::max) - low)
    };
    let ((x, width), (y, height)) = (range(0), range(1));
    [x, y, width, height]
}

/// The first page with frames, else the first page.
fn first_page(document: &Document) -> String {
    document
        .pages
        .iter()
        .find(|page| !page.frames.is_empty())
        .or_else(|| document.pages.first())
        .map(|page| page.id.clone())
        .unwrap_or_default()
}
