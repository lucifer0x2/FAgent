//! `--sheet glass`: a page of 18 app windows of liquid glass. Every glass has two fills, one of which blends with
//! what is behind it, two shadows around it and three in it. The numbers of everything are those of a real page
//! that lagged.
use serde_json::{json, Value};

const WINDOWS: usize = 18;
pub const SIZE: (i32, i32) = (1440, 900);
/// Stands for the image of the photos.
pub const PHOTO: &str = "photo";
const INK: &str = "#13233a";
const WORDS: [&str; 6] = [
    "Swim lanes",
    "Open at noon",
    "12 of 40",
    "Level 2",
    "Today",
    "Notes",
];

struct Page(Vec<Value>);

impl Page {
    fn node(&mut self, id: &str, kind: &str, parent: &str, at: [i32; 4], look: Value) {
        let mut props = json!({"x":at[0],"y":at[1],"width":at[2],"height":at[3]});
        let (Value::Object(all), Value::Object(look)) = (&mut props, look) else {
            unreachable!("both are objects");
        };
        all.extend(look);
        self.0
            .push(json!({"op":"create_node","id":id,"kind":kind,"parentId":parent,"props":props}));
    }

    fn text(&mut self, id: &str, parent: &str, at: [i32; 4], size: i32, text: &str) {
        let look = json!({"text":text,"fontId":"font_bundled","fontSize":size,"lineHeight":size * 7 / 5,"fill":INK});
        self.node(id, "text", parent, at, look);
    }

    /// A card or a `photo` on the ground. A photo may let its two shadows through, and so does the card.
    fn thing(&mut self, id: &str, parent: &str, at: [i32; 4], photo: bool) {
        let sky = json!({"type":"linear","angle":40,"stops":[[0,"#fbe6c8f2"],[1,"#4f79c4f2"]]});
        let look = json!({"radius":14,"fill":sky,"shadow":[
            {"y":2,"blur":5,"color":"#0b1a2e14"}, {"y":12,"blur":31,"color":"#0b1a2e1f"}]});
        if !photo {
            self.node(id, "rectangle", parent, at, look);
            return;
        }
        let look = json!({"assetId":PHOTO,"fit":"cover","radius":14,"shadow":look["shadow"]});
        self.node(id, "image", parent, at, look);
    }

    /// A glass: a `wide` one is a pane with continuous corners, the others are controls.
    fn glass(&mut self, id: &str, parent: &str, at: [i32; 4], wide: bool) {
        let radius = if wide { 22 } else { (at[3] / 2).min(22) };
        let shadow = |inset: bool, x: i32, y: i32, blur: i32, color: &str| json!({"x":x,"y":y,"blur":blur,"color":color,"inset":inset});
        let (near, far) = if wide { (3, (10, 40)) } else { (2, (8, 22)) };
        let effect = |radius: f64, depth: i32, dispersion: f64| {
            json!([{"type":"glass","radius":radius,"depth":depth,"refraction":1,"dispersion":dispersion,
                "lightAngle":-45,"lightIntensity":1,"splay":0.3}])
        };
        let (mode, tint, over, effects) = match wide {
            true => (
                "luminosity",
                "#f4f6faa0",
                "#ffffff40",
                effect(13.0, 32, 0.12),
            ),
            false => ("overlay", "#ffffff80", "#ffffff33", effect(2.5, 24, 0.2)),
        };
        let look = json!({
            "fill":["#ffffff00", {"type":"solid","color":tint,"blendMode":mode}, {"type":"solid","color":over}],
            "radius":radius,"cornerSmoothing":if wide { 0.6 } else { 0.0 },"effects":effects,"clip":false,
            "shadow":[
                shadow(false, 0, 1, near, "#0b1a2e2e"), shadow(false, 0, far.0, far.1, "#0b1a2e29"),
                shadow(true, 1, 1, 1, "#ffffffb8"), shadow(true, -1, -1, 1, "#ffffff70"),
                shadow(true, 0, -2, 5, "#ffffff4d"),
            ],
            "layout":{"mode":"free"}});
        self.node(id, "frame", parent, at, look);
    }

    /// Rows of a list with a badge and two texts each.
    fn rows(&mut self, parent: &str, [x, y, width]: [i32; 3], count: usize) {
        for i in 0..count {
            let id = format!("{parent}-row{i}");
            let look = json!({"radius":10,"cornerSmoothing":if i < 3 { 0.6 } else { 0.0 },"clip":true,
                "fill":if i % 4 == 1 { "#ffffff59" } else { "#ffffff00" },"layout":{"mode":"free"}});
            self.node(
                &id,
                "frame",
                parent,
                [x, y + 40 * i as i32, width, 34],
                look,
            );
            let tint = ["#3d6bd9", "#e8734a", "#2f9e77", "#8f5fd0"][i % 4];
            self.node(
                &format!("{id}-dot"),
                "rectangle",
                &id,
                [8, 8, 18, 18],
                json!({"fill":tint,"radius":6}),
            );
            self.text(
                &format!("{id}-name"),
                &id,
                [34, 8, width / 2, 18],
                13,
                WORDS[i % 6],
            );
            self.text(
                &format!("{id}-note"),
                &id,
                [width * 3 / 4, 9, width / 4, 16],
                11,
                WORDS[(i + 2) % 6],
            );
        }
    }

