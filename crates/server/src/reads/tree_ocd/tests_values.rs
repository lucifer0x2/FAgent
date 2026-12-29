//! Random numbers and props for the projects of `tests_generate`.
use serde_json::{json, Map, Value};

/// A small deterministic generator (xorshift), so a failure repeats.
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        let mut random = Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..4 {
            random.below(2);
        }
        random
    }
    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) % n.max(1) as u64) as usize
    }
    pub fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }
    pub fn pick<T: Clone>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())].clone()
    }

    pub fn text(&mut self) -> String {
        if self.one_in(12) {
            let words = self.pick(&["long \"text\" // ", "é🦄\n", "\u{E001} \\"]);
            return words.repeat(40 + self.below(160));
        }
        let parts = [
            "Sign in", "24", "\n", "\"", "\\", " // x=1", "#fff", "null", "{", "]", "=",
            "\u{200B}", "é",
        ];
        (0..1 + self.below(4)).map(|_| self.pick(&parts)).collect()
    }

    pub fn color(&mut self) -> Value {
        self.pick(&[
            json!("#fff"),
            json!("#12345678"),
            json!({"tokenId":"ink"}),
            json!({"tokenId":"a-ink"}),
            json!({"tokenId":"9"}),
            json!({"styleId":"f1"}),
        ])
    }

    pub fn size(&mut self) -> Value {
        self.pick(&[
            json!(40),
            json!(24.5),
            json!("fill"),
            json!("hug"),
            json!("50%"),
            json!("33.3%"),
            json!({"tokenId":"gap"}),
        ])
    }

    pub fn layout(&mut self) -> Value {
        let mut layout = json!({"mode": self.pick(&["row", "column", "column", "free"])});
        for (key, values) in [
            (
                "padding",
                [
                    json!(4),
                    json!([0, 12]),
                    json!([{"tokenId":"gap"}, 1, 2, 3]),
                ],
            ),
            ("gap", [json!(8), json!({"tokenId":"a-gap"}), json!(0)]),
            ("align", [json!("start"), json!("center"), json!("stretch")]),
            (
                "justify",
                [json!("space-between"), json!("end"), json!("start")],
            ),
            ("wrap", [json!(true), json!(false), json!(true)]),
        ] {
            if self.one_in(3) {
                layout[key] = self.pick(&values);
            }
        }
        layout
    }

    pub fn patch(&mut self, kind: &str) -> Value {
        let mut patch = json!({});
        if kind == "text" && !self.one_in(3) {
            patch["text"] = json!(self.text());
        }
        for _ in 0..self.below(4) {
            match self.below(8) {
                0 => patch["fill"] = self.color(),
                1 => patch["visible"] = json!(self.one_in(2)),
                2 => patch["width"] = self.size(),
                3 => {
                    patch["layout"] =
                        json!({"gap":self.pick(&[json!(4), json!({"tokenId":"gap"})])})
                }
                4 => patch["opacity"] = self.pick(&[json!(0.5), json!({"tokenId":"half"})]),
                5 => patch["stroke"] = json!({"color":self.color(),"width":2}),
                6 => patch["states"] = json!({"hover":{"fill":self.color()}}),
                _ => patch["name"] = json!(self.text()),
            }
        }
        patch
    }

    pub fn text_props(&mut self) -> Value {
        let mut props = json!({"text": self.text()});
        match self.below(4) {
            0 => props["styleId"] = json!("t1"),
            1 => props["styleId"] = json!("t2"),
            2 => {
                props["fontFamily"] = json!("Lato");
                props["fontSize"] = json!(10);
                props["lineHeight"] = json!({"tokenId":"gap"});
            }
            _ => {
                props["styleId"] = json!("t3");
                props["fontId"] = json!("lato");
                props["fontSize"] = json!({"tokenId":"a-gap"});
                props["lineHeight"] = json!(10);
            }
        }
        for _ in 0..self.below(4) {
            match self.below(9) {
                0 => props["fontWeight"] = self.pick(&[json!(700), json!({"tokenId":"a-bold"})]),
                1 => props["width"] = self.size(),
                2 => props["height"] = self.size(),
                3 => props["visible"] = json!(false),
                4 => props["fill"] = self.color(),
                5 => props["maxLines"] = json!(2),
                6 => props["name"] = json!(self.text()),
                7 => props["responsive"] = json!([{"maxWidth":320,"props":{"visible":true}}]),
                _ => props["opacity"] = json!({"tokenId":"half"}),
            }
        }
        props
    }

    pub fn page_props(&mut self) -> Map<String, Value> {
        let mut props = Map::new();
        for _ in 0..self.below(5) {
            let (key, value) = match self.below(6) {
                0 => ("fill", self.color()),
                1 => ("styleId", json!(self.pick(&["f1", "5x1"]))),
                2 => ("layout", self.layout()),
                3 => (
                    "opacity",
                    self.pick(&[json!(0.5), json!({"tokenId":"a-half"})]),
                ),
                4 => ("radius", json!({"tokenId":"a-gap"})),
                _ => ("minWidth", json!({"tokenId":"gap"})),
            };
            props.insert(key.into(), value);
        }
        props
    }

    /// A vector: path data or a list of entries, with paint on either and in a state.
    pub fn vector_props(&mut self) -> Value {
        const LENS: &str = "m21 21-4-4M3 11a8 8 0 1 0 16 0 8 8 0 1 0-16 0";
        let mut props = json!({ "path": LENS });
        if self.one_in(2) {
            let own = self.pick(&[json!("none"), json!({"width":3})]);
            props["path"] = json!([{"d":"M4 4h16","fill":self.color(),"fillRule":"evenodd"},
                {"d":LENS,"stroke":own,"opacity":{"tokenId":"half"}}]);
            props["stroke"] = json!({ "color": self.color() });
        }
        for _ in 0..self.below(5) {
            match self.below(8) {
                0 => props["name"] = json!(self.text()),
                1 => props["fill"] = self.color(),
                2 => props["styleId"] = json!(self.pick(&["f1", "5x1"])),
                3 => {
                    props["stroke"] = self.pick(&[
                        json!({"color":{"tokenId":"ink"},"width":2}),
                        json!({"color":"#000","width":{"tokenId":"gap"},"cap":"butt","dash":[4,2]}),
                    ])
                }
                4 => {
                    props["states"] = self.pick(&[
                        json!({"hover":{"stroke":{"color":{"tokenId":"a-ink"}}}}),
                        json!({"hover":{"fill":"none","opacity":0.5},"focus":{"stroke":{"color":"#111","dash":[]}}}),
                    ])
                }
                5 => props["viewBox"] = self.pick(&[json!([0, -960, 960, 960]), json!([120, 24])]),
                6 => props["visible"] = json!(false),
                _ => props["width"] = self.size(),
            }
        }
        props
    }

    /// `links` holds the frames a node may link to.
    pub fn box_props(&mut self, kind: &str, links: Option<&[String]>) -> Value {
        let mut props = json!({});
        for key in ["width", "height"] {
            if kind != "instance" || self.one_in(3) {
                props[key] = self.size();
            }
        }
        if matches!(kind, "frame" | "group") && !self.one_in(3) {
            props["layout"] = self.layout();
            if self.one_in(4) {
                let other = self.layout();
                props["layout"]["breakpoints"] = json!([{"maxWidth":350,"layout":other}]);
            }
        }
        for _ in 0..self.below(5) {
            match self.below(14) {
                0 => props["name"] = json!(self.text()),
                1 => props["fill"] = self.color(),
                2 => {
                    props["fill"] = json!({"type":"radial","center":[0.5,0.25],"stops":[[0,self.color()],[1,"#000"]]})
                }
                3 => props["styleId"] = json!(self.pick(&["f1", "5x1"])),
                4 => props["visible"] = json!(false),
                5 => {
                    props["opacity"] =
                        self.pick(&[json!(0.5), json!({"tokenId":"a-half"}), json!(0)])
                }
                6 => {
                    props["theme"] =
                        json!(self.pick(&["default", "night", "day", "type", "resolved"]))
                }
                7 => {
                    props["stroke"] = self.pick(&[
                        json!({"color":{"tokenId":"ink"}}),
                        json!({"color":"#000","width":[1,2],"align":"center"}),
                        json!([{"color":"#000","dash":[4,2]},{"color":{"styleId":"f1"}}]),
                        json!([]),
                    ])
                }
                8 => props["radius"] = self.pick(&[json!(8), json!([8, {"tokenId":"gap"}])]),
                9 => {
                    props["shadow"] = json!([{"y":2,"blur":{"tokenId":"gap"},"color":self.color()}])
                }
                10 => {
                    props["states"] = json!({"hover":{"fill":self.color(),"opacity":{"tokenId":"half"}},"focus":{}})
                }
                11 => {
                    props["responsive"] = json!([{"maxWidth":320,"props":{"visible":self.one_in(2),"width":{"tokenId":"gap"}}}])
                }
                12 if kind != "instance" && links.is_some() => {
                    let to = self.pick(links.unwrap_or_default());
                    props["links"] = json!([{ "to": to }]);
                    props["animations"] = json!([{"name":"a","on":"hover","triggerNodeId":to,"duration":200,"keyframes":[{"opacity":{"tokenId":"half"}}]}]);
                }
                _ => {
                    props["x"] = json!(-4.25);
                    props["minWidth"] = json!(1);
                }
            }
        }
        props
    }
}
