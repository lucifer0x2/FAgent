//! SVG files as icon sets publish them (Task 61, phase 4), from the inbox through `source` into a
//! commit, a read and a render: size, paint in two themes, and what the caller is told.
#[allow(dead_code)]
mod native_support;
use native_support::Server;
use serde_json::{json, Value};
use std::{fs, path::PathBuf};

fn files() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/vector/fixtures")
}

/// The names of Google's icons, without `.svg`.
fn icons() -> Vec<String> {
    let names = fs::read_dir(files()).unwrap().map(|entry| {
        let name = entry.unwrap().file_name().into_string().unwrap();
        name.strip_suffix(".svg").map(str::to_owned)
    });
    let mut names: Vec<_> = names.flatten().collect();
    names.sort_unstable();
    assert_eq!(names.len(), 14);
    names
}

fn text(name: &str) -> String {
    fs::read_to_string(files().join(format!("{name}.svg"))).unwrap()
}

/// A server with a project whose inbox has all icons.
async fn start() -> (Server, String, PathBuf) {
    let s = Server::start().await;
    let project = s.project().await;
    let inbox = s.root.path().join("data/native/inbox");
    for name in icons() {
        let file = format!("{name}.svg");
        fs::copy(files().join(&file), inbox.join(&file)).unwrap();
    }
    (s, project, inbox)
}

async fn send(s: &Server, project: &str, key: &str, source: &str, dry_run: bool) -> Value {
    let args = json!({"projectId":project,"idempotencyKey":key,"source":source,"dryRun":dry_run});
    s.call("apply_batch", args).await
}

/// The drawing and paint of a node as they are stored.
async fn props(s: &Server, project: &str, id: &str) -> Value {
    let keys = [
        "path", "viewBox", "fillRule", "width", "height", "fill", "stroke",
    ];
    let args = json!({"projectId":project,"ids":[id],"properties":keys});
    let found = s.call("find_nodes", args).await;
    let props = &found["matches"][0]["props"];
    assert!(props.is_object(), "{id}: {found}");
    props.clone()
}

async fn scene(s: &Server, project: &str, theme: &str) -> Value {
    let args = json!({"projectId":project,"revision":1,"frameId":"frame","theme":theme,
        "viewport":{"width":320,"height":200}});
    let job = s.call("render_frame", args).await;
    let job = s.wait(job["jobId"].as_str().unwrap()).await;
    assert_eq!(job["status"], "ready", "{job}");
    job["scene"]["nodes"].clone()
}

fn node<'a>(scene: &'a Value, id: &str) -> &'a Value {
    let mut nodes = scene.as_array().unwrap().iter();
    nodes.find(|node| node["id"] == id).unwrap()
}

/// Whether `d` is the path data `written` in a file, letter for letter but at the begin: an `m`
/// there is absolute and is stored as `M`, with an `l` for the lines after it.
fn is_text(d: &str, written: &str) -> bool {
    let same = |between: &str| d.replacen('l', between, 1).get(1..) == written.get(1..);
    d == written || d.starts_with('M') && written.starts_with('m') && (same("") || same(" "))
}

