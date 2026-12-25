//! Tray / menu-bar icon (`tray-icon` + its `muda` menus): Open window, a status line and
//! Quit. Menu clicks are forwarded to the winit loop through an `EventLoopProxy`, so a
//! hidden window still wakes the app.
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    Open,
    Quit,
}

pub struct Tray {
    _icon: TrayIcon,
    open: MenuId,
    quit: MenuId,
}

impl Tray {
    /// Must run on the main thread once the event loop runs (macOS: `StartCause::Init`).
    pub fn new(status: &str) -> Result<Self, String> {
        let open = MenuItem::new("Open window", true, None);
        let state = MenuItem::new(status, false, None);
        let quit = MenuItem::new("Quit FAgent spike", true, None);
        let menu = Menu::new();
        menu.append_items(&[&open, &state, &PredefinedMenuItem::separator(), &quit])
            .map_err(|e| e.to_string())?;
        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("FAgent desktop spike")
            .with_icon_templated(icon()?)
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self {
            _icon: icon,
            open: open.id().clone(),
            quit: quit.id().clone(),
        })
    }

    pub fn command(&self, event: &MenuEvent) -> Option<TrayCommand> {
        if event.id == self.open {
            Some(TrayCommand::Open)
        } else if event.id == self.quit {
            Some(TrayCommand::Quit)
        } else {
            None
        }
    }
}

/// A 32 px ring drawn in code (template image: only alpha matters on macOS).
fn icon() -> Result<Icon, String> {
    const N: u32 = 32;
    let mut rgba = Vec::with_capacity((N * N * 4) as usize);
    for y in 0..N {
        for x in 0..N {
            let (dx, dy) = (x as f32 - 15.5, y as f32 - 15.5);
            let r = (dx * dx + dy * dy).sqrt();
            let on = (9.0..14.0).contains(&r) || r < 4.0;
            rgba.extend_from_slice(&[0, 0, 0, if on { 255 } else { 0 }]);
        }
    }
    Icon::from_rgba(rgba, N, N).map_err(|e| e.to_string())
}
