//! The variation axes of font files, which a commit needs to know (`fontVariations`). Imports
//! record them; fonts imported before that get them on read, like the sizes of images (no
//! migration). A file that cannot be read has none that are known.
use crate::{Font, FontAxis};
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
};

type Axes = Option<Vec<FontAxis>>;

/// `Some` and empty for a static face.
pub(crate) fn axes(bytes: &[u8]) -> Axes {
    let axes = fagent_text::axes(bytes).ok()?.into_iter();
    let axis = |(tag, [min, default, max]): (String, [f32; 3])| FontAxis {
        tag,
        min,
        default,
        max,
    };
    Some(axes.map(axis).collect())
}

/// Fills the axes of each ready font stored without them. `read` returns the font's file; axes
/// are cached by content hash, which names immutable bytes.
pub(crate) fn fill_missing(fonts: &mut [Font], mut read: impl FnMut(&Font) -> Option<Vec<u8>>) {
    static KNOWN: OnceLock<Mutex<HashMap<String, Axes>>> = OnceLock::new();
    let known = KNOWN.get_or_init(Default::default);
    for font in fonts {
        let Some(hash) = font.content_hash.as_ref().filter(|_| font.axes.is_none()) else {
            continue;
        };
        if font.status != "ready" {
            continue;
        }
        let cached = known.lock().ok().and_then(|map| map.get(hash).cloned());
        let found = match cached {
            Some(found) => found,
            None => {
                let found = match font.bundled_id {
                    Some(_) => axes(crate::bundle::BUNDLED_FONT),
                    None => match read(font) {
                        Some(bytes) => axes(&bytes),
                        None => continue,
                    },
                };
                if let Ok(mut map) = known.lock() {
                    if map.len() >= 4096 {
                        map.clear();
                    }
                    map.insert(hash.clone(), found.clone());
                }
                found
            }
        };
        font.axes = found;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn font(hash: &str) -> Font {
        serde_json::from_value(serde_json::json!({"id":"f","family":"F","weight":400,
            "style":"normal","assetId":"a","contentHash":hash,"status":"ready"}))
        .unwrap()
    }

    #[test]
    fn a_font_stored_without_axes_gets_them_from_its_file_once() {
        let mut fonts = [font("old variable font")];
        let mut reads = 0;
        for _ in 0..2 {
            fonts[0].axes = None;
            fill_missing(&mut fonts, |_| {
                reads += 1;
                Some(crate::bundle::BUNDLED_FONT.to_vec())
            });
            let axes = fonts[0].axes.as_ref().unwrap();
            let tags: Vec<&str> = axes.iter().map(|axis| axis.tag.as_str()).collect();
            assert_eq!(tags, ["wght", "wdth"]);
            assert_eq!((axes[1].min, axes[1].max), (62.5, 100.0));
        }
        assert_eq!(reads, 1);

        // Its own record wins, and a file that is no font says nothing.
        fonts[0].axes = Some(Vec::new());
        fill_missing(&mut fonts, |_| panic!("they are known"));
        let mut broken = [font("no font")];
        fill_missing(&mut broken, |_| Some(b"nothing".to_vec()));
        assert_eq!(broken[0].axes, None);
        let mut missing = [font("missing")];
        missing[0].status = "missing".into();
        fill_missing(&mut missing, |_| panic!("there is no file"));
    }
}
