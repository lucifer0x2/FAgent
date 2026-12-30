//! A committed design with every authored prop: tokens with aliases and themes, styles,
//! gradients, strokes, responsive rules, states, motion, links, notes, components with
//! overrides and slots, hidden nodes and names that need quoting.
use fagent_storage::{
    BatchRequest, FontRegistration, ImportAssetItem, ImportAssetsRequest, Snapshot, Storage, Store,
};
use serde_json::{json, Value};

const PNG: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aX1sAAAAASUVORK5CYII=";

pub struct Project {
    _dir: tempfile::TempDir,
    storage: Storage,
    id: String,
    pub image: String,
}

impl Project {
    /// A project with the Lato faces `lato` (400) and `lato-b` (700) and one image.
    pub fn empty() -> Self {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let dir = tempfile::tempdir().unwrap();
        let storage: Storage = Store::open(dir.path()).unwrap().into();
        let project = storage
            .create_project("ocd-context", "OCD context")
            .unwrap();
        let fonts = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/fonts");
        let face = |file: &str, id: &str, weight| ImportAssetItem {
            media_type: "font/ttf".into(),
            bytes: std::fs::read(fonts.join(file)).unwrap(),
            font: Some(FontRegistration {
                id: id.into(),
                family: "Lato".into(),
                weight,
                style: "normal".into(),
                license: None,
            }),
        };
        let image = ImportAssetItem {
            media_type: "image/png".into(),
            bytes: STANDARD.decode(PNG).unwrap(),
            font: None,
        };
        let imported = project
            .import_assets(ImportAssetsRequest {
                project_id: project.id().into(),
                expected_revision: 0,
                idempotency_key: "assets".into(),
                items: vec![
                    face("Lato-Regular.ttf", "lato", 400),
                    face("Lato-Bold.ttf", "lato-b", 700),
                    image,
                ],
            })
            .unwrap();
        let id = project.id().to_owned();
        Self {
            image: imported.assets[2].id.clone(),
            storage,
            id,
            _dir: dir,
        }
    }

    pub fn apply(&self, operations: Value) {
        if let Err(e) = self.try_apply(operations) {
            panic!("{e:?}");
        }
    }

    pub fn try_apply(&self, operations: Value) -> fagent_storage::Result<()> {
        let revision = self.storage.project_meta(&self.id)?.revision;
        let request = json!({"projectId":self.id,"expectedRevision":revision,
            "idempotencyKey":format!("batch-{revision}"),"operations":operations});
        let request: BatchRequest = serde_json::from_value(request).unwrap();
        let project = self.storage.open_project(&self.id).unwrap();
        project.apply_batch(request).map(drop)
    }

    pub fn snapshot(&self) -> Snapshot {
        self.storage.snapshot(&self.id).unwrap()
    }
}

pub fn node(id: &str, kind: &str, parent: &str, props: Value) -> Value {
    json!({"op":"create_node","id":id,"kind":kind,"parentId":parent,"props":props})
}

fn page(id: &str, name: &str) -> Value {
    json!({"op":"create_node","id":id,"kind":"page","parentId":null,"props":{"name":name}})
}

fn token(id: &str, kind: &str, value: Value) -> Value {
    json!({"op":"upsert_token","token":{"id":id,"name":format!("Token {id}"),"type":kind,"value":value}})
}

fn style(id: &str, kind: &str, value: Value) -> Value {
    json!({"op":"upsert_style","style":{"id":id,"name":id,"kind":kind,"value":value}})
}

