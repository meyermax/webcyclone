//! The diagrams of a Markdown text (L26, LG-081, docs/decisions/0208): a block ` ```mermaid ` is drawn by the library of Rune,
//! which parses and lays it out itself — no script runs, nothing comes from the network, and nothing in a drawing is a link.
//!
//! Somebody else may have written the text, so what is drawn has a limit: of its length, of its items (Rune has it) and of
//! the time. A layout cannot be stopped on its way: one that took too long is not drawn again, nor is a text as long as it.
//! What is not drawn says why, over its text.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use rune::{El, TextStyle, col, text};
use rune_kit::{
    MarkdownRenderers, MarkdownStyle,
    mermaid::{self, MermaidError},
};
use rust_i18n::t;
use webcyclone_core::api::themes::ColorRole;
use webcyclone_view_api::{Look, UI_TEXT_SIZE};

/// A longer text of a diagram is not read.
const LONGEST: usize = 32 * 1024;
/// So long a diagram may take: the window stands still meanwhile.
const PATIENCE: Duration = Duration::from_millis(250);
/// So much of a line is said.
const WORDS: usize = 80;

/// The key of what is said in the place of a diagram.
pub const NOTE: &str = "markdown-diagram-note";

/// Why there is no drawing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wrong {
    Long,
    Slow,
    NotRead(MermaidError),
}

impl Wrong {
    fn words(&self) -> String {
        let shown = |words: &str| -> String {
            let words = words.trim();
            let some: String = words.chars().take(WORDS).collect();
            match some.len() < words.len() {
                true => some + "…",
                false => some,
            }
        };
        let said = match self {
            Self::Slow => t!("editor.markdown.diagram.slow"),
            Self::NotRead(MermaidError::Empty) => t!("editor.markdown.diagram.empty"),
            Self::NotRead(MermaidError::UnsupportedDiagram { header }) => {
                t!("editor.markdown.diagram.unknown", kind = shown(header))
            }
            Self::Long
            | Self::NotRead(
                MermaidError::ItemLimitExceeded { .. }
                | MermaidError::DepthLimitExceeded { .. }
                | MermaidError::LayoutLimitExceeded { .. },
            ) => t!("editor.markdown.diagram.big"),
            Self::NotRead(MermaidError::NoItems {
                line: Some(line),
                statement: Some(statement),
                ..
            }) => t!(
                "editor.markdown.diagram.line",
                line = line,
                words = shown(statement)
            ),
            Self::NotRead(_) => t!("editor.markdown.diagram.not_read"),
        };
        said.into_owned()
    }
}

/// How much is drawn, as the texts of this preview showed it.
struct Limits {
    /// A text as long as this is not tried.
    longest: Cell<usize>,
    patience: Duration,
}

impl Limits {
    fn new(patience: Duration) -> Self {
        Self {
            longest: Cell::new(LONGEST + 1),
            patience,
        }
    }

    fn draw(&self, source: &str, style: &MarkdownStyle) -> Result<El, Wrong> {
        if source.len() > LONGEST {
            return Err(Wrong::Long);
        }
        if source.len() >= self.longest.get() {
            return Err(Wrong::Slow);
        }
        let started = Instant::now();
        let drawn = mermaid::try_render(source, style);
        if started.elapsed() > self.patience {
            self.longest.set(source.len());
            return Err(Wrong::Slow);
        }
        drawn.map_err(Wrong::NotRead)
    }
}

/// What a preview draws its diagrams with. It is made once for a look: the view of Markdown builds everything again when it
/// gets another one.
#[derive(Default)]
pub struct Diagrams {
    made: RefCell<Option<(Colors, MarkdownRenderers)>>,
}

/// The colors of what is said, and the size of its letters.
type Colors = ([rune::Color; 2], f32);

impl Diagrams {
    pub fn renderers(&self, look: &Look, size: f32) -> MarkdownRenderers {
        let colors = ([look.text(), look.color(ColorRole::Warning)], size);
        let mut made = self.made.borrow_mut();
        match &*made {
            Some((of, renderers)) if *of == colors => renderers.clone(),
            _ => {
                let renderers = drawn_with(Rc::new(Limits::new(patience())), colors);
                *made = Some((colors, renderers.clone()));
                renderers
            }
        }
    }
}

/// A computer that runs all the tests at once draws nothing in time.
fn patience() -> Duration {
    match cfg!(any(test, feature = "testing")) {
        true => Duration::from_secs(60),
        false => PATIENCE,
    }
}

fn drawn_with(limits: Rc<Limits>, colors: Colors) -> MarkdownRenderers {
    MarkdownRenderers::new().with_diagram(move |source, context| {
        let drawn = limits.draw(source, context.style);
        Some(drawn.unwrap_or_else(|wrong| instead(source, &wrong, colors)))
    })
}

