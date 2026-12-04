//! The rows of a table and the fields of a form (PL-9): what a window gets is what it can show, and an answer
//! that it cannot is an error of the plugin (REL-1).

use super::*;
use crate::{
    api::{
        Handlers,
        command_handler::CommandHandler,
        commands::Parameter,
        icons::{ActionIcon, Icon},
        manifest::StringResource,
        texts::Message,
        tool_window_handler::ToolWindowHandler,
        tool_windows::{
            CellIcon, CellKind, ChoiceField, FieldChoice, FieldKind, FormContent, FormField,
            FormSubmit, ListItem, NumberField, TableCell, TableColumn, TableContent, TablePage,
            TableRow, TableSort, TextField, TreeNode,
        },
    },
    testing::with_toggle,
};

const TABLE: &str = "a.table";
const FORM: &str = "a.form";
const APPLY: &str = "a.apply";

/// What the plugin answers; without a page it never answers.
#[derive(Default)]
struct Answers {
    page: Mutex<Option<TablePage>>,
    form: Mutex<Option<FormContent>>,
    log: Log,
}

impl ToolWindowHandler for Answers {
    fn tree_children(
        &self,
        _: String,
        _: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
        Box::pin(ready(Ok(Vec::new())))
    }

    fn list_items(&self, _: String) -> BoxFuture<'_, Result<Vec<ListItem>, ApiError>> {
        Box::pin(ready(Ok(Vec::new())))
    }

    fn text(&self, _: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(ready(Ok(String::new())))
    }

    fn table_rows(
        &self,
        window: String,
        sort: Option<TableSort>,
        first: u32,
        count: u32,
    ) -> BoxFuture<'_, Result<TablePage, ApiError>> {
        let sort = sort.map_or(String::new(), |sort| format!(" by {}", sort.by));
        let call = format!("rows {window}{sort} {first} {count}");
        self.log.lock().unwrap().push(call);
        let page = self.page.lock().unwrap().clone();
        Box::pin(async move {
            match page {
                Some(page) => Ok(page),
                None => pending().await,
            }
        })
    }

    fn form(&self, window: String) -> BoxFuture<'_, Result<FormContent, ApiError>> {
        self.log.lock().unwrap().push(format!("form {window}"));
        let form = self.form.lock().unwrap().clone().expect("a form");
        Box::pin(ready(Ok(form)))
    }

    fn event(&self, _: String, _: ToolWindowEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(ready(Ok(())))
    }
}

struct Nothing;

impl CommandHandler for Nothing {
    fn run(&self, _: String, _: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(ready(Ok(())))
    }
}

fn column(id: &str, kind: CellKind) -> TableColumn {
    TableColumn {
        id: id.into(),
        title_key: "title".into(),
        kind,
        width: None,
        sortable: true,
    }
}

fn parameter(name: &str, kind: ValueKind, required: bool) -> Parameter {
    Parameter {
        name: name.into(),
        kind,
        required,
    }
}

/// The plugin `a` with a table of a file, its line, a check box and an icon, a form whose button runs `a.apply`,
/// and a tree; `b` has a command of its own.
fn table_calls(answers: Arc<Answers>) -> Calls {
    let table = ContentKind::Table(TableContent {
        columns: vec![
            column("file", CellKind::Text),
            column("line", CellKind::Number),
            column("done", CellKind::Check),
            column("state", CellKind::Icon),
        ],
    });
    let apply = Command {
        parameters: vec![
            parameter("pattern", ValueKind::Text, true),
            parameter("limit", ValueKind::Integer, false),
            parameter("ratio", ValueKind::Number, false),
            parameter("done", ValueKind::Boolean, true),
            parameter("severity", ValueKind::Text, false),
        ],
        ..command(APPLY)
    };
    let mut contributions = Vec::from(with_toggle(tool_window(TABLE, table)));
    contributions.push(tool_window(FORM, ContentKind::Form).into());
    contributions.push(tool_window("a.tree", ContentKind::Tree).into());
    contributions.push(apply.into());
    let mut a = plugin("a", contributions);
    a.manifest.strings = vec![StringResource {
        locale: "en".into(),
        toml: "title = \"Title\"\nlimit = \"At most %{count}\"".into(),
    }];
    a.handlers = Handlers {
        command_handler: Some(Arc::new(Nothing)),
        tool_window_handler: Some(answers),
        ..Handlers::default()
    };
    let mut b = plugin("b", vec![command("b.apply").into()]);
    b.handlers.command_handler = Some(Arc::new(Nothing));
    let registry = Registry::new();
    registry.register(a, TrustLevel::BuiltIn).unwrap();
    registry.register(b, TrustLevel::BuiltIn).unwrap();
    Calls::with_limits(registry, Arc::new(ThreadRuntime), LONG)
}