fn resources() -> Vec<Value> {
    vec![
        token(
            "z-base",
            "color",
            json!({"default":"#0055ff","themes":{"night":"#88aaff"}}),
        ),
        token("night-ink", "color", json!("#eef2ff")),
        token(
            "ink",
            "color",
            json!({"default":"#111827","themes":{"night":{"aliasId":"night-ink"}}}),
        ),
        // Its target sorts after it, and the alias itself has no theme.
        token("brand", "color", json!({"aliasId":"z-base"})),
        token("space", "dimension", json!(16)),
        token("tight", "dimension", json!({"aliasId":"space"})),
        token("half", "number", json!(0.5)),
        token("bold", "number", json!(700)),
        token("unused", "color", json!("#abcdef")),
        style(
            "heading",
            "text",
            json!({"fontFamily":"Lato","fontWeight":{"tokenId":"bold"},"fontSize":24,"lineHeight":32,"fill":{"tokenId":"ink"}}),
        ),
        style(
            "body",
            "text",
            json!({"fontId":"lato","fontSize":14,"lineHeight":20,"fill":{"tokenId":"ink"}}),
        ),
        style("accent", "fill", json!({"tokenId":"brand"})),
        style(
            "sunset",
            "fill",
            json!({"type":"linear","angle":45,"stops":[[0,"#ff8800"],[0.5,{"tokenId":"brand"}],[1,"#220044"]]}),
        ),
        style("spare", "fill", json!("#123456")),
    ]
}

/// Masters: `button` holds an instance of `zicon`, which sorts after it, and `card` has a slot.
fn library() -> Vec<Value> {
    vec![
        page("library", "Library"),
        node(
            "zicon",
            "frame",
            "library",
            json!({"component":{"name":"Icon"},"width":16,"height":16,"fill":"#ffffff00"}),
        ),
        node(
            "zicon-dot",
            "rectangle",
            "zicon",
            json!({"width":8,"height":8,"radius":4,"fill":{"tokenId":"brand"}}),
        ),
        node(
            "button",
            "frame",
            "library",
            json!({"component":{"name":"Button \"primary\""},"name":"Button","width":"hug","height":44,"radius":[8,8,8,2],"cornerSmoothing":0.6,"fill":{"styleId":"accent"},
            "layout":{"mode":"row","padding":[0,16],"gap":8,"align":"center","justify":"center"},
            "states":{"hover":{"fill":{"tokenId":"ink"},"opacity":0.9},"disabled":{"opacity":{"tokenId":"half"}}}}),
        ),
        node(
            "button-icon",
            "instance",
            "button",
            json!({"componentId":"zicon"}),
        ),
        node(
            "button-label",
            "text",
            "button",
            json!({"text":"Continue","styleId":"body","fill":"#ffffff","width":"hug","height":"hug"}),
        ),
        node(
            "card",
            "frame",
            "library",
            json!({"component":{"name":"Card"},"theme":"night","width":320,"height":"hug","fill":{"tokenId":"ink"},"layout":{"mode":"column","padding":{"tokenId":"space"},"gap":8}}),
        ),
        node(
            "card-title",
            "text",
            "card",
            json!({"text":"Title","styleId":"heading","width":"fill","height":"hug"}),
        ),
        node(
            "card-body",
            "frame",
            "card",
            json!({"slot":true,"width":"fill","height":"hug","layout":{"mode":"column","gap":4}}),
        ),
    ]
}

