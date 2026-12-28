//! One open project: its engine model and everything that must look the same after the window
//! was hidden or another tab was in front (page, camera, selection). No GPU types here.
use crate::{
    backend::Live,
    board::{
        fit_frame_board, Arrange, Board, Camera, Document, FrameSpec, Loader, Page, Pass, Resource,
    },
    layers::Layers,
    session::SavedTab,
};
use fagent_engine_wasm::{Model, NodeBounds};
use fagent_paint_vello::Image;
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Instant,
};

#[cfg(test)]
pub(crate) mod fixture;
#[cfg(test)]
#[path = "tab/loading_tests.rs"]
mod loading_tests;
mod steering;

pub use steering::LABEL_ROOM;
use steering::{Grid, Steering};

/// Packing frames into free space, as the web viewer does, is off for now (owner's decision).
const ARRANGE: Arrange = Arrange::Rows;

/// Where a node is drawn on the board, scene px.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    /// `[x, y, width, height]`.
    pub rect: [f64; 4],
    /// Corner radii, clockwise from the top left.
    pub radii: [f64; 4],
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
    incoming: Option<(Arc<Document>, String)>,
    page: String,
    board: Board,
    pub camera: Camera,
    /// The camera shows this page: set by a session or the first Fit.
    pub placed: bool,
    /// The selected node; may be a virtual instance child.
    selection: Option<String>,
    /// What the layers card shows of the page.
    pub layers: Layers,
    /// The inspector card is put away.
    pub inspector_hidden: bool,
    steering: Steering,
    grid: Grid,
    /// What the user's pans still owe, less than a pixel.
    owed: (f64, f64),
    pub live: Live,
    /// The engine refused the snapshot.
    pub error: Option<String>,
    /// Grows whenever the board shows something else at the same camera: the pixels of the same
    /// `content` always fit together.
    pub content: u64,
    /// `compute` calls since the tab opened.
    pub computes: usize,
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
            layers: Layers::default(),
            inspector_hidden: false,
            steering: Steering::default(),
            grid: Grid::default(),
            owed: (0.0, 0.0),
            live: Live::On,
            error: None,
            content: 0,
            computes: 0,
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
    pub fn receive(&mut self, document: Arc<Document>, json: String) {
        self.incoming = Some((document, json));
    }

    fn accept(&mut self) {
        let Some((document, json)) = self.incoming.take() else {
            return;
        };
        if let Err(error) = self.model.load_snapshot(&json) {
            self.error = Some(error.message);
            return;
        }
        self.error = None;
        if document.page(&self.page).is_none() {
            self.page = first_page(&document);
            self.placed = false;
        }
        if let Some(selected) = &self.selection {
            if document.locate(selected).is_none() {
                self.selection = None;
            }
        }
        self.document = Some(document);
        self.load_page();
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
        if self.page == page {
            return;
        }
        self.page = page.to_owned();
        self.placed = false;
        self.steering.stop();
        self.selection = None;
        self.load_page();
    }

    /// Asks for everything that failed again.
    pub fn retry(&mut self) {
        self.loader.retry_failed();
        self.load_page();
    }

    /// The GPU's images are gone; they are fetched again when the tab is next drawn.
    pub fn forget_images(&mut self) {
        self.loader.forget_images(&mut self.model);
        self.load_page();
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
        self.accept();
        let pass = self.loader.run(&mut self.model, deadline);
        self.computes += pass.computed;
        if pass.shown > 0 {
            self.content += 1;
        }
        if pass.resized {
            self.place();
        }
    }

    /// What failed while the connection was lost is asked for again once it is back.
    pub fn set_live(&mut self, live: Live) {
        let back = self.live != Live::On && live == Live::On;
        self.live = live;
        if back && self.loader.retry_failed() {
            self.load_page();
        }
    }

    pub fn take_requests(&mut self) -> Vec<Resource> {
        self.loader.take_requests()
    }

    pub fn font(&mut self, font: Resource, bytes: Option<&[u8]>) {
        self.loader.font(&mut self.model, font, bytes);
    }

    pub fn image(&mut self, image: Resource, source: Option<Image>) {
        self.loader.image(image, source);
    }

    pub fn frame_error(&self, frame: &str) -> Option<&str> {
        self.loader.error(frame)
    }

    pub fn select(&mut self, node: Option<String>) {
        self.selection = node;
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
        let (x, y) = self.camera.scene(px, py);
        let revision = self.model.snapshot_revision().unwrap_or_default();
        self.selection = self
            .model
            .hit_test(x, y, revision)
            .map(|node| node.id)
            .or_else(|| self.frame_at(px, py).map(str::to_owned));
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
        self.model.bounds("", None, &[selected]).pop()
    }

    /// Where a node of the page is drawn; `None` when its frame is not computed or draws
    /// nothing for it. `node` may be a virtual instance child.
    pub fn shape(&self, node: &str) -> Option<Shape> {
        self.model.placed().find_map(|frame| {
            let node = frame.node(node).filter(|node| !node.hidden)?;
            let (bounds, at) = (&node.bounds, &frame.placement);
            let (width, height) = (f64::from(bounds.width), f64::from(bounds.height));
            let most = width.min(height) / 2.0;
            Some(Shape {
                rect: [
                    at.x + f64::from(bounds.x),
                    at.y + f64::from(bounds.y),
                    width,
                    height,
                ],
                radii: node.radius.each().map(|radius| f64::from(radius).min(most)),
            })
        })
    }

    /// Where a root frame is on the board, computed or not.
    pub fn frame_shape(&self, frame: &str) -> Option<Shape> {
        if let Some(shape) = self.shape(frame) {
            return Some(shape);
        }
        let at = self.board.frames.iter().find(|at| at.id == frame)?;
        let radius = self.document()?.node(frame)?.props.get("radius");
        let radius = radius.and_then(serde_json::Value::as_f64).unwrap_or(0.0);
        Some(Shape {
            rect: [at.x, at.y, at.width, at.height],
            radii: [radius.min(at.width.min(at.height) / 2.0); 4],
        })
    }

    /// The page frame that holds the selection.
    pub fn selected_frame(&self) -> Option<&FrameSpec> {
        let (_, frame) = self.document()?.locate(self.selection()?)?;
        Some(frame)
    }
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