fn row(id: &str, line: f64) -> TableRow {
    TableRow {
        id: id.into(),
        cells: vec![
            TableCell::Label(Label::Data(format!("{id}.ts"))),
            TableCell::Number(line),
            TableCell::Check(false),
            TableCell::Icon(CellIcon {
                icon: Icon::Action(ActionIcon::Run),
                label: Label::Message(Message::new("title")),
            }),
        ],
    }
}

fn page(first: u32, total: u32, rows: Vec<TableRow>) -> TablePage {
    TablePage { total, first, rows }
}

fn rows(calls: &Calls, first: u32, count: u32) -> Result<TablePage, ApiError> {
    wait(calls.table_rows(TABLE, None, first, count).unwrap())
}

#[test]
fn pl9_a_table_gets_the_page_it_asked_for_in_its_order() {
    let answers = Arc::new(Answers::default());
    let long = format!("{}TODO", "x".repeat(2_000));
    let mut long_row = row("b", 2.0);
    long_row.cells[0] = TableCell::Label(Label::Data(long));
    let answer = page(100, 1_000, vec![row("a", 1.0), long_row]);
    *answers.page.lock().unwrap() = Some(answer);
    let calls = table_calls(answers.clone());

    let sort = Some(TableSort {
        by: "line".into(),
        descending: true,
    });
    let page = wait(calls.table_rows(TABLE, sort, 100, 50).unwrap()).unwrap();
    assert_eq!(
        *answers.log.lock().unwrap(),
        ["rows a.table by line 100 50"]
    );
    assert_eq!((page.first, page.total, page.rows.len()), (100, 1_000, 2));
    assert_eq!(page.rows[0], row("a", 1.0));
    // A text of the plugin's data is cut as a label of a tree node is (AR-4).
    let TableCell::Label(Label::Data(cut)) = &page.rows[1].cells[0] else {
        panic!("a label");
    };
    assert!(
        cut.chars().count() <= 502,
        "{} characters",
        cut.chars().count()
    );
}

#[test]
fn rel1_a_page_that_is_not_what_was_asked_for_is_an_error_of_the_plugin() {
    let answers = Arc::new(Answers::default());
    let calls = table_calls(answers.clone());
    let mut fewer_cells = row("a", 1.0);
    fewer_cells.cells.pop();
    let cases = [
        (page(10, 100, vec![row("a", 1.0)]), "starts at the row 10"),
        (
            page(0, 100, vec![row("a", 1.0), row("b", 2.0), row("c", 3.0)]),
            "asked for at most 2",
        ),
        (
            page(0, 1, vec![row("a", 1.0), row("b", 2.0)]),
            "the table has 1 rows",
        ),
        (
            page(0, 100, vec![fewer_cells]),
            "has 3 cells, the table has 4 columns",
        ),
        (
            page(0, 100, vec![row("a", 1.0), row("a", 2.0)]),
            "in the page twice",
        ),
    ];
    for (answer, message) in cases {
        *answers.page.lock().unwrap() = Some(answer);
        let error = rows(&calls, 0, 2).unwrap_err();
        assert_eq!(error.code, "tool-windows.invalid-table", "{message}");
        assert!(error.message.contains(message), "{}", error.message);
        assert_eq!(error.place, "plugin a, tool window a.table");
    }
    let stats = calls.registry().stats("a").unwrap();
    assert_eq!(
        (stats.calls, stats.errors),
        (5, 5),
        "the errors are the plugin's"
    );

    // Past the end of a table that got shorter there is nothing, and that is no mistake.
    *answers.page.lock().unwrap() = Some(page(200, 150, Vec::new()));
    assert!(rows(&calls, 200, 100).unwrap().rows.is_empty());
}