fn screen(image: &str) -> Vec<Value> {
    let keyframes = json!([{"offset":0,"opacity":0,"translateY":8},{"offset":1,"opacity":1,"easing":"ease-out"}]);
    vec![
        page("home", "Home — \"début\"\nline 2 // not a comment"),
        node(
            "main",
            "frame",
            "home",
            json!({"name":"Main","flowStart":"App","width":390,"height":844,"minHeight":600,"clip":true,"fill":{"styleId":"sunset"},
            "layout":{"mode":"column","padding":[24,{"tokenId":"space"}],"gap":12,"align":"stretch","breakpoints":[{"maxWidth":360,"layout":{"mode":"column","padding":8,"gap":4}}]}}),
        ),
        node(
            "header",
            "group",
            "main",
            json!({"width":"fill","height":"hug","maxWidth":600,"layout":{"mode":"row","wrap":true,"gap":8,"align":"center","justify":"space-between"}}),
        ),
        node(
            "logo",
            "image",
            "header",
            json!({"name":"Logo","assetId":image,"fit":"cover","crop":{"x":0,"y":0,"width":0.5,"height":1},"adjust":{"exposure":-0.25,"shadows":{"tokenId":"half"}},"width":40.5,"height":40,"exportSettings":[{"format":"png","scale":2},{"format":"svg"}]}),
        ),
        node(
            "title",
            "text",
            "header",
            json!({"text":"Crème \"brûlée\"\nsecond line \\ // end","name":"Title","styleId":"heading","letterSpacing":-0.5,"textAlign":"center","textTransform":"uppercase","textDecoration":"underline","width":200,"height":"hug"}),
        ),
        node(
            "glyph",
            "text",
            "header",
            json!({"text":"\u{E5C8}\u{200B}🦄","fontFamily":"Lato","fontWeight":700,"fontStyle":"normal","fontSize":{"tokenId":"space"},"lineHeight":20,"textWrap":"nowrap"}),
        ),
        node(
            "figures",
            "text",
            "header",
            json!({"text":"1,204","fontId":"font_bundled","fontSize":14,"lineHeight":20,"fontFeatures":{"tnum":1,"liga":0},"fontVariations":{"wdth":87.5},
            "textDecoration":{"line":"underline","style":"wavy","color":{"tokenId":"ink"},"skipInk":true}}),
        ),
        // The style names one face and the node's own weight picks another.
        node(
            "strong",
            "text",
            "header",
            json!({"text":"24","styleId":"body","fontWeight":700,"maxLines":1,"textOverflow":"ellipsis","width":80,"height":20,"minWidth":10}),
        ),
        node(
            "motto",
            "text",
            "header",
            json!({"text":"Round","styleId":"body","width":80,"height":40,"textAlign":"center","textPath":{"path":"M0 40Q40 0 80 40","start":0.1}}),
        ),
        node(
            "panel",
            "frame",
            "main",
            json!({"name":"Panel","theme":"night","width":"fill","height":200,"maxHeight":400,"fill":{"tokenId":"ink"},"opacity":{"tokenId":"half"},"blendMode":"multiply",
            "mask":{"type":"linear","angle":90,"stops":[[0.5,{"tokenId":"ink"}],[1,"#0000"]]},
            "stroke":{"color":["#111","#222","#333",{"tokenId":"brand"}],"width":[1,2,1,2]},
            "effects":[{"type":"backdrop-blur","radius":{"tokenId":"tight"}},{"type":"blur","radius":0.5}],
            "shadow":[{"y":8,"blur":24,"color":"#00000033"},{"inset":true,"spread":1,"color":{"tokenId":"brand"}}]}),
        ),
        node(
            "bar",
            "rectangle",
            "panel",
            json!({"x":12,"y":-4.25,"width":"50%","height":2,"isMask":"luminance","rotate":-12.5,"flip":"xy","fill":[{"tokenId":"brand"},{"type":"solid","color":{"tokenId":"ink"},"opacity":0.5,"blendMode":"overlay"}],"radius":{"tokenId":"tight"},"stroke":{"color":{"tokenId":"brand"},"width":2,"align":"outside"},"states":{"focus":{"stroke":{"color":"#fff","width":2},"shadow":[{"blur":4,"color":{"tokenId":"brand"}}]}}}),
        ),
        node(
            "ring",
            "rectangle",
            "panel",
            json!({"x":40,"y":0,"width":24,"height":24,"stroke":[{"color":"#000","width":2,"dash":[4,2]},{"color":{"styleId":"accent"}}],"fill":{"type":"radial","center":[0.5,0.25],"stops":[[0,"#fff"],[1,{"tokenId":"ink"}]]},
            "animations":[{"name":"lift","on":"hover","triggerNodeId":"panel","duration":300,"delay":50,"keyframes":[{"scale":1.1}]},{"name":"pulse","duration":300,"iterations":2,"keyframes":keyframes}]}),
        ),
        // Two paints of its own, and a stroke whose width the state keeps.
        node(
            "lens",
            "vector",
            "panel",
            json!({"name":"Search","x":70,"y":4,"width":24,"path":[{"d":"m21 21-4-4","fill":"none"},{"d":"M3 11a8 8 0 1 0 16 0 8 8 0 1 0-16 0","fill":{"tokenId":"brand"},"stroke":{"width":1},"opacity":{"tokenId":"half"}}],
            "stroke":{"color":{"tokenId":"ink"},"width":2,"cap":"butt"},"states":{"hover":{"stroke":{"color":{"styleId":"accent"}}}}}),
        ),
        node(
            "home-icon",
            "vector",
            "panel",
            json!({"path":"M10 20v-6h4v6h5v-8h3L12 3 2 12h3v8z","viewBox":[0,0,24,24],"fillRule":"evenodd","fill":{"tokenId":"brand"},"height":20}),
        ),
        // Hidden, with an opacity of its own.
        node(
            "ghost",
            "group",
            "panel",
            json!({"visible":false,"opacity":0.75,"width":10,"height":10,"repeat":{"type":"linear","count":3,"offset":[{"tokenId":"space"},-2.5]}}),
        ),
        node(
            "ghost-text",
            "text",
            "ghost",
            json!({"text":"hidden","styleId":"body","width":10,"height":10}),
        ),
        node(
            "caption",
            "text",
            "panel",
            json!({"text":"Caption","styleId":"body","visible":false,"responsive":[{"maxWidth":300,"props":{"visible":true,"width":{"tokenId":"space"}}}],"width":100,"height":"hug"}),
        ),
        // No authored size: the compiler would write one in this layout.
        node(
            "plain",
            "frame",
            "main",
            json!({"height":"hug","width":300,"layout":{"mode":"column"}}),
        ),
        node(
            "unsized",
            "text",
            "plain",
            json!({"text":"No size","styleId":"body"}),
        ),
        node(
            "go",
            "instance",
            "main",
            json!({"componentId":"button","name":"Go","width":"fill","stroke":{"color":"#000"},"overrides":{"button-label":{"text":"Go \"now\"","fill":{"tokenId":"ink"}},"button-icon/zicon-dot":{"fill":"#ff0000"},"button-icon":{"width":20}}}),
        ),
        node(
            "tile",
            "instance",
            "main",
            json!({"componentId":"card","theme":"default","x":1,"y":2}),
        ),
        node(
            "tile-text",
            "text",
            "tile",
            json!({"slotId":"card-body","text":"In the slot","styleId":"body"}),
        ),
        node(
            "dark-tile",
            "instance",
            "main",
            json!({"componentId":"card","overrides":{"card-title":{"text":"Dark"}}}),
        ),
        node(
            "dark-text",
            "text",
            "dark-tile",
            json!({"slotId":"card-body","text":"Night by its master","styleId":"body","width":"fill","height":"hug"}),
        ),
        node(
            "link",
            "rectangle",
            "main",
            json!({"name":"props={} \"x\" // y","height":44,"links":[{"to":"main"},{"on":"hover","action":"overlay","to":"main"}],"fill":"#0000"}),
        ),
        json!({"op":"create_note","id":"n1","nodeId":"home","text":"About the page"}),
        json!({"op":"create_note","id":"n2","nodeId":"title","text":"Intentional overflow: \"yes\"\nkeep","author":"designer"}),
        json!({"op":"reply_note","id":"n2","text":"ok"}),
        json!({"op":"create_note","id":"n3","nodeId":"go/button-label","text":"Label of the button"}),
        json!({"op":"create_note","id":"n4","nodeId":"link","text":"Done"}),
        json!({"op":"update_note","id":"n4","resolved":true}),
    ]
}

/// The project and its frame `main`.
pub fn design() -> Project {
    let project = Project::empty();
    let mut operations = resources();
    operations.extend(library());
    operations.extend(screen(&project.image));
    project.apply(json!(operations));
    project
}
