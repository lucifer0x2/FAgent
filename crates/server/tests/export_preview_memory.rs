//! Peak memory of a preview. For `export_nodes` over the largest PNGs the exporter allows: eight
//! nodes of 64,000,000 pixels, then a noisy image whose first PNG passes the 2 MiB limit. For a
//! batch: up to 16 replays at once of one that changed eight noisy screens. What is shown is
//! rendered first, so the peak is the preview's own. Last, four new batches at once, whose peak
//! includes the renders. It is the heap of the whole process, so it includes the answers on
//! their way out and this client's copies of them.
//!
//! cargo test --release -p fagent-server --test export_preview_memory -- --ignored --nocapture
#[allow(dead_code)]
mod native_support;
use base64::{engine::general_purpose::STANDARD, Engine};
use native_support::Server;
use serde_json::{json, Value};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
    time::{Duration, Instant},
};

struct Counting;
static HELD: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

fn grow(bytes: usize) {
    PEAK.fetch_max(HELD.fetch_add(bytes, Relaxed) + bytes, Relaxed);
}

// SAFETY: every call goes to `System` unchanged; the counters only observe sizes.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        grow(layout.size());
        System.alloc(layout)
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        grow(layout.size());
        System.alloc_zeroed(layout)
    }
    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        HELD.fetch_sub(layout.size(), Relaxed);
        System.dealloc(block, layout)
    }
    unsafe fn realloc(&self, block: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        grow(size);
        HELD.fetch_sub(layout.size(), Relaxed);
        System.realloc(block, layout, size)
    }
}
#[global_allocator]
static HEAP: Counting = Counting;

/// Restarts the peak at what is held now, and returns that.
fn start_peak() -> usize {
    let held = HELD.load(Relaxed);
    PEAK.store(held, Relaxed);
    held
}

/// Waits for the renders a commit starts by itself, which would count as the preview's.
async fn settle() {
    loop {
        let held = start_peak();
        tokio::time::sleep(Duration::from_secs(1)).await;
        if PEAK.load(Relaxed) - held < 1024 * 1024 {
            return;
        }
    }
}

const MIB: f64 = 1024.0 * 1024.0;
/// Well under one decoded 64,000,000-pixel PNG (244 MiB).
const LIMIT_MIB: f64 = 48.0;

/// Exports `nodes`, then previews the finished files in `calls` calls at once and returns the
/// metadata, the same for each.
async fn measure(s: &Server, project: &str, nodes: Value, scale: u32, calls: usize) -> Value {
    let mut args = json!({"projectId":project,"nodeIds":nodes,"settings":[{"scale":scale}]});
    let done = loop {
        let value = s.call("export_nodes", args.clone()).await;
        let exports = value["exports"].as_array().unwrap();
        assert!(exports.iter().all(|e| e["status"] != "failed"), "{value}");
        if exports.iter().all(|e| e["status"] == "ready") {
            break value;
        }
    };
    let files = done["exports"].as_array().unwrap().iter();
    let bytes: u64 = files
        .map(|e| e["files"][0]["bytes"].as_u64().unwrap())
        .sum();

    args["preview"] = json!(2048);
    print!(
        "{} files, {:.1} MiB of PNG: ",
        done["exports"].as_array().unwrap().len(),
        bytes as f64 / MIB,
    );
    previews(s, "export_nodes", &args, calls).await
}

/// The preview of `calls` equal calls at once, whose pictures are rendered already.
async fn previews(s: &Server, tool: &str, args: &Value, calls: usize) -> Value {
    settle().await;
    let held = start_peak();
    let started = Instant::now();
    let all = (0..calls).map(|_| s.result(tool, args.clone()));
    let results = futures_util::future::join_all(all).await;
    let elapsed = started.elapsed();
    let peak = (PEAK.load(Relaxed) - held) as f64 / MIB;
    assert!(results.iter().all(|other| *other == results[0]));
    let result = &results[0];
    let png = STANDARD
        .decode(result["content"][1]["data"].as_str().unwrap())
        .unwrap();
    let about = result["structuredContent"]["preview"].clone();
    println!(
        "{calls} call(s) -> {about}, {} B; peak heap +{peak:.1} MiB in {elapsed:.2?}",
        png.len(),
    );
    assert!(png.len() <= 2 * 1024 * 1024);
    assert!(peak < LIMIT_MIB, "peak heap grew by {peak:.1} MiB");
    about
}

/// A 1700×1700 RGB PNG of noise, near the largest base64 import.
fn noise() -> String {
    let mut seed = 7_u32;
    let data: Vec<u8> = std::iter::repeat_with(|| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 24) as u8
    })
    .take(1700 * 1700 * 3)
    .collect();
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, 1700, 1700);
    encoder.set_color(png::ColorType::Rgb);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&data).unwrap();
    writer.finish().unwrap();
    STANDARD.encode(png)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "release measurement: --release -- --ignored --nocapture"]
