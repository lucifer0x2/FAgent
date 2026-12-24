//! Batches with several independent mistakes, sent every way a batch can be sent. The two
//! storage backends run the same cases (`batch_failures`, `postgres_batch_failures`).
use serde_json::{json, Value};
use std::path::Path;

/// One `tools/call` and its structured result.
pub trait Call {
    fn call(&self, name: &str, args: Value) -> impl std::future::Future<Output = Value>;
}

/// A design with a token, a style, a master and a frame.
const BASE: &str = "@token ink #111827\n@token muted #6B7280\n@style body font=font_bundled size=14/20 fill=$ink\n\
page#home\n  comp#input 200x40 row\n    text#ph .body \"Text\"\n  frame#screen 390x844 col\n    frame#card w=fill h=hug col\n      text#title .body \"Title\"\n";

fn error(result: &Value) -> &Value {
    assert!(result["error"].is_object(), "{result}");
    &result["error"]
}

/// `[place, message start]` of the first error, then of the others in order.
fn told(error: &Value) -> Vec<(Value, String)> {
    let others = error["otherErrors"].as_array();
    std::iter::once(error)
        .chain(others.into_iter().flatten())
        .map(|e| {
            let place = match (e.get("line"), e.get("opIndex")) {
                (Some(line), _) => json!([line, e["column"]]),
                (None, Some(index)) => json!(index),
                _ => e["field"].clone(),
            };
            let message = e["message"].as_str().unwrap().split(['(', ';']).next();
            (place, message.unwrap().trim_end().to_owned())
        })
        .collect()
}

pub struct Case<'a, C> {
    pub client: &'a C,
    pub project: String,
    pub inbox: &'a Path,
}

