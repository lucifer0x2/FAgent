//! The icon in the menu bar or tray. macOS takes it as a template, so only its alpha counts there.
use crate::mark::{draw, MENU_BAR};
use tray_icon::Icon;

/// Points of a side.
const SIDE: u16 = 18;
/// Pixels of a point.
const SCALE: u16 = 2;

pub fn icon() -> Result<Icon, String> {
    let side = SIDE * SCALE;
    // Black on nothing, so it does not matter that the colors are multiplied by the alpha.
    let pixels = draw(&MENU_BAR, side);
    let rgba = pixels.data().iter().flat_map(|pixel| [0, 0, 0, pixel.a]);
    Icon::from_rgba_with_scale(rgba.collect(), side.into(), side.into(), SCALE.into())
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_system_takes_it() {
        assert!(super::icon().is_ok());
    }
}