#[test]
fn pl9_rows_are_asked_for_only_in_a_window_with_a_table() {
    let calls = table_calls(Arc::new(Answers::default()));
    let Err(error) = calls.table_rows("a.tree", None, 0, 10) else {
        panic!("a tree has no rows");
    };
    assert_eq!(error.code, "tool-windows.wrong-content");
    assert_eq!(error.message, "the content of the window is Tree");
    assert_eq!(error.expected, "a window whose content is Table");
    let Err(error) = calls.form(TABLE) else {
        panic!("a table has no fields");
    };
    assert_eq!(error.code, "tool-windows.wrong-content");
    assert_eq!(error.message, "the content of the window is Table");
    let Err(error) = calls.tree_children(FORM, None) else {
        panic!("a form has no nodes");
    };
    assert_eq!(error.message, "the content of the window is Form");
}

/// The window drops a page that went out of sight before it came (AR-4): the plugin stops working on it, and
/// that is no mistake of the plugin.
#[test]
fn ar4_a_request_for_rows_that_is_dropped_is_cancelled() {
    let answers = Arc::new(Answers::default());
    let calls = table_calls(answers.clone());
    let request = calls.table_rows(TABLE, None, 0, 100).unwrap();
    eventually(|| !answers.log.lock().unwrap().is_empty());
    drop(request);
    eventually(|| {
        let stats = calls.registry().stats("a").unwrap();
        stats.calls == 1
    });
    let stats = calls.registry().stats("a").unwrap();
    assert_eq!(stats.errors, 0);
}

fn field(id: &str, kind: FieldKind) -> FormField {
    FormField {
        id: id.into(),
        label_key: "title".into(),
        description_key: None,
        required: false,
        kind,
        error: None,
    }
}

fn number(value: Option<f64>, min: Option<f64>, max: Option<f64>, integer: bool) -> FieldKind {
    FieldKind::Number(NumberField {
        value,
        min,
        max,
        integer,
    })
}

fn choice(value: Option<&str>, choices: &[&str]) -> FieldKind {
    let choices = choices.iter().map(|value| FieldChoice {
        value: (*value).into(),
        label: Label::Data(value.to_uppercase()),
    });
    FieldKind::Choice(ChoiceField {
        value: value.map(str::to_owned),
        choices: choices.collect(),
    })
}

/// Every parameter of `a.apply`.
fn good_form() -> FormContent {
    let text = FieldKind::Text(TextField {
        value: "TODO".into(),
        placeholder_key: Some("title".into()),
    });
    FormContent {
        fields: vec![
            FormField {
                required: true,
                description_key: Some("title".into()),
                ..field("pattern", text)
            },
            field("limit", number(Some(200.0), Some(1.0), Some(1e4), true)),
            field("ratio", number(Some(0.5), None, None, false)),
            field("done", FieldKind::Check(false)),
            FormField {
                error: Some(Label::Message(Message {
                    key: "limit".into(),
                    arguments: Vec::new(),
                })),
                ..field("severity", choice(Some("error"), &["warning", "error"]))
            },
        ],
        submit: FormSubmit {
            title_key: "title".into(),
            command: APPLY.into(),
        },
    }
}

fn form(answers: &Answers, calls: &Calls, form: FormContent) -> Result<FormContent, ApiError> {
    *answers.form.lock().unwrap() = Some(form);
    wait(calls.form(FORM).unwrap())
}