/// Why there is no drawing, over the text of the diagram.
fn instead(source: &str, wrong: &Wrong, ([ink, warning], size): Colors) -> El {
    // The rest of a text that is too long says nothing more.
    let shown = &source[..source.floor_char_boundary(LONGEST)];
    let note = text(wrong.words())
        .key(NOTE)
        .role("note")
        .font(TextStyle::new(UI_TEXT_SIZE, 400.))
        .color(warning)
        .wrap();
    let source = text(shown.trim_end().to_owned())
        .font(TextStyle::new(size - 1., 400.).mono())
        .color(ink)
        .wrap();
    col().w_full().gap(6.).child(note).child(source)
}

/// Where a diagram stays a text: a card of a hint has no room for it.
pub fn none() -> MarkdownRenderers {
    thread_local! {
        static NONE: MarkdownRenderers = MarkdownRenderers::new().with_diagram(|_, _| None);
    }
    NONE.with(Clone::clone)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(source: &str) -> Result<(), String> {
        let limits = Limits::new(Duration::from_secs(60));
        let drawn = limits.draw(source, &MarkdownStyle::neutral(false));
        drawn.map(drop).map_err(|wrong| wrong.words())
    }

    /// L26, LG-081: the kinds of diagrams that people write are drawn; what is not says why.
    #[test]
    fn l26_lg081_a_diagram_is_drawn_or_says_why_not() {
        for source in [
            "flowchart LR\n  A[One] --> B{Two}\n",
            "sequenceDiagram\n  A->>B: Hi\n",
            "classDiagram\n  class A {\n    +int b\n  }\n",
            "erDiagram\n  A ||--o{ B : has\n",
            "gantt\n  dateFormat YYYY-MM-DD\n  One :a, 2026-01-01, 3d\n",
            "pie\n  \"a\" : 3\n  \"b\" : 1\n",
        ] {
            assert_eq!(drawn(source), Ok(()), "{source}");
        }
        for (source, why) in [
            ("", "The diagram is empty"),
            ("kanban\n  a\n", "Diagrams of the kind kanban are not drawn"),
        ] {
            assert_eq!(drawn(source), Err(why.to_owned()), "{source}");
        }
        assert!(drawn("sequenceDiagram\n  ?? !!\n").is_err());
    }

    /// L26: of a long line only the beginning is said.
    #[test]
    fn l26_only_the_beginning_of_a_long_line_is_said() {
        for (long, shown) in [
            (WORDS, "я".repeat(WORDS)),
            (WORDS + 1, "я".repeat(WORDS) + "…"),
        ] {
            let header = format!(" {}", "я".repeat(long));
            let wrong = Wrong::NotRead(MermaidError::UnsupportedDiagram { header });
            let words = format!("Diagrams of the kind {shown} are not drawn");
            assert_eq!(wrong.words(), words);
        }
    }

    /// L26, SEC-1: a text of somebody else has a limit: of its length, of its items, and of the time it took once.
    #[test]
    fn l26_sec1_a_big_diagram_is_not_drawn() {
        let big = "The diagram is too big to be drawn".to_owned();
        let long = format!("flowchart LR\n  A[{}]\n", "a".repeat(LONGEST));
        assert_eq!(drawn(&long), Err(big.clone()));
        let nodes: String = (0..600).map(|at| format!("  a{at} --> b{at}\n")).collect();
        assert_eq!(drawn(&format!("flowchart LR\n{nodes}")), Err(big));

        let limits = Limits::new(Duration::ZERO);
        let style = MarkdownStyle::neutral(false);
        let source = "flowchart LR\n  A --> B\n";
        let wrong = |source: &str| limits.draw(source, &style).map(drop).unwrap_err();
        assert_eq!(wrong(source), Wrong::Slow);
        assert_eq!(limits.longest.get(), source.len());
        // It is not tried again, a shorter one is.
        assert_eq!(wrong(&format!("{source}  B --> C\n")), Wrong::Slow);
        assert_eq!(limits.longest.get(), source.len());
        assert_eq!(wrong("flowchart LR\n  A\n"), Wrong::Slow);
        assert!(limits.longest.get() < source.len());
    }

    /// NFR-1: the biggest diagrams that are drawn do not hold the window for long.
    #[test]
    fn l26_nfr1_the_biggest_diagram() {
        let links = (0..390).map(|at| format!("  n{} --> n{}\n", at % 40, (at * 7 + 1) % 40));
        let source = format!("flowchart TD\n{}", links.collect::<String>());
        let started = Instant::now();
        let limits = Limits::new(Duration::from_secs(60));
        let _ = limits.draw(&source, &MarkdownStyle::neutral(false));
        assert!(started.elapsed() < Duration::from_secs(10));
    }
}
