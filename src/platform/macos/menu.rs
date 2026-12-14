use muda::{
    Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu,
    accelerator::{Key, KeyAccelerator, Modifiers},
};
use winit::event_loop::EventLoopProxy;

use crate::UserEvent;

pub(crate) struct MacMenu {
    _menu: Menu,
}

impl MacMenu {
    pub(crate) fn install(proxy: EventLoopProxy<UserEvent>) -> Result<Self, String> {
        let menu = Menu::new();

        let app_menu = Submenu::new("Trifolae", true);
        app_menu
            .append_items(&[
                &PredefinedMenuItem::about(Some("About Trifolae"), None),
                &PredefinedMenuItem::separator(),
                &PredefinedMenuItem::services(None),
                &PredefinedMenuItem::separator(),
                &PredefinedMenuItem::hide(None),
                &PredefinedMenuItem::hide_others(None),
                &PredefinedMenuItem::show_all(None),
                &PredefinedMenuItem::separator(),
                &PredefinedMenuItem::quit(None),
            ])
            .map_err(|error| error.to_string())?;
        menu.append(&app_menu).map_err(|error| error.to_string())?;

        let file_menu = Submenu::new("File", true);
        let export_item = MenuItem::with_id("trifolae.export", "Export…", true, None);
        let export_as_item = MenuItem::with_id("trifolae.export_as", "Export As…", true, None);
        export_item
            .set_key_accelerator(Some(KeyAccelerator::new(
                Modifiers::META,
                Key::Character("e".to_owned()),
            )))
            .map_err(|error| error.to_string())?;
        export_as_item
            .set_key_accelerator(Some(KeyAccelerator::new(
                Modifiers::META | Modifiers::SHIFT,
                Key::Character("e".to_owned()),
            )))
            .map_err(|error| error.to_string())?;
        let export_id = export_item.id().clone();
        let export_as_id = export_as_item.id().clone();
        file_menu
            .append_items(&[&export_item, &export_as_item])
            .map_err(|error| error.to_string())?;
        menu.append(&file_menu).map_err(|error| error.to_string())?;

        MenuEvent::set_event_handler(Some(move |event| {
            let action = if event.id == export_id {
                Some(UserEvent::MacExport)
            } else if event.id == export_as_id {
                Some(UserEvent::MacExportAs)
            } else {
                None
            };
            if let Some(action) = action {
                let _ = proxy.send_event(action);
            }
        }));
        menu.init_for_nsapp();

        Ok(Self { _menu: menu })
    }
}
