//! Menu bar app: an eye icon in the menu bar, no Dock icon, no window.
//! The reminder loop runs on a background thread; AppKit owns the main thread.

use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Sender};
use std::sync::Arc;
use std::thread;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSControlStateValueOff, NSControlStateValueOn,
    NSImage, NSMenu, NSMenuDelegate, NSMenuItem, NSStatusBar, NSStatusItem,
    NSVariableStatusItemLength,
};
use objc2_foundation::{NSString, ns_string};
use objc2_service_management::{SMAppService, SMAppServiceStatus};

use crate::log::{self, log};
use crate::notify::{self, Notifier};
use crate::presence;
use crate::scheduler::{self, Config, Shared};

pub fn run(cfg: Config) -> ! {
    let mtm = MainThreadMarker::new().expect("the app must start on the main thread");
    if let Some(home) = std::env::var_os("HOME") {
        let path = std::path::Path::new(&home).join("Library/Logs/20-20-20.log");
        let _ = log::also_to_file(&path);
    }

    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let _notification_delegate = notify::init_native();

    let shared = Arc::new(Shared::default());
    let (break_now_tx, break_now_rx) = mpsc::channel();
    {
        let shared = Arc::clone(&shared);
        let cfg = cfg.clone();
        thread::spawn(move || {
            if cfg.use_camera {
                // Ask for camera access right away rather than at the first reminder.
                if let Err(e) = presence::ensure_camera_access() {
                    log(&format!("{e:#}"));
                }
            }
            scheduler::run(&cfg, Notifier::Native, &shared, Some(&break_now_rx));
        });
    }

    let status_item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    let controller = MenuController::new(mtm, shared, break_now_tx, status_item);
    controller.refresh();

    app.run();
    std::process::exit(0);
}

struct Ivars {
    shared: Arc<Shared>,
    break_now: Sender<()>,
    status_item: Retained<NSStatusItem>,
    next_item: Retained<NSMenuItem>,
    last_item: Retained<NSMenuItem>,
    pause_item: Retained<NSMenuItem>,
    login_item: Retained<NSMenuItem>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and we don't implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TwentyTwentyTwentyMenuController"]
    #[ivars = Ivars]
    struct MenuController;

    impl MenuController {
        #[unsafe(method(takeBreakNow:))]
        fn take_break_now(&self, _sender: Option<&AnyObject>) {
            let _ = self.ivars().break_now.send(());
        }

        #[unsafe(method(togglePause:))]
        fn toggle_pause(&self, _sender: Option<&AnyObject>) {
            let paused = !self.ivars().shared.paused.fetch_xor(true, Ordering::SeqCst);
            log(if paused { "Reminders paused" } else { "Reminders resumed" });
            self.refresh();
        }

        #[unsafe(method(toggleOpenAtLogin:))]
        fn toggle_open_at_login(&self, _sender: Option<&AnyObject>) {
            let service = unsafe { SMAppService::mainAppService() };
            let result = if unsafe { service.status() } == SMAppServiceStatus::Enabled {
                unsafe { service.unregisterAndReturnError() }
            } else {
                unsafe { service.registerAndReturnError() }
            };
            if let Err(e) = result {
                log(&format!("Changing 'Open at Login' failed: {}", e.localizedDescription()));
            }
            self.refresh();
        }
    }

    unsafe impl NSObjectProtocol for MenuController {}

    unsafe impl NSMenuDelegate for MenuController {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, _menu: &NSMenu) {
            self.refresh();
        }
    }
);

impl MenuController {
    fn new(
        mtm: MainThreadMarker,
        shared: Arc<Shared>,
        break_now: Sender<()>,
        status_item: Retained<NSStatusItem>,
    ) -> Retained<Self> {
        let next_item = menu_item(mtm, "Starting…", None);
        let last_item = menu_item(mtm, "", None);
        let break_item = menu_item(mtm, "Take a Break Now", Some(sel!(takeBreakNow:)));
        let pause_item = menu_item(mtm, "Pause Reminders", Some(sel!(togglePause:)));
        let login_item = menu_item(mtm, "Open at Login", Some(sel!(toggleOpenAtLogin:)));
        // No target: the action travels the responder chain to NSApplication.
        let quit_item = menu_item(mtm, "Quit 20-20-20", Some(sel!(terminate:)));
        quit_item.setKeyEquivalent(ns_string!("q"));

        let this = Self::alloc(mtm).set_ivars(Ivars {
            shared,
            break_now,
            status_item,
            next_item: next_item.clone(),
            last_item: last_item.clone(),
            pause_item: pause_item.clone(),
            login_item: login_item.clone(),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };

        for item in [&break_item, &pause_item, &login_item] {
            unsafe { item.setTarget(Some(&this)) };
        }

        let menu = NSMenu::new(mtm);
        menu.setDelegate(Some(ProtocolObject::from_ref(&*this)));
        for item in [&next_item, &last_item] {
            menu.addItem(item);
        }
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        for item in [&break_item, &pause_item] {
            menu.addItem(item);
        }
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        menu.addItem(&login_item);
        menu.addItem(&quit_item);
        this.ivars().status_item.setMenu(Some(&menu));
        this
    }

    /// Syncs the menu and icon with the scheduler state.
    fn refresh(&self) {
        let ivars = self.ivars();
        let status = ivars.shared.status();
        let paused = ivars.shared.paused.load(Ordering::SeqCst);

        let next = match (paused, status.next) {
            (true, _) => "Reminders paused".to_owned(),
            (false, Some(t)) => format!("Next break at {}", t.format("%H:%M")),
            (false, None) => "Starting…".to_owned(),
        };
        ivars.next_item.setTitle(&NSString::from_str(&next));
        ivars.last_item.setHidden(status.last.is_none());
        if let Some(last) = &status.last {
            ivars.last_item.setTitle(&NSString::from_str(&format!("Last: {last}")));
        }
        ivars.pause_item.setTitle(if paused {
            ns_string!("Resume Reminders")
        } else {
            ns_string!("Pause Reminders")
        });

        let login = unsafe { SMAppService::mainAppService().status() };
        ivars.login_item.setState(if login == SMAppServiceStatus::Enabled {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        ivars.login_item.setTitle(if login == SMAppServiceStatus::RequiresApproval {
            ns_string!("Open at Login (approve in System Settings)")
        } else {
            ns_string!("Open at Login")
        });

        if let Some(button) = ivars.status_item.button(self.mtm()) {
            let symbol = if paused { ns_string!("eye.slash") } else { ns_string!("eye") };
            let image =
                NSImage::imageWithSystemSymbolName_accessibilityDescription(symbol, Some(ns_string!("20-20-20")));
            if let Some(image) = &image {
                image.setTemplate(true);
            }
            button.setImage(image.as_deref());
        }
    }
}

fn menu_item(mtm: MainThreadMarker, title: &str, action: Option<Sel>) -> Retained<NSMenuItem> {
    unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(title),
            action,
            ns_string!(""),
        )
    }
}
