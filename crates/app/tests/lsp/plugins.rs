//! A third-party plugin in the editor next to a language server (PL-6, PL-7, PL-8, docs/decisions/0075): its
//! quick fix comes in one list with the actions of the server and is taken back with one undo; its
//! decorations and its icon on the margin are drawn, the icon runs its command; Problems says whose its
//! diagnostic is. The server is the provider that the tests play; the plugin is `console`, the example of
//! the pictures, registered as a third-party one.

use std::sync::{Arc, Mutex};

use gpui_kit::{Modifiers, TestAppContext, component::input::Undo};
use webcyclone_core::{
    TrustLevel,
    api::{
        languages::{CodeAction, CodeActionKind},
        tool_windows::TreeNode,
    },
};
use webcyclone_editor::{PROBLEMS_WINDOW, PluginDecorations, SHOW_INTENTIONS};

use crate::{
    console,
    window::{Fake, Running, fake_plugin},
};

const FILE: &str = "src/main.ts";
const TEXT: &str = "let user = 1;\nconsole.log(user);\nexport { user };\n";

fn started(cx: &TestAppContext) -> (Running, Arc<Fake>) {
    let fake = Arc::new(Fake::default());
    let plugins = fake.clone();
    let register = move |registry: &webcyclone_core::Registry,
                         host: &webcyclone_core::api::Host| {
        let mut problems = Vec::new();
        problems.extend(
            registry
                .register(fake_plugin(plugins), TrustLevel::BuiltIn)
                .err(),
        );
        let plugin = console::plugin(host.clone());
        problems.extend(registry.register(plugin, TrustLevel::ThirdParty).err());
        problems
    };
    let running = Running::start(&[(FILE, TEXT)], |_, _| {}, register, cx);
    running.open_file(FILE);
    (running, fake)
}

fn pick(running: &Running) -> Vec<String> {
    let assist = running.assist(FILE);
    running.read(|cx| assist.read(cx).pick_rows())
}

fn decorations(running: &Running) -> gpui_kit::Entity<PluginDecorations> {
    let tab = running.read(|cx| running.app.tabs.read(cx).tab(FILE).cloned());
    let tab = tab.expect("the file has a tab");
    running.read(|cx| tab.read(cx).plugin_decorations().clone())
}

/// The nodes of Problems under the file, as the window gets them.
fn problems(running: &Running) -> Vec<TreeNode> {
    let runtime =
        running.read(|cx| webcyclone_ui::GpuiRuntime::new(cx.background_executor().clone()));
    let calls = webcyclone_core::Calls::new(running.app.registry.clone(), Arc::new(runtime));
    let parent = format!("file:{FILE}");
    let call = calls.tree_children(PROBLEMS_WINDOW, Some(&parent)).unwrap();
    let slot = Arc::new(Mutex::new(None));
    let sent = slot.clone();
    let executor = running.cx.borrow().executor();
    executor
        .spawn(async move { *sent.lock().unwrap() = Some(call.await) })
        .detach();
    running.wait_until("the problems", |_| slot.lock().unwrap().is_some());
    let nodes = slot.lock().unwrap().take().unwrap();
    nodes.unwrap()
}

/// PL-8, PL-7: the user presses Alt+Enter on a `console.log`: the fix of the plugin is first (it is
/// preferred), the refactoring of the server after it; Enter removes the line, one undo brings it back.
/// Problems names the plugin as the source of what it found.
#[gpui_kit::test]
fn pl7_pl8_the_fix_of_a_third_party_plugin_comes_with_the_actions_of_the_server_and_one_undo_takes_it_back(
    cx: &mut TestAppContext,
) {
    let (running, fake) = started(cx);
    let found = problems(&running);
    let [problem] = &found[..] else {
        panic!("{found:?}");
    };
    assert_eq!(
        problem.detail.as_deref(),
        Some(format!("2:1 {}(no-console)", console::NAME).as_str())
    );
    *fake.actions.lock().unwrap() = vec![CodeAction {
        title: "Extract to function".into(),
        kind: CodeActionKind::Refactoring,
        preferred: false,
        data: "extract".into(),
    }];
    running.caret_after(FILE, "console");
    fake.take_log();
    running.press(&running.shortcut(SHOW_INTENTIONS));
    assert_eq!(fake.take_log(), ["code-actions 1:7-1:7 any"]);
    assert_eq!(
        pick(&running),
        [
            format!("> {}", console::FIX),
            "Extract to function".to_owned()
        ]
    );
    running.press("enter");
    assert_eq!(
        fake.take_log(),
        [""; 0],
        "the server is not asked for the edits"
    );
    assert_eq!(running.text(FILE), "let user = 1;\nexport { user };\n");
    running.wait_until("the plugin heard the change", |running| {
        problems(running).is_empty()
    });

    running.update(|window, cx| window.dispatch_action(Box::new(Undo), cx));
    running.settle();
    assert_eq!(running.text(FILE), TEXT, "one step of undo");
    running.wait_until("the problem is back", |running| {
        problems(running).len() == 1
    });
}

/// PL-8: what the plugin set is drawn: an underline on the call, a mark on the scroll bar, an icon on the
/// margin of its line with the text of the plugin; a click on the icon runs the command of the plugin,
/// which removes the line, and the decorations of the new text follow.
#[gpui_kit::test]
fn pl8_the_decorations_of_a_third_party_plugin_are_drawn_and_its_icon_runs_its_command(
    cx: &mut TestAppContext,
) {
    let (running, _) = started(cx);
    let decorations = decorations(&running);
    let start = TEXT.find("console").unwrap();
    let call = start..start + "console.log".len();
    let shown = running.read(|cx| decorations.read(cx).shown(cx));
    let looks: Vec<_> = shown.iter().map(|shown| shown.look.as_str()).collect();
    assert_eq!(looks, ["underline wavy Warning", "ruler Warning"]);
    assert_eq!(shown[0].range, call);
    let line = start - "\n".len()..TEXT[start..].find('\n').unwrap() + start;
    assert_eq!(shown[1].range, line.start + 1..line.end, "the whole line");
    let icons = running.read(|cx| decorations.read(cx).icons(cx));
    assert_eq!(icons, [(1, Some(console::TOOLTIP.to_owned()))]);
    let drawn = running.read(|cx| decorations.read(cx).drawn_icons());
    assert_eq!(drawn.len(), 1);
    assert_eq!(drawn[0].row, 1);

    running.click_with(drawn[0].bounds.center(), Modifiers::default(), |_| {});
    assert_eq!(running.text(FILE), "let user = 1;\nexport { user };\n");
    running.wait_until("the marks of the new text", |running| {
        running.read(|cx| decorations.read(cx).shown(cx).is_empty())
    });
    assert!(running.read(|cx| decorations.read(cx).icons(cx).is_empty()));
}
