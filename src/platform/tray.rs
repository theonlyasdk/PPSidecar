use crate::config::DockMode;
use std::sync::{Arc, Mutex};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ToggleWindow,
    CycleDock,
    ToggleAutoCollapse,
    TogglePin,
    ToggleAutoHidePremiere,
    ToggleHideToTray,
    ToggleStartup,
    Quit,
}

pub struct TrayHandles {
    _tray: TrayIcon,
    dock_item: MenuItem,
    collapse_item: CheckMenuItem,
    pin_item: CheckMenuItem,
    autohide_item: CheckMenuItem,
    hide_to_tray_item: CheckMenuItem,
    startup_item: CheckMenuItem,
}

// TrayIcon holds non-Send handles on some platforms, but on Windows it is safe to store
// behind a Mutex on the UI thread / event callbacks.
unsafe impl Send for TrayHandles {}
unsafe impl Sync for TrayHandles {}

impl TrayHandles {
    pub fn sync_dock(&self, mode: DockMode) {
        self.dock_item.set_text(mode.menu_label());
    }

    pub fn sync_collapse(&self, checked: bool) {
        self.collapse_item.set_checked(checked);
    }

    pub fn sync_pin(&self, checked: bool) {
        self.pin_item.set_checked(checked);
    }

    pub fn sync_autohide(&self, checked: bool) {
        self.autohide_item.set_checked(checked);
    }

    pub fn sync_hide_to_tray(&self, checked: bool) {
        self.hide_to_tray_item.set_checked(checked);
    }

    pub fn sync_startup(&self, checked: bool) {
        self.startup_item.set_checked(checked);
    }
}

fn build_tray_icon() -> Option<Icon> {
    let png_bytes = include_bytes!("../../assets/icon.png");
    if let Ok(decoded) = rune::image::png_rgba8(png_bytes) {
        let w = decoded.width();
        let h = decoded.height();
        if let Ok(icon) = Icon::from_rgba(decoded.into_raw(), w, h) {
            return Some(icon);
        }
    }
    let mut rgba = vec![0u8; 16 * 16 * 4];
    for px in rgba.as_chunks_mut::<4>().0 {
        px.copy_from_slice(&[0x3b, 0x82, 0xf6, 0xff]);
    }
    Icon::from_rgba(rgba, 16, 16).ok()
}

pub fn init_tray(
    dock_mode: DockMode,
    auto_collapse: bool,
    pinned: bool,
    auto_hide_premiere: bool,
    hide_to_tray: bool,
    startup: bool,
    on_action: impl Fn(TrayAction) + Send + Sync + 'static,
) -> Option<Arc<Mutex<TrayHandles>>> {
    let toggle_item = MenuItem::with_id("toggle", "Show / Hide", true, None);
    let dock_item = MenuItem::with_id("dock", dock_mode.menu_label(), true, None);
    let collapse_item = CheckMenuItem::with_id("collapse", "Auto-collapse", true, auto_collapse, None);
    let pin_item = CheckMenuItem::with_id("pin", "Always on top", true, pinned, None);
    let autohide_item = CheckMenuItem::with_id(
        "autohide",
        "Auto-hide with Premiere",
        true,
        auto_hide_premiere,
        None,
    );
    let hide_to_tray_item = CheckMenuItem::with_id(
        "hide_to_tray",
        "Auto-hide to tray",
        true,
        hide_to_tray,
        None,
    );
    let startup_item = CheckMenuItem::with_id("startup", "Open at startup", true, startup, None);
    let quit_item = MenuItem::with_id("quit", "Quit", true, None);

    let sep1 = PredefinedMenuItem::separator();
    let sep2 = PredefinedMenuItem::separator();

    let menu = Menu::new();
    let _ = menu.append_items(&[
        &toggle_item,
        &sep1,
        &dock_item,
        &collapse_item,
        &pin_item,
        &autohide_item,
        &hide_to_tray_item,
        &startup_item,
        &sep2,
        &quit_item,
    ]);

    let mut builder = TrayIconBuilder::new()
        .with_tooltip("PPSidecar")
        .with_menu(Box::new(menu));
    if let Some(icon) = build_tray_icon() {
        builder = builder.with_icon(icon);
    }
    let tray = builder.build().ok()?;

    let action_cb = Arc::new(on_action);
    let menu_cb = action_cb.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |ev: MenuEvent| {
        let act = match ev.id.as_ref() {
            "toggle" => Some(TrayAction::ToggleWindow),
            "dock" => Some(TrayAction::CycleDock),
            "collapse" => Some(TrayAction::ToggleAutoCollapse),
            "pin" => Some(TrayAction::TogglePin),
            "autohide" => Some(TrayAction::ToggleAutoHidePremiere),
            "hide_to_tray" => Some(TrayAction::ToggleHideToTray),
            "startup" => Some(TrayAction::ToggleStartup),
            "quit" => Some(TrayAction::Quit),
            _ => None,
        };
        if let Some(a) = act {
            menu_cb(a);
        }
    })));

    TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = ev
        {
            action_cb(TrayAction::ToggleWindow);
        }
    }));

    Some(Arc::new(Mutex::new(TrayHandles {
        _tray: tray,
        dock_item,
        collapse_item,
        pin_item,
        autohide_item,
        hide_to_tray_item,
        startup_item,
    })))
}
