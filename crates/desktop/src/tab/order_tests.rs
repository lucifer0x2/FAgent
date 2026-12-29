//! Revisions, pages, fonts and images in any order: once all of it has come, the board is as if
//! there had only been the last revision, and until then no change goes by unseen.
use super::fixture::{self, node, step, FONT, FONT_BYTES, IMAGES};
use super::*;
use crate::board::ResourceKind;
use fagent_paint_vello::vello_common::paint::{ImageSource, TextureRegion};
use serde_json::{json, Value};
use std::{collections::HashMap, sync::LazyLock};

/// The same numbers in every run.
struct Dice(u64);

impl Dice {
    /// Below `sides`.
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005) + 1;
        (self.0 >> 33) as usize % sides
    }
}

/// Two pages with three frames each: one of two fills, a text or none, an image or none.
fn design(mut dice: Dice) -> Value {
    let mut nodes = Vec::new();
    for page in ["home", "other"] {
        nodes.push(node(page, None, "page", json!({})));
        for index in 0..3 {
            let frame = format!("{page}-{index}");
            let fill = ["#ffffff", "#000000"][dice.roll(2)];
            let look = json!({"width":100,"height":80,"fill":fill});
            nodes.push(node(&frame, Some(page), "frame", look));
            if dice.roll(2) == 0 {
                let look = json!({"text":"Hi","x":0,"y":0,"width":80,"height":20,"fontId":FONT,
                    "fontSize":14,"lineHeight":20});
                nodes.push(node(&format!("{frame}-text"), Some(&frame), "text", look));
            }
            if let Some(asset) = IMAGES.get(dice.roll(3)) {
                let look = json!({"assetId":asset,"width":30,"height":20});
                nodes.push(node(&format!("{frame}-image"), Some(&frame), "image", look));
            }
        }
    }
    json!(nodes)
}

/// A tab and what is on its way to it.
struct Life {
    tab: Tab,
    asked: Vec<Resource>,
    /// The last texture of each image, and how many there were.
    textures: HashMap<String, ImageId>,
    uploads: u64,
}

impl Life {
    fn new() -> Self {
        Self {
            tab: Tab::new("p".into(), "P".into()),
            asked: Vec::new(),
            textures: HashMap::new(),
            uploads: 0,
        }
    }

    fn receive(&mut self, revision: u64, (nodes, font): &(Value, usize)) {
        let json = fixture::snapshot("p", "P", revision, nodes.clone());
        let mut snapshot: Value = serde_json::from_str(&json).unwrap();
        snapshot["fonts"][0]["contentHash"] = json!(FILES[*font].1);
        let document = Document::parse(&snapshot.to_string()).unwrap();
        self.tab.receive(Arc::new(document));
    }

    fn answer(&mut self, resource: Resource, there: bool) {
        if resource.kind == ResourceKind::Font {
            // The bytes that the manifest of then meant.
            let file = FILES.iter().find(|(_, hash)| *hash == resource.hash);
            let bytes = file.map(|(bytes, _)| &bytes[..]);
            return self.tab.font(resource, bytes.filter(|_| there));
        }
        if !there {
            return self.tab.image(resource, None);
        }
        self.uploads += 1;
        let id = ImageId(self.uploads);
        self.textures.insert(resource.id.clone(), id);
        let image = Image {
            source: ImageSource::external_texture(id, TextureRegion::Full, true),
            width: 1,
            height: 1,
        };
        self.tab.image(resource, Some(image));
    }

    /// The frames on the board, and which of their images are there.
    fn seen(&self) -> Vec<(String, String, Vec<bool>)> {
        let frames = self.tab.model.placed().map(|frame| {
            let images = frame.summary.assets.iter();
            let images = images.map(|image| self.tab.model.has_image(&image.id));
            let digest = frame.digest.clone();
            (frame.id().to_owned(), digest, images.collect())
        });
        frames.collect()
    }

    /// Everything comes, what failed before too.
    fn settle(&mut self) {
        self.tab.retry();
        loop {
            while self.tab.has_work() {
                step(&mut self.tab);
            }
            self.asked.extend(self.tab.take_requests());
            let Some(resource) = self.asked.pop() else {
                return;
            };
            self.answer(resource, true);
        }
    }
}

/// Two files with the same face, and their hashes.
static FILES: LazyLock<[(Vec<u8>, String); 2]> = LazyLock::new(|| {
    let files = [FONT_BYTES.to_vec(), [FONT_BYTES, &[0; 4]].concat()];
    files.map(|file| {
        let hash = fixture::hash(&file);
        (file, hash)
    })
});

#[test]
fn whatever_the_order_the_board_ends_as_the_last_revision() {
    for seed in 0..8 {
        let mut dice = Dice(seed);
        // Few designs, so that one often comes back.
        let any = |dice: &mut Dice| {
            let nodes = design(Dice(dice.roll(3) as u64));
            (nodes, dice.roll(2))
        };
        let mut life = Life::new();
        let (mut revision, mut latest) = (1, any(&mut dice));
        life.receive(revision, &latest);
        for turn in 0..60 {
            let before = (life.tab.content, life.seen());
            match dice.roll(12) {
                0..=3 => step(&mut life.tab),
                4..=7 if !life.asked.is_empty() => {
                    let next = dice.roll(life.asked.len());
                    let resource = life.asked.swap_remove(next);
                    life.answer(resource, dice.roll(4) > 0);
                }
                8 => {
                    (revision, latest) = (revision + 1, any(&mut dice));
                    life.receive(revision, &latest);
                }
                9 => life.tab.show_page(["home", "other"][dice.roll(2)]),
                10 => life.tab.retry(),
                11 if dice.roll(3) == 0 => life.tab.forget_images(),
                _ => {}
            }
            for resource in life.tab.take_requests() {
                // A closed tab of the project may have asked for the same.
                let times = 1 + usize::from(dice.roll(3) == 0);
                life.asked.extend(std::iter::repeat_n(resource, times));
            }
            for texture in life.tab.take_released() {
                let of = |(_, id): &(&String, &ImageId)| **id == texture;
                let image = life.textures.iter().find(of).map(|(image, _)| image);
                let is_drawn = image.is_some_and(|image| life.tab.model.has_image(image));
                assert!(!is_drawn, "{seed}, {turn}: {image:?} is on the board");
            }
            let after = (life.tab.content, life.seen());
            let is_told = after.0 > before.0 || after.1 == before.1;
            assert!(is_told, "{seed}, {turn}: {before:?} {after:?}");
        }
        life.settle();
        let page = life.tab.page().unwrap().id.clone();
        let mut fresh = Life::new();
        fresh.receive(revision, &latest);
        fresh.settle();
        fresh.tab.show_page(&page);
        fresh.settle();
        assert_eq!(life.seen(), fresh.seen(), "{seed}");
        assert!(life
            .seen()
            .iter()
            .all(|(_, _, images)| !images.contains(&false)));
        assert_eq!((life.tab.remaining(), life.seen().len()), (0, 3));
        assert_eq!(life.tab.model.resolved_frames(), 0, "{seed}");
    }
}
