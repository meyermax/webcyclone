//! Shared helpers of the LSP tests.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use async_channel::Receiver;

use super::client::{ClientEvent, ServerCommand, ServerState, Spawner};

/// Runs every client task on its own thread: the client does not need GPUI.
pub fn thread_spawner() -> Spawner {
    Arc::new(|task| {
        std::thread::spawn(move || futures_lite::future::block_on(task));
    })
}

/// The scripted server of `mock_server.rs`: this test executable started
/// again as a child process, running only the mock's entry point.
///
/// The shell moves the LSP pipes to descriptors 3 and 4 and silences the
/// harness's own stdout; `exec` keeps the pid, so signals sent to the pid the
/// client reports reach the mock itself.
pub fn mock_server(scenario: &str) -> ServerCommand {
    let test_executable = std::env::current_exe().expect("path of the test executable");
    let script = format!(
        "{}={scenario} exec \"$0\" \"$@\" 3<&0 4>&1 </dev/null >/dev/null",
        super::mock_server::SCENARIO_VAR
    );
    ServerCommand {
        program: PathBuf::from("/bin/sh"),
        args: vec![
            "-c".into(),
            script,
            test_executable.to_string_lossy().into_owned(),
            "--exact".into(),
            super::mock_server::ENTRY_TEST.into(),
            "--ignored".into(),
            "--nocapture".into(),
        ],
    }
}

/// Whether a process still runs, asked from the system rather than from the
/// client under test. A zombie (killed, not yet reaped) counts as gone.
pub fn process_alive(pid: u32) -> bool {
    let output = std::process::Command::new("ps")
        .args(["-o", "state=", "-p", &pid.to_string()])
        .output()
        .expect("run ps");
    let state = String::from_utf8_lossy(&output.stdout);
    let state = state.trim();
    !state.is_empty() && !state.starts_with('Z')
}

/// Sends a signal with `kill`, for example `-STOP`. Returns whether it was delivered.
pub fn signal(pid: u32, signal: &str) -> bool {
    std::process::Command::new("kill")
        .args([signal, &pid.to_string()])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// Ends a server process when a test is over, also after a failed assertion
/// and also when the server is stopped with SIGSTOP.
///
/// The signal is sent from here, synchronously and by pid: after a panic
/// nobody polls the client's tasks any more, and a failing test may hold the
/// client's own lock. (The first version only queued a kill request, and
/// failed tests left stopped servers behind.)
pub struct KillOnDrop(pub u32);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        signal(self.0, "-KILL");
    }
}

/// The mock's own request: everything it has received so far.
pub enum MockState {}

impl lsp_types::request::Request for MockState {
    type Params = serde_json::Value;
    type Result = serde_json::Value;
    const METHOD: &'static str = "mock/state";
}

/// `tests/fixtures/ts-project` of this crate.
pub fn fixture_project() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ts-project")
}

/// Collects client events on the test thread.
pub struct EventLog {
    events: Receiver<ClientEvent>,
    pub seen: Vec<ClientEvent>,
}

impl EventLog {
    pub fn new(events: Receiver<ClientEvent>) -> Self {
        Self {
            events,
            seen: Vec::new(),
        }
    }

    /// Blocks the test thread until `state` is reported or `timeout` passes.
    pub fn wait_for_state(
        &mut self,
        timeout: Duration,
        wanted: impl Fn(&ServerState) -> bool,
    ) -> ServerState {
        let deadline = Instant::now() + timeout;
        loop {
            while let Ok(event) = self.events.try_recv() {
                self.seen.push(event.clone());
                if let ClientEvent::State(state) = event
                    && wanted(&state)
                {
                    return state;
                }
            }
            assert!(
                Instant::now() < deadline,
                "state not reached in {timeout:?}; events: {:#?}",
                self.seen
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn drain(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            self.seen.push(event);
        }
    }

    pub fn states(&self) -> Vec<ServerState> {
        self.seen
            .iter()
            .filter_map(|event| match event {
                ClientEvent::State(state) => Some(state.clone()),
                ClientEvent::Log(_) => None,
            })
            .collect()
    }

    pub fn log_lines(&self) -> Vec<String> {
        self.seen
            .iter()
            .filter_map(|event| match event {
                ClientEvent::Log(line) => Some(line.clone()),
                ClientEvent::State(_) => None,
            })
            .collect()
    }
}