async fn a_preview_of_the_largest_exports_stays_within_a_few_sheets() {
    let s = Server::start().await;
    let project = s.project().await;
    let mut operations = vec![
        json!({"op":"create_node","id":"page","kind":"page","parentId":null,"props":{"name":"Page"}}),
    ];
    for i in 0..8 {
        let frame = format!("frame{i}");
        operations.push(json!({"op":"create_node","id":frame,"kind":"frame","parentId":"page","props":{"width":4000,"height":4000,"fill":"#f8fafc","layout":{"mode":"free"}}}));
        for n in 0..40 {
            operations.push(json!({"op":"create_node","id":format!("{frame}-{n}"),"kind":"rectangle","parentId":frame,"props":{"x":n % 8 * 500 + 20,"y":n / 8 * 800 + 20,"width":440,"height":700,"radius":40,"fill":format!("#{:02x}{:02x}ea", n * 6, 255 - n * 5)}}));
        }
    }
    let made = s.batch(&project, 0, json!(operations)).await;
    assert_eq!(made["committedRevision"], 1, "{made}");
    let nodes: Vec<String> = (0..8).map(|i| format!("frame{i}")).collect();
    let about = measure(&s, &project, json!(nodes), 2, 1).await;
    assert_eq!(about["width"], 2048);
    let about = measure(&s, &project, json!(["frame0"]), 2, 1).await;
    assert_eq!(
        (&about["width"], &about["height"]),
        (&json!(2048), &json!(2048))
    );

    let asset = json!({"projectId":project,"expectedRevision":1,"idempotencyKey":"noise","mediaType":"image/png","base64":noise()});
    let asset = s.call("import_asset", asset).await;
    let id = asset["asset"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("{asset}"));
    let photo = json!([
        {"op":"create_node","id":"photo","kind":"frame","parentId":"page","props":{"width":2048,"height":2048,"layout":{"mode":"free"}}},
        {"op":"create_node","id":"noise","kind":"image","parentId":"photo","props":{"x":0,"y":0,"width":2048,"height":2048,"assetId":id}},
    ]);
    let made = s.batch(&project, 2, photo).await;
    assert_eq!(made["committedRevision"], 3, "{made}");
    for calls in [1, 4] {
        let about = measure(&s, &project, json!(["photo"]), 1, calls).await;
        assert!(about["width"].as_u64().unwrap() < 2048, "{about}");
    }

    // Eight screens of 1700×1700 noise, about 8 MiB of PNG each, all changed by one batch.
    let mut screens = Vec::new();
    for i in 0..8 {
        let (frame, image) = (format!("shot{i}"), format!("shot{i}-noise"));
        screens.push(json!({"op":"create_node","id":frame,"kind":"frame","parentId":"page","props":{"width":1700,"height":1700,"layout":{"mode":"free"}}}));
        screens.push(json!({"op":"create_node","id":image,"kind":"image","parentId":frame,"props":{"x":0,"y":0,"width":1700,"height":1700,"assetId":id}}));
    }
    let batch = json!({"projectId":project,"expectedRevision":3,"idempotencyKey":"shots","operations":screens,"preview":2048});
    let shown = loop {
        let done = s.call("apply_batch", batch.clone()).await;
        assert_eq!(done["committedRevision"], 4, "{done}");
        if done["preview"].get("pending").is_none() {
            break done["preview"].clone();
        }
    };
    assert_eq!(shown["nodeIds"].as_array().unwrap().len(), 8, "{shown}");
    for calls in [1, 4, 16] {
        let about = previews(&s, "apply_batch", &batch, calls).await;
        assert_eq!(about, shown);
    }

    // Four writers change two screens each. The records of the new renders stay, so the peak
    // counts from what is held afterwards.
    settle().await;
    start_peak();
    let all = (0..4).map(|n| {
        let paint = |i: usize| json!({"op":"update_node","id":format!("shot{i}"),"props":{"fill":"#ff0000"}});
        let operations = [paint(n * 2), paint(n * 2 + 1)];
        let args = json!({"projectId":project,"idempotencyKey":format!("paint{n}"),"operations":operations,"preview":2048});
        s.call("apply_batch", args)
    });
    let results = futures_util::future::join_all(all).await;
    let peak = PEAK.load(Relaxed);
    for done in &results {
        let shown = done["preview"]["nodeIds"].as_array().unwrap().len();
        assert_eq!(shown, 2, "{done}");
    }
    settle().await;
    let peak = (peak - HELD.load(Relaxed)) as f64 / MIB;
    println!("4 new batches: peak heap +{peak:.1} MiB over what stays");
    assert!(peak < 2.0 * LIMIT_MIB, "peak heap grew by {peak:.1} MiB");
}
