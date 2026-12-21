//! The samples of the contract 0.3.0 against the core: what is there now, and what says that its step has
//! not come yet (docs/decisions/0051, the table of the services).

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use gpui_kit::TestAppContext;
use webcyclone_core::{
    TrustLevel,
    api::{Host, Plugin, commands::Argument, errors::ApiError},
    testing::TestHost,
};

use crate::{gpui_runtime::GpuiRuntime, stage3};

fn host(cx: &mut TestAppContext) -> TestHost {
    let host = TestHost::new(Arc::new(GpuiRuntime(cx.executor())));
    for plugin in [stage3::git, stage3::terminal, stage3::npm] {
        host.register(plugin);
    }
    host
}

fn run(
    host: &TestHost,
    command: &str,
    args: Vec<Argument>,
    cx: &mut TestAppContext,
) -> Result<(), ApiError> {
    let call = host.calls.run_command(command, args).unwrap();
    let result = Arc::new(Mutex::new(None));
    let sent = result.clone();
    let task = cx.executor().spawn(async move {
        *sent.lock().unwrap() = Some(call.await);
    });
    // A call that ends on a thread of its own, such as one of the service `system`, comes later.
    let began = Instant::now();
    loop {
        cx.run_until_parked();
        if let Some(result) = result.lock().unwrap().take() {
            drop(task);
            return result;
        }
        assert!(
            began.elapsed() < Duration::from_secs(10),
            "the call did not end"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// PL-4, AR-5: the samples are built-in plugins; a third-party one cannot have what they contribute.
#[gpui_kit::test]
fn pl4_the_samples_of_0_3_are_built_in_plugins(cx: &mut TestAppContext) {
    let host = host(cx);
    let plugins: Vec<_> = host
        .registry
        .plugins()
        .into_iter()
        .map(|info| info.id)
        .collect();
    for id in ["minigit", "miniterm", "mininpm"] {
        assert!(plugins.iter().any(|plugin| plugin.as_str() == id), "{id}");
    }
    // A third-party plugin has an author in its id (0.4): `acme.minigit`. A closed point refuses it before
    // anything else is checked; npm has open points only, so what refuses it is that the ids are of `mininpm`.
    let other = TestHost::new(Arc::new(GpuiRuntime(cx.executor())));
    let as_third_party = |plugin: fn(Host) -> Plugin| {
        let mut plugin = plugin(other.host());
        plugin.manifest.id = format!("acme.{}", plugin.manifest.id);
        other.registry.register(plugin, TrustLevel::ThirdParty)
    };
    for plugin in [stage3::git, stage3::terminal] {
        let error = as_third_party(plugin).unwrap_err();
        assert_eq!(error.code, "contribution.trust", "{error}");
    }
    let error = as_third_party(stage3::npm).unwrap_err();
    assert_eq!(error.code, "contribution.foreign-id", "{error}");
}

/// RUN-3: a link of the terminal opens with the system; a file or a script does not.
#[gpui_kit::test]
fn run3_a_link_of_the_terminal_opens_with_the_system(cx: &mut TestAppContext) {
    // The service waits for the program of the system on a thread of its own.
    cx.executor().allow_parking();
    let host = host(cx);
    let link = |url: &str| vec![Argument::new("url", url)];
    let opened = run(
        &host,
        "miniterm.open-link",
        link("https://example.org/a"),
        cx,
    );
    assert_eq!(opened, Ok(()));
    assert_eq!(host.take_log(), ["open-url https://example.org/a"]);
    let error = run(&host, "miniterm.open-link", link("file:///etc/hosts"), cx).unwrap_err();
    assert_eq!(error.code, "system.unsupported-url");
    assert!(host.take_log().is_empty());
}

/// GIT-3 (docs/decisions/0052): the plugin opens the tab of a difference with the service `native-views`; the
/// host of the tests writes it down, a view nobody contributed is an error.
#[gpui_kit::test]
fn git3_the_plugin_opens_the_tab_of_a_difference(cx: &mut TestAppContext) {
    let host = host(cx);
    let args = vec![Argument::new("path", "src/a.ts"), Argument::new("line", 3)];
    run(&host, "minigit.show-diff", args, cx).unwrap();
    assert_eq!(
        host.take_log(),
        ["open-view minigit.diff working:src/a.ts with focus"]
    );
    let core =
        webcyclone_core::testing::TestHost::new(webcyclone_core::testing::ManualRuntime::new());
    let error = core
        .host()
        .native_views
        .open("minigit.diff".into(), "k".into(), true);
    assert_eq!(error.unwrap_err().code, "native-views.unknown");
}

/// GIT-4 (step 7, docs/decisions/0057): the list of branches and the prompt of a new branch go to the window;
/// the host of the tests writes them down. A prompt asked again has what was typed and why it was not taken.
#[gpui_kit::test]
fn git4_the_plugin_shows_the_list_of_branches_and_asks_for_a_name(cx: &mut TestAppContext) {
    let host = host(cx);
    run(&host, "minigit.show-branches", Vec::new(), cx).unwrap();
    let branch = vec![Argument::new("branch", "feature")];
    run(&host, "minigit.branch-actions", branch, cx).unwrap();
    run(&host, "minigit.ask-new-branch", Vec::new(), cx).unwrap();
    let blank = vec![Argument::new("text", "  ")];
    run(&host, "minigit.create-branch", blank, cx).unwrap();
    assert_eq!(
        host.take_log(),
        [
            "show-list minigit.branches - status-item minigit.branch",
            "show-list minigit.branches feature status-item minigit.branch",
            "ask-text minigit.new-branch \"\"",
            "ask-text minigit.new-branch \"  \" error branches.empty",
        ]
    );
}

/// GIT-1: a service whose side of the core comes with a later step says so, and the plugin that calls it tells
/// the user why (AG-6). The last one in the host of the tests: the directories of version control, which need
/// a watcher of the system.
#[gpui_kit::test]
fn git1_a_service_of_a_later_step_says_that_it_is_not_connected(cx: &mut TestAppContext) {
    let host = host(cx);
    let error = run(&host, "minigit.refresh", Vec::new(), cx).unwrap_err();
    assert_eq!(error.code, "host.not-connected");
    assert_eq!(error.place, "service vcs");
}

/// The result of a future that is ready now.
fn now<T>(future: impl std::future::Future<Output = T>) -> T {
    let mut future = std::pin::pin!(future);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    match future.as_mut().poll(&mut context) {
        std::task::Poll::Ready(value) => value,
        std::task::Poll::Pending => panic!("not ready"),
    }
}

/// PL-12, SEC-2, AR-1 (step 9 of stage 3, docs/decisions/0055; RUN-2 before docs/decisions/0152): a plugin runs a
/// program in the terminal of another one through the core. The core checks the trust before the provider hears of
/// it; the provider starts the program in a pseudoterminal; whoever waits hears its end from the core; a build without
/// a terminal says so.
#[gpui_kit::test]
fn pl12_sec2_ar1_a_plugin_runs_a_program_in_the_terminal_through_the_core(cx: &mut TestAppContext) {
    let host = host(cx);
    let script = || vec![Argument::new("script", "test")];
    let error = run(&host, "mininpm.run", script(), cx).unwrap_err();
    assert_eq!(error.code, "terminals.untrusted");
    assert!(
        host.processes.started().is_empty(),
        "the provider was not asked"
    );

    host.trust.set(true);
    host.processes.add_program("npm");
    run(&host, "mininpm.run", script(), cx).unwrap();
    let started = host.processes.started();
    let [program] = started.as_slice() else {
        panic!("one program: {}", started.len());
    };
    assert_eq!(program.command.program, "npm");
    assert_eq!(program.command.arguments, ["run", "test"]);
    assert!(program.command.terminal.is_some(), "in a pseudoterminal");

    let terminals = host.host().terminals;
    terminals
        .ended("miniterm.terminal".into(), 1, Some(0))
        .unwrap();
    assert_eq!(now(terminals.wait(1)), Ok(Some(0)));

    let without = TestHost::new(Arc::new(GpuiRuntime(cx.executor())));
    without.register(stage3::npm);
    without.trust.set(true);
    let error = run(&without, "mininpm.run", script(), cx).unwrap_err();
    assert_eq!(error.code, "terminals.no-provider");
}
