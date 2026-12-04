//! REL-1: the long tasks of an application that is gone end quietly when something that outlives it, a
//! store of files of the user or a plugin, wakes them; the watches of the files end with it.

use gpui_kit::TestAppContext;
use webcyclone_core::{
    TrustLevel, WATCH_INTERVAL,
    api::{
        Handlers, Plugin,
        diagnostics::Severity,
        manifest::{Manifest, StringResource},
        notifications::{Notification, Notifications as _},
        status_bar::{Side, Status, StatusBar as _, StatusItem, StatusLevel},
        texts::Message,
    },
};
use webcyclone_ui::FIND_ACTION;

use crate::support::{FILE, HAS_THEMES, Profile, user_binding};

/// A plugin with an item of the status bar and a notification, as the one of the language server.
fn speaking() -> Plugin {
    Plugin {
        manifest: Manifest {
            id: "speaking".into(),
            name_key: "name".into(),
            version: "0.1.0".into(),
            api_version: "0.4.0".into(),
            contributions: vec![
                StatusItem {
                    id: "speaking.status".into(),
                    side: Side::Right,
                    order: 15,
                    initial: None,
                }
                .into(),
                Notification {
                    id: "speaking.notice".into(),
                    severity: Severity::Information,
                    text_key: "notice".into(),
                    actions: Vec::new(),
                }
                .into(),
            ],
            strings: vec![StringResource {
                locale: "en".into(),
                toml: "name = \"Speaking\"\nstatus = \"Ready\"\nnotice = \"Something\"\n".into(),
            }],
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers::default(),
    }
}

#[gpui_kit::test]
fn rel1_the_tasks_of_an_application_that_is_gone_end_quietly(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start(cx);
    running.open_file(FILE);
    let app = &running.app;
    app.registry
        .register(speaking(), TrustLevel::BuiltIn)
        .unwrap();
    running.settle();
    let keymap = app.keymap.clone();
    let settings = app.settings.clone();
    let registry = app.registry.clone();
    let status = app.services.status_items.clone();
    let notifications = app.services.notifications.clone();
    let shortcuts = |keymap: &webcyclone_core::KeymapStore| {
        let keymap = keymap.keymap();
        let keys = keymap.shortcuts(FIND_ACTION).iter();
        keys.map(ToString::to_string).collect::<Vec<_>>()
    };
    drop(running);

    // Everything that wakes a long task of the window and of the application.
    std::fs::write(profile.keymap(), user_binding("f9", FIND_ACTION)).unwrap();
    std::fs::write(profile.settings(), "[ui]\ntheme = \"themes.dark\"\n").unwrap();
    keymap.reload().detach();
    settings.reload().detach();
    let ready = Status {
        text: Message::new("status"),
        tooltip: None,
        level: StatusLevel::Busy,
        command: None,
        icon: None,
    };
    status
        .update("speaking.status".into(), Some(ready))
        .unwrap();
    notifications
        .show("speaking.notice".into(), Vec::new())
        .unwrap();
    if HAS_THEMES {
        registry.unregister("themes").unwrap();
    }
    registry.unregister("speaking").unwrap();
    // Before: "app was released before async operation completed".
    cx.run_until_parked();
    let read = shortcuts(&keymap);
    assert!(
        read.iter().any(|keys| keys == "f9"),
        "read when asked: {read:?}"
    );

    // The watches ended with the application: a later edit of the files is not read.
    std::fs::write(profile.keymap(), user_binding("f10", FIND_ACTION)).unwrap();
    for _ in 0..4 {
        cx.executor().advance_clock(WATCH_INTERVAL);
        cx.run_until_parked();
    }
    assert_eq!(shortcuts(&keymap), read, "nobody watches the file any more");
}