#[test]
fn pl9_a_form_whose_fields_fit_its_command_is_shown() {
    let answers = Arc::new(Answers::default());
    let calls = table_calls(answers.clone());
    assert_eq!(form(&answers, &calls, good_form()).unwrap(), good_form());
    assert_eq!(*answers.log.lock().unwrap(), ["form a.form"]);

    // Optional parameters may have no field, and an integer one takes a whole number field only.
    let mut fewer = good_form();
    fewer
        .fields
        .retain(|field| ["pattern", "done"].contains(&field.id.as_str()));
    assert!(form(&answers, &calls, fewer).is_ok());
}

#[test]
fn pl9_a_form_that_contradicts_itself_or_its_command_is_refused() {
    let answers = Arc::new(Answers::default());
    let calls = table_calls(answers.clone());
    let changed = |change: &dyn Fn(&mut FormContent)| {
        let mut form = good_form();
        change(&mut form);
        form
    };
    let set = |id: &'static str, kind: FieldKind| {
        move |form: &mut FormContent| {
            let field = form.fields.iter_mut().find(|field| field.id == id).unwrap();
            field.kind = kind.clone();
        }
    };
    let cases: Vec<(FormContent, &str)> = vec![
        (
            changed(&|form| form.submit.command = "b.apply".into()),
            "the plugin has no command `b.apply`",
        ),
        (
            changed(&|form| form.submit.command = "a.missing".into()),
            "the plugin has no command `a.missing`",
        ),
        (
            changed(&|form| form.fields.push(field("done", FieldKind::Check(true)))),
            "the field `done` is listed twice",
        ),
        (
            changed(&|form| form.fields.push(field("other", FieldKind::Check(true)))),
            "has no parameter `other`",
        ),
        (
            changed(&set("done", choice(None, &["yes"]))),
            "the field `done` is a choice, the parameter of the command is of the kind boolean",
        ),
        (
            changed(&set("limit", number(None, None, None, false))),
            "the field `limit` is a field of a number, the parameter of the command is of the kind integer",
        ),
        (
            changed(&|form| form.fields[0].required = false),
            "requires the parameter `pattern`, and its field may be left empty",
        ),
        (
            changed(&|form| form.fields.retain(|field| field.id != "done")),
            "requires the parameter `done`, and no field gives it",
        ),
        (
            changed(&set("limit", number(None, Some(10.0), Some(1.0), true))),
            "the minimum 10 of the field `limit` is above its maximum 1",
        ),
        (
            changed(&set("ratio", number(Some(f64::NAN), None, None, false))),
            "not a finite number",
        ),
        (
            changed(&set("limit", number(Some(2.5), None, None, true))),
            "the value 2.5 of the field `limit` is not a whole number",
        ),
        (
            changed(&set("severity", choice(None, &[]))),
            "the choice `severity` has no choices",
        ),
        (
            changed(&set("severity", choice(None, &["error", "error"]))),
            "the choice `error` is listed twice",
        ),
        (
            changed(&set("severity", choice(Some("fatal"), &["error"]))),
            "`fatal` is not one of the choices",
        ),
    ];
    for (answer, message) in cases {
        let error = form(&answers, &calls, answer).unwrap_err();
        assert_eq!(error.code, "tool-windows.invalid-form", "{message}");
        assert!(error.message.contains(message), "{}", error.message);
        assert_eq!(error.place, "plugin a, tool window a.form");
    }
}

/// QA-4: what the form names is in the resources of the plugin.
#[test]
fn qa4_a_form_names_texts_that_the_plugin_has() {
    let answers = Arc::new(Answers::default());
    let calls = table_calls(answers.clone());
    let missing: [&dyn Fn(&mut FormContent); 4] = [
        &|form| form.submit.title_key = "missing".into(),
        &|form| form.fields[0].label_key = "missing".into(),
        &|form| form.fields[0].description_key = Some("missing".into()),
        &|form| form.fields[4].error = Some(Label::Message(Message::new("missing"))),
    ];
    for change in missing {
        let mut answer = good_form();
        change(&mut answer);
        let error = form(&answers, &calls, answer).unwrap_err();
        assert_eq!(error.code, "strings.missing-text");
        assert_eq!(error.message, "there is no English text `missing`");
    }
}