/// Every icon has the box of its file, 24×24 also where that draws on 960×960, unless the line says
/// another size; and the default color, as neither gives it one.
#[tokio::test]
async fn icons_of_a_set_come_in_at_the_size_of_the_file_or_of_the_line() {
    let (s, p, _) = start().await;
    let names = icons();
    let lines = names.iter().map(|name| {
        format!("    vector#{name} svg={name}.svg\n    vector#{name}-16 16x16 svg={name}.svg\n")
    });
    let source = format!(
        "page#page\n  frame#frame 320x200 row wrap\n{}",
        lines.collect::<String>()
    );
    let made = send(&s, &p, "icons", &source, false).await;
    assert_eq!(made["committedRevision"], 1, "{made}");
    let scene = scene(&s, &p, "default").await;
    for name in &names {
        let file = text(name);
        let on_24 = file.contains("viewBox=\"0 0 24 24\"");
        assert_ne!(on_24, name.ends_with("-symbol"), "{name}");
        let mut stored = props(&s, &p, name).await;
        let mut small = props(&s, &p, &format!("{name}-16")).await;
        let path = stored.as_object_mut().unwrap().remove("path").unwrap();
        assert_eq!(small.as_object_mut().unwrap().remove("path").unwrap(), path);
        for props in [&mut stored, &mut small] {
            let fill = props.as_object_mut().unwrap().remove("fill");
            assert_eq!(fill, Some(json!("#182230")), "{name}");
        }
        let mut written = file.split(" d=\"").skip(1);
        let mut in_file = |d: &str| written.any(|rest| is_text(d, rest.split('"').next().unwrap()));
        match (path.as_str(), &**name) {
            (Some(d), "open-in-full") => assert!(d.starts_with("M21,11 21,3"), "{d}"),
            (Some(d), _) => assert!(in_file(d), "{name}: {d}"),
            (None, _) => assert!(path[0]["d"].is_string(), "{name}: {path}"),
        }
        // The colors on the outlined palette stay shapes of their own: they lie within its bounds.
        let listed = name.ends_with("-twotone") || name == "palette-outlined";
        assert_eq!(path.is_array(), listed, "{name}: {path}");
        match on_24 {
            true => {
                assert_eq!(stored, json!({}), "{name}");
                assert_eq!(small, json!({"width":16,"height":16}), "{name}");
            }
            false => {
                let view = json!([0, -960, 960, 960]);
                assert_eq!(
                    stored,
                    json!({"viewBox":view,"width":24,"height":24}),
                    "{name}"
                );
                assert_eq!(
                    small,
                    json!({"viewBox":view,"width":16,"height":16}),
                    "{name}"
                );
            }
        }
        for (id, side) in [(name.clone(), 24.0), (format!("{name}-16"), 16.0)] {
            let node = node(&scene, &id);
            let bounds = &node["bounds"];
            let size = (bounds["width"].as_f64(), bounds["height"].as_f64());
            assert_eq!(size, (Some(side), Some(side)), "{node}");
        }
    }
}

/// AC 2. Who writes the line need not know whether an icon fills or strokes: `stroke` colors both,
/// in every theme. A picture in several colors keeps them, and its black part, which its file gives
/// no color at all.
#[tokio::test]
async fn icons_take_the_color_of_the_line_and_pictures_keep_theirs() {
    let (s, p, inbox) = start().await;
    let outline = "<svg xmlns='http://www.w3.org/2000/svg' width='24' height='24' viewBox='0 0 24 24' fill='none' stroke='currentColor' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'><path d='m21 21-4.34-4.34'/><circle cx='11' cy='11' r='8'/></svg>";
    fs::write(inbox.join("outline.svg"), outline).unwrap();
    let pictures: Vec<Value> =
        serde_json::from_str(include_str!("../../vector/fixtures/icons.json")).unwrap();
    let rocket = pictures
        .iter()
        .find(|icon| icon["name"] == "twemoji-rocket");
    let parts = &rocket.unwrap()["parts"];
    let black = "#000000";
    let shapes = parts.as_array().unwrap().iter().map(|part| {
        let d = part["d"].as_str().unwrap();
        match part["fill"].as_str().unwrap() {
            fill if fill == black => format!("<path d='{d}'/>"),
            fill => format!("<path fill='{fill}' d='{d}'/>"),
        }
    });
    let shapes: String = shapes.collect();
    let markup =
        format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 36 36'>{shapes}</svg>");
    fs::write(inbox.join("rocket.svg"), markup).unwrap();

    let source = "@token ink #111827 night=#EEF2FF\npage#page\n  frame#frame 320x200 row\n    vector#outline svg=outline.svg stroke=$ink\n    vector#solid svg=search-symbol.svg stroke=$ink\n    vector#filled svg=outline.svg fill=$ink\n    vector#rocket 24x24 svg=rocket.svg stroke=$ink\n";
    let made = send(&s, &p, "icons", source, false).await;
    assert_eq!(made["committedRevision"], 1, "{made}");
    let recolored = json!({"stroke":["outline","filled"],"fill":["solid"]});
    assert_eq!(made["svg"], recolored, "{made}");
    let ink = json!({"tokenId":"ink"});
    for id in ["outline", "filled"] {
        let stored = props(&s, &p, id).await;
        assert_eq!(stored["stroke"], json!({"color":ink,"width":2}), "{id}");
        assert!(stored.get("fill").is_none(), "{id}: {stored}");
    }
    let stored = props(&s, &p, "solid").await;
    assert_eq!(stored["fill"], ink, "{stored}");
    assert!(stored.get("stroke").is_none(), "{stored}");

    for (theme, color) in [("default", "#111827"), ("night", "#EEF2FF")] {
        let scene = scene(&s, &p, theme).await;
        let drawn = |id: &str| node(&scene, id)["vector"].clone();
        for id in ["outline", "filled"] {
            let stroke = &drawn(id)["stroke"];
            assert_eq!(
                (&stroke["color"], &stroke["width"]),
                (&json!(color), &json!(2.0)),
                "{theme}"
            );
        }
        assert_eq!(drawn("solid")["fill"], color, "{theme}");
        let painted = drawn("rocket")["parts"].clone();
        let painted = painted.as_array().unwrap();
        assert_eq!(painted.len(), 6);
        assert!(painted.iter().any(|part| part["fill"] == black));
        for (painted, part) in painted.iter().zip(parts.as_array().unwrap()) {
            assert_eq!(painted["fill"], part["fill"], "{painted}");
            let (d, written) = (painted["d"].as_str().unwrap(), part["d"].as_str().unwrap());
            assert!(is_text(d, written), "{d}");
            // The stroke of the line is for none of its parts.
            assert_eq!(painted["stroke"], "none", "{painted}");
        }
    }
}

