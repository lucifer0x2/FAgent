//! Where the baseline of a line box is on screens of several scales.
mod support;
use fagent_text::Font;
use support::*;

const LATO: &[u8] = include_bytes!("../../../fixtures/fonts/Lato-Regular.ttf");

/// Read from the pixels of Chrome 156 on macOS, with `--force-device-scale-factor`: device px from
/// the top of a line box to its baseline. At 2x, twice the value of 1x would be off for half of them.
#[test]
fn baselines_are_where_chrome_has_them_on_a_screen_of_that_scale() {
    const SCALES: [f64; 4] = [1.0, 1.5, 2.0, 3.0];
    let noto = [
        (10.0, 10.0, [9.0, 13.0, 17.0, 26.0]),
        (12.0, 12.0, [10.0, 16.0, 21.0, 31.0]),
        (13.0, 18.0, [14.0, 21.0, 28.0, 42.0]),
        (15.0, 18.0, [15.0, 22.0, 29.0, 44.0]),
        (16.0, 24.0, [18.0, 27.0, 36.0, 54.0]),
        (24.0, 34.0, [26.0, 39.0, 52.0, 79.0]),
        (46.0, 55.0, [45.0, 68.0, 90.0, 136.0]),
    ];
    let lato = [
        (10.0, 10.0, [9.0, 13.0, 18.0, 27.0]),
        (12.0, 12.0, [10.0, 16.0, 21.0, 32.0]),
        (13.0, 18.0, [14.0, 21.0, 28.0, 42.0]),
        (15.0, 18.0, [15.0, 22.0, 30.0, 44.0]),
        (16.0, 24.0, [18.0, 27.0, 36.0, 54.0]),
        (24.0, 34.0, [26.0, 39.0, 52.0, 79.0]),
        (46.0, 55.0, [45.0, 67.0, 90.0, 136.0]),
    ];
    let lato_font = Font::from_bytes(LATO, &hash(LATO)).unwrap();
    for (name, font, table) in [("Noto", font(), noto), ("Lato", lato_font, lato)] {
        for (size, line_height, expected) in table {
            let line = font.line_extents(size).unwrap();
            let found = SCALES.map(|scale| line.baseline(line_height, scale));
            assert_eq!(found, expected, "{name} {size}/{line_height}");
        }
    }
}

/// Layout stays that of a 1x screen, also for line heights right beside a whole number.
#[test]
fn at_scale_1_it_is_the_baseline_of_the_layout() {
    let (font, fonts) = (font(), set());
    for half in 2..160u8 {
        let size = f32::from(half) / 2.0;
        let whole = (size * 1.4).round();
        for line_height in [size, whole, whole.next_down(), whole.next_up(), whole + 0.5] {
            let metrics = font.metrics(size).unwrap();
            let (ascent, descent) = (f64::from(metrics.ascent), f64::from(metrics.descent));
            let expected = ascent + ((f64::from(line_height) - ascent - descent) / 2.0).floor();
            let line = font.line_extents(size).unwrap();
            assert_eq!(line.baseline(line_height, 1.0), expected);
            let mut request = request("H");
            (request.font_size, request.line_height) = (size, line_height);
            let measured = fonts.measure(&request).unwrap();
            assert_eq!(f64::from(measured.lines[0].y), expected);
        }
    }
}
