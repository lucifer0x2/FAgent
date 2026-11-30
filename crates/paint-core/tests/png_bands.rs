//! Task 57: banded PNG encoding (exports above 16 Mpx) and the per-call pixel budget.
use fagent_paint_core::{
    encode_png, encode_png_bands, validate, DrawStats, PaintScene, Raster, RenderOptions,
    Resources, PNG_BYTES_EXCEEDED,
};
use serde_json::json;

/// Premultiplied RGBA with every alpha level, translucent and transparent pixels.
fn raster(width: u32, height: u32) -> Raster {
    let mut rgba = Vec::new();
    for i in 0..width * height {
        let a = (i * 37 % 256) as u8;
        let c = |k: u32| ((i * k % 256) as u8).min(a);
        rgba.extend_from_slice(&[c(7), c(13), c(29), a]);
    }
    Raster {
        width,
        height,
        rgba,
        draw: DrawStats::default(),
        source_scene_key: String::new(),
        diagnostics: Vec::new(),
        readiness: Vec::new(),
    }
}

fn decode(png: &[u8]) -> (u32, u32, Vec<u8>) {
    let image = image::load_from_memory(png).unwrap().to_rgba8();
    (image.width(), image.height(), image.into_raw())
}

/// The rows `[y, y + rows)` of `r`, clipped to its height.
fn rows(r: &Raster, y: u32, rows: u32) -> Vec<u8> {
    let stride = r.width as usize * 4;
    let end = (y + rows).min(r.height) as usize;
    r.rgba[y as usize * stride..end * stride].to_vec()
}

#[test]
fn banded_png_decodes_to_the_single_pass_pixels_including_an_uneven_last_band() {
    let r = raster(37, 53);
    let single = encode_png(&r).unwrap();
    for band in [1, 4, 16, 52, 53, 200] {
        let banded = encode_png_bands(r.width, r.height, usize::MAX, |y| Ok(rows(&r, y, band)));
        assert_eq!(decode(&banded.unwrap()), decode(&single), "band {band}");
    }
}

#[test]
fn banded_png_stops_at_its_byte_cap() {
    let r = raster(64, 64);
    let size = encode_png_bands(64, 64, usize::MAX, |y| Ok(rows(&r, y, 8)))
        .unwrap()
        .len();
    // At the cap the buffer never reserves past it.
    let exact = encode_png_bands(64, 64, size, |y| Ok(rows(&r, y, 8))).unwrap();
    assert!(exact.len() == size && exact.capacity() <= size);
    let error = encode_png_bands(64, 64, size - 1, |y| Ok(rows(&r, y, 8))).unwrap_err();
    assert_eq!(
        (error.code.as_str(), error.message.as_str()),
        ("PIXEL_BUDGET", PNG_BYTES_EXCEEDED)
    );
}

#[test]
fn banded_png_rejects_bands_of_the_wrong_size_and_passes_band_errors_through() {
    let r = raster(8, 8);
    for bad in [Vec::new(), vec![0; 8 * 4 + 1], vec![0; 9 * 8 * 4]] {
        let error = encode_png_bands(8, 8, usize::MAX, |_| Ok(bad.clone())).unwrap_err();
        assert_eq!(error.code, "ENCODE_FAILED");
    }
    let error = encode_png_bands(8, 8, usize::MAX, |y| {
        if y == 0 {
            Ok(rows(&r, 0, 4))
        } else {
            Err(fagent_paint_core::RenderError::new("CANCELLED", "stop"))
        }
    })
    .unwrap_err();
    assert_eq!(error.code, "CANCELLED");
}

fn scene(width: u32, height: u32) -> PaintScene {
    serde_json::from_value(json!({"schemaVersion":1,"coordinateSpace":"frame-local",
        "provenance":{"projectId":"p","revision":1,"frameId":"f",
            "viewport":{"width":width,"height":height},"theme":"default","state":"default",
            "sceneVersion":"scene-3","rendererVersion":"web-4","sourceSceneKey":"opaque",
            "fontManifestHash":"fonts","assetManifestHash":"assets"},
        "nodes":[],"fonts":[],"assets":[],"diagnostics":[]}))
    .unwrap()
}

#[test]
fn validate_respects_the_pixel_budget_of_the_call() {
    let r = Resources::default();
    let over = scene(4_000, 4_001); // 16,004,000 px
    let default = RenderOptions::default();
    assert_eq!(
        validate(&over, &r, &default).unwrap_err().code,
        "PIXEL_BUDGET"
    );
    assert_eq!(
        validate(&scene(4_000, 4_000), &r, &default).unwrap(),
        (4_000, 4_000)
    );
    let large = RenderOptions {
        max_pixels: 64_000_000,
        ..Default::default()
    };
    assert_eq!(validate(&over, &r, &large).unwrap(), (4_000, 4_001));
    let at2 = RenderOptions {
        scale: 2.0,
        ..large
    };
    assert_eq!(
        validate(&scene(1440, 6000), &r, &at2).unwrap(),
        (2880, 12000)
    );
    assert_eq!(
        validate(&scene(4_000, 4_001), &r, &at2).unwrap_err().code,
        "PIXEL_BUDGET"
    );
}
