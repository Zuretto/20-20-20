//! Desktop notifications.
//!
//! Inside the .app bundle we use Apple's UserNotifications framework, so
//! notifications carry the app's own name and icon and can be configured in
//! System Settings → Notifications. That framework refuses to work for a bare
//! command-line binary, so the terminal mode falls back to `notify-rust`.

use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AllocAnyThread, define_class, msg_send};
use objc2_foundation::{NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification,
    UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationSound,
    UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};

use crate::log::log;

/// Reusing one identifier makes "Break's over" replace "Time for a break" in
/// Notification Center instead of piling up.
const NOTIFICATION_ID: &str = "twenty-twenty-twenty.break";

#[derive(Debug, Clone, Copy)]
pub enum Notifier {
    /// notify-rust; works from a terminal.
    Terminal,
    /// UNUserNotificationCenter; requires running from the .app bundle.
    Native,
}

impl Notifier {
    pub fn send(self, title: &str, body: &str) {
        log(&format!("Notification: {title}"));
        match self {
            Notifier::Terminal => {
                if let Err(e) = notify_rust::Notification::new()
                    .summary(title)
                    .body(body)
                    .sound_name("Glass")
                    .show()
                {
                    log(&format!("Failed to send notification: {e}"));
                }
            }
            Notifier::Native => send_native(title, body),
        }
    }
}

/// Asks for permission to notify (first launch only shows a prompt) and makes
/// notifications appear even while our menu is open. Keep the returned
/// delegate alive for the lifetime of the app (the center holds it weakly).
pub fn init_native() -> Retained<NotificationDelegate> {
    let center = UNUserNotificationCenter::currentNotificationCenter();
    let delegate = NotificationDelegate::new();
    center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));

    let handler = RcBlock::new(|granted: Bool, error: *mut NSError| {
        if let Some(error) = unsafe { error.as_ref() } {
            log(&format!("Notification permission error: {}", error.localizedDescription()));
        } else if !granted.as_bool() {
            log("Notifications are disabled – enable them in System Settings → Notifications → 20-20-20");
        }
    });
    center.requestAuthorizationWithOptions_completionHandler(
        UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
        &handler,
    );
    delegate
}

fn send_native(title: &str, body: &str) {
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(title));
    content.setBody(&NSString::from_str(body));
    content.setSound(Some(&UNNotificationSound::defaultSound()));

    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSString::from_str(NOTIFICATION_ID),
        &content,
        None,
    );
    let on_done = RcBlock::new(|error: *mut NSError| {
        if let Some(error) = unsafe { error.as_ref() } {
            log(&format!("Failed to send notification: {}", error.localizedDescription()));
        }
    });
    UNUserNotificationCenter::currentNotificationCenter()
        .addNotificationRequest_withCompletionHandler(&request, Some(&on_done));
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and we don't implement Drop.
    #[unsafe(super(NSObject))]
    #[name = "TwentyTwentyTwentyNotificationDelegate"]
    pub struct NotificationDelegate;

    unsafe impl NSObjectProtocol for NotificationDelegate {}

    unsafe impl UNUserNotificationCenterDelegate for NotificationDelegate {
        /// Show banners even when the app counts as "in the foreground".
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            handler: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            handler.call((UNNotificationPresentationOptions::Banner
                | UNNotificationPresentationOptions::List
                | UNNotificationPresentationOptions::Sound,));
        }
    }
);

impl NotificationDelegate {
    fn new() -> Retained<Self> {
        let this = Self::alloc().set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}
