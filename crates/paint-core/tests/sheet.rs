//! `Sheet`: area averaging with correct alpha, exact 1:1 copies and the byte cap.
use fagent_paint_core::{Cell, Sheet, PNG_BYTES_EXCEEDED};

fn png(width: u32, height: u32, color: png::ColorType, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(color);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(data).unwrap();
    writer.finish().unwrap();
    out
}

fn rgba(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
    let data: Vec<u8> = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .flat_map(|(x, y)| pixel(x, y))
        .collect();
    png(width, height, png::ColorType::Rgba, &data)
}

fn pixels(sheet: &Sheet) -> Vec<[u8; 4]> {
    let bytes = sheet.encode(usize::MAX).unwrap();
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    let mut data = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut data).unwrap();
    assert_eq!((info.width, info.height), sheet.size());
    data.as_chunks::<4>().0.to_vec()
}

fn cell(x: u32, y: u32, width: u32, height: u32) -> Cell {
    Cell {
        x,
        y,
        width,
        height,
    }
}

fn drawn(png: &[u8], width: u32, height: u32) -> Vec<[u8; 4]> {
    let mut sheet = Sheet::new(width, height);
    sheet.draw_png(png, cell(0, 0, width, height)).unwrap();
    pixels(&sheet)
}

#[test]
fn averages_every_source_pixel_by_area() {
    // One white pixel in sixteen: a nearest or 2x2 bilinear sample would miss or double it.
    let dot = rgba(4, 4, |x, y| match (x, y) {
        (2, 1) => [255; 4],
        _ => [0, 0, 0, 255],
    });
    assert_eq!(drawn(&dot, 1, 1), [[16, 16, 16, 255]]);
    // 3 to 2: the middle column is split half and half.
    let columns = rgba(3, 1, |x, _| {
        [[0, 0, 0, 255], [90, 90, 90, 255], [240, 240, 240, 255]][x as usize]
    });
    assert_eq!(
        drawn(&columns, 2, 1),
        [[30, 30, 30, 255], [190, 190, 190, 255]]
    );
    let rows = rgba(1, 3, |_, y| {
        [[0, 0, 0, 255], [90, 90, 90, 255], [240, 240, 240, 255]][y as usize]
    });
    assert_eq!(
        drawn(&rows, 1, 2),
        [[30, 30, 30, 255], [190, 190, 190, 255]]
    );
}

#[test]
fn transparent_pixels_do_not_tint_their_neighbors() {
    // A straight average would give a dark or green half-transparent red.
    let edge = rgba(2, 2, |x, _| {
        if x == 0 {
            [255, 0, 0, 255]
        } else {
            [0, 255, 0, 0]
        }
    });
    assert_eq!(drawn(&edge, 1, 1), [[255, 0, 0, 128]]);
    // An opaque and a half-transparent color mix by coverage.
    let mixed = rgba(2, 1, |x, _| {
        if x == 0 {
            [255, 0, 0, 255]
        } else {
            [0, 0, 255, 85]
        }
    });
    let [px] = drawn(&mixed, 1, 1)[..] else {
        panic!("one pixel")
    };
    let near = |channel: usize, exact: u8| px[channel].abs_diff(exact) <= 1;
    assert!(near(0, 191) && near(2, 64), "{px:?}");
    assert_eq!((px[1], px[3]), (0, 170));
}

#[test]
fn a_cell_of_the_pictures_size_is_an_exact_copy() {
    let source = |x: u32, y: u32| {
        [
            x as u8 * 30,
            y as u8 * 50,
            7,
            if x == y { 128 } else { 255 },
        ]
    };
    let mut sheet = Sheet::new(7, 5);
    sheet
        .draw_png(&rgba(5, 4, source), cell(1, 1, 5, 4))
        .unwrap();
    for (at, px) in pixels(&sheet).into_iter().enumerate() {
        let (x, y) = (at as u32 % 7, at as u32 / 7);
        let inside = (1..6).contains(&x) && (1..5).contains(&y);
        let want = if inside { source(x - 1, y - 1) } else { [0; 4] };
        // One step of rounding is lost where the pixel is translucent, as in every export.
        let near = px
            .iter()
            .zip(want)
            .all(|(a, b)| a.abs_diff(b) <= u8::from(want[3] == 128));
        assert!(near, "({x},{y}): {px:?} is not {want:?}");
    }
}

#[test]
fn opaque_rgb_files_are_read_and_unsuitable_ones_refused() {
    let rgb = png(2, 1, png::ColorType::Rgb, &[10, 20, 30, 30, 40, 50]);
    assert_eq!(drawn(&rgb, 1, 1), [[20, 30, 40, 255]]);

    let mut sheet = Sheet::new(8, 8);
    let whole = rgba(4, 4, |_, _| [255; 4]);
    for outside in [
        cell(0, 0, 5, 4),
        cell(6, 0, 4, 4),
        cell(0, 0, 0, 4),
        cell(u32::MAX, 0, 1, 1),
    ] {
        assert!(sheet.draw_png(&whole, outside).is_err(), "{outside:?}");
    }
    for bad in [&whole[..whole.len() - 30], b"not a png"] {
        let error = sheet.draw_png(bad, cell(0, 0, 4, 4)).unwrap_err();
        assert_eq!(error.code, "DECODE_FAILED");
    }
}

#[test]
fn a_shrunk_sheet_keeps_colors_and_the_byte_cap_stops_the_encoder() {
    // Noise does not compress, so its PNG is about four bytes a pixel.
    let mut seed = 1_u32;
    let noise: Vec<u8> = std::iter::repeat_with(|| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 24) as u8 | 1
    })
    .take(64 * 64 * 4)
    .collect();
    let mut sheet = Sheet::new(64, 64);
    let source = png(64, 64, png::ColorType::Rgba, &noise);
    sheet.draw_png(&source, cell(0, 0, 64, 64)).unwrap();
    let error = sheet.encode(8 * 1024).unwrap_err();
    assert_eq!(error.message, PNG_BYTES_EXCEEDED);
    let small = sheet.shrunk(32, 32).unwrap();
    assert!(small.encode(8 * 1024).unwrap().len() <= 8 * 1024);

    let mut flat = Sheet::new(4, 4);
    let half = rgba(4, 4, |_, _| [200, 100, 0, 128]);
    flat.draw_png(&half, cell(0, 0, 4, 4)).unwrap();
    let flat = flat.shrunk(3, 3).unwrap();
    assert!(
        pixels(&flat).iter().all(|px| *px == [199, 100, 0, 128]),
        "{:?}",
        pixels(&flat)
    );
}

#[test]
fn a_color_behind_the_sheet_shows_only_through_what_is_transparent() {
    let shades = rgba(3, 1, |x, _| {
        [[200, 40, 0, 255], [255, 255, 255, 128], [9, 9, 9, 0]][x as usize]
    });
    let mut sheet = Sheet::new(4, 1);
    sheet.draw_png(&shades, cell(0, 0, 3, 1)).unwrap();
    sheet.over([128, 128, 128]);
    let gray = [128, 128, 128, 255];
    assert_eq!(
        pixels(&sheet),
        [[200, 40, 0, 255], [192, 192, 192, 255], gray, gray]
    );
    // Nothing is transparent any more, so another color changes nothing.
    sheet.over([255, 0, 0]);
    assert_eq!(pixels(&sheet)[3], gray);
}
