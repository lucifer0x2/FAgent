use super::*;
use fagent_paint_core::Cell;

fn noise(width: u32, height: u32) -> Sheet {
    let mut seed = 7_u32;
    let data: Vec<u8> = std::iter::repeat_with(|| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 24) as u8
    })
    .take((width * height * 3) as usize)
    .collect();
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, width, height);
    encoder.set_color(png::ColorType::Rgb);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&data).unwrap();
    writer.finish().unwrap();
    let mut sheet = Sheet::new(width, height);
    let cell = Cell {
        x: 0,
        y: 0,
        width,
        height,
    };
    sheet.draw_png(&png, cell).unwrap();
    sheet
}

#[test]
fn a_preview_over_the_byte_limit_is_reduced_until_it_fits() {
    let large = encode(&noise(1200, 900)).unwrap();
    assert!(large.png.len() <= MAX_BYTES, "{} bytes", large.png.len());
    // Noise takes about three bytes a pixel: 3.1 MiB at first, under 1.8 MiB one step down.
    assert_eq!((large.size, large.factor), ((900, 675), 0.75));

    let small = encode(&noise(600, 400)).unwrap();
    assert!(small.png.len() > 600 * 400 * 2);
    assert_eq!((small.size, small.factor), ((600, 400), 1.0));
}
