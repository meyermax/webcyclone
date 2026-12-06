//! The end of the process by `SIGTERM` (REL-1, AG-9, docs/decisions/0101): a script, a terminal or the system asks
//! the application to end. It quits as when the system quits it — what the plugins keep is written, the recordings of
//! plugins that run are kept, how the projects were left is remembered, the programs end —, and ends anyway
//! [`GRACE`] after [`finishing::LIMIT`](crate::finishing::LIMIT), or at a second `SIGTERM`.
//!
//! A thread waits for the signal in a read (signal-hook): it wakes nothing while none comes (docs/decisions/0066). The
//! tests, which start no GPUI application of their own, have no such thread: the signal ends them as before.

use std::{sync::OnceLock, time::Duration};

use gpui_kit::App;

/// How long past the limit of quitting the process ends anyway after `SIGTERM`.
const GRACE: Duration = Duration::from_secs(2);

/// What the thread of the signal tells the application: quit.
fn asked() -> &'static (async_channel::Sender<()>, async_channel::Receiver<()>) {
    static ASKED: OnceLock<(async_channel::Sender<()>, async_channel::Receiver<()>)> =
        OnceLock::new();
    ASKED.get_or_init(|| async_channel::bounded(1))
}

/// Listens for `SIGTERM`, once for the process: before GPUI runs.
pub(crate) fn listen() {
    #[cfg(unix)]
    {
        static LISTENING: OnceLock<()> = OnceLock::new();
        LISTENING.get_or_init(|| {
            use signal_hook::{
                consts::SIGTERM, iterator::Signals, low_level::emulate_default_handler,
            };
            let Ok(mut signals) = Signals::new([SIGTERM]) else {
                return;
            };
            let _ = std::thread::Builder::new()
                .name("sigterm".into())
                .spawn(move || {
                    let mut asked_before = false;
                    for _ in signals.forever() {
                        // A second one: at once.
                        if asked_before {
                            let _ = emulate_default_handler(SIGTERM);
                        }
                        asked_before = true;
                        let _ = asked().0.try_send(());
                        let _ = std::thread::Builder::new()
                            .name("sigterm limit".into())
                            .spawn(|| {
                                std::thread::sleep(crate::finishing::LIMIT + GRACE);
                                let _ = emulate_default_handler(SIGTERM);
                            });
                    }
                });
        });
    }
}

/// Quits the application when `SIGTERM` comes: a task that waits for it.
pub(crate) fn quit_when_asked(cx: &mut App) {
    let asked = asked().1.clone();
    cx.spawn(async move |cx| {
        if asked.recv().await.is_ok() {
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
}
