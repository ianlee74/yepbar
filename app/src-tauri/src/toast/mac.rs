//! macOS notifications. Clicks come to a delegate, also when a click started the app.
use super::Toast;
use block2::{DynBlock, RcBlock};
use objc2::{define_class, msg_send, rc::Retained, runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject}, AllocAnyThread, DefinedClass};
use objc2_foundation::{NSArray, NSBundle, NSDictionary, NSError, NSSet, NSString};
use objc2_user_notifications::*;
use std::{
    collections::BTreeMap,
    sync::{mpsc::{channel, Sender}, Mutex},
    time::Duration,
};

const LAUNCH: &str = "launch";
/// The button sets used so far. macOS wants all of them again each time one is added.
static BUTTONS: Mutex<BTreeMap<String, Vec<String>>> = Mutex::new(BTreeMap::new());

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "YepbarNotificationDelegate"]
    #[ivars = Sender<String>]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        // Without this, nothing is shown while one of Yepbar's windows is in front.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(&self, _: &UNUserNotificationCenter, _: &UNNotification, done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>) {
            done.call((UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::List | UNNotificationPresentationOptions::Sound,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn clicked(&self, _: &UNUserNotificationCenter, response: &UNNotificationResponse, done: &DynBlock<dyn Fn()>) {
            let action = response.actionIdentifier();
            // The notification itself, or the number of a button. Dismissing one matches neither.
            let which = if &*action == unsafe { UNNotificationDefaultActionIdentifier } { NSString::from_str(LAUNCH) } else { action };
            let info = response.notification().request().content().userInfo();
            if let Some(args) = info.objectForKey(&which).and_then(|v| v.downcast::<NSString>().ok()) {
                let _ = self.ivars().send(args.to_string());
            }
            done.call(());
        }
    }
);

/// macOS ends a process that asks for this outside an app bundle, as in `cargo test`.
fn center() -> Result<Retained<UNUserNotificationCenter>, String> {
    NSBundle::mainBundle().bundleIdentifier().ok_or("Notifications need the packaged app.")?;
    Ok(UNUserNotificationCenter::currentNotificationCenter())
}

/// macOS knows the app from its bundle.
pub fn register() -> Result<(), String> {
    Ok(())
}

/// Receives clicks for as long as the process lives. Call before the app has finished starting, or the click that started it is lost.
pub fn listen(clicks: Sender<String>, ready: Sender<Result<(), String>>) {
    let _ = ready.send(center().map(|center| {
        let delegate = Delegate::alloc().set_ivars(clicks);
        let delegate: Retained<Delegate> = unsafe { msg_send![super(delegate), init] };
        center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        // The center doesn't keep it alive.
        std::mem::forget(delegate);
        // The badge is the count on the Dock icon, which macOS also hides without this.
        let options = UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound | UNAuthorizationOptions::Badge;
        // Asks the person once. A refusal shows up as an error when something is sent.
        center.requestAuthorizationWithOptions_completionHandler(options, &RcBlock::new(|_allowed: Bool, _error: *mut NSError| {
            #[cfg(feature = "test-server")]
            eprintln!("notifications allowed={} error={:?}", _allowed.as_bool(), unsafe { _error.as_ref() }.map(|e| e.localizedDescription().to_string()));
        }));
    }));
}

fn use_buttons(center: &UNUserNotificationCenter, id: &str, labels: Vec<String>) {
    let mut all = BUTTONS.lock().unwrap_or_else(|e| e.into_inner());
    if all.insert(id.to_string(), labels).is_some() {
        return;
    }
    let sets: Vec<_> = all
        .iter()
        .map(|(id, labels)| {
            let actions: Vec<_> = labels
                .iter()
                .enumerate()
                .map(|(i, label)| UNNotificationAction::actionWithIdentifier_title_options(&NSString::from_str(&i.to_string()), &NSString::from_str(label), UNNotificationActionOptions::Foreground))
                .collect();
            UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(&NSString::from_str(id), &NSArray::from_retained_slice(&actions), &NSArray::new(), UNNotificationCategoryOptions::empty())
        })
        .collect();
    center.setNotificationCategories(&NSSet::from_retained_slice(&sets));
}

impl Toast {
    /// Call off the main thread: it waits for the answer.
    pub fn show(&self) -> Result<(), String> {
        let center = center()?;
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(&self.title));
        content.setBody(&NSString::from_str(&self.lines.join("\n")));
        content.setSound(Some(&UNNotificationSound::defaultSound()));
        if !self.buttons.is_empty() {
            let labels: Vec<String> = self.buttons.iter().map(|b| b.0.clone()).collect();
            let id = labels.join("|");
            content.setCategoryIdentifier(&NSString::from_str(&id));
            use_buttons(&center, &id, labels);
        }
        let (keys, values): (Vec<_>, Vec<_>) = std::iter::once((LAUNCH.to_string(), &self.launch))
            .chain(self.buttons.iter().enumerate().map(|(i, b)| (i.to_string(), &b.1)))
            .map(|(k, v)| (NSString::from_str(&k), NSString::from_str(v)))
            .unzip();
        let keys: Vec<&NSString> = keys.iter().map(|k| &**k).collect();
        let info = NSDictionary::from_retained_objects(&keys, &values);
        // Only text goes in, which a property list can hold.
        unsafe { content.setUserInfo(info.cast_unchecked()) };

        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&NSString::from_str(&self.tag), &content, None);
        let (tx, rx) = channel();
        let done = RcBlock::new(move |error: *mut NSError| {
            let _ = tx.send(unsafe { error.as_ref() }.map(|e| e.localizedDescription().to_string()));
        });
        center.addNotificationRequest_withCompletionHandler(&request, Some(&done));
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(None) => Ok(()),
            Ok(Some(why)) => Err(why),
            Err(_) => Err("macOS didn't answer.".into()),
        }
    }
}

pub fn off_main(work: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || objc2::rc::autoreleasepool(|_| work()));
}

pub fn withdraw(about: &str) {
    if let Ok(center) = center() {
        center.removeDeliveredNotificationsWithIdentifiers(&NSArray::from_retained_slice(&[NSString::from_str(about)]));
    }
}
