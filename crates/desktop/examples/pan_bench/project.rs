//! A large synthetic project: one page of landing pages and phone screens with the mix a real
//! one has (clipping cards, soft shadows, strokes, gradients, a lot of small text).
use fagent_storage::{BatchRequest, Storage};
use serde_json::{json, Value};

const COPY: [&str; 4] = [
    "Plan, review and ship design changes with live previews, shared tokens and precise layout.",
    "Every frame keeps its own revision, so people and agents can edit the same board safely.",
    "Components, themes and variable fonts resolve before any pixel is drawn on the board.",
    "Large boards stay responsive: unchanged frames are reused and only edited ones recompute.",
];
const PAPER: [&str; 5] = ["#ffffff", "#f6f7fb", "#fdf6ec", "#eef6f1", "#17324d"];
const TINT: [&str; 4] = ["#dbe8ff", "#ffe3d1", "#d8f3e3", "#eadcf8"];

struct Screen {
    id: String,
    next: usize,
    operations: Vec<Value>,
}

impl Screen {
    fn node(&mut self, parent: &str, kind: &str, at: [u32; 4], props: Value) -> String {
        let id = format!("{}-{}", self.id, self.next);
        self.next += 1;
        let [x, y, width, height] = at;
        let mut all = json!({"x":x,"y":y,"width":width,"height":height});
        if let (Value::Object(all), Value::Object(props)) = (&mut all, props) {
            all.extend(props);
        }
        self.operations
            .push(json!({"op":"create_node","id":id,"kind":kind,"parentId":parent,"props":all}));
        id
    }

    fn text(&mut self, parent: &str, at: [u32; 4], size: u32, ink: &str, text: &str) {
        let props = json!({"text":text,"fontId":"font_bundled","fontSize":size,
            "lineHeight":size * 7 / 5,"fill":ink});
        self.node(parent, "text", at, props);
    }

    fn card(&mut self, parent: &str, at: [u32; 4], index: usize) -> String {
        let [_, _, width, _] = at;
        let mut props = json!({"fill":"#ffffff","radius":16,"clip":true,"layout":{"mode":"free"}});
        if index.is_multiple_of(2) {
            props["shadow"] = json!([{"x":0,"y":6,"blur":20,"color":"#1d243322"}]);
        } else {
            props["stroke"] = json!({"color":"#d0d5dd","width":1,"align":"inside"});
        }
        let card = self.node(parent, "frame", at, props);
        let tint = TINT[index % TINT.len()];
        let fill = json!({"type":"linear","angle":90,"stops":[[0,tint],[1,"#ffffff"]]});
        self.node(&card, "rectangle", [0, 0, width, 120], json!({"fill":fill}));
        let inner = width - 32;
        let title = format!("Card title {}", index + 1);
        self.text(&card, [16, 136, inner, 28], 18, "#1d2433", &title);
        let copy = COPY[index % COPY.len()];
        self.text(&card, [16, 168, inner, 80], 13, "#5b6170", copy);
        let button = self.node(
            &card,
            "frame",
            [16, 256, 110, 34],
            json!({"fill":"#2456d6","radius":17,"layout":{"mode":"free"}}),
        );
        self.text(&button, [20, 9, 80, 18], 12, "#ffffff", "Read more");
        card
    }
}