    /// Cards with a picture and texts, in rows of three.
    fn cards(&mut self, parent: &str, [x, y]: [i32; 2], count: usize) {
        for i in 0..count {
            let id = format!("{parent}-card{i}");
            let place = [x + 148 * (i as i32 % 3), y + 150 * (i as i32 / 3), 136, 138];
            let mut look =
                json!({"fill":"#ffffff8c","radius":14,"clip":true,"layout":{"mode":"free"}});
            if i % 4 == 0 || count == 4 {
                look["shadow"] = json!([{"y":1,"blur":2,"color":"#0b1a2e2e"}]);
            } else {
                look["stroke"] = json!({"color":"#ffffff99","width":1,"align":"inside"});
            }
            if i == 5 {
                look["opacity"] = json!(0.6);
            }
            self.node(&id, "frame", parent, place, look);
            let sky = json!({"type":"linear","angle":35 * (i % 10),"stops":[[0,"#ffd9a8"],[1,"#5a86d8"]]});
            self.node(
                &format!("{id}-sky"),
                "rectangle",
                &id,
                [8, 8, 120, 62],
                json!({"fill":sky,"radius":8,"shadow":[{"y":1,"blur":2,"color":"#0b1a2e2e"}]}),
            );
            for (k, size) in [13, 11, 10, 10, 9].into_iter().enumerate() {
                let at = [10, 74 + 12 * k as i32, 116, size + 5];
                self.text(&format!("{id}-{k}"), &id, at, size, WORDS[(i + k) % 6]);
            }
        }
    }
}

/// One window; `index` says how much is in it.
fn window(page: &mut Page, index: usize) {
    let root = &format!("screen-{index}");
    let ground = ["#7fa6d6", "#d9b38c", "#6fae9d"][index % 3];
    let look = json!({"name":format!("Window {}", index + 1),"fill":ground,"radius":28,"clip":true,
        "layout":{"mode":"free"}});
    page.node(root, "frame", "home", [0, 0, SIZE.0, SIZE.1], look);
    for i in 0..7 {
        let at = [i * 230 - 120, (i * 397) % 700 - 120, 420, 340];
        let from = ["#ffb27d", "#6b7fe0", "#ffe39a", "#3f9d93"][i as usize % 4];
        let glow = json!({"type":"radial","stops":[[0,from],[1,format!("{from}00")]]});
        page.node(
            &format!("{root}-glow{i}"),
            "rectangle",
            root,
            at,
            json!({"fill":glow,"radius":170}),
        );
    }
    page.text(
        &format!("{root}-title"),
        root,
        [60, 96, 700, 60],
        40,
        "The pool is open",
    );
    let name = |what: &str| format!("{root}-{what}");
    let pane = &name("pane");
    // Three windows only have a pane and some buttons.
    if matches!(index, 10 | 13 | 14) {
        page.glass(pane, root, [420, 300, 600, 260], true);
        page.rows(pane, [20, 20, 560], 5);
        for i in 0..3 {
            page.glass(
                &name(&format!("button{i}")),
                root,
                [640 + 60 * i, 780, 44, 44],
                false,
            );
        }
        return;
    }
    for i in 0..3 {
        page.thing(
            &name(&format!("photo{i}")),
            root,
            [60 + 500 * i, 140, 320, 660],
            true,
        );
    }
    let side = &name("side");
    page.glass(side, root, [36, 160, 220, 480], true);
    page.rows(side, [10, 14, 200], 11);
    let bar = &name("bar");
    page.glass(bar, root, [30, 24, 360, 44], false);
    for (i, word) in WORDS.into_iter().enumerate().take(4) {
        page.text(
            &format!("{bar}{i}"),
            bar,
            [16 + 84 * i as i32, 13, 80, 18],
            13,
            word,
        );
    }
    // A label of glass on each of these.
    for i in 0..4 {
        let (id, width) = (name(&format!("button{i}")), [82, 64][i as usize % 2]);
        let x = 462 + 108 * i;
        page.thing(&format!("{id}-on"), root, [x - 6, 762, 94, 94], false);
        page.glass(&id, root, [x, 802, width, 48], false);
        page.text(
            &format!("{id}-name"),
            &id,
            [10, 16, width - 20, 18],
            12,
            WORDS[i as usize],
        );
    }
    if index.is_multiple_of(2) {
        let info = &name("info");
        page.glass(info, root, [1180, 270, 220, 200], true);
        page.rows(info, [10, 14, 200], 4);
    } else {
        page.glass(&name("state"), root, [1210, 24, 200, 44], false);
    }
    let list = &name("list");
    page.glass(list, root, [278, 150, 390, 600], true);
    page.rows(list, [20, 40, 350], 13);
    page.glass(pane, root, [678, 150, 484, 600], true);
    // Four next to each other have a photo in the pane, with glasses on it.
    let photo = (4..8).contains(&index);
    page.cards(pane, [26, 40], if photo { 4 } else { 9 });
    if photo {
        let frame = &name("frame");
        let look = json!({"radius":14,"clip":true,"layout":{"mode":"free"}});
        page.node(frame, "frame", pane, [26, 350, 432, 220], look);
        page.node(
            &name("view"),
            "image",
            frame,
            [0, 0, 432, 220],
            json!({"assetId":PHOTO,"fit":"cover"}),
        );
        page.glass(&name("find"), frame, [22, 18, 220, 36], false);
        page.glass(&name("add"), frame, [324, 16, 40, 40], false);
        page.glass(&name("more"), frame, [376, 16, 40, 40], false);
        page.glass(&name("help"), root, [1230, 700, 120, 48], false);
    }
}

/// What makes the frames of the page `home`.
pub fn operations() -> Vec<Value> {
    let mut page = Page(Vec::new());
    (0..WINDOWS).for_each(|index| window(&mut page, index));
    page.0
}