impl<C: Call> Case<'_, C> {
    fn args(&self, key: &str, batch: Value) -> Value {
        let mut args = json!({"projectId":self.project,"idempotencyKey":key});
        let fields = batch.as_object().unwrap().clone();
        args.as_object_mut().unwrap().extend(fields);
        args
    }

    /// The error of `batch` sent inline, checked to be the same for a dry run, and for the
    /// same content in an inbox file when `file` names one.
    async fn rejected(&self, batch: Value, file: Option<(&str, String)>) -> Value {
        let found = self
            .client
            .call("apply_batch", self.args("k", batch.clone()))
            .await;
        let mut dry = self.args("k", batch);
        dry["dryRun"] = json!(true);
        assert_eq!(self.client.call("apply_batch", dry).await, found);
        if let Some((name, content)) = file {
            std::fs::write(self.inbox.join(name), content).unwrap();
            for dry in [false, true] {
                let args = self.args("k", json!({"path":name,"dryRun":dry}));
                assert_eq!(self.client.call("apply_batch_file", args).await, found);
            }
        }
        error(&found).clone()
    }

    async fn source(&self, source: &str) -> Value {
        let file = Some(("case.ocd", source.to_owned()));
        self.rejected(json!({ "source": source }), file).await
    }

    async fn operations(&self, operations: Value) -> Value {
        let file = Some(("case.json", operations.to_string()));
        self.rejected(json!({ "operations": operations }), file)
            .await
    }

    pub async fn run(&self) {
        let base = self.args("base", json!({"source":BASE}));
        let base = self.client.call("apply_batch", base).await;
        assert_eq!(base["committedRevision"], 1, "{base}");
        self.syntax_and_references().await;
        self.stored_failures().await;
        self.schema_failures().await;
        self.mixed_inputs().await;
        // Nothing was written, and the key of every rejected batch is still free.
        let outline = json!({"projectId":self.project});
        let outline = self.client.call("get_outline", outline).await;
        assert_eq!(outline["revision"], 1);
        let good = self.args("k", json!({"source":"@set title text=\"Done\""}));
        let good = self.client.call("apply_batch", good).await;
        assert_eq!(good["committedRevision"], 2, "{good}");
    }

    async fn syntax_and_references(&self) {
        let source = "@in card\n  text#a .body colr=#fff \"A\"\n  text#b .bodyy \"B\"\n  rect#c fillx44 fill=$inkk\n  rect#d 10x10 fill=$inkk\n  rect#e 10x10 fill=$later\n  use#f inputt\n@tokn later #fff\n@set titel size=16\n";
        let error = self.source(source).await;
        assert_eq!(error["code"], "SOURCE_PARSE_FAILED");
        assert_eq!(
            told(&error),
            [
                (
                    json!([4, 10]),
                    "`fillx44` is no size: WxH takes two numbers".into()
                ),
                (json!([2, 16]), "Unknown key `colr`".into()),
                (json!([3, 3]), "Style `bodyy` does not exist".to_owned()),
                (json!([5, 3]), "Token `inkk` does not exist".into()),
                (json!([7, 3]), "Component `inputt` does not exist".into()),
                (json!([8, 1]), "Unknown directive `@tokn`".into()),
                (json!([9, 1]), "Node `titel` does not exist".into()),
            ],
            "{error:#}"
        );
        // `$later` stands in the wrong line, so it may be what that line defines.
        assert!(!error.to_string().contains("`later`"), "{error}");
        assert_eq!(error["suggestion"], "w=fill h=44");
        let others = error["otherErrors"].as_array().unwrap();
        assert_eq!(others[1]["suggestion"], "body");
        assert_eq!(others[2]["suggestion"], "ink");
        assert_eq!(others[3]["suggestion"], "input");
        assert!(others.iter().all(|e| e.get("retryable").is_none()));
    }

    async fn stored_failures(&self) {
        let source = "@set title sizee=3\n@in card\n  rect#a 10x10 opacity=4 layout={}\n  group#g w=375px\n    rect#under 10x10\n    rect#ref 10x10 fill=$nope\n  rect#b 10x10 fill=$muted radius=x\n";
        let error = self.source(source).await;
        assert_eq!(error["code"], "VALIDATION_FAILED");
        assert_eq!(
            (&error["line"], &error["nodeId"]),
            (&json!(1), &json!("title"))
        );
        let places: Vec<_> = told(&error).into_iter().map(|(place, _)| place).collect();
        // Lines 5 and 6 hang on line 4; what line 6 refers to exists nowhere.
        assert_eq!(
            places,
            [
                json!([1, 1]),
                json!([3, 3]),
                json!([4, 3]),
                json!([6, 5]),
                json!([7, 3])
            ],
            "{error:#}"
        );
        // The keys of a node kind are told once.
        let kinds = error.to_string().matches("allowedKeys").count();
        assert!(kinds <= 2, "{error:#}");
        // A root frame takes no `fill`, `hug` or percentage, so none is offered.
        for width in ["fill", "hug", "50%", "375px"] {
            let error = self.source(&format!("@set screen w={width}")).await;
            let message = error["message"].as_str().unwrap();
            assert_eq!(message, "Root frames require a numeric width");
        }
    }

    async fn schema_failures(&self) {
        let node = |id: &str, parent: &str, props: Value| json!({"op":"create_node","id":id,"kind":"rectangle","parentId":parent,"props":props});
        let error = self
            .operations(json!([
                node("a", "card", json!({})),
                {"op":"create_node","id":"b","kind":"rect","parentId":"card","props":{}},
                node("bad id", "card", json!({})),
                {"op":"update_node","nodeId":"title","props":{}},
                {"op":"updat_node","id":"title","props":{}},
                node("c", "b", json!({}))
            ]))
            .await;
        assert_eq!(error["code"], "INVALID_REQUEST");
        let places: Vec<_> = told(&error).into_iter().map(|(place, _)| place).collect();
        assert_eq!(
            places,
            [json!(1), json!(2), json!(3), json!(4)],
            "{error:#}"
        );
        // One failure per operation: a renamed field is both unknown and missing.
        let others = error["otherErrors"].as_array().unwrap().iter();
        let fields: Vec<_> = others.map(|e| e["field"].clone()).collect();
        assert_eq!(
            fields,
            [
                "operations[2].id",
                "operations[3].nodeId",
                "operations[4].op"
            ]
        );
        // Operations of the right shape are checked by the design.
        let error = self
            .operations(json!([
                node("a", "gone", json!({})),
                node("b", "a", json!({})),
                node("c", "card", json!({"fill":{"tokenId":"inkk"}})),
                node("d", "card", json!({"fill":{"tokenId":"ink"}}))
            ]))
            .await;
        let places: Vec<_> = told(&error).into_iter().map(|(place, _)| place).collect();
        assert_eq!(places, [json!(0), json!(2)], "{error:#}");
    }

    async fn mixed_inputs(&self) {
        // Every input's own mistakes: a field, an operation and two lines.
        let mixed = json!({"source":"@in card\n  rect#a 1x1 colr=1\n  txt#b \"x\"\n",
            "operations":[{"op":"delete_subtree","id":"title"},{"op":"delete_subtree"}],
            "expectedRevision":"1"});
        let error = self.rejected(mixed, None).await;
        assert_eq!(error["code"], "INVALID_REQUEST");
        let places: Vec<_> = told(&error).into_iter().map(|(place, _)| place).collect();
        assert_eq!(places.len(), 4, "{error:#}");
        for place in [
            json!([2, 14]),
            json!([3, 3]),
            json!(1),
            json!("expectedRevision"),
        ] {
            assert!(places.contains(&place), "{place}: {error:#}");
        }
        // A JSON operation keeps its own index after a source, wrong or not.
        let operations = json!([{"op":"update_node","id":"a","props":{"x":1}},
            {"op":"update_node","id":"gone","props":{}}]);
        for (source, first) in [
            ("rect#a colr=1", json!([2, 10])),
            ("rect#a 1x1 r=x", json!([2, 3])),
        ] {
            let source = format!("@in card\n  {source}\n");
            let mixed = json!({"source":source,"operations":operations});
            let error = self.rejected(mixed, None).await;
            let places: Vec<_> = told(&error).into_iter().map(|(place, _)| place).collect();
            assert_eq!(places, [first, json!(1)], "{error:#}");
        }
    }
}