/// AC 6, with the files as they are: twenty icons are listed by the keys that recolor them, and
/// nothing that a caller gets back has a piece of the markup.
#[tokio::test]
async fn no_answer_repeats_the_markup() {
    let (s, p, inbox) = start().await;
    let clean = |answer: &Value| {
        let text = answer.to_string();
        for piece in [
            "xmlns",
            "<svg xml",
            "<path d",
            "</",
            "/>",
            "enable-background",
        ] {
            assert!(!text.contains(piece), "{piece}: {answer}");
        }
    };
    let frame = "page#page\n  frame#frame 320x200 row wrap\n";
    let names = icons();
    let twice = names.iter().flat_map(|name| [(name, "a"), (name, "b")]);
    let lines = twice.map(|(name, which)| {
        let inline = text(name).replace('"', "'");
        let svg = match which {
            "a" => format!("{name}.svg"),
            _ => format!("\"{}\"", inline.trim_end()),
        };
        format!("    vector#{name}-{which} svg={svg}\n")
    });
    let source = format!("{frame}{}", lines.collect::<String>());
    let ids: Vec<String> = names
        .iter()
        .flat_map(|name| [format!("{name}-a"), format!("{name}-b")])
        .collect();
    let listed = json!({"fill":ids[..20],"count":28});
    for (dry_run, replayed) in [
        (true, Value::Null),
        (false, json!(false)),
        (false, json!(true)),
    ] {
        let result = send(&s, &p, "icons", &source, dry_run).await;
        assert_eq!(result["replayed"], replayed, "{result}");
        assert_eq!(result["svg"], listed, "{result}");
        assert!(!result.to_string().contains("M10 20"), "{result}");
        clean(&result);
    }
    // Of a file and of the same markup in the line the same is stored.
    for name in &names {
        let (file, line) = (format!("{name}-a"), format!("{name}-b"));
        assert_eq!(props(&s, &p, &file).await, props(&s, &p, &line).await);
    }
    let args = json!({"projectId":p,"sinceRevision":0,"includeOperations":true});
    let changes = s.call("get_changes", args).await;
    clean(&changes);
    assert!(!changes.to_string().contains("\"svg\""), "{changes}");

    // Files that are cut off, have an element too many, or repeat an attribute; as files and in
    // the line, and beside a mistake of the source.
    let whole = text("palette-outlined").replace('"', "'");
    let whole = whole.trim_end();
    let end = "</svg>";
    let broken = [
        whole[..whole.len() / 2].to_owned(),
        whole.replace(end, &format!("<style>.a{{fill:red}}</style>{end}")),
        whole.replace(
            end,
            &format!("<path fill='url(#gradient)' d='M0 0h9v9z'/>{end}"),
        ),
        whole.replace("<g>", "<g xmlns='a' xmlns='b'>"),
        whole.replace("M12,22C", "M12,22#C"),
    ];
    for (i, markup) in broken.iter().enumerate() {
        fs::write(inbox.join("broken.svg"), markup).unwrap();
        for svg in ["broken.svg".to_owned(), format!("\"{markup}\"")] {
            for beside in ["", "    rect colr=1\n"] {
                let source = format!("@in frame\n  vector#wrong svg={svg}\n{beside}")
                    .replace("\n    ", "\n  ");
                let failed = send(&s, &p, "wrong", &source, false).await;
                let error = &failed["error"];
                let error = match beside {
                    "" => error,
                    _ => &error["otherErrors"][0],
                };
                assert_eq!(error["field"], "props.svg", "{i}: {failed}");
                assert_eq!(error["nodeId"], "wrong", "{i}: {failed}");
                clean(&failed);
                assert!(failed.to_string().len() < 800, "{i}: {failed}");
            }
        }
    }
    let outline = s.call("get_outline", json!({"projectId":p})).await;
    assert_eq!(outline["revision"], 1);
}

