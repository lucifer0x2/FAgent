//! `--frame-log`: one line per window redraw with where its time went, so a stutter can
//! be traced to the board draw, egui or the surface. Times are CPU wall times; the GPU
//! is never waited for, so GPU back-pressure shows up in `acquire` (the next surface
//! texture) rather than in `board`.

#[derive(Clone, Copy, Default)]
pub struct FrameTimes {
    /// `take_egui_input` plus egui `run_ui` (layout of the panels and the canvas).
    pub ui_ms: f64,
    /// Board drawn this frame: `draw` encode and `vello_gpu` render + submit.
    pub board: Option<(f64, f64)>,
    pub tessellate_ms: f64,
    /// `get_current_texture`.
    pub acquire_ms: f64,
    /// egui buffers + render pass + submit.
    pub egui_ms: f64,
    pub present_ms: f64,
}

#[derive(Default)]
pub struct FrameLog {
    frames: usize,
    last: Option<std::time::Instant>,
}

pub struct Context {
    pub zoom: f64,
    /// Board target textures created since launch.
    pub reallocs: usize,
    pub computes: usize,
    pub total_ms: f64,
}

impl FrameLog {
    pub fn record(&mut self, t: &FrameTimes, cx: &Context) {
        let now = std::time::Instant::now();
        let since = self.last.map_or(0.0, |at| (now - at).as_secs_f64() * 1e3);
        self.last = Some(now);
        self.frames += 1;
        let (encode, submit) = t.board.unwrap_or((0.0, 0.0));
        println!(
            "frame {} since_ms={since:.1} total_ms={:.2} zoom%={:.2} board={} encode_ms={encode:.2} \
             board_submit_ms={submit:.2} ui_ms={:.2} tess_ms={:.2} acquire_ms={:.2} egui_ms={:.2} \
             present_ms={:.2} reallocs={} computes={}",
            self.frames,
            cx.total_ms,
            cx.zoom * 100.0,
            u8::from(t.board.is_some()),
            t.ui_ms,
            t.tessellate_ms,
            t.acquire_ms,
            t.egui_ms,
            t.present_ms,
            cx.reallocs,
            cx.computes,
        );
    }
}
