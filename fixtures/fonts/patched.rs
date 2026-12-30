//! Fonts for tests that need what the bundled ones lack, made from the bundled Noto Sans (OFL) by
//! renaming tags in its tables. Never written to disk or drawn outside of tests.
#![allow(dead_code)] // Shared by independent test binaries.

const NOTO: &[u8] = include_bytes!("../../renderer/fonts/NotoSans.ttf");

fn u16_at(bytes: &[u8], at: usize) -> usize {
    usize::from(u16::from_be_bytes([bytes[at], bytes[at + 1]]))
}

fn table(bytes: &[u8], tag: &[u8; 4]) -> usize {
    let records = bytes[12..].as_chunks::<16>().0;
    let records = records.iter().take(u16_at(bytes, 4));
    let mut found = records.filter(|record| &record[..4] == tag);
    let record = found.next().expect("the font has the table");
    u32::from_be_bytes(record[8..12].try_into().unwrap()) as usize
}

/// Digits that are as wide as they look, until `tnum` makes them equal: `pnum`, which Noto Sans has
/// for them, is `calt` here, which is always on.
pub fn proportional_digits() -> Vec<u8> {
    let mut bytes = NOTO.to_vec();
    let gsub = table(&bytes, b"GSUB");
    let features = gsub + u16_at(&bytes, gsub + 6);
    let mut renamed = 0;
    for record in 0..u16_at(&bytes, features) {
        let at = features + 2 + 6 * record;
        if &bytes[at..at + 4] == b"pnum" {
            bytes[at..at + 4].copy_from_slice(b"calt");
            renamed += 1;
        }
    }
    assert!(renamed > 0);
    bytes
}

/// Axes `GRAD` 100..900:400, which is the weight, and `wdth` 62.5..100:100.
pub fn graded() -> Vec<u8> {
    let mut bytes = NOTO.to_vec();
    let fvar = table(&bytes, b"fvar");
    let axis = fvar + u16_at(&bytes, fvar + 4);
    assert_eq!(&bytes[axis..axis + 4], b"wght");
    bytes[axis..axis + 4].copy_from_slice(b"GRAD");
    bytes
}
