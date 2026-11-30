//! The diff of gpui-kit in a real window (GIT-3, GIT-2): build, frames of the scroll, Split and Unified, the
//! next change, a revert mark on each group of changes and a card «include in commit» under it.
//!
//!   probe diff <case> <split|unified> <light|dark> [--frames N] [--cards] [--builtin] [--picture FILE]

use std::{
    cell::RefCell,
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Bounds, Context, Entity, Focusable as _,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, canvas,
    component::{
        ActiveTheme as _, Theme, ThemeMode,
        checkbox::Checkbox,
        diff::{
            Diff, DiffAnnotation, DiffDecoration, DiffEvent, DiffFile, DiffGutterMarker,
            DiffHunkSeparator, DiffLinePosition, DiffLineRange, DiffMode, DiffSide, DiffState,
        },
        h_flex,
        highlighter::SyntaxHighlighter,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use crate::{
    bench::{ms, rss_kib},
    frames::{self, frame_after},
    patch::{self, Group},
    texts,
};

/// One file of the diff: its texts, its groups and which of them go to the commit.
#[derive(Clone)]
struct Model {
    path: String,
    old: String,
    new: String,
    binary: bool,
    groups: Vec<Group>,
    included: Vec<bool>,
}

impl Model {
    fn new(path: &str, old: String, new: String) -> Self {
        let binary = patch::is_binary(old.as_bytes()) || patch::is_binary(new.as_bytes());
        let groups = if binary {
            Vec::new()
        } else {
            patch::imara_groups(&old, &new, imara_diff::Algorithm::Histogram)
        };
        let included = vec![true; groups.len()];
        Self {
            path: path.into(),
            old,
            new,
            binary,
            groups,
            included,
        }
    }

    fn patch(&self, context: Option<usize>) -> String {
        if self.binary {
            return patch::binary(&self.path);
        }
        let (old, new) = (patch::lines(&self.old), patch::lines(&self.new));
        patch::unified(&self.path, &old, &new, &self.groups, context)
    }

    /// The revert of one group: its old lines come back into the new text (GIT-3).
    fn revert(&mut self, group: usize) {
        let (old, new) = (patch::lines(&self.old), patch::lines(&self.new));
        let mut keep = vec![true; self.groups.len()];
        keep[group] = false;
        self.new = patch::apply_some(&old, &new, &self.groups, &keep);
        self.groups = patch::imara_groups(&self.old, &self.new, imara_diff::Algorithm::Histogram);
        self.included = vec![true; self.groups.len()];
    }

    /// Where the mark of a group is: its first line, on the side that is shown first.
    fn mark(&self, group: &Group, mode: DiffMode) -> DiffLinePosition {
        let on_old =
            DiffLinePosition::new(self.path.clone(), DiffSide::Original, group.old.start + 1);
        let on_new =
            DiffLinePosition::new(self.path.clone(), DiffSide::Modified, group.new.start + 1);
        match mode {
            // Unified: the deleted lines come first.
            DiffMode::Unified if !group.old.is_empty() => on_old,
            DiffMode::Unified => on_new,
            // Split: the right column, the text that is there now.
            _ if !group.new.is_empty() => on_new,
            _ => on_old,
        }
    }

    /// The last line of a group, for the card under it.
    fn last(&self, group: &Group) -> DiffLinePosition {
        if group.new.is_empty() {
            DiffLinePosition::new(self.path.clone(), DiffSide::Original, group.old.end)
        } else {
            DiffLinePosition::new(self.path.clone(), DiffSide::Modified, group.new.end)
        }
    }

    /// The lines of a group as a range of the view.
    fn range(&self, group: &Group) -> DiffLineRange {
        if group.new.is_empty() {
            DiffLineRange::new(
                self.path.clone(),
                DiffSide::Original,
                group.old.start + 1,
                group.old.end,
            )
        } else if group.old.is_empty() {
            DiffLineRange::new(
                self.path.clone(),
                DiffSide::Modified,
                group.new.start + 1,
                group.new.end,
            )
        } else {
            DiffLineRange::new(
                self.path.clone(),
                DiffSide::Original,
                group.old.start + 1,
                group.new.end,
            )
            .with_end_side(DiffSide::Modified)
        }
    }
}

/// The cases of the measurements.
fn models(case: &str) -> (Vec<Model>, Option<usize>) {
    match case {
        // A patch of ~10 thousand lines: 8000 lines, every third one changed, three lines of context.
        "p10k" => {
            let old = texts::typescript(8_000);
            let new = texts::dense(&old, 3);
            (vec![Model::new("src/dense.ts", old, new)], Some(3))
        }
        // A file of 100 thousand lines with a hundred groups, the whole file in the patch: every unchanged
        // line can be shown on request.
        "f100k" => {
            let old = texts::typescript(100_000);
            let new = texts::changed(&old, &texts::plan(100_000, 100, 11));
            (vec![Model::new("src/large.ts", old, new)], None)
        }
        // The same with three lines of context: what a patch of git has.
        "f100k3" => {
            let old = texts::typescript(100_000);
            let new = texts::changed(&old, &texts::plan(100_000, 100, 11));
            (vec![Model::new("src/large.ts", old, new)], Some(3))
        }
        "edge" => (edge(), None),
        other => panic!("unknown case {other}: p10k, f100k, f100k3, edge"),
    }
}

/// Cyrillic, CRLF, a file without a line break at its end, a change of the line break only, a binary
/// file, very long lines.
fn edge() -> Vec<Model> {
    let crlf_old = "const a = 1;\r\nconst b = 2;\r\nconst c = 3;\r\n".to_owned();
    let crlf_new = "const a = 1;\r\nconst b = 20;\r\nconst c = 3;\r\nconst d = 4;\r\n".to_owned();
    let eol_old = "export const x = 1;\nexport const y = 2;".to_owned();
    let eol_new = "export const x = 1;\nexport const y = 3;".to_owned();
    let ending_old = "line one\nline two\nline three\n".to_owned();
    let ending_new = "line one\r\nline two\nline three\n".to_owned();
    let cyrillic_old =
        "// Привет, мир\nconst имя = \"Мир\";\nconsole.log(`Привет, ${имя}!`);\n".to_owned();
    let cyrillic_new =
        "// Привет, мир 👋\nconst имя = \"Вселенная\";\nconsole.log(`Привет, ${имя}!`);\n"
            .to_owned();
    let png_old = String::from_utf8_lossy(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR").into_owned();
    let png_new = String::from_utf8_lossy(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDX").into_owned();
    let long = |marker: &str| {
        let mut line = String::from("var bundle=[");
        for number in 0..4000 {
            line.push_str(&format!("{{id:{number},name:\"item{number}{marker}\"}},"));
        }
        line.push_str("];\n");
        format!("// minified\n{line}var end=1;\n")
    };
    vec![
        Model::new("src/crlf.ts", crlf_old, crlf_new),
        Model::new("src/no-newline.ts", eol_old, eol_new),
        Model::new("src/line-ending.txt", ending_old, ending_new),
        Model::new("src/привет.ts", cyrillic_old, cyrillic_new),
        Model::new("assets/logo.png", png_old, png_new),
        Model::new("dist/bundle.min.js", long(""), long("x")),
    ]
}

/// How long the background highlighting took: the calls and the last end.
#[derive(Default)]
struct Highlighting {
    calls: usize,
    busy: Duration,
    finished: Option<Instant>,
}

/// What a click on a mark or a card did, for the run to check.
#[derive(Default)]
struct Seen {
    marks: Vec<(usize, usize, Bounds<Pixels>)>,
    boxes: Vec<(usize, usize, Bounds<Pixels>)>,
    events: Vec<String>,
}

struct DiffProbe {
    state: Entity<DiffState>,
    models: Vec<Model>,
    context: Option<usize>,
    cards: bool,
    seen: Rc<RefCell<Seen>>,
    _events: gpui_kit::Subscription,
}

impl DiffProbe {
    fn files(&self) -> Vec<DiffFile> {
        let patch: String = self
            .models
            .iter()
            .map(|model| model.patch(self.context))
            .collect();
        DiffFile::parse(&patch).expect("the patch parses")
    }

    fn revert(&mut self, file: usize, group: usize, cx: &mut Context<Self>) {
        let mode = self.state.read(cx).mode();
        let position = self.models[file].mark(&self.models[file].groups[group], mode);
        let began = Instant::now();
        self.models[file].revert(group);
        let files = self.files();
        let built = began.elapsed();
        self.state.update(cx, |state, cx| {
            state.set_files(files, cx);
            // set_files puts the view at the top: back to the place of the change.
            state.scroll_to_line(position, cx);
        });
        self.seen.borrow_mut().events.push(format!(
            "revert {file}:{group}, patch and parse {} ms",
            ms(built)
        ));
        cx.notify();
    }

    fn toggle(&mut self, file: usize, group: usize, cx: &mut Context<Self>) {
        let included = &mut self.models[file].included[group];
        *included = !*included;
        let now = *included;
        self.seen
            .borrow_mut()
            .events
            .push(format!("include {file}:{group} = {now}"));
        cx.notify();
    }
}

impl Render for DiffProbe {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mode = self.state.read(cx).mode();
        let mut where_is: HashMap<DiffLinePosition, (usize, usize)> = HashMap::new();
        let mut markers = Vec::new();
        let mut cards = Vec::new();
        let mut excluded = Vec::new();
        for (file, model) in self.models.iter().enumerate() {
            for (ix, group) in model.groups.iter().enumerate() {
                let mark = model.mark(group, mode);
                where_is.insert(mark.clone(), (file, ix));
                markers.push(
                    DiffGutterMarker::new(("mark", file * 100_000 + ix), mark).with_label("Revert"),
                );
                if self.cards {
                    let last = model.last(group);
                    where_is.insert(last.clone(), (file, ix));
                    cards.push(DiffAnnotation::line(("card", file * 100_000 + ix), last));
                }
                if !model.included[ix] {
                    let muted = cx.theme().muted_foreground.opacity(0.18);
                    excluded.push(DiffDecoration::new(model.range(group)).with_background(muted));
                }
            }
        }
        let where_is = Rc::new(where_is);
        let probe = cx.entity().downgrade();
        let seen = self.seen.clone();
        let included: Rc<Vec<Vec<bool>>> = Rc::new(
            self.models
                .iter()
                .map(|model| model.included.clone())
                .collect(),
        );
        let mark = {
            let (where_is, probe, seen) = (where_is.clone(), probe.clone(), seen.clone());
            move |marker: &DiffGutterMarker, _: &mut Window, cx: &mut App| {
                let (file, group) = where_is.get(marker.position()).copied().unwrap_or_default();
                revert_mark(file, group, probe.clone(), seen.clone(), cx)
            }
        };
        let card = {
            let (where_is, probe, seen) = (where_is.clone(), probe.clone(), seen.clone());
            move |annotation: &DiffAnnotation, _: &mut Window, _: &mut App| {
                let position = annotation.position().expect("a line card");
                let (file, group) = where_is.get(position).copied().unwrap_or_default();
                include_card(
                    file,
                    group,
                    included[file][group],
                    probe.clone(),
                    seen.clone(),
                )
            }
        };
        div().size_full().child(
            Diff::new(&self.state)
                .size_full()
                .hunk_separator(DiffHunkSeparator::Simple)
                .gutter_markers(markers)
                .render_gutter_marker(mark)
                .decorations(excluded)
                .when(self.cards, |diff| {
                    diff.annotations(cards).render_annotation(card)
                }),
        )
    }
}

/// A mark that reverts its group, and the place it was drawn at.
fn revert_mark(
    file: usize,
    group: usize,
    probe: WeakEntity<DiffProbe>,
    seen: Rc<RefCell<Seen>>,
    cx: &App,
) -> impl IntoElement + use<> {
    let color = cx.theme().muted_foreground;
    div()
        .id(("revert", file * 100_000 + group))
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .rounded_sm()
        .text_color(color)
        .cursor_pointer()
        .hover(|this| this.bg(gpui_kit::black().opacity(0.08)))
        .child("↶")
        .child(
            canvas(
                move |bounds, _, _| seen.borrow_mut().marks.push((file, group, bounds)),
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        )
        .on_click(move |_, _, cx| {
            let _ = probe.update(cx, |probe, cx| probe.revert(file, group, cx));
        })
}

/// A card under a group: «include in commit» (GIT-2). The flag of gpui-kit (`Checkbox`) is drawn; the
/// click is taken by the whole row, an element with `on_click`, as the revert mark.
fn include_card(
    file: usize,
    group: usize,
    included: bool,
    probe: WeakEntity<DiffProbe>,
    seen: Rc<RefCell<Seen>>,
) -> impl IntoElement {
    h_flex()
        .id(("include-row", file * 100_000 + group))
        .relative()
        .gap_2()
        .cursor_pointer()
        .child(Checkbox::new(("include", file * 100_000 + group)).checked(included))
        .child("Include in commit")
        .child(SharedString::from(format!("group {}", group + 1)))
        .child(
            canvas(
                move |bounds, _, _| seen.borrow_mut().boxes.push((file, group, bounds)),
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        )
        .on_click(move |_, _, cx| {
            let _ = probe.update(cx, |probe, cx| probe.toggle(file, group, cx));
        })
}

/// A highlighter of the application with a clock: the same work as the one of gpui-kit, with the styles of the
/// theme of the moment (the hook keeps styles, not names).
fn timed_highlighter(
    clock: Arc<Mutex<Highlighting>>,
    cx: &App,
) -> impl Fn(&str, &str) -> Vec<(std::ops::Range<usize>, gpui_kit::HighlightStyle)> + Send + Sync + 'static
{
    let theme = cx.theme().highlight_theme.clone();
    let plain = std::env::var_os("PROBE_PLAIN").is_some();
    move |language, text| {
        let began = Instant::now();
        let styles = if plain {
            Vec::new()
        } else {
            let mut highlighter = SyntaxHighlighter::new(language);
            let rope = gpui_kit::component::Rope::from_str(text);
            highlighter.update(None, &rope, None);
            highlighter.styles(&(0..text.len()), &*theme)
        };
        let mut clock = clock.lock().expect("the clock");
        clock.calls += 1;
        clock.busy += began.elapsed();
        clock.finished = Some(Instant::now());
        styles
    }
}

pub struct Options {
    pub case: String,
    pub mode: DiffMode,
    pub theme: ThemeMode,
    pub frames: usize,
    pub cards: bool,
    pub builtin: bool,
    pub picture: Option<PathBuf>,
}

pub fn run(options: Options) {
    gpui_kit::platform::application().run(move |cx| {
        gpui_kit::init(cx);
        Theme::change(options.theme, None, cx);
        let rss_start = rss_kib();
        let began = Instant::now();
        let (models, context) = models(&options.case);
        let texts = began.elapsed();
        let clock = Arc::new(Mutex::new(Highlighting::default()));
        let seen = Rc::new(RefCell::new(Seen::default()));
        let mode = options.mode;
        let builtin = options.builtin;
        let cards = options.cards;
        let highlighter_clock = clock.clone();
        let probe_seen = seen.clone();
        let mut timing = Vec::new();
        let opened = gpui_kit::open_window(frames::options(cx), cx, |_, cx| {
            cx.new(|cx: &mut Context<DiffProbe>| {
                let began = Instant::now();
                let patch: String = models.iter().map(|model| model.patch(context)).collect();
                let written = began.elapsed();
                let began = Instant::now();
                let files = DiffFile::parse(&patch).expect("the patch parses");
                let parsed = began.elapsed();
                let lines = patch.lines().count();
                drop(patch);
                let began = Instant::now();
                let highlighter = timed_highlighter(highlighter_clock, cx);
                let state = cx.new(|cx| {
                    let state = DiffState::new(files, cx).with_mode(mode);
                    if builtin { state } else { state.with_syntax_highlighter(highlighter) }
                });
                let built = began.elapsed();
                timing.push(format!(
                    "patch lines {lines}; groups {}; write {} ms; parse {} ms; DiffState::new {} ms",
                    models.iter().map(|model| model.groups.len()).sum::<usize>(),
                    ms(written),
                    ms(parsed),
                    ms(built)
                ));
                let events_seen = probe_seen.clone();
                let events = cx.subscribe(&state, move |_, _, event: &DiffEvent, _| {
                    events_seen.borrow_mut().events.push(format!("{event:?}"));
                });
                DiffProbe {
                    state,
                    models,
                    context,
                    cards,
                    seen: probe_seen,
                    _events: events,
                }
            })
        });
        let (window, probe) = opened.expect("the window opens");
        println!("case {}, {:?}, {:?}, texts {} ms", options.case, options.mode, options.theme, ms(texts));
        for line in timing {
            println!("{line}");
        }
        cx.spawn(async move |cx| {
            measure(window, probe, clock, seen, rss_start, options, cx).await;
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

async fn measure(
    window: AnyWindowHandle,
    probe: Entity<DiffProbe>,
    clock: Arc<Mutex<Highlighting>>,
    seen: Rc<RefCell<Seen>>,
    rss_start: u64,
    options: Options,
    cx: &mut AsyncApp,
) {
    let began = Instant::now();
    let first = frame_after(window, cx, |_, _| {}).await;
    println!(
        "first frame: drawn in {} ms, {} ms after the window; memory {:.1} → {:.1} MiB",
        ms(first),
        ms(began.elapsed()),
        rss_start as f64 / 1024.,
        rss_kib() as f64 / 1024.
    );
    // The background highlighting of every hunk side.
    if !options.builtin {
        // Each side of each hunk is one call; the sides of a hunk without lines are not asked for.
        let expected = cx.read_entity(&probe, |probe, _| {
            let context = probe.context.unwrap_or(usize::MAX / 4);
            probe
                .models
                .iter()
                .filter(|model| !model.binary)
                .map(|model| {
                    patch::hunks(&model.groups, context)
                        .iter()
                        .map(|hunk| {
                            let groups = &model.groups[hunk.clone()];
                            let (first, last) = (&groups[0], &groups[groups.len() - 1]);
                            let before = first.old.start.min(context);
                            let old_lines = patch::lines(&model.old).len();
                            let after = (old_lines - last.old.end).min(context);
                            let old = last.old.end + after - (first.old.start - before);
                            let new = last.new.end + after - (first.new.start - before);
                            usize::from(old > 0) + usize::from(new > 0)
                        })
                        .sum::<usize>()
                })
                .sum::<usize>()
        });
        let mut waited = 0;
        loop {
            frames::pause(cx, 50).await;
            waited += 50;
            let clock = clock.lock().expect("the clock");
            let settled = clock.calls >= expected
                && clock
                    .finished
                    .is_some_and(|finished| finished.elapsed() > Duration::from_millis(300));
            if settled || waited > 30_000 {
                println!(
                    "highlighting in the background: {} calls, {} ms busy, done {} ms after the first frame",
                    format!("{}/{expected}", clock.calls),
                    ms(clock.busy),
                    clock
                        .finished
                        .map_or("-".into(), |finished| ms(finished.duration_since(began)))
                );
                break;
            }
        }
    } else {
        frames::pause(cx, 1500).await;
    }
    println!(
        "memory after highlighting: {:.1} MiB",
        rss_kib() as f64 / 1024.
    );

    let center = cx
        .update_window(window, |_, window, _| window.bounds().size)
        .map(|size| gpui_kit::point(size.width / 2., size.height / 2.))
        .unwrap_or_default();
    if let Some(file) = &options.picture {
        frames::pause(cx, 200).await;
        frames::picture(file);
    }

    // The scroll: a frame after each step.
    let mut times = Vec::with_capacity(options.frames);
    for frame in 0..options.frames {
        times.push(
            frame_after(window, cx, move |window, cx| {
                frames::scroll(window, cx, center, px(48.))
            })
            .await,
        );
        if std::env::var_os("PROBE_MEMORY").is_some() && frame % 50 == 49 {
            println!(
                "  memory after {} frames: {:.1} MiB",
                frame + 1,
                rss_kib() as f64 / 1024.
            );
        }
    }
    println!(
        "scroll {} frames by 48 px, draw ms p50/p95/p99/max: {}",
        times.len(),
        frames::percentiles(&mut times)
    );
    println!(
        "memory after the scroll: {:.1} MiB",
        rss_kib() as f64 / 1024.
    );

    // The other mode and back.
    let state = cx.read_entity(&probe, |probe, _| probe.state.clone());
    for mode in [other(options.mode), options.mode] {
        let state = state.clone();
        let took = frame_after(window, cx, move |_, cx| {
            state.update(cx, |state, cx| state.set_mode(mode, cx))
        })
        .await;
        println!("switch to {mode:?}: frame {} ms", ms(took));
    }

    // Next change, twenty times.
    let mut next = Vec::new();
    for _ in 0..20 {
        let state = state.clone();
        next.push(
            frame_after(window, cx, move |_, cx| {
                state.update(cx, |state, cx| state.next_change(cx))
            })
            .await,
        );
    }
    println!(
        "next change ×20, frame ms p50/p95/p99/max: {}",
        frames::percentiles(&mut next)
    );

    // Every unchanged line shown, then the scroll again.
    let expand = state.clone();
    let took = frame_after(window, cx, move |_, cx| {
        expand.update(cx, |state, cx| state.expand_unchanged(cx))
    })
    .await;
    println!("expand every unchanged line: frame {} ms", ms(took));
    let mut times = Vec::new();
    for _ in 0..options.frames.min(200) {
        times.push(
            frame_after(window, cx, move |window, cx| {
                frames::scroll(window, cx, center, px(480.))
            })
            .await,
        );
    }
    println!(
        "scroll expanded {} frames by 480 px, draw ms p50/p95/p99/max: {}",
        times.len(),
        frames::percentiles(&mut times)
    );
    let collapse = state.clone();
    frame_after(window, cx, move |_, cx| {
        collapse.update(cx, |state, cx| state.collapse_unchanged(cx))
    })
    .await;

    // Select all and the text a copy would take (not the clipboard: the owner works at this machine).
    let select = state.clone();
    frame_after(window, cx, move |window, cx| {
        let focus = select.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        window.dispatch_keystroke(
            gpui_kit::Keystroke::parse("cmd-a").expect("a keystroke"),
            cx,
        );
    })
    .await;
    let selected = cx.read_entity(&state, |state, cx| {
        (state.selected_lines(), state.selected_text(cx).len())
    });
    println!(
        "cmd-a in the diff: {:?}, {} bytes to copy",
        selected.0, selected.1
    );

    // A click on the first revert mark that is on the screen, then on the first card.
    seen.borrow_mut().marks.clear();
    frame_after(window, cx, |_, _| {}).await;
    let first_mark = seen.borrow().marks.first().copied();
    let groups_before = cx.read_entity(&probe, |probe, _| {
        probe.models.iter().map(|m| m.groups.len()).sum::<usize>()
    });
    if let Some((file, group, bounds)) = first_mark {
        let took = frame_after(window, cx, move |window, cx| {
            frames::click(window, cx, bounds.center())
        })
        .await;
        let groups_after = cx.read_entity(&probe, |probe, _| {
            probe.models.iter().map(|m| m.groups.len()).sum::<usize>()
        });
        println!(
            "click on the revert mark of {file}:{group} at {:?}: groups {groups_before} → {groups_after}, frame {} ms",
            bounds.center(),
            ms(took)
        );
    } else {
        println!("no revert mark drawn");
    }
    if options.cards {
        seen.borrow_mut().boxes.clear();
        frame_after(window, cx, |_, _| {}).await;
        let first_box = seen.borrow().boxes.first().copied();
        if let Some((file, group, bounds)) = first_box {
            frame_after(window, cx, move |window, cx| {
                frames::click(window, cx, bounds.center())
            })
            .await;
            let included = cx.read_entity(&probe, |probe, _| probe.models[file].included[group]);
            println!("click on the card of {file}:{group}: included = {included}");
        } else {
            println!("no card drawn");
        }
    }
    for event in seen.borrow().events.iter().take(12) {
        println!("event: {event}");
    }
}

fn other(mode: DiffMode) -> DiffMode {
    if mode == DiffMode::Split {
        DiffMode::Unified
    } else {
        DiffMode::Split
    }
}
