use std::path::PathBuf;

use objc2::{
    DefinedClass, MainThreadOnly, define_class, msg_send, rc::Retained, runtime::ProtocolObject,
};
use objc2_app_kit::{NSApplication, NSApplicationDelegate};
use objc2_foundation::{MainThreadMarker, NSArray, NSObject, NSObjectProtocol, NSString, NSURL};
use winit::event_loop::EventLoopProxy;

use crate::UserEvent;

struct Ivars {
    proxy: EventLoopProxy<UserEvent>,
}

define_class!(
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "TrifolaeApplicationDelegate"]
    #[ivars = Ivars]
    struct ApplicationDelegate;

    unsafe impl NSObjectProtocol for ApplicationDelegate {}

    unsafe impl NSApplicationDelegate for ApplicationDelegate {
        #[unsafe(method(application:openFiles:))]
        fn application_open_files(
            &self,
            _application: &NSApplication,
            filenames: &NSArray<NSString>,
        ) {
            let paths = filenames
                .iter()
                .map(|filename| PathBuf::from(filename.to_string()))
                .collect();
            let _ = self
                .ivars()
                .proxy
                .send_event(UserEvent::MacOpenFiles(paths));
        }

        #[unsafe(method(application:openURLs:))]
        fn application_open_urls(&self, _application: &NSApplication, urls: &NSArray<NSURL>) {
            let paths = urls
                .iter()
                .filter_map(|url| url.path())
                .map(|path| PathBuf::from(path.to_string()))
                .collect();
            let _ = self
                .ivars()
                .proxy
                .send_event(UserEvent::MacOpenFiles(paths));
        }
    }
);

pub(crate) struct OpenFilesDelegate(Retained<ApplicationDelegate>);

impl OpenFilesDelegate {
    pub(crate) fn install(proxy: EventLoopProxy<UserEvent>) -> Self {
        let marker = MainThreadMarker::new().expect("macOS application runs on the main thread");
        let delegate = ApplicationDelegate::alloc(marker).set_ivars(Ivars { proxy });
        // SAFETY: `NSObject`'s `init` selector initializes this declared class.
        let delegate: Retained<ApplicationDelegate> = unsafe { msg_send![super(delegate), init] };
        let application = NSApplication::sharedApplication(marker);
        application.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        Self(delegate)
    }
}
