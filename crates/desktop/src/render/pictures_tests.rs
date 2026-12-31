//! The thread that makes pictures, and whatever may happen to the board while it is at one.
use super::*;
use crate::{
    board::Camera,
    render::{
        instance,
        tests::{difference, gpu, Window, TOP},
        Gpu,
    },
    tab::{
        fixture::{self, node, FONT},
        Tab,
    },
};
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        Weak,
    },
    time::{Duration, Instant},
};

/// Where a test holds the thread, just before it makes a picture.
#[derive(Default)]
pub struct Gate {
    state: Mutex<State>,
    changes: Condvar,
}

#[derive(Default)]
struct State {
    is_shut: bool,
    is_held: bool,
    breaks: bool,
}

impl Gate {
    pub fn pass(&self) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if std::mem::take(&mut state.breaks) {
            panic!("planned: a picture");
        }
        while state.is_shut {
            state.is_held = true;
            self.changes.notify_all();
            state = self.changes.wait(state).unwrap();
        }
        state.is_held = false;
    }

    fn shut(&self, is_shut: bool) {
        self.state.lock().unwrap().is_shut = is_shut;
        self.changes.notify_all();
    }

    fn until_held(&self) {
        let state = self.state.lock().unwrap();
        let long = Duration::from_secs(20);
        let held = self
            .changes
            .wait_timeout_while(state, long, |state| !state.is_held);
        assert!(!held.unwrap().1.timed_out(), "nothing was ordered");
    }
}

/// Two frames side by side, each with words under a glass and a bar.
fn page(title: &str) -> Value {
    let mut nodes = vec![node("home", None, "page", json!({}))];
    for frame in ["one", "two"] {
        let fill = json!({"type":"linear","angle":160,"stops":[[0,"#fff1c4"],[1,"#3d6bd9"]]});
        let look =
            json!({"width":390,"height":300,"clip":true,"fill":fill,"layout":{"mode":"free"}});
        nodes.push(node(frame, Some("home"), "frame", look));
        let text = json!({"x":10,"y":30,"width":370,"height":240,"fontId":FONT,"text":title,
            "fontSize":40,"lineHeight":52,"fill":"#13182a"});
        nodes.push(node(&format!("{frame}-text"), Some(frame), "text", text));
        for (name, y, effect) in [
            ("glass", 40, json!({"type":"glass","radius":4,"depth":20})),
            ("bar", 180, json!({"type":"backdrop-blur","radius":10})),
        ] {
            let look = json!({"x":30,"y":y,"width":300,"height":100,"radius":20,"fill":"#ffffff40",
                "effects":[effect],"layout":{"mode":"free"}});
            nodes.push(node(&format!("{frame}-{name}"), Some(frame), "frame", look));
        }
    }
    nodes.into()
}

const TITLE: &str = "Swim lanes open at noon and close when they are full";
const PICTURES: usize = 4;

/// A window whose thread wakes it, as the app's does.
struct Woken<'a> {
    window: Window<'a>,
    wakes: Arc<AtomicUsize>,
}

impl<'a> Woken<'a> {
    fn open(gpu: &'a Gpu) -> Self {
        let mut window = Window::open(gpu);
        let wakes = Arc::new(AtomicUsize::new(0));
        let count = wakes.clone();
        let wake = move || {
            count.fetch_add(1, Ordering::Relaxed);
        };
        window.painter.wake_with(Arc::new(wake));
        Self { window, wakes }
    }

    fn pictures(&self) -> &Pictures {
        &self.window.painter.board.pictures
    }

    fn gate(&self) -> &Gate {
        &self.pictures().shared.gate
    }

    /// Draws until nothing is left to be made; how many pictures came in.
    fn settle(&mut self, tab: &mut Tab) -> usize {
        let taken = |woken: &Self| woken.window.painter.draws().pictures;
        let before = taken(self);
        let mut rests = 0;
        for _ in 0..200 {
            let last = taken(self);
            let more = self.window.draw(tab);
            let is_idle = self.pictures().is_idle();
            self.pictures().rest();
            // What a draw orders may be done before that is over.
            rests = match is_idle && !more && taken(self) == last {
                true => rests + 1,
                false => 0,
            };
            if rests == 2 {
                return last - before;
            }
        }
        panic!("it never rests");
    }

