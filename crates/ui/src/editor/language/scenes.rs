//! The scenes of the language and of the navigation (`--scene s1-…`): a file of TypeScript in front with the provider of
//! [`sample`](super::sample), which answers at once, so the pictures, the scenarios and the benchmark need no server.

use std::collections::BTreeMap;

use webcyclone_core::api::{
    diagnostics::{Diagnostic, DiagnosticTag, Severity},
    languages::{
        CompletionDetails, CompletionItem, HoverText, Location, RenameCheck, RenameTarget,
        Signature, SignatureHelp, SignatureParameter, SymbolKind, Target,
    },
    text::{Position, Range, Span},
};

use super::sample::{Answers, PROVIDER, SampleLanguage, item, outline};
use crate::{
    editor::{
        sample::{SAMPLE_FILE, open_generated, open_text},
        text,
    },
    window::{State, set_dark},
};

/// The file in front, in memory: the project of the scenes has only [`SAMPLE_FILE`], which it imports.
pub const FILE: &str = "src/shapes.ts";

pub const TEXT: &str = r#"import { greet } from "./greet";

export interface Shape {
  readonly name: string;
  area(): number;
}

export class Circle implements Shape {
  readonly name = "circle";

  constructor(private readonly radius: number) {}

  area(): number {
    return Math.PI * this.radius ** 2;
  }
}

export class Square implements Shape {
  readonly name = "square";

  constructor(private readonly side: number) {}

  area(): number {
    return this.side ** 2;
  }
}

// Привет 👋: the largest one of the shapes.
export function largest(shapes: readonly Shape[]): Shape | undefined {
  const sorted = [...shapes].sort((one, other) => other.area() - one.area());
  return sorted[0];
}

const unused = 1;
console.log(greet(largest([new Circle(2), new Square(3)])?.nam ?? "nobody"));
"#;

/// The scene of [`TEXT`] in front with the caret at its end, in the theme of an appearance.
pub fn open(s: &mut State, dark: bool) {
    set_dark(s, dark);
    open_text(s, FILE, TEXT.into());
    provide(s, answers());
    let Some(project) = &s.project else {
        return;
    };
    let version = s.editor.front().map(|tab| tab.version);
    let _ = project.host.diagnostics.publish(
        PROVIDER.into(),
        FILE.into(),
        version,
        vec![
            diagnostic(
                name("?.nam", "nam"),
                Severity::Error,
                "Property 'nam' does not exist on type 'Shape'. Did you mean 'name'?",
            ),
            Diagnostic {
                tags: vec![DiagnosticTag::Unnecessary],
                ..diagnostic(
                    name("const unused", "unused"),
                    Severity::Hint,
                    "'unused' is declared but its value is never read.",
                )
            },
        ],
    );
}

/// The benchmark of typing with the list open: the file of 10 000 lines of the station R3, a provider with a list as
/// long as a server gives.
pub fn open_long(s: &mut State) {
    open_generated(s, 10_000);
    let words = [
        "row",
        "rowCount",
        "rows",
        "response",
        "retries",
        "rowHeight",
    ];
    let completion = (0..2_000)
        .map(|n| match words.get(n) {
            Some(word) => item(word),
            None => item(&format!("row{n}Of")),
        })
        .collect();
    let answers = Answers {
        completion,
        ..Answers::default()
    };
    provide(s, answers);
}

/// The provider of the scene instead of the plugin LSP, which would answer first that no server runs.
fn provide(s: &mut State, answers: Answers) {
    if let Some(project) = &s.project {
        let _ = project.registry.unregister("lsp");
        let _ = SampleLanguage::new(answers).register(&project.registry);
    }
    if let Some(tab) = s.editor.front.and_then(|id| s.editor.tab_mut(id)) {
        let end = tab.edit.text.len();
        tab.edit.set_caret(end);
    }
    s.editor.touched();
}

