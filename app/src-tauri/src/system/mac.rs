//! Locking and waking on macOS. The menu bar looks after its own colours and scaling.
use super::{tell, Change};
use objc2::{define_class, msg_send, rc::Retained, runtime::NSObject, sel, AllocAnyThread};
use objc2_app_kit::{NSWorkspace, NSWorkspaceDidWakeNotification};
use objc2_foundation::{ns_string, NSDistributedNotificationCenter, NSNotification, NSNotificationSuspensionBehavior};
use std::{thread, time::Duration};

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "YepbarSystemObserver"]
    struct Observer;

    impl Observer {
        #[unsafe(method(locked:))]
        fn locked(&self, _: &NSNotification) {
            tell(Change::Locked)
        }
        #[unsafe(method(unlocked:))]
        fn unlocked(&self, _: &NSNotification) {
            tell(Change::Unlocked)
        }
        #[unsafe(method(woke:))]
        fn woke(&self, _: &NSNotification) {
            tell(Change::Back);
            // The network is often a few seconds behind.
            thread::spawn(|| {
                thread::sleep(Duration::from_secs(8));
                tell(Change::Back)
            });
        }
    }
);

pub(super) fn start() {
    let observer: Retained<Observer> = unsafe { msg_send![Observer::alloc(), init] };
    let shared = NSDistributedNotificationCenter::defaultCenter();
    // By default these wait until the app is in front, which Yepbar rarely is.
    let now = NSNotificationSuspensionBehavior::DeliverImmediately;
    unsafe {
        shared.addObserver_selector_name_object_suspensionBehavior(&observer, sel!(locked:), Some(ns_string!("com.apple.screenIsLocked")), None, now);
        shared.addObserver_selector_name_object_suspensionBehavior(&observer, sel!(unlocked:), Some(ns_string!("com.apple.screenIsUnlocked")), None, now);
        NSWorkspace::sharedWorkspace().notificationCenter().addObserver_selector_name_object(&observer, sel!(woke:), Some(NSWorkspaceDidWakeNotification), None);
    }
    // The centers don't keep it alive.
    std::mem::forget(observer);
}

/// Only Windows treats an elevated app differently.
pub fn elevated() -> bool {
    false
}
