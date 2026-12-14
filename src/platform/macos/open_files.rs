use std::path::PathBuf;

use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, rc::Retained, sel};
use objc2_foundation::{
    MainThreadMarker, NSAppleEventDescriptor, NSAppleEventManager, NSNotification,
    NSNotificationCenter, NSObject, NSObjectProtocol, NSString,
};
use winit::event_loop::EventLoopProxy;

use crate::app::UserEvent;

const CORE_EVENT_CLASS: u32 = u32::from_be_bytes(*b"aevt");
const OPEN_DOCUMENTS_EVENT_ID: u32 = u32::from_be_bytes(*b"odoc");
const DIRECT_OBJECT_KEY: u32 = u32::from_be_bytes(*b"----");
const FILE_URL_DESCRIPTOR_TYPE: u32 = u32::from_be_bytes(*b"furl");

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
        #[unsafe(method(applicationWillFinishLaunching:))]
        fn application_will_finish_launching(&self, _notification: &NSNotification) {
            eprintln!("[mac-open] registering Apple Event handler before first open event");
            let manager = NSAppleEventManager::sharedAppleEventManager();
            // SAFETY: The selector matches `handle_event`; the handler remains retained by
            // `OpenFilesHandler` for the entire application lifetime.
            let _: () = unsafe {
                msg_send![&*manager,
                    setEventHandler: self,
                    andSelector: sel!(handleEvent:withReplyEvent:),
                    forEventClass: CORE_EVENT_CLASS,
                    andEventID: OPEN_DOCUMENTS_EVENT_ID,
                ]
            };
        }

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
    _notification_center: Retained<NSNotificationCenter>,
}

impl OpenFilesHandler {
    pub(crate) fn install(proxy: EventLoopProxy<UserEvent>) -> Self {
        let marker = MainThreadMarker::new().expect("macOS application runs on the main thread");
        let handler = OpenFilesAppleEventHandler::alloc(marker).set_ivars(Ivars { proxy });
        // SAFETY: `NSObject`'s `init` selector initializes this declared class.
        let handler: Retained<OpenFilesAppleEventHandler> =
            unsafe { msg_send![super(handler), init] };
        let notification_center = NSNotificationCenter::defaultCenter();
        let notification_name = NSString::from_str("NSApplicationWillFinishLaunchingNotification");
        // SAFETY: The observer implements `applicationWillFinishLaunching:` and is retained
        // in `OpenFilesHandler` for the application lifetime.
        unsafe {
            notification_center.addObserver_selector_name_object(
                &*handler,
                sel!(applicationWillFinishLaunching:),
                Some(&notification_name),
                None,
            );
        }
        Self { _handler: handler, _notification_center: notification_center }
    }
}

fn paths_from_open_event(event: &NSAppleEventDescriptor) -> Vec<PathBuf> {
    // `paramDescriptorForKeyword:` is gated behind objc2-core-services. Its Objective-C ABI
    // takes an unsigned four-character code and returns a retained descriptor.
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
    // Finder may send aliases instead of `typeFileURL`; coerce before reading the URL.
    let file_url_descriptor: Option<Retained<NSAppleEventDescriptor>> = unsafe {
        msg_send![descriptor, coerceToDescriptorType: FILE_URL_DESCRIPTOR_TYPE]
    };
    file_url_descriptor
        .as_deref()
        .and_then(NSAppleEventDescriptor::fileURLValue)
        .and_then(|url| url.path())
        .map(|path| PathBuf::from(path.to_string()))
}