/// Where a name is in [`TEXT`]: the last one in the first text that is `around`.
fn name(around: &str, name: &str) -> Range {
    let start = TEXT.find(around).expect("the text of the scene has it")
        + around.rfind(name).expect("the name is in it");
    let position = |at| text::position(TEXT, at);
    Range::new(position(start), position(start + name.len()))
}

fn diagnostic(range: Range, severity: Severity, message: &str) -> Diagnostic {
    Diagnostic {
        range,
        severity,
        message: message.into(),
        source: Some("ts".into()),
        code: None,
        tags: Vec::new(),
        related: Vec::new(),
    }
}

fn answers() -> Answers {
    let here = |around, of| Location {
        path: FILE.into(),
        range: name(around, of),
    };
    Answers {
        completion: completion(),
        details: details(),
        hover: Some(HoverText {
            contents: "```typescript\nfunction largest(shapes: readonly Shape[]): Shape | undefined\n```\n\n\
                       The largest one of the shapes by its `area`, or nothing for no shapes."
                .into(),
            range: None,
        }),
        signatures: Some(SignatureHelp {
            signatures: vec![Signature {
                label: "largest(shapes: readonly Shape[]): Shape | undefined".into(),
                documentation: None,
                parameters: vec![SignatureParameter {
                    label: Span { start: 8, end: 32 },
                    documentation: None,
                }],
            }],
            active_signature: 0,
            active_parameter: Some(0),
        }),
        places: vec![
            (
                Target::Declaration,
                vec![Location {
                    path: SAMPLE_FILE.into(),
                    range: Range::new(Position::new(0, 16), Position::new(0, 21)),
                }],
            ),
            (
                Target::Implementation,
                vec![here("class Circle", "Circle"), here("class Square", "Square")],
            ),
            (
                Target::Usages,
                vec![
                    here("Circle implements Shape", "Shape"),
                    here("Square implements Shape", "Shape"),
                    here("readonly Shape", "Shape"),
                    here("]): Shape", "Shape"),
                ],
            ),
        ],
        rename_check: Some(RenameCheck::Possible(RenameTarget {
            range: name("function largest", "largest"),
            placeholder: "largest".into(),
        })),
        symbols: [(FILE.to_owned(), outline(TEXT))].into(),
        ..Answers::default()
    }
}

fn completion() -> Vec<CompletionItem> {
    let of = |label: &str, kind, detail: Option<&str>, origin: Option<&str>| CompletionItem {
        kind,
        detail: detail.map(str::to_owned),
        origin: origin.map(str::to_owned),
        ..item(label)
    };
    vec![
        of("Shape", SymbolKind::Interface, None, None),
        of(
            "shapes",
            SymbolKind::Variable,
            Some(": readonly Shape[]"),
            None,
        ),
        of(
            "shift",
            SymbolKind::Method,
            Some("(): Shape | undefined"),
            None,
        ),
        of(
            "short",
            SymbolKind::Function,
            Some("(text: string): string"),
            Some("./text"),
        ),
        CompletionItem {
            deprecated: true,
            ..of("showAll", SymbolKind::Function, Some("(): void"), None)
        },
        of("Square", SymbolKind::Class, None, None),
        of("largest", SymbolKind::Function, None, None),
    ]
}

fn details() -> BTreeMap<String, CompletionDetails> {
    let details = |detail: &str, documentation: &str| CompletionDetails {
        detail: Some(detail.into()),
        documentation: Some(documentation.into()),
        additional_edits: Vec::new(),
    };
    [
        (
            "Shape".to_owned(),
            details("interface Shape", "What has a `name` and an **area**."),
        ),
        (
            "shift".to_owned(),
            details(
                "(method) Array<Shape>.shift(): Shape | undefined",
                "Removes the first element from an array and returns it.\n\n\
                 If the array is empty, `undefined` is returned and the array is not modified.",
            ),
        ),
        (
            "shapes".to_owned(),
            details(
                "(parameter) shapes: readonly Shape[]",
                "The shapes to choose from.",
            ),
        ),
    ]
    .into()
}
