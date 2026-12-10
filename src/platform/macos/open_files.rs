use std::path::PathBuf;

use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, rc::Retained, sel};
use objc2_foundation::{
    MainThreadMarker, NSAppleEventDescriptor, NSAppleEventManager, NSObject, NSObjectProtocol,
};
use winit::event_loop::EventLoopProxy;

use crate::UserEvent;

const CORE_EVENT_CLASS: u32 = u32::from_be_bytes(*b"aevt");
const OPEN_DOCUMENTS_EVENT_ID: u32 = u32::from_be_bytes(*b"odoc");
const DIRECT_OBJECT_KEY: u32 = u32::from_be_bytes(*b"----");

struct Ivars {
    proxy: EventLoopProxy<UserEvent>,
}

define_class!(
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "TrifolaeOpenFilesAppleEventHandler"]
    #[ivars = Ivars]
    struct OpenFilesAppleEventHandler;

    unsafe impl NSObjectProtocol for OpenFilesAppleEventHandler {}

    impl OpenFilesAppleEventHandler {
        #[unsafe(method(handleEvent:withReplyEvent:))]
        fn handle_event(
            &self,
            event: &NSAppleEventDescriptor,
            _reply: &NSAppleEventDescriptor,
        ) {
            eprintln!("[mac-open] received open-documents Apple Event");
            let paths = paths_from_open_event(event);
            eprintln!("[mac-open] parsed {} path(s): {paths:?}", paths.len());
            if !paths.is_empty() {
                if let Err(error) = self.ivars().proxy.send_event(UserEvent::MacOpenFiles(paths)) {
                    eprintln!("[mac-open] could not queue file-open event: {error}");
                }
            }
        }
    }
);

pub(crate) struct OpenFilesHandler {
    _handler: Retained<OpenFilesAppleEventHandler>,
    _manager: Retained<NSAppleEventManager>,
}

impl OpenFilesHandler {
    pub(crate) fn install(proxy: EventLoopProxy<UserEvent>) -> Self {
        let marker = MainThreadMarker::new().expect("macOS application runs on the main thread");
        let handler = OpenFilesAppleEventHandler::alloc(marker).set_ivars(Ivars { proxy });
        // SAFETY: `NSObject`'s `init` selector initializes this declared class.
        let handler: Retained<OpenFilesAppleEventHandler> =
            unsafe { msg_send![super(handler), init] };
        let manager = NSAppleEventManager::sharedAppleEventManager();
        // SAFETY: The selector matches `handle_event`; the event class and ID are Apple Event
        // four-character codes, and both objects remain retained for the registration lifetime.
        let _: () = unsafe {
            msg_send![&*manager,
                setEventHandler: &*handler
                andSelector: sel!(handleEvent:withReplyEvent:)
                forEventClass: CORE_EVENT_CLASS
                andEventID: OPEN_DOCUMENTS_EVENT_ID
            ]
        };
        Self {
            _handler: handler,
            _manager: manager,
        }
    }
}

fn paths_from_open_event(event: &NSAppleEventDescriptor) -> Vec<PathBuf> {
    // `paramDescriptorForKeyword:` is gated behind objc2-core-services in objc2-foundation.
    // Its Objective-C ABI is an unsigned four-character code and returns a retained descriptor.
    let direct_object: Option<Retained<NSAppleEventDescriptor>> =
        unsafe { msg_send![event, paramDescriptorForKeyword: DIRECT_OBJECT_KEY] };
    let Some(direct_object) = direct_object else {
        eprintln!("[mac-open] Apple Event has no direct object");
        return Vec::new();
    };

    if let Some(path) = path_from_descriptor(&direct_object) {
        return vec![path];
    }

    let item_count = direct_object.numberOfItems();
    eprintln!("[mac-open] direct object contains {item_count} item(s)");
    (0..item_count)
        .filter_map(|index| direct_object.descriptorAtIndex(index))
        .filter_map(|descriptor| path_from_descriptor(&descriptor))
        .collect()
}

fn path_from_descriptor(descriptor: &NSAppleEventDescriptor) -> Option<PathBuf> {
    descriptor
        .fileURLValue()
        .and_then(|url| url.path())
        .map(|path| PathBuf::from(path.to_string()))
}