/// An `icon` from a file is a component like one from a path. Its instances are recolored by the
/// key that the result lists for it; the other key is a paint of its own, as on any vector.
#[tokio::test]
async fn icons_from_files_are_components_that_their_listed_key_recolors() {
    let (s, p, inbox) = start().await;
    let line = "<svg viewBox='0 0 24 24' fill='none' stroke='currentColor' stroke-width='2'><circle cx='11' cy='11' r='8'/><path d='m21 21-4-4'/></svg>";
    fs::write(inbox.join("line.svg"), line).unwrap();
    let source = "@token ink #111827\n@token pri #2563EB night=#93C5FD\npage#library\n  frame#icons 320x72 row p=24 gap=16\n    icon#find svg=line.svg stroke=$ink\n    icon#house svg=home.svg fill=$ink\n    icon#symbol svg=home-symbol.svg stroke=$ink\n    icon#bare svg=favorite-symbol.svg\npage#page\n  frame#frame 320x200 row gap=8\n    use#find-1 find\n    use#find-2 find 16x16 stroke=$pri\n    use#house-1 house\n    use#house-2 house 16x16 fill=$pri\n    use#symbol-1 symbol\n    use#symbol-2 symbol fill=$pri\n    use#find-x find fill=$pri\n    use#house-x house stroke=$pri\n    use#symbol-x symbol stroke=$pri\n    use#bare-2 bare fill=$pri\n    use#bare-x bare stroke=$pri\n";
    let made = send(&s, &p, "icons", source, false).await;
    assert_eq!(made["committedRevision"], 1, "{made}");
    let listed = json!({"stroke":["find"],"fill":["house","symbol","bare"]});
    assert_eq!(made["svg"], listed, "{made}");
    let args = json!({"projectId":p,"ids":["find","house","symbol"],"properties":["component"]});
    let found = s.call("find_nodes", args).await;
    for icon in found["matches"].as_array().unwrap() {
        assert_eq!(icon["kind"], "vector", "{icon}");
        assert_eq!(icon["props"]["component"]["name"], icon["id"], "{icon}");
    }

    let ink = "#111827";
    for (theme, pri) in [("default", "#2563EB"), ("night", "#93C5FD")] {
        let scene = scene(&s, &p, theme).await;
        let paint = |id: &str| {
            let vector = &node(&scene, id)["vector"];
            let stroke = &vector["stroke"];
            json!([vector["fill"], stroke["color"], stroke["width"]])
        };
        let side = |id: &str| node(&scene, id)["bounds"]["width"].as_f64().unwrap();
        assert_eq!(paint("find-1"), json!([null, ink, 2.0]), "{theme}");
        assert_eq!(paint("find-2"), json!([null, pri, 2.0]), "{theme}");
        assert_eq!((side("find-1"), side("find-2")), (24.0, 16.0));
        for icon in ["house", "symbol"] {
            assert_eq!(paint(&format!("{icon}-1")), json!([ink, null, null]));
            assert_eq!(paint(&format!("{icon}-2")), json!([pri, null, null]));
        }
        assert_eq!((side("house-2"), side("symbol-2")), (16.0, 24.0));
        // The wrong key does not recolor. It fills what the lines enclose, or adds an outline one
        // unit wide, which on 960 units is a fortieth of a pixel.
        assert_eq!(paint("find-x"), json!([pri, ink, 2.0]), "{theme}");
        assert_eq!(paint("house-x"), json!([ink, pri, 1.0]), "{theme}");
        assert_eq!(paint("symbol-x"), json!([ink, pri, 1.0]), "{theme}");
        // An icon that nobody gave a color has the default one stored, so that a stroke does not
        // take its place and leave nothing but that outline.
        assert_eq!(paint("bare-2"), json!([pri, null, null]), "{theme}");
        assert_eq!(paint("bare-x"), json!(["#182230", pri, 1.0]), "{theme}");
    }
}

