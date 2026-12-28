//! NAV-1, SEC-2, SEC-3: which server runs. TypeScript 7 of a trusted project; otherwise the pinned
//! version that was downloaded with its checksum; without either the user is asked.

use webcyclone_builtin_lsp as lsp;
use webcyclone_core::{api::status_bar::StatusLevel, testing::ManualRuntime};

use super::support::{
    Client, DOWNLOADED, MAIN, OTHER, platform, program_downloaded, program_of_project,
};

fn notification_ids(client: &Client) -> Vec<String> {
    client
        .notifications()
        .into_iter()
        .map(|(id, _)| id)
        .collect()
}

#[test]
fn sec2_nothing_of_a_project_that_is_not_trusted_runs() {
    let runtime = &ManualRuntime::new();
    let client = Client::new(runtime).with_typescript("7.0.2");
    client.host.documents.open(MAIN);
    runtime.run();
    assert_eq!(client.processes(), 0);
    assert_eq!(
        client.status(),
        (
            "TypeScript: no language server".into(),
            StatusLevel::Warning
        )
    );
    let notifications = client.notifications();
    assert_eq!(notifications.len(), 1, "{notifications:?}");
    let (id, text) = &notifications[0];
    assert_eq!(id, "lsp.untrusted");
    assert!(text.contains("has TypeScript 7.0.2"), "{text}");
    assert!(
        text.contains(&format!("download TypeScript {}", lsp::PINNED)),
        "{text}"
    );
    let shown = client.host.services.notifications.shown("en");
    let actions: Vec<&str> = shown[0]
        .actions
        .iter()
        .map(|action| action.command.as_str())
        .collect();
    assert_eq!(actions, ["app.trust-project", "lsp.download"]);

    // The user trusts it: its server starts.
    client.run("app.trust-project", runtime).unwrap();
    runtime.run();
    assert_eq!(client.processes(), 1);
    assert_eq!(
        client.server().process.command.program,
        program_of_project()
    );
    client.hello(runtime);
    assert_eq!(client.notifications(), Vec::<(String, String)>::new());
}

#[test]
fn nav1_without_typescript_the_pinned_version_is_offered_and_downloaded() {
    let runtime = &ManualRuntime::new();
    let client = Client::new(runtime);
    client.offer_download();
    client.host.documents.open(OTHER);
    runtime.run();
    assert_eq!(
        client.processes(),
        0,
        "nothing is downloaded without the user"
    );
    assert_eq!(notification_ids(&client), ["lsp.missing"]);
    let (_, text) = &client.notifications()[0];
    assert!(
        text.contains(&format!("Download TypeScript {} from npm", lsp::PINNED)),
        "{text}"
    );
    assert_eq!(client.status_command().as_deref(), Some("lsp.download"));

    client.run("lsp.download", runtime).unwrap();
    runtime.run();
    assert_eq!(client.processes(), 1);
    assert_eq!(
        client.server().process.command.program,
        program_downloaded()
    );
    client.hello(runtime);
    assert_eq!(client.notifications(), Vec::<(String, String)>::new());
    assert_eq!(
        client.status(),
        ("TypeScript 7.0.2".into(), StatusLevel::Normal)
    );

    // The next run finds it without asking.
    client.run("lsp.restart", runtime).unwrap();
    runtime.run();
    assert_eq!(
        client.server().process.command.program,
        program_downloaded()
    );
}

#[test]
fn sec3_a_package_with_another_checksum_is_not_run() {
    let runtime = &ManualRuntime::new();
    let client = Client::new(runtime);
    let url = lsp::package_url().unwrap();
    let other = format!("{}==", "B".repeat(86));
    client.host.downloads.offer(&url, &other, DOWNLOADED);
    client.host.processes.add_program(&program_downloaded());
    client.host.documents.open(MAIN);
    runtime.run();
    client.run("lsp.download", runtime).unwrap();
    runtime.run();
    assert_eq!(client.processes(), 0);
    let notifications = client.notifications();
    let (id, text) = &notifications[0];
    assert_eq!(id, "lsp.download-failed");
    assert!(text.contains("sha512"), "{text}");
    assert_eq!(
        client.status(),
        (
            "TypeScript: no language server".into(),
            StatusLevel::Warning
        )
    );
}

#[test]
fn nav1_the_package_is_the_pinned_one_of_this_platform() {
    let url = lsp::package_url().unwrap();
    let name = format!("typescript-{}", platform());
    assert_eq!(
        url,
        format!(
            "https://registry.npmjs.org/@typescript/{name}/-/{name}-{}.tgz",
            lsp::PINNED
        )
    );
    assert_eq!(lsp::package_sha512().unwrap().len(), 88);
}

#[test]
fn nav1_typescript_of_pnpm_is_found() {
    let runtime = &ManualRuntime::new();
    let client = Client::new(runtime);
    let name = format!("typescript-{}", platform());
    let place =
        format!("node_modules/.pnpm/@typescript+{name}@7.1.0/node_modules/@typescript/{name}");
    let package = "{\"name\": \"typescript\", \"version\": \"7.1.0\"}";
    let documents = &client.host.documents;
    // `node_modules/typescript` is a link to `.pnpm/typescript@7.1.0/node_modules/typescript`.
    documents.add_file("node_modules/typescript/package.json", package);
    documents.add_file(&format!("{place}/package.json"), package);
    let program = format!("{place}/lib/{}", lsp::EXECUTABLE);
    documents.add_file(&program, "");
    client.host.processes.add_program(&program);
    client.host.trust.set(true);
    documents.open(MAIN);
    runtime.run();
    assert_eq!(client.server().process.command.program, program);
}

/// NAV-1, L2: TypeScript 5 whose package lacks its `tsserver.js`, and TypeScript 7 whose package of the platform is of
/// another version, are not run. One that is whole is: `tsserver.rs`.
#[test]
fn nav1_a_package_that_is_not_whole_or_of_another_version_is_not_run() {
    let runtime = &ManualRuntime::new();
    let client = Client::new(runtime).with_typescript("5.9.3");
    client.host.trust.set(true);
    client.host.documents.open(MAIN);
    runtime.run();
    assert_eq!(client.processes(), 0);
    assert_eq!(notification_ids(&client), ["lsp.missing"]);

    let client = Client::new(runtime).with_typescript("7.0.2");
    client.host.documents.add_file(
        "node_modules/typescript/package.json",
        "{\"version\": \"7.1.0\"}",
    );
    client.host.trust.set(true);
    client.host.documents.open(MAIN);
    runtime.run();
    assert_eq!(
        client.processes(),
        0,
        "the package of the platform is of 7.0.2"
    );
}

#[test]
fn sec2_the_server_follows_the_trust_of_the_project() {
    let runtime = &ManualRuntime::new();
    let client = Client::new(runtime).with_typescript("7.0.2");
    client.offer_download();
    client.host.documents.open(MAIN);
    runtime.run();
    client.run("lsp.download", runtime).unwrap();
    runtime.run();
    client.hello(runtime);
    assert_eq!(
        client.server().process.command.program,
        program_downloaded()
    );

    // Trusted: the server of the project.
    client.host.trust.set(true);
    runtime.run();
    assert_eq!(client.processes(), 2);
    assert_eq!(
        client.server().process.command.program,
        program_of_project()
    );
    client.hello(runtime);

    // Not any more: the downloaded one again.
    client.host.trust.set(false);
    runtime.run();
    assert_eq!(client.processes(), 3);
    assert_eq!(
        client.server().process.command.program,
        program_downloaded()
    );
}
