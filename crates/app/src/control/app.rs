//! `app.*`: the process the client talks to (step 3 of stage 5, docs/decisions/0093).

use webcyclone_control_api::{
    API_VERSION, Handlers,
    app::{AppInfo, AppInfoAnswer},
};
use webcyclone_ui::State;

pub(super) fn register(handlers: &mut Handlers<State>) {
    // On the thread of the server, from what the main thread last told it: it answers while the application is
    // busy, so that `ctl` and the bridge pick a process without waiting (report of the probe of the channel).
    handlers.snapshot::<AppInfo>(|snapshot, _, _| {
        Ok(AppInfoAnswer {
            pid: std::process::id(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            api_version: API_VERSION.to_owned(),
            contract_version: webcyclone_core::api::VERSION.to_owned(),
            safe_mode: snapshot.safe_mode,
            projects: snapshot
                .projects
                .iter()
                .map(|root| root.display().to_string())
                .collect(),
            trusted: snapshot
                .trusted
                .iter()
                .map(|root| root.display().to_string())
                .collect(),
        })
    });
}
