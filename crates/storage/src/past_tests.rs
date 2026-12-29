use super::*;
use serde_json::json;

fn node(id: &str, parent: Option<&str>, sort_key: i64) -> Node {
    Node {
        id: id.into(),
        parent_id: parent.map(str::to_owned),
        sort_key,
        kind: NodeKind::Frame,
        props: json!({"name": id}),
    }
}

fn asset(id: &str) -> Asset {
    Asset {
        id: id.into(),
        content_hash: "a".repeat(64),
        media_type: "font/ttf".into(),
        byte_size: 1,
        relative_key: "a".repeat(64),
        width: None,
        height: None,
        status: "ready".into(),
    }
}

fn font(id: &str, asset: &str, status: &str) -> Font {
    Font {
        id: id.into(),
        family: "F".into(),
        weight: 400,
        style: "normal".into(),
        asset_id: Some(asset.into()),
        bundled_id: None,
        content_hash: None,
        license: None,
        status: status.into(),
        axes: None,
    }
}

fn snapshot(nodes: Vec<Node>) -> Snapshot {
    Snapshot {
        schema_version: SCHEMA_VERSION,
        project_id: "p".into(),
        slug: "p".into(),
        name: "P".into(),
        revision: 3,
        nodes,
        tokens: vec![],
        styles: vec![],
        assets: vec![],
        fonts: vec![],
        notes: vec![],
        retention: Retention {
            oldest_commit_revision: 1,
            idempotency_policy: "Retained for project lifetime; no expiration".into(),
        },
    }
}

#[test]
fn window_walks_contiguous_commits_within_both_bounds() {
    let sizes = [(5, Some(10)), (4, Some(10)), (3, None), (2, Some(1))];
    assert_eq!(oldest_within(5, &sizes, 1000, 1000), 3, "stops at a NULL");
    assert_eq!(oldest_within(5, &sizes, 1, 1000), 4, "commit bound");
    assert_eq!(oldest_within(5, &sizes, 1000, 15), 4, "byte bound");
    assert_eq!(
        oldest_within(5, &sizes, 1000, 20),
        3,
        "exactly at the byte bound"
    );
    assert_eq!(oldest_within(5, &[(4, Some(1))], 1000, 1000), 5, "gap");
    assert_eq!(oldest_within(2, &[(2, Some(1)), (1, Some(1))], 9, 9), 0);
    assert_eq!(oldest_within(0, &[], 9, 9), 0);
}

#[test]
fn window_rejects_outside_and_incomplete_history() {
    let sizes = [(3, Some(1)), (2, Some(1)), (1, None)];
    let none = || -> Result<Vec<(u64, Option<String>)>> { panic!("not fetched") };
    let unavailable = |w: Window| match w {
        Window::Unavailable { oldest } => oldest,
        Window::Images(_) => panic!("expected unavailable"),
    };
    assert_eq!(unavailable(window(3, 0, &sizes, none).unwrap()), 1);
    assert_eq!(unavailable(window(3, 4, &sizes, none).unwrap()), 1);
    let gap = || Ok(vec![(3, Some("{}".into()))]);
    assert_eq!(unavailable(window(3, 1, &sizes, gap).unwrap()), 3);
    let full = || {
        Ok(vec![
            (3, Some("{}".into())),
            (2, Some("{\"nodes\":[]}".into())),
        ])
    };
    match window(3, 1, &sizes, full).unwrap() {
        Window::Images(texts) => assert_eq!(texts.len(), 2),
        Window::Unavailable { .. } => panic!("expected images"),
    }
}

#[test]
fn encoding_over_the_cap_stores_nothing() {
    let mut images = BeforeImages::default();
    assert_eq!(encode_capped(&images, 2).unwrap().as_deref(), Some("{}"));
    images.nodes.push(("a".into(), None));
    assert_eq!(encode_capped(&images, 2).unwrap(), None);
    let text = images.encode().unwrap().unwrap();
    assert_eq!(text, r#"{"nodes":[["a",null]]}"#);
    assert_eq!(serde_json::from_str::<BeforeImages>(&text).unwrap(), images);
}

#[test]
fn rewind_takes_the_oldest_image_and_sorts_like_a_database_read() {
    // Revision 3: `b` moved to sort key 30, `c` created at 2, `a` deleted at 3.
    let current = snapshot(vec![
        node("root", None, 0),
        node("c", Some("root"), 5),
        node("b", Some("root"), 30),
    ]);
    let newest = BeforeImages {
        nodes: vec![("a".into(), Some(node("a", Some("root"), 7)))],
        ..Default::default()
    };
    let older = BeforeImages {
        nodes: vec![
            ("c".into(), None),
            ("b".into(), Some(node("b", Some("root"), 1))),
        ],
        ..Default::default()
    };
    let oldest = BeforeImages {
        nodes: vec![("b".into(), Some(node("b", Some("root"), 2)))],
        ..Default::default()
    };
    let past = rewind(current, 0, vec![newest, older, oldest]);
    let order: Vec<_> = past
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), n.sort_key))
        .collect();
    assert_eq!(order, [("root", 0), ("b", 2), ("a", 7)]);
    assert_eq!(past.revision, 0);
}

#[test]
fn rewind_drops_later_assets_and_takes_font_status_from_assets() {
    let mut current = snapshot(vec![]);
    current.assets = vec![asset("asset_new"), asset("asset_old")];
    current.assets[1].status = "missing".into();
    current.fonts = vec![font("font_a", "asset_new", "ready")];
    let image = BeforeImages {
        assets: vec![("asset_new".into(), None)],
        fonts: vec![("font_a".into(), Some(font("font_a", "asset_old", "ready")))],
        ..Default::default()
    };
    let past = rewind(current, 2, vec![image]);
    assert_eq!(past.assets.len(), 1);
    assert_eq!(past.assets[0].id, "asset_old");
    assert_eq!(past.fonts[0].asset_id.as_deref(), Some("asset_old"));
    assert_eq!(past.fonts[0].status, "missing", "status follows the asset");
}

#[test]
fn an_undecodable_before_image_ends_the_window_at_its_commit() {
    let current = Arc::new(snapshot(vec![node("root", None, 0)]));
    let images = vec![
        (3, "{}".to_owned()),
        (2, "{\"nodes\":[[\"x\"".to_owned()),
        (1, "{}".to_owned()),
    ];
    let read = |revision, latest| {
        assert_eq!((revision, latest), (0, 3));
        Ok(Window::Images(images))
    };
    let past = rebuild(current.clone(), 0, read).unwrap();
    assert_eq!(
        past,
        RevisionSnapshot::Unavailable {
            current: 3,
            oldest: 2
        }
    );
    let read = |_, _| Ok(Window::Images(vec![(3, "{}".to_owned())]));
    assert!(matches!(
        rebuild(current, 2, read).unwrap(),
        RevisionSnapshot::Ready(s) if s.revision == 2
    ));
}
