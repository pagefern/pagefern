//! Files the desktop asks Pagefern to open.
//!
//! Paths arrive from the command line at start-up and, on macOS, from
//! Finder: double-clicking a PDF, dropping one on the Dock icon or using
//! "Open With". Finder doesn't pass files as arguments; it sends an "open
//! documents" Apple Event, both when it launches the app and when the app
//! is already running. Every source puts paths in one queue, and the app
//! takes them on its next frame.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Mutex;

static PENDING: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
/// The running app's context, woken when a request arrives between frames.
static WAKE: Mutex<Option<egui::Context>> = Mutex::new(None);

/// Queues files to open and wakes the app.
pub fn push(paths: Vec<PathBuf>) {
    if paths.is_empty() {
        return;
    }
    PENDING.lock().unwrap_or_else(|e| e.into_inner()).extend(paths);
    if let Some(ctx) = WAKE.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        ctx.request_repaint();
    }
}

/// Takes everything queued so far, oldest first.
pub fn take() -> Vec<PathBuf> {
    std::mem::take(&mut *PENDING.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Lets requests that arrive while the app waits for input wake it.
pub fn wake_with(ctx: &egui::Context) {
    *WAKE.lock().unwrap_or_else(|e| e.into_inner()) = Some(ctx.clone());
}

/// The files named on the command line. Older macOS versions add a
/// `-psn_…` process serial number when Finder launches an app; it isn't a
/// file.
pub fn paths_from_args(args: impl IntoIterator<Item = OsString>) -> Vec<PathBuf> {
    args.into_iter()
        .filter(|a| !a.to_string_lossy().starts_with("-psn_"))
        .map(PathBuf::from)
        .collect()
}

/// Starts listening for the desktop's open requests. Call it on the main
/// thread before the event loop starts.
pub fn listen() {
    #[cfg(target_os = "macos")]
    mac::listen();
}

#[cfg(target_os = "macos")]
mod mac {
    //! AppKit installs its own "open documents" handler while the app
    //! finishes launching, and sends launch files right after. Apple's
    //! advice is to install your own handler in "will finish launching",
    //! which replaces AppKit's and still comes before the first event. So
    //! this watches for that notification, then installs the handler.

    use std::path::PathBuf;

    use objc2::rc::Retained;
    use objc2::runtime::NSObject;
    use objc2::{declare_class, msg_send, msg_send_id, mutability, sel, ClassType, DeclaredClass};
    use objc2_foundation::{
        MainThreadMarker, NSAppleEventDescriptor, NSAppleEventManager, NSNotification, NSNotificationCenter,
        NSString,
    };

    /// 'aevt', 'odoc' and '----' (the direct object), as four-char codes.
    const CORE_EVENT_CLASS: u32 = u32::from_be_bytes(*b"aevt");
    const OPEN_DOCUMENTS: u32 = u32::from_be_bytes(*b"odoc");
    const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");

    declare_class!(
        struct OpenHandler;

        // SAFETY: NSObject has no subclassing requirements, and OpenHandler
        // doesn't implement Drop.
        unsafe impl ClassType for OpenHandler {
            type Super = NSObject;
            type Mutability = mutability::MainThreadOnly;
            const NAME: &'static str = "PagefernOpenHandler";
        }

        impl DeclaredClass for OpenHandler {}

        unsafe impl OpenHandler {
            #[method(applicationWillFinishLaunching:)]
            fn will_finish_launching(&self, _note: &NSNotification) {
                // SAFETY: the handler lives for the whole process (it is
                // leaked in `listen`), and the selector has the signature
                // NSAppleEventManager expects.
                unsafe {
                    let manager = NSAppleEventManager::sharedAppleEventManager();
                    let _: () = msg_send![
                        &manager,
                        setEventHandler: self,
                        andSelector: sel!(handleOpenDocuments:withReplyEvent:),
                        forEventClass: CORE_EVENT_CLASS,
                        andEventID: OPEN_DOCUMENTS
                    ];
                }
            }

            #[method(handleOpenDocuments:withReplyEvent:)]
            fn handle_open_documents(&self, event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
                super::push(paths_in(event));
            }
        }
    );

    /// The files in an "open documents" event: a list of file URLs, or a
    /// single one.
    fn paths_in(event: &NSAppleEventDescriptor) -> Vec<PathBuf> {
        // SAFETY: plain Foundation calls on a valid descriptor;
        // descriptorAtIndex counts from 1.
        unsafe {
            let direct: Option<Retained<NSAppleEventDescriptor>> =
                msg_send_id![event, paramDescriptorForKeyword: DIRECT_OBJECT];
            let Some(direct) = direct else { return Vec::new() };
            let count = direct.numberOfItems();
            let items: Vec<Retained<NSAppleEventDescriptor>> = if count > 0 {
                (1..=count).filter_map(|i| direct.descriptorAtIndex(i)).collect()
            } else {
                vec![direct]
            };
            items
                .iter()
                .filter_map(|d| d.fileURLValue())
                .filter_map(|url| url.path())
                .map(|p| PathBuf::from(p.to_string()))
                .collect()
        }
    }

    pub(super) fn listen() {
        let Some(mtm) = MainThreadMarker::new() else {
            log::warn!("not on the main thread; Finder open requests are ignored");
            return;
        };
        // SAFETY: init on a freshly allocated NSObject subclass; the
        // observer's selector takes one NSNotification.
        unsafe {
            let handler: Retained<OpenHandler> = msg_send_id![mtm.alloc::<OpenHandler>(), init];
            let name = NSString::from_str("NSApplicationWillFinishLaunchingNotification");
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                &handler,
                sel!(applicationWillFinishLaunching:),
                Some(&name),
                None,
            );
            // The notification centre and the event manager don't keep the
            // handler alive, so it stays for the life of the process.
            std::mem::forget(handler);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_line_skips_the_process_serial_number() {
        let args = ["-psn_0_12345", "/tmp/a.pdf", "b c.pdf"].map(OsString::from);
        assert_eq!(paths_from_args(args), vec![PathBuf::from("/tmp/a.pdf"), PathBuf::from("b c.pdf")]);
    }

    #[test]
    fn requests_queue_in_order_and_wake_the_app() {
        let ctx = egui::Context::default();
        wake_with(&ctx);
        take();
        push(vec![PathBuf::from("one.pdf")]);
        push(Vec::new());
        push(vec![PathBuf::from("two.pdf")]);
        assert!(ctx.has_requested_repaint());
        assert_eq!(take(), vec![PathBuf::from("one.pdf"), PathBuf::from("two.pdf")]);
        assert!(take().is_empty());
    }
}
