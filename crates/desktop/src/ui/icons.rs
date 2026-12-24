//! The Material Symbols the shell draws, by their code point in the bundled subsets.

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
    Computer = '\u{e31e}',
    ContentCopy = '\u{e14d}',
    CropSquare = '\u{e3c6}',
    Database = '\u{f20e}',
    Description = '\u{e873}',
    DockToRight = '\u{f7e4}',
    Download = '\u{f090}',
    ExpandLess = '\u{e5ce}',
    ExpandMore = '\u{e5cf}',
    FitScreen = '\u{ea10}',
    Fullscreen = '\u{e5d0}',
    GridView = '\u{e9b0}',
    Layers = '\u{e53b}',
    Link = '\u{e250}',
    Memory = '\u{e322}',
    Pan = '\u{e925}',
    Remove = '\u{e15b}',
    Search = '\u{e8b6}',
    Select = '\u{f82f}',
    Settings = '\u{e8b8}',
    Sort = '\u{e164}',
    Tag = '\u{e9ef}',
    Title = '\u{e264}',
    Visibility = '\u{e8f4}',
}