    /// Draws the page once, with the thread held at its first picture.
    fn begun(&mut self, tab: &mut Tab) {
        self.gate().shut(true);
        assert!(!self.window.draw(tab), "it is woken for more");
        self.gate().until_held();
    }
}

fn tab(title: &str) -> Tab {
    let mut tab = fixture::with_text(page(title));
    tab.camera.zoom = 0.5;
    tab
}

fn assert_same(a: &[u8], b: &[u8]) {
    // Patches round a pixel here and there the other way.
    let (count, apart) = difference(a, b);
    assert!(count < 20 && apart <= 1, "{count} pixels, by {apart}");
}

fn first_look(gpu: &Gpu, tab: &mut Tab) -> Vec<u8> {
    let mut window = Window::open(gpu);
    window.draw(tab);
    window.pixels()
}

fn prepared(tab: &Tab) -> Weak<fagent_paint_vello::Prepared> {
    Arc::downgrade(&tab.model.frame("one").unwrap().prepared)
}

#[test]
fn a_frame_does_not_wait_for_a_picture_and_is_drawn_again_when_it_is_there() {
    let Some(gpu) = gpu() else { return };
    let mut tab = tab(TITLE);
    let mut woken = Woken::open(&gpu);
    woken.begun(&mut tab);
    // All of these would hang if they waited.
    let without = woken.window.pixels();
    for _ in 0..3 {
        assert!(!woken.window.draw(&mut tab));
    }
    assert_eq!(woken.window.painter.draws().pictures, 0);
    assert_eq!(woken.wakes.load(Ordering::Relaxed), 0);
    woken.gate().shut(false);
    assert_eq!(woken.settle(&mut tab), PICTURES);
    assert_eq!(woken.wakes.load(Ordering::Relaxed), PICTURES);
    let with = woken.window.pixels();
    assert!(difference(&with, &without).0 > 20_000);
    assert_eq!(woken.settle(&mut tab), 0, "at rest none is made");
    assert_same(&with, &first_look(&gpu, &mut tab));
}

#[test]
fn a_commit_while_a_picture_is_made_gets_its_own() {
    let Some(gpu) = gpu() else { return };
    let mut tab = tab(TITLE);
    let mut woken = Woken::open(&gpu);
    woken.begun(&mut tab);
    let old = prepared(&tab);
    fixture::receive(&mut tab, 2, page("Other words behind it all"));
    fixture::load(&mut tab);
    woken.window.draw(&mut tab);
    assert!(old.upgrade().is_some(), "the thread has it still");
    woken.gate().shut(false);
    assert_eq!(
        woken.settle(&mut tab),
        PICTURES,
        "nothing of the version before"
    );
    assert!(old.upgrade().is_none());
    // In a window of its own, a tab takes its pictures there.
    let mut alone = self::tab("Other words behind it all");
    assert_same(&woken.window.pixels(), &first_look(&gpu, &mut alone));

    // The next one has those of this one until its own are there.
    let shown = woken.window.pixels();
    woken.gate().shut(true);
    let mut paler = page("Other words behind it all");
    paler[1]["props"]["fill"] = json!("#ffd0d0");
    fixture::receive(&mut tab, 3, paler);
    fixture::load(&mut tab);
    woken.window.draw(&mut tab);
    let meanwhile = woken.window.pixels();
    woken.gate().shut(false);
    woken.settle(&mut tab);
    let after = woken.window.pixels();
    // In the middle of the first bar.
    let at = |pixels: &[u8]| {
        let frame = &tab.board().frames[0];
        let (x, y) = (
            frame.x * 0.5 + 180.0 * 0.5,
            frame.y * 0.5 + 230.0 * 0.5 + 30.0,
        );
        let [x, y] = [x, y].map(|at| (at * 2.0) as usize);
        pixels[4 * (y * 840 + x)..][..3].to_vec()
    };
    assert_eq!(at(&meanwhile), at(&shown));
    assert_ne!(at(&after), at(&shown));
}

#[test]
fn a_closed_tab_leaves_nothing_behind() {
    let Some(gpu) = gpu() else { return };
    let mut tab = tab(TITLE);
    let mut woken = Woken::open(&gpu);
    woken.begun(&mut tab);
    let frame = prepared(&tab);
    drop(tab);
    // Another one is in front.
    let mut other = fixture::with_text(page("Another project"));
    other.camera.zoom = 0.5;
    woken.window.draw(&mut other);
    woken.gate().shut(false);
    assert_eq!(woken.settle(&mut other), PICTURES);
    assert!(frame.upgrade().is_none());
    assert_same(&woken.window.pixels(), &first_look(&gpu, &mut other));
    drop(other);
    let painter = &mut woken.window.painter;
    painter.free_textures(Default::default());
    assert_eq!(painter.images(), 0);
}