fn screen(index: usize, bars: Option<&str>) -> Vec<Value> {
    let phone = index % 3 == 2;
    let (width, sections, columns) = if phone { (390, 3, 1) } else { (1440, 3, 4) };
    let section_height = if phone { 1100 } else { 700 };
    let height = 560 + sections * section_height;
    let paper = PAPER[index % PAPER.len()];
    let ink = if paper == "#17324d" {
        "#ffffff"
    } else {
        "#17324d"
    };
    let mut screen = Screen {
        id: format!("screen-{index}"),
        next: 0,
        operations: Vec::new(),
    };
    let root = screen.id.clone();
    screen.operations.push(
        json!({"op":"create_node","id":root,"kind":"frame","parentId":"home",
        "props":{"name":format!("Screen {}", index + 1),"width":width,"height":height,
            "fill":paper,"clip":true,"layout":{"mode":"free"}}}),
    );
    let bar = json!({"fill":"#ffffff1a","layout":{"mode":"free"}});
    let bar = screen.node(&root, "frame", [0, 0, width, 64], bar);
    for link in 0..if phone { 3 } else { 7 } {
        let at = [24 + link * 110, 22, 96, 20];
        screen.text(
            &bar,
            at,
            14,
            ink,
            ["Product", "Pricing", "Guides"][link as usize % 3],
        );
    }
    let title = if phone { 34 } else { 64 };
    let heading = format!("Screen {} plans the work", index + 1);
    screen.text(
        &root,
        [24, 130, width - 48, title * 3],
        title,
        ink,
        &heading,
    );
    screen.text(
        &root,
        [24, 350, (width - 48).min(680), 90],
        18,
        ink,
        COPY[index % COPY.len()],
    );
    let mut first = None;
    for section in 0..sections {
        let top = 540 + section * section_height;
        let name = format!("Section {}", section + 1);
        screen.text(&root, [24, top, width - 48, 40], 28, ink, &name);
        let gap = 24;
        let card = (width - 48 - (columns - 1) * gap) / columns;
        for slot in 0..if phone { 3 } else { 8 } {
            let (column, row) = (slot % columns, slot / columns);
            let at = [24 + column * (card + gap), top + 56 + row * 324, card, 306];
            let card = screen.card(&root, at, (index + slot as usize) % 7);
            first.get_or_insert(card);
        }
    }
    let multiply = |fill: &str| json!({"fill":fill,"blendMode":"multiply"});
    let blur = json!([{"type":"backdrop-blur","radius":20}]);
    let look = match bars {
        None => return screen.operations,
        // On the gradient of the first card.
        Some("badge") => {
            screen.node(
                &first.expect("every screen has cards"),
                "rectangle",
                [24, 60, 90, 40],
                multiply("#ffcc00"),
            );
            return screen.operations;
        }
        // The first card fades out.
        Some("fade") => {
            let first = first.expect("every screen has cards");
            let made = |op: &&mut Value| op["id"] == *first;
            let card = screen.operations.iter_mut().find(made).expect("made above");
            card["props"]["mask"] =
                json!({"type":"linear","stops":[[0.4,"#000000"],[1,"#00000000"]]});
            return screen.operations;
        }
        // A picture and a line of text seen through a sibling: an opaque shape, or one that fades.
        Some(kind @ ("shape" | "soft")) => {
            let at = [24, height - 330, width - 48, 200];
            let frame = screen.node(&root, "frame", at, json!({"layout":{"mode":"free"}}));
            let faded = json!({"type":"linear","stops":[[0.4,"#000000"],[1,"#00000000"]]});
            let fill = if kind == "soft" {
                faded
            } else {
                json!("#000000")
            };
            let place = [0, 0, 340, 200];
            let mask = json!({"fill":fill,"radius":100,"isMask":true});
            screen.node(&frame, "rectangle", place, mask);
            let sky = json!({"type":"linear","angle":120,"stops":[[0,"#ffd36b"],[1,"#1d3f8f"]]});
            screen.node(&frame, "rectangle", place, json!({"fill":sky}));
            screen.text(&frame, [40, 80, 260, 40], 28, "#ffffff", "Seen through it");
            return screen.operations;
        }
        Some("plain") => json!({"fill":"#ffffff99"}),
        Some("blur") => json!({"fill":"#ffffff99","effects":blur}),
        Some("blend") => multiply("#ffe08099"),
        Some(other) => panic!("no such bars: {other}"),
    };
    screen.node(&root, "frame", [0, height - 300, width, 90], look);
    screen.operations
}

/// The operations that make `screens` root frames on the page `home`; `bars` as `--bars` says.
pub fn operations(screens: usize, bars: Option<&str>) -> Vec<Value> {
    (0..screens).flat_map(|index| screen(index, bars)).collect()
}

/// A project with these `frames` on its page `home`; returns its ID.
pub fn seed(storage: &Storage, frames: &[Value]) -> String {
    let project = storage.create_project("large", "Large").unwrap();
    let home = json!({"op":"create_node","id":"home","kind":"page","parentId":null,
        "props":{"name":"Home"}});
    let mut operations = vec![home];
    operations.extend_from_slice(frames);
    for (index, operations) in operations.chunks(500).enumerate() {
        let request: BatchRequest = serde_json::from_value(json!({
            "projectId":project.id(),"idempotencyKey":format!("seed-{index}"),
            "operations":operations
        }))
        .unwrap();
        project.apply_batch(request).unwrap();
    }
    project.id().to_owned()
}
