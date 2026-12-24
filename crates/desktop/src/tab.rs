//! One open project: its engine model and everything that must look the same after the window
//! was hidden or another tab was in front (page, camera, selection). No GPU types here.
use crate::{
    backend::Live,
    board::{fit_frame_board, Area, Board, Camera, Document, FrameSpec, Loader, Page, Resource},
    layers::Layers,
    session::SavedTab,
};
use fagent_engine_wasm::{Model, NodeBounds};
use fagent_paint_vello::Image;
use std::{sync::Arc, time::Instant};

pub struct Tab {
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
    /// The camera was set by the user, a session or the first Fit.
    pub placed: bool,
    /// The selected node; may be a virtual instance child.
    selection: Option<String>,
    /// What the layers card shows of the page.
    pub layers: Layers,
    /// The node the camera should move to, until the board has done it.
    focus: Option<String>,
    pub live: Live,
    /// The engine refused the snapshot.
    pub error: Option<String>,
    /// Grows whenever the board shows something else at the same camera.
    pub content: u64,
    /// `compute` calls since the tab opened.
    pub computes: usize,
}

impl Tab {
    pub fn new(project: String, name: String) -> Self {
        Self {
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
            focus: None,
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
        self.board = fit_frame_board(frames, |frame| self.loader.height(frame));
        self.model.set_layout(self.board.frames.clone());
        self.content += 1;
    }

    pub fn show_page(&mut self, page: &str) {
        if self.page == page {
            return;
        }
        self.page = page.to_owned();
        self.placed = false;
        self.selection = None;
        self.load_page();
    }

    /// Asks for everything that failed again.
    pub fn retry(&mut self) {
        self.loader.retry_failed();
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

    pub fn take_requests(&mut self) -> Vec<Resource> {
        self.loader.take_requests()
    }

    pub fn font(&mut self, font: Resource, bytes: Option<&[u8]>) {
        self.loader.font(&mut self.model, font, bytes);
    }

    pub fn image(&mut self, image: Resource, source: Option<Image>) {
        self.loader.image(&mut self.model, image, source);
    }

    pub fn frame_error(&self, frame: &str) -> Option<&str> {
        self.loader.error(frame)
    }

    /// Shows the whole page in `area` of the canvas.
    pub fn fit(&mut self, area: Area) {
        let extent = [0.0, 0.0, self.board.width, self.board.height];
        self.camera = Camera::fit(extent, area);
        self.placed = true;
    }

    /// Shows one frame of the page.
    pub fn fit_frame(&mut self, frame: &str, area: Area) {
        if let Some(at) = self.board.frames.iter().find(|at| at.id == frame) {
            self.camera = Camera::fit([at.x, at.y, at.width, at.height], area);
            self.placed = true;
        }
    }

    /// Asks the board to move the camera to a node at its next pass.
    pub fn focus(&mut self, node: String) {
        self.focus = Some(node);
    }

    pub fn take_focus(&mut self) -> Option<String> {
        self.focus.take()
    }

    pub fn select(&mut self, node: Option<String>) {
        self.selection = node;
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
            .or_else(|| {
                let inside = |from: f64, side: f64, at: f64| at >= from && at <= from + side;
                self.board
                    .frames
                    .iter()
                    .rev()
                    .find(|at| inside(at.x, at.width, x) && inside(at.y, at.height, y))
                    .map(|at| at.id.clone())
            });
    }

    /// Computed geometry of the selected node, frame-local, once its frame is shown.
    pub fn selected_bounds(&self) -> Option<NodeBounds> {
        let selected = self.selection.clone()?;
        self.model.bounds("", None, &[selected]).pop()
    }

    /// The selected node's box on the board, scene px.
    pub fn selected_box(&self) -> Option<[f64; 4]> {
        let bounds = self.selected_bounds()?;
        let at = self
            .board
            .frames
            .iter()
            .find(|at| at.id == bounds.frame_id)?;
        Some([
            at.x + f64::from(bounds.x),
            at.y + f64::from(bounds.y),
            f64::from(bounds.width),
            f64::from(bounds.height),
        ])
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
