//! macOS: files Finder asks Novaplot to open. A double-click on a `.novaplot` file, "Open With",
//! a drop on the Dock icon and files from AirDrop or Mail arrive as an open-documents Apple
//! Event (`kAEOpenDocuments`), not as command-line arguments. winit does not handle it, so
//! without a handler AppKit answers with "Novaplot cannot open files in this format".
//!
//! The handler is installed before the event loop starts and again when the application is
//! about to finish launching (NSApplication installs its own default handlers before that
//! moment, which would replace an earlier one), so the event that launched Novaplot is caught
//! too. It passes the files to [`novaplot_gui::push_os_open`].

// Objective-C calls: the selectors and argument types below follow Apple's documentation of
// NSAppleEventManager and NSAppleEventDescriptor.
#![allow(unsafe_code)]

use std::path::PathBuf;

use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{ClassType, DeclaredClass, declare_class, msg_send, msg_send_id, mutability, sel};
use objc2_app_kit::NSApplicationWillFinishLaunchingNotification;
use objc2_foundation::{
    NSAppleEventDescriptor, NSAppleEventManager, NSNotification, NSNotificationCenter,
};

/// A four-character code of the Apple Event Manager.
const fn four_cc(code: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*code)
}

/// `kCoreEventClass`.
const CORE_EVENT_CLASS: u32 = four_cc(b"aevt");
/// `kAEOpenDocuments`.
const OPEN_DOCUMENTS: u32 = four_cc(b"odoc");
/// `keyDirectObject`: the list of files in an open-documents event.
const DIRECT_OBJECT: u32 = four_cc(b"----");

declare_class!(
    /// Receives the open-documents event and the will-finish-launching notification.
    struct OpenDocumentsHandler;

    unsafe impl ClassType for OpenDocumentsHandler {
        type Super = NSObject;
        type Mutability = mutability::InteriorMutable;
        const NAME: &'static str = "NovaplotOpenDocumentsHandler";
    }

    impl DeclaredClass for OpenDocumentsHandler {}

    unsafe impl OpenDocumentsHandler {
        #[method(handleOpenDocuments:withReplyEvent:)]
        fn handle_open_documents(
            &self,
            event: &NSAppleEventDescriptor,
            _reply: &NSAppleEventDescriptor,
        ) {
            novaplot_gui::push_os_open(file_paths(event));
        }

        #[method(applicationWillFinishLaunching:)]
        fn will_finish_launching(&self, _notification: &NSNotification) {
            self.install();
        }
    }
);

impl OpenDocumentsHandler {
    fn new() -> Retained<Self> {
        let this = Self::alloc().set_ivars(());
        // SAFETY: `init` of NSObject on a freshly allocated object.
        unsafe { msg_send_id![super(this), init] }
    }

    /// Makes this object the handler of open-documents events.
    fn install(&self) {
        // SAFETY: `setEventHandler:andSelector:forEventClass:andEventID:` takes an object, a
        // selector with the signature of `handle_open_documents` and two `FourCharCode`s. The
        // handler lives as long as the process (see `install`).
        unsafe {
            let manager = NSAppleEventManager::sharedAppleEventManager();
            let _: () = msg_send![
                &*manager,
                setEventHandler: self,
                andSelector: sel!(handleOpenDocuments:withReplyEvent:),
                forEventClass: CORE_EVENT_CLASS,
                andEventID: OPEN_DOCUMENTS,
            ];
        }
    }
}

/// The files of an open-documents event: each item of its direct object as a file URL.
fn file_paths(event: &NSAppleEventDescriptor) -> Vec<PathBuf> {
    // SAFETY: `paramDescriptorForKeyword:` takes an `AEKeyword` (`FourCharCode`) and returns
    // a descriptor or nil; the other calls are typed bindings on that descriptor.
    unsafe {
        let direct: Option<Retained<NSAppleEventDescriptor>> =
            msg_send_id![event, paramDescriptorForKeyword: DIRECT_OBJECT];
        let Some(direct) = direct else {
            return Vec::new();
        };
        let n = direct.numberOfItems();
        // A single file may come as the descriptor itself rather than a list of one.
        let items: Vec<Retained<NSAppleEventDescriptor>> = if n > 0 {
            (1..=n)
                .filter_map(|i| direct.descriptorAtIndex(i))
                .collect()
        } else {
            vec![direct]
        };
        items
            .iter()
            .filter_map(|item| item.fileURLValue())
            .filter_map(|url| url.path())
            .map(|path| PathBuf::from(path.to_string()))
            .collect()
    }
}

/// Installs the open-documents handler: now, and again when NSApplication is about to finish
/// launching. Call on the main thread before the event loop starts.
pub fn install() {
    let handler = OpenDocumentsHandler::new();
    handler.install();
    // SAFETY: the observer is an object with a method for the selector, which takes the
    // notification; the notification name is a static of AppKit.
    unsafe {
        NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
            &handler,
            sel!(applicationWillFinishLaunching:),
            Some(NSApplicationWillFinishLaunchingNotification),
            None,
        );
    }
    // Neither the Apple Event Manager nor the notification center keeps the handler alive.
    std::mem::forget(handler);
}
