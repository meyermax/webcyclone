//! The tool window Endpoints through the real program (R29, RN-106, NV-192, docs/decisions/0205): the routes of the project
//! as the sources of the search find them, the way to their code, what changes in a text and on the disk, a request to a
//! route.

use std::fs;

use super::{
    bookmarks::run,
    recent_places::{change, go_to},
    *,
};
use webcyclone_ui::{editor::endpoints::plugin::WINDOW, testing::press_keys};

const USERS: &str = "\
import { Controller, Get, Post } from '@nestjs/common';

@Controller('users')
export class UsersController {
  @Get(':id')
  find() {}

  @Post()
  add() {}
}
";
const FILES: [(&str, &str); 6] = [
    ("src/main.ts", "app.setGlobalPrefix('api');\n"),
    ("src/users.ts", USERS),
    (
        "web/server.js",
        "const app = require('express')();\napp.get('/health', ok);\n",
    ),
    ("src/client.ts", "http.get('/users', {});\n"),
    (".gitignore", "dist/\n"),
    (
        "dist/users.js",
        "@Controller('built') class A { @Get() a() {} }\n",
    ),
];
const ALL: [&str; 6] = [
    "Found 3 endpoints in 2 files",
    "UsersController",
    "GET /api/users/:id",
    "POST /api/users",
    "server.js",
    "GET /health",
];

fn project() -> TestProject {
    let project = support::project();
    let files = FILES.into_iter();
    files.fold(project, |project, (path, text)| project.file(path, text))
}

fn until_rows(rt: &mut Runtime<State>, expected: &[&str]) {
    let rows = |s: &State| -> Vec<String> {
        let rows = s.tool_windows.rows(WINDOW).into_iter();
        rows.map(|row| row.trim().to_owned()).collect()
    };
    until_rows_are(rt, rows, expected);
    settle(rt, 2);
}

fn shown(project: &TestProject) -> Runtime<State> {
    let mut rt = window(project);
    run(&mut rt, "endpoints.toggle-window");
    until_rows(&mut rt, &ALL);
    rt
}

/// RN-106, NV-192: the window has the routes of the servers and not the requests of the clients, nor what git ignores;
/// Enter goes to the code, and the menu of a row makes a request that the HTTP client reads.
#[test]
fn r29_rn106_the_window_has_the_routes_of_the_project() {
    let project = project();
    let mut rt = shown(&project);
    press(&mut rt, Key::Home);
    for _ in 0..3 {
        press_keys(&mut rt, "down");
    }
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "the code of the route", |s| {
        super::place(s) == Some(("src/users.ts".into(), 8))
    });
    let row = rt.state.tool_windows.selected_element(WINDOW).unwrap();
    let args = vec![webcyclone_core::api::commands::Argument::new(
        "element", row,
    )];
    let runner = &rt.state.project.as_ref().unwrap().runner;
    runner
        .execute_by_person("endpoints.new-request".into(), args)
        .unwrap();
    wait_until(&mut rt, "the request", |s| {
        let front = s.editor.front();
        front.is_some_and(|tab| {
            tab.language == "http" && tab.edit.text.contains("\nPOST {{host}}/api/users\n")
        })
    });
}

/// RN-106: what is typed and not saved is in the window, so is what changes on the disk.
#[test]
fn r29_rn106_the_window_follows_the_files() {
    let project = project();
    let mut rt = shown(&project);
    go_to(&mut rt, "src/users.ts", 9);
    change(&mut rt, "@Controller('b') class B { @Get() b() {} }\n");
    until_rows(
        &mut rt,
        &[
            "Found 4 endpoints in 2 files",
            "UsersController",
            "GET /api/users/:id",
            "POST /api/users",
            "B",
            "GET /api/b",
            "server.js",
            "GET /health",
        ],
    );
    fs::remove_file(project.root().join("web/server.js")).unwrap();
    fs::write(project.root().join("src/main.ts"), "start();\n").unwrap();
    until_rows(
        &mut rt,
        &[
            "Found 3 endpoints in 1 files",
            "UsersController",
            "GET /users/:id",
            "POST /users",
            "B",
            "GET /b",
        ],
    );
}
