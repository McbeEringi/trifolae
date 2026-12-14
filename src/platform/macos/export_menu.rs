use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, rc::Retained, sel};
use objc2_app_kit::{NSApplication, NSEventModifierFlags, NSMenu, NSMenuItem};
use objc2_foundation::{MainThreadMarker, NSObject, NSObjectProtocol, ns_string};
use winit::event_loop::EventLoopProxy;

use crate::UserEvent;

struct Ivars {
    proxy: EventLoopProxy<UserEvent>,
}

define_class!(
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "TrifolaeExportMenuHandler"]
    #[ivars = Ivars]
    struct ExportMenuHandler;

    unsafe impl NSObjectProtocol for ExportMenuHandler {}

    impl ExportMenuHandler {
        #[unsafe(method(exportMesh:))]
        fn export_mesh(&self, _sender: &NSMenuItem) {
            let _ = self.ivars().proxy.send_event(UserEvent::MacExport);
        }

        #[unsafe(method(exportMeshAs:))]
        fn export_mesh_as(&self, _sender: &NSMenuItem) {
            let _ = self.ivars().proxy.send_event(UserEvent::MacExportAs);
        }
    }
);

pub(crate) struct ExportMenu {
    _handler: Retained<ExportMenuHandler>,
}

impl ExportMenu {
    pub(crate) fn install(proxy: EventLoopProxy<UserEvent>) -> Self {
        let marker = MainThreadMarker::new().expect("macOS application runs on the main thread");
        let application = NSApplication::sharedApplication(marker);
        let main_menu = application
            .mainMenu()
            .expect("winit creates a macOS menu bar");

        let file_menu = NSMenu::new(marker);
        file_menu.setTitle(ns_string!("File"));

        let file_item = NSMenuItem::new(marker);
        file_item.setTitle(ns_string!("File"));
        file_item.setSubmenu(Some(&file_menu));
        main_menu.addItem(&file_item);

        let handler = ExportMenuHandler::alloc(marker).set_ivars(Ivars { proxy });
        // SAFETY: `NSObject`'s `init` initializes this Objective-C action target.
        let handler: Retained<ExportMenuHandler> = unsafe { msg_send![super(handler), init] };

        let export = menu_item(marker, "Export…", "e", false, &handler);
        file_menu.addItem(&export);
        let export_as = menu_item(marker, "Export As…", "e", true, &handler);
        file_menu.addItem(&export_as);

        Self { _handler: handler }
    }
}

fn menu_item(
    marker: MainThreadMarker,
    title: &str,
    key: &str,
    shift: bool,
    handler: &ExportMenuHandler,
) -> Retained<NSMenuItem> {
    let title = objc2_foundation::NSString::from_str(title);
    let key = objc2_foundation::NSString::from_str(key);
    // SAFETY: The selectors match the methods implemented by `ExportMenuHandler`.
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            marker.alloc(),
            &title,
            Some(if shift {
                sel!(exportMeshAs:)
            } else {
                sel!(exportMesh:)
            }),
            &key,
        )
    };
    let mut modifiers = NSEventModifierFlags::Command;
    if shift {
        modifiers |= NSEventModifierFlags::Shift;
    }
    item.setKeyEquivalentModifierMask(modifiers);
    // SAFETY: The handler is retained in `ExportMenu` for the application's lifetime.
    unsafe { item.setTarget(Some(handler)) };
    item
}
