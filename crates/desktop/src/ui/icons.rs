//! The Material Symbols the shell draws, by their code point in the bundled subset: the Rounded
//! style, filled.

macro_rules! icons {
    ($($name:ident = $code:literal,)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Icon { $($name,)* }

        impl Icon {
            #[cfg(test)]
            pub const ALL: &'static [Icon] = &[$(Icon::$name,)*];

            pub fn glyph(self) -> char {
                match self { $(Icon::$name => $code,)* }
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
    Pan = '\u{e925}',
    Rectangle = '\u{eb54}',
    Remove = '\u{e15b}',
    Search = '\u{ef7a}',
    Select = '\u{f82f}',
    Settings = '\u{e8b8}',
    Sort = '\u{e164}',
    Tag = '\u{e9ef}',
    Title = '\u{e264}',
    Visibility = '\u{e8f4}',
}

impl Icon {
    /// Its share of the size it is asked for: one solid shape looks larger than the others.
    pub fn share(self) -> f32 {
        match self {
            Self::Rectangle => 0.84,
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
            _ => Self::Rectangle,
        }
    }
}