#[test]
fn a_project_that_is_loaded_anew_gets_its_pictures() {
    let Some(gpu) = gpu() else { return };
    let mut tab = tab(TITLE);
    let mut woken = Woken::open(&gpu);
    woken.begun(&mut tab);
    let camera = tab.camera;
    // The engine is let go of with all its frames.
    tab.fail();
    woken.window.draw(&mut tab);
    woken.gate().shut(false);
    let mut again = fixture::with_text(page(TITLE));
    again.camera = camera;
    assert_eq!(woken.settle(&mut again), PICTURES);
    assert_same(&woken.window.pixels(), &first_look(&gpu, &mut again));
}

#[test]
fn a_new_gpu_gets_what_was_made_for_the_old_one() {
    let Some(gpu) = gpu() else { return };
    let mut tab = tab(TITLE);
    let before = first_look(&gpu, &mut tab);
    tab.drop_pictures();
    let mut old = Woken::open(&gpu);
    old.begun(&mut tab);
    gpu.device.destroy();
    let gpu = Gpu::new(instance(), None).unwrap();
    let mut woken = Woken::open(&gpu);
    tab.forget_images();
    fixture::load(&mut tab);
    let shared = old.pictures().shared.clone();
    drop(old);
    woken.window.draw(&mut tab);
    shared.gate.shut(false);
    // The old thread ends after this one, and the new GPU gets it.
    while Arc::strong_count(&shared) > 1 {
        std::thread::sleep(Duration::from_millis(1));
    }
    woken.settle(&mut tab);
    assert_eq!(woken.window.painter.draws().pictures, PICTURES);
    assert_same(&woken.window.pixels(), &before);
}

