// Added by The WebCyclone Authors, see third_party/README.md.
//! Parsing for the editor off the main thread.
//!
//! An edit only moves the trees the highlighter has ([`tree_sitter::Tree::edit`]); the main thread never
//! waits for a parser. Two jobs run in the background:
//!
//! - the parse of the document. It starts with the edit. Edits made while it runs neither stop it nor make
//!   it useless: its tree is moved by them when it comes, and the next parse starts. So the colours are
//!   behind by one parse at most, however fast somebody types.
//! - what is read from the whole tree: the languages embedded in the document and the fold candidates. It
//!   comes after the parse; for a large document after a pause.

use std::{
    cell::RefCell,
    ops::ControlFlow,
    rc::{Rc, Weak},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use gpui::{
    AsyncWindowContext, BackgroundExecutor, Context, Priority, SharedString, Task, WeakEntity,
    Window,
};
use gpui_base::input::{EditorState, FoldRange};
use ropey::Rope;
use tree_sitter::{InputEdit, ParseOptions, Tree};

use super::{
    LanguageRegistry, SyntaxHighlighter,
    highlighter::{
        INJECTION_PARSE_TIMEOUT, InjectionLayer, InjectionParseData, parse_input_bytes,
    },
    input_adapter::extract_fold_ranges,
};

/// A document larger than this is read as a whole only after [`READ_PAUSE`].
pub(super) const LARGE_DOCUMENT_BYTES: usize = 256 * 1024;
const READ_PAUSE: Duration = Duration::from_millis(150);

pub(super) struct BackgroundParse {
    highlighter: Rc<RefCell<SyntaxHighlighter>>,
    jobs: Rc<RefCell<Jobs>>,
}

#[derive(Default)]
struct Jobs {
    parse: Job,
    read: Job,
    /// The tree changed while the last reading ran.
    read_again: bool,
}

#[derive(Default)]
struct Job {
    /// Dropping it cancels the work.
    task: Option<Task<()>>,
    runs: bool,
    /// Made since the job took the text it works on.
    edits: Vec<InputEdit>,
}

impl Job {
    fn cancel(&mut self) {
        *self = Self::default();
    }

    /// The edits the result of the job does not have.
    fn take_edits(&mut self) -> Vec<InputEdit> {
        std::mem::take(&mut self.edits)
    }
}

impl BackgroundParse {
    pub(super) fn new(highlighter: Rc<RefCell<SyntaxHighlighter>>) -> Self {
        Self {
            highlighter,
            jobs: Rc::default(),
        }
    }

    /// Stop: what the jobs work on has nothing to do with the document any more.
    pub(super) fn cancel(&self) {
        let mut jobs = self.jobs.borrow_mut();
        jobs.parse.cancel();
        jobs.read.cancel();
        jobs.read_again = false;
    }

    /// The trees of the highlighter were moved by `edits`, parse the text again.
    pub(super) fn edited(
        &self,
        edits: &[InputEdit],
        folding: bool,
        window: &mut Window,
        cx: &mut Context<EditorState>,
    ) {
        let mut jobs = self.jobs.borrow_mut();
        jobs.read.edits.extend_from_slice(edits);
        if jobs.parse.runs {
            jobs.parse.edits.extend_from_slice(edits);
            return;
        }
        jobs.parse.runs = true;
        let shared = self.downgrade();
        jobs.parse.task = Some(cx.spawn_in(window, async move |editor, cx| {
            shared.parse(folding, editor, cx).await;
        }));
    }

    fn downgrade(&self) -> Shared {
        Shared {
            highlighter: Rc::downgrade(&self.highlighter),
            jobs: Rc::downgrade(&self.jobs),
        }
    }

    fn read(
        &self,
        folding: bool,
        cx: &mut AsyncWindowContext,
        editor: &WeakEntity<EditorState>,
    ) {
        let mut jobs = self.jobs.borrow_mut();
        if jobs.read.runs {
            jobs.read_again = true;
            return;
        }
        jobs.read.runs = true;
        let shared = self.downgrade();
        let editor = editor.clone();
        jobs.read.task = Some(cx.spawn(async move |cx| {
            shared.read(folding, editor, cx).await;
        }));
    }
}

/// What a job keeps while it waits: the editor may go away meanwhile.
struct Shared {
    highlighter: Weak<RefCell<SyntaxHighlighter>>,
    jobs: Weak<RefCell<Jobs>>,
}

impl Shared {
    fn upgrade(&self) -> Option<BackgroundParse> {
        Some(BackgroundParse {
            highlighter: self.highlighter.upgrade()?,
            jobs: self.jobs.upgrade()?,
        })
    }

    async fn parse(
        &self,
        folding: bool,
        editor: WeakEntity<EditorState>,
        cx: &mut AsyncWindowContext,
    ) {
        let cancelled = CancelOnDrop::default();
        loop {
            let Some(this) = self.upgrade() else {
                return;
            };
            let parse = {
                let highlighter = this.highlighter.borrow();
                let mut jobs = this.jobs.borrow_mut();
                jobs.parse.edits.clear();
                Parse {
                    language: highlighter.language().clone(),
                    text: highlighter.text().clone(),
                    old_tree: highlighter.tree().cloned(),
                    cancelled: cancelled.0.clone(),
                }
            };
            drop(this);
            let parsed = cx
                .background_executor()
                .spawn_with_priority(Priority::High, async move { parse.run() })
                .await;

            let Some(this) = self.upgrade() else {
                return;
            };
            let Some(Parsed { mut tree, changed }) = parsed else {
                this.jobs.borrow_mut().parse.runs = false;
                return;
            };
            let edits = this.jobs.borrow_mut().parse.take_edits();
            for edit in &edits {
                tree.edit(edit);
            }
            let replaced = this.highlighter.borrow_mut().replace_tree(tree);
            drop_in_background(replaced, cx.background_executor());
            if changed && editor.update(cx, |_, cx| cx.notify()).is_err() {
                return;
            }
            if edits.is_empty() {
                this.jobs.borrow_mut().parse.runs = false;
                this.read(folding, cx, &editor);
                return;
            }
        }
    }

    async fn read(
        &self,
        folding: bool,
        editor: WeakEntity<EditorState>,
        cx: &mut AsyncWindowContext,
    ) {
        loop {
            let is_large = {
                let Some(this) = self.upgrade() else {
                    return;
                };
                let highlighter = this.highlighter.borrow();
                highlighter.text().len() > LARGE_DOCUMENT_BYTES
            };
            if is_large {
                cx.background_executor().timer(READ_PAUSE).await;
            }

            let Some(this) = self.upgrade() else {
                return;
            };
            let read = {
                let highlighter = this.highlighter.borrow();
                let mut jobs = this.jobs.borrow_mut();
                jobs.read_again = false;
                let tree = highlighter.tree().cloned();
                let injections = highlighter.injection_parse_data();
                // A tree that waits for a parse is read when that has come.
                let tree = tree.filter(|tree| !tree.root_node().has_changes());
                let is_needed = folding || injections.is_some();
                let Some(tree) = tree.filter(|_| is_needed) else {
                    jobs.read.runs = false;
                    return;
                };
                jobs.read.edits.clear();
                Read {
                    tree,
                    text: highlighter.text().clone(),
                    injections,
                    folding,
                }
            };
            drop(this);
            let found = cx
                .background_executor()
                .spawn(async move { read.run() })
                .await;

            let Some(this) = self.upgrade() else {
                return;
            };
            let edits = this.jobs.borrow_mut().read.take_edits();
            let replaced = this
                .highlighter
                .borrow_mut()
                .replace_injection_layers(found.injections, &edits);
            let layers_changed =
                !replaced.is_empty() || !this.highlighter.borrow().injection_layers().is_empty();
            drop_in_background(replaced, cx.background_executor());
            // The candidates have the numbers of lines, so they are only good for the text they were read
            // from. Meanwhile the editor moves the ones it has.
            let folds = found.folds.filter(|_| edits.is_empty());
            let shown = editor.update(cx, |editor, cx| {
                match folds.filter(|folds| folds != editor.fold_candidates()) {
                    Some(folds) => editor.apply_highlighter_fold_candidates(folds, cx),
                    None if layers_changed => cx.notify(),
                    None => {}
                }
            });
            let mut jobs = this.jobs.borrow_mut();
            if shown.is_err() || !jobs.read_again {
                jobs.read.runs = false;
                return;
            }
        }
    }
}

/// Every edit leaves a tree that shares most of its nodes with the next one, but a tree of another text
/// takes a while to free.
pub(super) fn drop_in_background(replaced: impl Send + 'static, executor: &BackgroundExecutor) {
    executor
        .spawn_with_priority(Priority::Low, async move { drop(replaced) })
        .detach();
}

#[derive(Default)]
struct CancelOnDrop(Arc<AtomicBool>);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

struct Parse {
    language: SharedString,
    text: Rope,
    old_tree: Option<Tree>,
    cancelled: Arc<AtomicBool>,
}

struct Parsed {
    tree: Tree,
    /// Whether the nodes are others than in the old tree, so the colours may be.
    changed: bool,
}

impl Parse {
    fn run(self) -> Option<Parsed> {
        let (mut parser, grammar) = LanguageRegistry::singleton().parser(&self.language).ok()?;
        parser.set_language(&grammar).ok()?;
        let mut progress = |_: &tree_sitter::ParseState| {
            if self.cancelled.load(Ordering::Relaxed) {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        };
        let options = ParseOptions::new().progress_callback(&mut progress);
        let tree = parser.parse_with_options(
            &mut |offset, _| parse_input_bytes(&self.text, offset),
            self.old_tree.as_ref(),
            Some(options),
        )?;
        let changed = self
            .old_tree
            .is_none_or(|old| old.changed_ranges(&tree).len() > 0);
        Some(Parsed { tree, changed })
    }
}

struct Read {
    tree: Tree,
    text: Rope,
    injections: Option<InjectionParseData>,
    folding: bool,
}

struct Found {
    injections: Vec<InjectionLayer>,
    folds: Option<Vec<FoldRange>>,
}

impl Read {
    fn run(self) -> Found {
        let injections = self.injections.map_or_else(Vec::new, |data| {
            SyntaxHighlighter::compute_injection_layers(
                data,
                &self.tree,
                &self.text,
                Some(INJECTION_PARSE_TIMEOUT),
            )
        });
        let folds = self.folding.then(|| extract_fold_ranges(&self.tree));
        Found { injections, folds }
    }
}
