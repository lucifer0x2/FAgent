//! How a text is set: size, letter spacing, OpenType features and the axes of its font. Everything
//! that is kept of a shaped line or an outline is kept for one of these.
use fagent_layout::{SceneNode, Tags};

/// Faces one font keeps ready, and as many as one picture has. Most fonts are set in one or two ways.
const MOST: usize = 64;

/// The setting of a text, as a key. The numbers of the last two are never used again for others.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Setting {
    /// Bits of the font size.
    size: u32,
    /// Bits of the letter spacing.
    spacing: u32,
    /// Of its [`Face`].
    face: u32,
    /// Of the first face with the same axes: features change which glyphs there are, but not how one
    /// looks.
    axes: u32,
}

/// What decides about an outline, besides the glyph: optical size varies outlines.
pub(crate) type Shape = (u32, u32);

impl Setting {
    pub fn size(self) -> f32 {
        f32::from_bits(self.size)
    }

    pub fn spacing(self) -> f32 {
        f32::from_bits(self.spacing)
    }

    pub fn shape(self) -> Shape {
        (self.size, self.axes)
    }
}

struct Face {
    number: u32,
    /// The picture that had it last.
    picture: u64,
    axes: u32,
    features: Tags<u16>,
    variations: Tags<f32>,
    font: fagent_text::Font,
}

/// A font in every way that texts set it.
pub(crate) struct Faces {
    /// As the manifest has it, number 0.
    plain: fagent_text::Font,
    set: Vec<Face>,
    last: u32,
    picture: u64,
}

impl Faces {
    pub fn new(plain: fagent_text::Font) -> Self {
        Self {
            plain,
            set: Vec::new(),
            last: 0,
            picture: 0,
        }
    }

    /// As the manifest has it.
    #[cfg(feature = "cpu")]
    pub fn plain(&self) -> &fagent_text::Font {
        &self.plain
    }

    /// Beyond [`MOST`], those that the last two pictures did not have are forgotten.
    pub fn start_picture(&mut self) {
        if self.set.len() > MOST {
            self.set.retain(|face| face.picture + 1 >= self.picture);
        }
        self.picture += 1;
    }

    pub fn font(&self, setting: Setting) -> &fagent_text::Font {
        let set = self.set.iter().find(|face| face.number == setting.face);
        set.map_or(&self.plain, |face| &face.font)
    }

    pub fn setting(&mut self, n: &SceneNode) -> Setting {
        let (face, axes) = match (n.font_features.as_deref(), n.font_variations.as_deref()) {
            (None, None) => (0, 0),
            (features, variations) => self.numbers(
                features.unwrap_or(&Tags::new()),
                variations.unwrap_or(&Tags::new()),
            ),
        };
        Setting {
            size: n.font_size.to_bits(),
            spacing: n.letter_spacing.to_bits(),
            face,
            axes,
        }
    }

    fn numbers(&mut self, features: &Tags<u16>, variations: &Tags<f32>) -> (u32, u32) {
        let same = |face: &&mut Face| face.features == *features && face.variations == *variations;
        if let Some(known) = self.set.iter_mut().find(same) {
            known.picture = self.picture;
            return (known.number, known.axes);
        }
        self.last += 1;
        let number = self.last;
        let alike = self.set.iter().find(|face| face.variations == *variations);
        let axes = match variations.is_empty() {
            true => 0,
            false => alike.map_or(number, |face| face.axes),
        };
        self.set.push(Face {
            number,
            picture: self.picture,
            axes,
            features: features.clone(),
            variations: variations.clone(),
            font: self.plain.typed(features, variations),
        });
        (number, axes)
    }
}
