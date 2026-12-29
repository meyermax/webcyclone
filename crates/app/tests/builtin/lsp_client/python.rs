//! The language server of TypeScript under a python the person names (NAV-1, REL-1; docs/decisions/0122): with the
//! setting `lsp.typescript-server-python` the plugin starts that python, and the python starts the server as its
//! child; without it the server is started directly. Against a server the test plays; with the real python and
//! the real server: `real`.

use webcyclone_core::testing::ManualRuntime;

use super::support::{Client, MAIN, program_of_project};

const PYTHON: &str = webcyclone_builtin_lsp::PYTHON;
const UNDER_PYTHON: &str = webcyclone_builtin_lsp::UNDER_PYTHON;

/// NAV-1, REL-1: the python the person names gets the program of the server and its arguments after its own
/// code; the setting emptied, the next start is a direct one.
#[test]
fn nav1_rel1_the_language_server_is_started_under_the_python_the_person_names() {
    let runtime = &ManualRuntime::new();
    let client = Client::trusted(runtime);
    client.host.processes.add_program("/usr/bin/python3");
    client.host.settings.set(PYTHON, " /usr/bin/python3 ");
    client.host.documents.open(MAIN);
    let server = client.hello(runtime);
    let command = &server.process.command;
    assert_eq!(command.program, "/usr/bin/python3");
    assert_eq!(
        command.arguments,
        [
            "-c",
            UNDER_PYTHON,
            program_of_project().as_str(),
            "--lsp",
            "--stdio"
        ],
        "its code, then the server and what the server is started with"
    );
    assert_eq!(client.status().0, "TypeScript 7.0.2");

    client.host.settings.set(PYTHON, "  ");
    client.run("lsp.restart", runtime).unwrap();
    let server = client.hello(runtime);
    let command = &server.process.command;
    assert_eq!(
        command.program,
        program_of_project(),
        "no python is named: the server itself"
    );
    assert_eq!(command.arguments, ["--lsp", "--stdio"]);
}