/// What drawing programs write around their shapes changes nothing: a clip that cuts nothing off,
/// notes in namespaces of their own, a `<!DOCTYPE>`. Of a clip that cuts the caller is told where.
#[tokio::test]
async fn files_of_drawing_programs_are_stored_like_plain_ones() {
    let (s, p, inbox) = start().await;
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"24\" viewBox=\"0 0 24 24\"";
    let path = "<path fill=\"#17324D\" d=\"M12 2L22 20H2L12 2Z\"/>";
    let clip = "<defs>\n<clipPath id=\"clip0_1_2\">\n<rect width=\"24\" height=\"24\" fill=\"white\"/>\n</clipPath>\n</defs>";
    let clipped =
        format!("{svg}>\n<g clip-path=\"url(#clip0_1_2)\">\n{path}\n</g>\n{clip}\n</svg>\n");
    let files = [
        ("plain", format!("{svg}>{path}</svg>")),
        ("figma", clipped.clone()),
        (
            "inkscape",
            format!("{svg} xmlns:sodipodi=\"http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd\">\n<sodipodi:namedview id=\"base\"><sodipodi:guide/></sodipodi:namedview>\n{path}</svg>"),
        ),
        (
            "illustrator",
            format!("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\">\n{svg}>{path}</svg>"),
        ),
    ];
    let mut source = String::from("page#page\n  frame#frame 320x200 row\n");
    for (name, markup) in &files {
        fs::write(inbox.join(format!("{name}.svg")), markup).unwrap();
        source += &format!("    vector#{name} svg={name}.svg\n");
    }
    let made = send(&s, &p, "icons", &source, false).await;
    assert_eq!(made["committedRevision"], 1, "{made}");
    let names = files.each_ref().map(|(name, _)| *name);
    assert_eq!(made["svg"], json!({"fill":names}), "{made}");
    for name in names {
        let expected = json!({"path":"M12 2L22 20H2L12 2Z","fill":"#17324D"});
        assert_eq!(props(&s, &p, name).await, expected, "{name}");
    }

    let cut = clipped.replace("<rect width=\"24\"", "<rect width=\"12\"");
    fs::write(inbox.join("cut.svg"), cut).unwrap();
    let failed = send(
        &s,
        &p,
        "cut",
        "@in frame\n  vector#cut svg=cut.svg\n",
        false,
    )
    .await;
    let error = &failed["error"];
    assert_eq!(
        json!([
            error["code"],
            error["field"],
            error["nodeId"],
            error["line"]
        ]),
        json!(["VALIDATION_FAILED", "props.svg", "cut", 2]),
        "{failed}"
    );
    let message = error["message"].as_str().unwrap();
    let told = "clip-path on <g> on line 2 is not supported: a vector cannot cut, ";
    assert!(message.starts_with(told), "{message}");
}