/// Quitting and a new GPU let go of the painter.
#[test]
fn nobody_waits_for_the_thread_to_end() {
    let Some(gpu) = gpu() else { return };
    let mut tab = tab(TITLE);
    let mut woken = Woken::open(&gpu);
    woken.begun(&mut tab);
    let shared = woken.pictures().shared.clone();
    // It would hang.
    drop(woken);
    assert_eq!(Arc::strong_count(&shared), 2, "the thread is at a picture");
    shared.gate.shut(false);
    let until = Instant::now() + Duration::from_secs(20);
    while Arc::strong_count(&shared) > 1 {
        assert!(Instant::now() < until, "the thread goes on");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Those of a project that is closed must not stay.
#[test]
fn fonts_and_images_are_let_go_of_after_a_while() {
    let Some(gpu) = gpu() else { return };
    let mut tab = tab(TITLE);
    let mut woken = Woken::open(&gpu);
    woken.settle(&mut tab);
    let until = Instant::now() + Duration::from_secs(20);
    while woken.pictures().shared.queue().sources.is_some() {
        assert!(Instant::now() < until, "it keeps them");
        std::thread::sleep(Duration::from_millis(1));
    }
    // It asks for them again.
    fixture::receive(&mut tab, 2, page("Other words behind it all"));
    fixture::load(&mut tab);
    assert_eq!(woken.settle(&mut tab), PICTURES);
    let mut alone = self::tab("Other words behind it all");
    assert_same(&woken.window.pixels(), &first_look(&gpu, &mut alone));
}

#[test]
fn a_picture_that_panics_is_left_out_and_the_others_are_made() {
    let Some(gpu) = gpu() else { return };
    let mut tab = tab(TITLE);
    let mut woken = Woken::open(&gpu);
    woken.gate().state.lock().unwrap().breaks = true;
    assert_eq!(woken.settle(&mut tab), PICTURES - 1);
    let shown = woken.window.pixels();
    assert_eq!(woken.settle(&mut tab), 0, "it is not tried again");
    // Texts behind the others have their font, also after what the thread knew was let go of.
    let whole = first_look(&gpu, &mut self::tab(TITLE));
    let rows = |pixels: &[u8]| {
        pixels[..]
            .chunks(840 * 4)
            .map(<[u8]>::to_vec)
            .collect::<Vec<_>>()
    };
    let differ = |x0: usize, x1: usize| {
        let pairs = rows(&shown).into_iter().zip(rows(&whole));
        let apart = pairs.map(|(a, b)| difference(&a[x0 * 4..x1 * 4], &b[x0 * 4..x1 * 4]).1);
        apart.filter(|apart| *apart > 1).count()
    };
    let second = tab.board().frames[1].x as usize;
    assert!(differ(0, second) > 20);
    assert_eq!(differ(second, 840), 0);
    // The next version is.
    fixture::receive(&mut tab, 2, page("Other words behind it all"));
    fixture::load(&mut tab);
    assert_eq!(woken.settle(&mut tab), PICTURES);
}

#[test]
fn a_picture_that_comes_too_late_for_the_zoom_is_shown_until_a_finer_one_is_there() {
    let Some(gpu) = gpu() else { return };
    let mut tab = tab(TITLE);
    tab.camera.zoom = 0.15;
    let mut woken = Woken::open(&gpu);
    woken.begun(&mut tab);
    tab.camera.zoom = 1.0;
    woken.window.draw(&mut tab);
    let nothing = woken.window.pixels();
    woken.gate().shut(false);
    woken.pictures().rest();
    woken.gate().shut(true);
    // All are finer ones now, but for the first, which was begun before.
    woken.settle(&mut tab);
    let settled = woken.window.pixels();
    assert!(difference(&settled, &nothing).0 > 20_000);
    assert_same(&settled, &first_look(&gpu, &mut tab));
}

#[test]
fn panning_and_zooming_there_and_back_make_a_picture_once() {
    let Some(gpu) = gpu() else { return };
    let mut tab = tab(TITLE);
    let mut woken = Woken::open(&gpu);
    let mut look = |tab: &mut Tab, zoom: f64, x: f64| {
        tab.camera = Camera { zoom, x, y: 10.0 };
        woken.settle(tab)
    };
    assert_eq!(look(&mut tab, 0.2, 0.0), PICTURES);
    // One frame out of view, both, and the other one.
    for x in [-90.0, 0.0, 200.0, 300.0, 0.0] {
        assert_eq!(look(&mut tab, 0.2, x), 0, "at {x}");
    }
    let mut made = 0;
    for step in 0..=20 {
        made += look(&mut tab, 0.2 * 1.2_f64.powi(step), 0.0);
    }
    // The two glasses in the steps from 0.5 to 2 pixels per px; the plain blurs are as good from everywhere.
    assert!((2..=4).contains(&made), "{made}");
    for step in (0..=20).rev().chain(0..=20) {
        assert_eq!(look(&mut tab, 0.2 * 1.2_f64.powi(step), 0.0), 0, "{step}");
    }
}

/// Nobody orders it a second time, and nothing else may move once the view is there.
#[test]
fn a_picture_begun_ahead_wakes_the_window_when_its_frame_has_come_into_view() {
    let Some(gpu) = gpu() else { return };
    let mut tab = tab(TITLE);
    let mut woken = Woken::open(&gpu);
    // What is made ahead is as fine as this needs. A part of one frame is in view, and then one of the other.
    let zoom = 0.25;
    let [first, second] = [0, 1].map(|index: usize| tab.board().frames[index].x);
    let looks_at = |tab: &mut Tab, x: f64| {
        tab.camera = Camera {
            zoom,
            x: 400.0 - x * zoom,
            y: 10.0,
        };
    };
    looks_at(&mut tab, first);
    woken.window.draw(&mut tab);
    woken.pictures().rest();
    woken.gate().shut(true);
    woken.window.draw(&mut tab);
    woken.gate().until_held();
    let wakes = woken.wakes.load(Ordering::Relaxed);
    assert_eq!(wakes, PICTURES / 2, "those of the first frame");
    looks_at(&mut tab, second);
    assert!(!woken.window.draw(&mut tab), "it is woken for more");
    woken.gate().shut(false);
    woken.pictures().rest();
    assert_eq!(woken.wakes.load(Ordering::Relaxed), wakes + PICTURES / 2);
    woken.window.draw(&mut tab);
    let shown = woken.window.pixels();
    assert_eq!(woken.settle(&mut tab), 0, "all are there");
    assert_same(&shown, &first_look(&gpu, &mut tab));
}

/// A glass over stripes that turn from blue to yellow, `x` px to the right, and as wide as that.
fn drag(x: f64, width: f64) -> Value {
    let mut nodes = vec![node("home", None, "page", json!({}))];
    let look =
        json!({"width":390,"height":300,"clip":true,"fill":"#6b7fa8","layout":{"mode":"free"}});
    nodes.push(node("one", Some("home"), "frame", look));
    for i in 0..13 {
        let red = 40 + 16 * i;
        let color = format!("#{red:02x}{:02x}{:02x}", 60 + 11 * i, 220 - 15 * i);
        let look = json!({"x":30 * i,"y":0,"width":22,"height":300,"fill":color});
        nodes.push(node(&format!("stripe{i}"), Some("one"), "rectangle", look));
    }
    let text = json!({"x":10,"y":100,"width":370,"height":100,"fontId":FONT,"text":TITLE,
        "fontSize":30,"lineHeight":40,"fill":"#13182a"});
    nodes.push(node("text", Some("one"), "text", text));
    let fill = json!([{"type":"solid","color":"#ffffff","blendMode":"overlay"},
        {"type":"solid","color":"#ffffff14"}]);
    let look = json!({"x":x,"y":80,"width":width,"height":120,"radius":24,"fill":fill,
        "effects":[{"type":"glass","radius":5,"depth":24,"lightIntensity":0.8}],"layout":{"mode":"free"}});
    // They lie on one another by ID.
    nodes.push(node("top", Some("one"), "frame", look));
    nodes.into()
}

/// One commit after the other, each drawn before any picture for it can be there.
#[test]
fn a_glass_that_is_dragged_and_resized_never_turns_into_a_plate() {
    let Some(gpu) = gpu() else { return };
    let mut tab = fixture::with_text(drag(20.0, 150.0));
    tab.camera.zoom = 1.0;
    let mut woken = Woken::open(&gpu);
    // The mean color in the middle of the glass.
    let mean = |pixels: &[u8], tab: &Tab, x: f64, width: f64| -> [f64; 3] {
        let frame = &tab.board().frames[0];
        let range = |from: f64, length: f64| {
            let at = |share: f64| (2.0 * (from + share * length)) as usize;
            at(0.3)..at(0.7)
        };
        let columns = range(tab.camera.x + frame.x + x, width);
        let rows = range(tab.camera.y + frame.y + 80.0 + f64::from(TOP), 120.0);
        let count = (columns.len() * rows.len()) as f64;
        let mut sum = [0.0; 3];
        for (row, column) in rows.flat_map(|row| columns.clone().map(move |column| (row, column))) {
            let pixel = &pixels[4 * (row * 840 + column)..];
            sum.iter_mut()
                .zip(pixel)
                .for_each(|(sum, value)| *sum += f64::from(*value) / count);
        }
        sum
    };
    let far = |a: [f64; 3], b: [f64; 3]| {
        a.iter()
            .zip(b)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f64::max)
    };
    woken.gate().shut(true);
    woken.window.draw(&mut tab);
    let bare = mean(&woken.window.pixels(), &tab, 20.0, 150.0);
    woken.gate().shut(false);
    woken.settle(&mut tab);
    let whole = mean(&woken.window.pixels(), &tab, 20.0, 150.0);
    println!("at first {bare:.0?}, then {whole:.0?}");
    assert!(far(bare, [255.0; 3]) > 60.0, "{bare:?}");
    let steps = (1..=8).map(|step| (20.0 + 15.0 * f64::from(step), 150.0));
    let steps = steps.chain((1..=4).map(|step| (140.0, 150.0 + 20.0 * f64::from(step))));
    for (revision, (x, width)) in steps.enumerate() {
        woken.gate().shut(true);
        fixture::receive(&mut tab, 2 + revision as u64, drag(x, width));
        fixture::load(&mut tab);
        woken.window.draw(&mut tab);
        let shown = woken.window.pixels();
        let first = mean(&shown, &tab, x, width);
        // Every third picture is too late for its version.
        if revision % 3 == 2 {
            continue;
        }
        woken.gate().shut(false);
        assert_eq!(woken.settle(&mut tab), 1);
        let shown = woken.window.pixels();
        let then = mean(&shown, &tab, x, width);
        println!("{x}, {width}: {first:.0?}, then {then:.0?}");
        assert!(far(first, then) < 24.0, "{x}, {width}: {first:?}, {then:?}");
    }
    woken.gate().shut(false);
}
