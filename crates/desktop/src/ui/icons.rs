//! The icons the shell draws: Material Symbols, by their code point in the bundled subset (the
//! Rounded style, filled), and those that are drawn from an outline.
use super::outlines::{self, Outline};

/// What an icon is drawn from.
pub enum Source {
    /// The symbol font has it.
    Glyph(char),
    Outline(&'static Outline),
}

macro_rules! icons {
    ($($glyph:ident = $code:literal,)*; $($drawn:ident = $outline:path,)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Icon {
            $($glyph,)*
            $($drawn,)*
        }

        impl Icon {
            #[cfg(test)]
            pub const ALL: &'static [Icon] = &[$(Icon::$glyph,)* $(Icon::$drawn,)*];

            pub fn source(self) -> Source {
                match self {
                    $(Icon::$glyph => Source::Glyph($code),)*
                    $(Icon::$drawn => Source::Outline(&$outline),)*
                }
            }
        }
    };
}

icons! {
    Add = '\u{e145}',
    Animation = '\u{e71c}',
    ArrowForward = '\u{e5c8}',
    Bolt = '\u{ea0b}',
    ChevronRight = '\u{e5cc}',
    Close = '\u{e5cd}',
    Computer = '\u{e30a}',
    ContentCopy = '\u{e14d}',
    Database = '\u{f20e}',
    Description = '\u{e873}',
    DockToLeft = '\u{f7e5}',
    Download = '\u{f090}',
    ExpandLess = '\u{e5ce}',
    ExpandMore = '\u{e5cf}',
    FitScreen = '\u{ea10}',
    Fullscreen = '\u{e5d0}',
    GridView = '\u{e9b0}',
    Image = '\u{e3f4}',
    Layers = '\u{e53b}',
    Link = '\u{e250}',
    Memory = '\u{e322}',
    Rectangle = '\u{eb54}',
    Remove = '\u{e15b}',
    Search = '\u{ef7a}',
    Select = '\u{f82f}',
    Settings = '\u{e8b8}',
    Sort = '\u{e164}',
    Tag = '\u{e9ef}',
    Title = '\u{e264}',
    Visibility = '\u{e8f4}',
    ;
    Code = outlines::CODE,
    Hand = outlines::HAND,
    Mask = outlines::MASK,
    Shapes = outlines::SHAPES,
}

impl Icon {
    /// Its share of the size it is asked for: one solid shape looks larger than the others.
    pub fn share(self) -> f32 {
        match self {
            Self::Rectangle => 0.84,
            // Its outline has no room around it, as glyphs do.
            Self::Hand => 0.8,
            // It reaches further out than the symbols of the other layers.
            Self::Shapes => 0.9,
            _ => 1.0,
        }
    }

    /// What stands for a node of this kind.
    pub fn of_kind(kind: &str) -> Self {
        match kind {
            "frame" | "group" | "page" => Self::Tag,
            "text" => Self::Title,
            // Four parts of one shape, as design tools mark a component.
            "instance" => Self::GridView,
            "image" => Self::Image,
            "vector" => Self::Shapes,
            _ => Self::Rectangle,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Icon;

    #[test]
    fn a_vector_has_a_symbol_of_its_own() {
        let kinds = ["frame", "text", "instance", "image", "rectangle"];
        assert_eq!(Icon::of_kind("vector"), Icon::Shapes);
        assert!(kinds.iter().all(|kind| Icon::of_kind(kind) != Icon::Shapes));
    }
}
