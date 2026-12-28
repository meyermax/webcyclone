use super::*;
use webcyclone_core::api::{
    icons::{ActionIcon, Icon},
    texts::Message,
};

/// A level from the ids of its elements; the ones that end with `/` can be expanded.
fn level(ids: &[&str]) -> Level {
    let elements = ids.iter().map(|id| Element {
        id: SharedString::new(id),
        label: SharedString::new(id),
        expandable: id.ends_with('/'),
        // With `+` the plugin wants it expanded.
        starts_expanded: id.contains('+'),
        ..Element::default()
    });
    elements.collect()
}

/// The elements of a window whose plugin answers at once.
struct Window {
    elements: Elements,
    levels: HashMap<String, Vec<&'static str>>,
    /// What was asked for, `-` is the top level.
    asked: Vec<String>,
}

const TOP: &str = "-";

impl Window {
    fn new(levels: &[(&str, &[&'static str])]) -> Self {
        let mut this = Self {
            elements: Elements::new(),
            levels: HashMap::new(),
            asked: Vec::new(),
        };
        for (parent, ids) in levels {
            this.set(parent, ids);
        }
        this.answer();
        this
    }

    fn set(&mut self, parent: &str, ids: &[&'static str]) {
        self.levels.insert(parent.to_owned(), ids.to_vec());
    }

    fn answer(&mut self) {
        loop {
            let requests = self.elements.take_requests();
            if requests.is_empty() {
                return;
            }
            for request in requests {
                let parent = request.parent.as_deref().unwrap_or(TOP).to_owned();
                let answer = match self.levels.get(&parent) {
                    Some(ids) => Ok(level(ids)),
                    None => Err("no such level".into()),
                };
                self.asked.push(parent);
                self.elements.loaded(request, answer);
            }
        }
    }

    fn take_asked(&mut self) -> Vec<String> {
        std::mem::take(&mut self.asked)
    }

    fn act(
        &mut self,
        act: impl FnOnce(&mut Elements) -> Option<ToolWindowEvent>,
    ) -> Option<ToolWindowEvent> {
        let event = act(&mut self.elements);
        self.answer();
        event
    }

    fn toggle(&mut self, id: &str) -> Option<ToolWindowEvent> {
        self.act(|elements| elements.toggle(elements.row_of(id).expect(id)))
    }

    fn select(&mut self, id: &str) -> Option<ToolWindowEvent> {
        self.act(|elements| elements.select(elements.row_of(id).expect(id)))
    }

    /// A press with ⌘ on the element.
    fn also(&mut self, id: &str) -> Option<ToolWindowEvent> {
        self.act(|elements| elements.select_also(elements.row_of(id).expect(id)))
    }

    /// A press with ⇧ on the element.
    fn up_to(&mut self, id: &str) -> Option<ToolWindowEvent> {
        self.act(|elements| elements.select_up_to(elements.row_of(id).expect(id)))
    }

    /// The selected elements, with `!` at the one that a command of one element gets.
    fn chosen(&self) -> String {
        let one = self.elements.selected_element().map(ToString::to_string);
        let several = self.elements.several_selected();
        let all = match several.is_empty() {
            true => one.clone().into_iter().collect(),
            false => several,
        };
        let mark = |id: String| match Some(&id) == one.as_ref() {
            true => format!("{id}!"),
            false => id,
        };
        all.into_iter().map(mark).collect::<Vec<_>>().join(" ")
    }

    fn refresh_nodes(&mut self, ids: &[&str]) {
        let ids = ids.iter().map(|id| (*id).to_owned()).collect();
        self.elements.refresh_nodes(&ids);
    }

    fn rows(&self) -> Vec<String> {
        rows(&self.elements)
    }
}

/// The rows as they are drawn: `-` is an expanded element, `+` one that can be, `*` the selected one.
fn rows(elements: &Elements) -> Vec<String> {
    let rows = 0..elements.row_count();
    let row = |row| match elements.row(row).expect("every row can be drawn") {
        RowView::Element {
            element,
            depth,
            expanded,
            selected,
        } => {
            let state = match (element.expandable, expanded) {
                (true, true) => "-",
                (true, false) => "+",
                (false, _) => "",
            };
            let selected = if selected { "*" } else { "" };
            format!("{}{state}{}{selected}", "  ".repeat(depth), element.label)
        }
        RowView::Loading { depth } => format!("{}...", "  ".repeat(depth)),
        RowView::Failed { depth, reason } => format!("{}!{reason}", "  ".repeat(depth)),
        RowView::Empty => "empty".to_owned(),
    };
    rows.map(row).collect()
}

fn expanded(id: &str) -> Option<ToolWindowEvent> {
    Some(ToolWindowEvent::Expanded(id.into()))
}

fn selected(id: &str) -> Option<ToolWindowEvent> {
    Some(ToolWindowEvent::Selected(id.into()))
}

#[test]
fn ru4_pl9_only_expanded_levels_are_asked_for() {
    let mut window = Window::new(&[(TOP, &["a/", "b/", "c"]), ("a/", &["a/x/", "a/y"])]);
    assert_eq!(window.rows(), ["+a/", "+b/", "c"]);
    assert_eq!(window.take_asked(), [TOP]);

    assert_eq!(window.toggle("a/"), expanded("a/"));
    assert_eq!(window.rows(), ["-a/", "  +a/x/", "  a/y", "+b/", "c"]);
    assert_eq!(window.take_asked(), ["a/"]);
}

#[test]
fn ru4_pl9_a_level_that_was_loaded_is_not_asked_for_again() {
    let mut window = Window::new(&[(TOP, &["a/"]), ("a/", &["a/x"])]);
    window.toggle("a/");
    assert_eq!(window.toggle("a/"), None, "collapsing is not an event");
    assert_eq!(window.rows(), ["+a/"]);
    window.take_asked();
    assert_eq!(window.toggle("a/"), expanded("a/"));
    assert_eq!(window.rows(), ["-a/", "  a/x"]);
    assert!(window.take_asked().is_empty());
}

#[test]
fn ru4_pl9_a_leaf_cannot_be_expanded() {
    let mut window = Window::new(&[(TOP, &["a"])]);
    assert_eq!(window.toggle("a"), None);
    window.select("a");
    assert_eq!(window.act(Elements::expand_selected), None);
    assert_eq!(window.rows(), ["a*"]);
}

#[test]
fn ru4_ar4_a_level_has_a_place_while_it_is_loaded() {
    let mut elements = Elements::new();
    assert_eq!(rows(&elements), ["..."]);
    let mut requests = elements.take_requests();
    assert!(elements.take_requests().is_empty(), "asked once");
    elements.loaded(requests.remove(0), Ok(level(&["a/", "b"])));
    elements.toggle(0);
    assert_eq!(rows(&elements), ["-a/", "  ...", "b"]);

    // The place is not an element: it is stepped over and is not selected.
    elements.select(0);
    assert_eq!(elements.expand_selected(), None);
    assert_eq!(elements.select(1), None);
    assert_eq!(elements.select_next(), selected("b"));
    assert_eq!(elements.select_previous(), selected("a/"));
}

#[test]
fn ru4_rel1_a_failed_level_says_why_and_is_asked_for_when_it_is_expanded_again() {
    let mut window = Window::new(&[(TOP, &["a/", "b"])]);
    window.toggle("a/");
    assert_eq!(window.rows(), ["-a/", "  !no such level", "b"]);
    window.take_asked();
    window.answer();
    assert!(window.take_asked().is_empty(), "not asked for by itself");

    window.set("a/", &["a/x"]);
    window.toggle("a/");
    window.toggle("a/");
    assert_eq!(window.rows(), ["-a/", "  a/x", "b"]);
    assert_eq!(window.take_asked(), ["a/"]);
}

#[test]
fn ru4_rel1_a_window_without_content_says_why_and_may_be_asked_again() {
    let mut window = Window::new(&[]);
    assert_eq!(window.rows(), ["!no such level"]);
    window.set(TOP, &[]);
    window.elements.retry();
    window.answer();
    assert_eq!(window.rows(), ["empty"]);
    assert_eq!(window.act(Elements::select_next), None);
    assert_eq!(window.act(Elements::select_previous), None);
}

#[test]
fn ru4_pl9_a_refresh_keeps_what_is_expanded_and_selected_by_id() {
    let mut window = Window::new(&[
        (TOP, &["a/", "b/"]),
        ("a/", &["a/x/", "a/y"]),
        ("a/x/", &["a/x/1", "a/x/2"]),
    ]);
    window.toggle("a/");
    window.toggle("a/x/");
    window.select("a/x/2");
    window.take_asked();

    // Everything moves, something appears, something disappears.
    window.set(TOP, &["0", "b/", "a/"]);
    window.set("a/", &["a/new", "a/x/"]);
    window.set("a/x/", &["a/x/2", "a/x/3"]);
    window.elements.refresh();
    assert_eq!(
        window.rows(),
        ["-a/", "  -a/x/", "    a/x/1", "    a/x/2*", "  a/y", "+b/"],
        "what was there stays until the answers come"
    );
    window.answer();
    assert_eq!(
        window.rows(),
        [
            "0",
            "+b/",
            "-a/",
            "  a/new",
            "  -a/x/",
            "    a/x/2*",
            "    a/x/3"
        ]
    );
    assert_eq!(
        window.take_asked(),
        [TOP, "a/", "a/x/"],
        "from the top, so nothing is asked about nodes that are gone"
    );
}

#[test]
fn ru4_pl9_a_refresh_does_not_ask_about_nodes_that_are_gone() {
    let mut window = Window::new(&[
        (TOP, &["a/", "b/"]),
        ("a/", &["a/x/"]),
        ("a/x/", &["a/x/1"]),
        ("b/", &["b/1"]),
    ]);
    for id in ["a/", "a/x/", "b/"] {
        window.toggle(id);
    }
    window.select("a/x/1");
    window.take_asked();

    window.set(TOP, &["b/"]);
    window.elements.refresh();
    window.answer();
    assert_eq!(window.rows(), ["-b/", "  b/1"]);
    assert_eq!(window.take_asked(), [TOP, "b/"]);
    assert_eq!(window.elements.levels.len(), 2, "nothing is kept of them");
    assert_eq!(window.act(Elements::select_next), selected("b/"));

    // They are back: expanded and asked for again.
    window.set(TOP, &["a/", "b/"]);
    window.elements.refresh();
    window.answer();
    assert_eq!(
        window.rows(),
        ["-a/", "  -a/x/", "    a/x/1", "-b/*", "  b/1"]
    );
}

#[test]
fn ru4_pl9_a_refresh_of_a_node_asks_for_its_children_only() {
    let mut window = Window::new(&[
        (TOP, &["a/", "b/"]),
        ("a/", &["a/x/"]),
        ("a/x/", &["a/x/1"]),
    ]);
    window.toggle("a/");
    window.toggle("a/x/");
    window.take_asked();

    window.set("a/", &["a/x/", "a/y"]);
    window.refresh_nodes(&["a/", "b/", "unknown"]);
    window.answer();
    assert_eq!(
        window.rows(),
        ["-a/", "  -a/x/", "    a/x/1", "  a/y", "+b/"]
    );
    assert_eq!(window.take_asked(), ["a/"]);
}

#[test]
fn ru4_pl9_nothing_is_kept_of_the_nodes_that_are_gone_from_a_level() {
    let mut window = Window::new(&[
        (TOP, &["a/"]),
        ("a/", &["a/x/", "a/y/"]),
        ("a/x/", &["a/x/z/"]),
        ("a/x/z/", &["a/x/z/1"]),
        ("a/y/", &["a/y/1"]),
    ]);
    for id in ["a/", "a/x/", "a/x/z/", "a/y/"] {
        window.toggle(id);
    }
    window.toggle("a/x/");
    assert_eq!(window.elements.levels.len(), 5);

    window.set("a/", &["a/y/"]);
    window.refresh_nodes(&["a/"]);
    window.answer();
    assert_eq!(window.rows(), ["-a/", "  -a/y/", "    a/y/1"]);
    assert_eq!(window.elements.levels.len(), 3, "also what was collapsed");
    assert_eq!(window.elements.take_garbage().len(), 3);
}

/// Data as it is, a message as its key with its arguments.
fn texts(label: Label) -> String {
    match label {
        Label::Data(data) => data,
        Label::Message(message) => {
            let arguments = message
                .arguments
                .iter()
                .map(|argument| format!(" {}", argument.value));
            format!("{}{}", message.key, arguments.collect::<String>())
        }
    }
}

#[test]
fn ru4_pl9_a_label_is_one_line() {
    let node = TreeNode::new("a\nb", "a\r\nb");
    let level = Level::of_nodes(vec![node], &texts);
    assert_eq!(
        level.elements[0].id, "a\nb",
        "the id is what the plugin gave"
    );
    assert_eq!(level.elements[0].label, "a  b");
    let item = ListItem::new("c", "c\nd");
    assert_eq!(Level::of_items(vec![item], &texts).elements[0].label, "c d");
}

/// QA-4, question 31 of 0050: a node or an item says a text of the resources, in the language of the interface.
#[test]
fn ru4_qa4_a_label_may_be_a_text_of_the_resources() {
    let note = Message::new("tree.more").with("limit", "200");
    let level = Level::of_nodes(vec![TreeNode::new("more", note)], &texts);
    assert_eq!(level.elements[0].label, "tree.more 200");
    let item = ListItem::new("empty", Message::new("list.empty"));
    assert_eq!(
        Level::of_items(vec![item], &texts).elements[0].label,
        "list.empty"
    );
}

/// UI-2, GIT-7: a row of a list shows what a node shows: the date of a stash, its icon, the match.
#[test]
fn ru4_ui2_an_item_of_a_list_has_a_detail_an_icon_and_matches() {
    let item = ListItem {
        matches: vec![Span { start: 6, end: 9 }],
        detail: Some("2 days\nago".into()),
        icon: Some(Icon::Action(ActionIcon::Stash)),
        ..ListItem::new("stash@{0}", "On main: wip")
    };
    let element = &Level::of_items(vec![item], &texts).elements[0];
    assert_eq!(element.label, "On main: wip");
    assert_eq!(element.matches, vec![Range { start: 6, end: 9 }]);
    assert_eq!(element.detail.as_deref(), Some("2 days ago"));
    assert_eq!(element.icon, Some(Icon::Action(ActionIcon::Stash)));
    assert!(!element.expandable);
}

#[test]
fn ru4_pl9_a_collapsed_level_is_asked_for_after_a_refresh_when_it_is_expanded() {
    let mut window = Window::new(&[(TOP, &["a/"]), ("a/", &["a/x"])]);
    window.toggle("a/");
    window.toggle("a/");
    window.take_asked();

    window.set("a/", &["a/y"]);
    window.elements.refresh();
    window.answer();
    assert_eq!(window.take_asked(), [TOP]);
    assert_eq!(window.elements.take_garbage().len(), 2, "both old levels");
    window.toggle("a/");
    assert_eq!(window.rows(), ["-a/", "  a/y"]);
    assert_eq!(window.take_asked(), ["a/"]);
}

#[test]
fn ru4_rel1_an_answer_about_a_node_that_is_gone_is_ignored() {
    let mut elements = Elements::new();
    let top = elements.take_requests().remove(0);
    elements.loaded(top, Ok(level(&["a/"])));
    elements.toggle(0);
    let children = elements.take_requests().remove(0);
    elements.refresh();
    let top = elements.take_requests().remove(0);
    elements.loaded(top, Ok(level(&["b"])));

    elements.loaded(children, Ok(level(&["a/x"])));
    assert_eq!(rows(&elements), ["b"]);
    assert_eq!(
        elements.take_garbage().len(),
        2,
        "the answer and the old top"
    );
}

#[test]
fn ru4_pl9_a_node_that_cannot_be_expanded_any_more_is_not() {
    let mut window = Window::new(&[(TOP, &["a/"]), ("a/", &["a/x"])]);
    window.toggle("a/");
    let request = {
        window.elements.refresh();
        window.elements.take_requests().remove(0)
    };
    let leaf = Element {
        id: "a/".into(),
        label: "a/".into(),
        ..Element::default()
    };
    window
        .elements
        .loaded(request, Ok([leaf].into_iter().collect()));
    assert_eq!(window.rows(), ["a/"]);
}

#[test]
fn ru4_ui2_keys_move_the_selection_over_what_is_shown() {
    let mut window = Window::new(&[(TOP, &["a/", "b"]), ("a/", &["a/x", "a/y"])]);
    assert_eq!(window.act(Elements::select_previous), selected("a/"));
    assert_eq!(window.act(Elements::select_previous), None, "the first one");
    window.toggle("a/");
    for id in ["a/x", "a/y", "b"] {
        assert_eq!(window.act(Elements::select_next), selected(id));
    }
    assert_eq!(window.act(Elements::select_next), None, "the last one");
    assert_eq!(window.rows(), ["-a/", "  a/x", "  a/y", "b*"]);
    assert_eq!(window.act(Elements::select_previous), selected("a/y"));
    assert_eq!(window.select("a/y"), None, "selected already");
}

/// Page Up, Page Down, Home and End (docs/decisions/0052): by some rows, as far as there are elements, and to
/// the ends.
#[test]
fn ru4_ui2_pages_move_the_selection_by_rows_and_to_the_ends() {
    let mut window = Window::new(&[(TOP, &["a/", "b", "c", "d", "e"]), ("a/", &["a/x", "a/y"])]);
    let by = |rows| move |elements: &mut Elements| elements.select_by(rows);
    assert_eq!(
        window.act(by(3)),
        selected("a/"),
        "the first one without a selection"
    );
    window.toggle("a/");
    assert_eq!(window.act(by(3)), selected("b"));
    assert_eq!(window.act(by(3)), selected("e"));
    assert_eq!(window.act(by(3)), None, "the last one");
    assert_eq!(window.act(by(-4)), selected("a/y"));
    assert_eq!(window.act(by(-4)), selected("a/"));
    assert_eq!(window.act(by(-4)), None, "the first one");
    assert_eq!(window.act(Elements::select_last), selected("e"));
    assert_eq!(window.act(Elements::select_first), selected("a/"));
    assert_eq!(
        window.rows(),
        ["-a/*", "  a/x", "  a/y", "b", "c", "d", "e"]
    );
}

/// A row that is not an element yet, such as the one of a level that is loading, is passed by.
#[test]
fn ru4_ui2_a_page_passes_by_a_row_that_is_loading() {
    let mut elements = Elements::new();
    let top = elements.take_requests().remove(0);
    elements.loaded(top, Ok(level(&["a/", "b"])));
    elements.select(0);
    elements.toggle(0);
    // The children of `a/` are asked for and not there: a row says so.
    assert_eq!(rows(&elements), ["-a/*", "  ...", "b"]);
    assert_eq!(
        elements.select_by(1),
        None,
        "the loading row is not selected"
    );
    assert_eq!(elements.select_by(2), selected("b"));
    assert_eq!(elements.select_by(-1), None);
    assert_eq!(elements.select_by(-2), selected("a/"));
}

#[test]
fn ru4_ui2_right_expands_and_goes_in_left_collapses_and_goes_out() {
    let mut window = Window::new(&[(TOP, &["a/", "b"]), ("a/", &["a/x", "a/y"])]);
    window.select("a/");
    assert_eq!(window.act(Elements::expand_selected), expanded("a/"));
    assert_eq!(window.act(Elements::expand_selected), selected("a/x"));
    assert_eq!(window.act(Elements::expand_selected), None, "a leaf");
    window.select("a/y");
    assert_eq!(window.act(Elements::collapse_selected), selected("a/"));
    assert_eq!(window.act(Elements::collapse_selected), None);
    assert_eq!(window.rows(), ["+a/*", "b"]);
    assert_eq!(window.act(Elements::collapse_selected), None, "no parent");
}

#[test]
fn ru4_ui2_the_selection_moves_to_the_element_that_is_collapsed_over_it() {
    let mut window = Window::new(&[(TOP, &["a/", "b"]), ("a/", &["a/x/"]), ("a/x/", &["a/x/1"])]);
    window.toggle("a/");
    window.toggle("a/x/");
    window.select("a/x/1");
    assert_eq!(window.toggle("a/"), selected("a/"));
    assert_eq!(window.rows(), ["+a/*", "b"]);
    window.toggle("a/");
    assert_eq!(
        window.rows(),
        ["-a/*", "  -a/x/", "    a/x/1", "b"],
        "what was expanded inside is expanded again"
    );
    window.select("b");
    assert_eq!(window.toggle("a/"), None, "the selection is elsewhere");
    assert_eq!(window.rows(), ["+a/", "b*"]);
}

/// REL-1: ids are unique in a window, but a plugin may break that.
#[test]
fn ru4_rel1_repeated_ids_do_not_make_the_rows_endless() {
    let mut window = Window::new(&[(TOP, &["a/", "b", "b"]), ("a/", &["a/", "b", "c/"])]);
    assert_eq!(window.rows(), ["+a/", "b"], "once in a level");
    window.toggle("a/");
    assert_eq!(window.rows()[..2], ["-a/", "  -a/"]);
    assert!(window.elements.row_count() < 10, "{:?}", window.rows());

    window.set("c/", &["a/"]);
    window.toggle("c/");
    assert!(window.elements.row_count() < 10, "{:?}", window.rows());
    for row in 0..window.elements.row_count() {
        window.elements.select(row);
        window.elements.collapse_selected();
    }
}

#[test]
fn ru4_ui2_expanded_elements_are_found_in_a_level_of_any_size() {
    let mut window = Window::new(&[(TOP, &["a/", "b/", "c/"])]);
    for (id, children) in [("a/", ["a/1/"]), ("b/", ["b/1/"]), ("c/", ["c/1/"])] {
        window.set(id, &children.map(|id| id));
    }
    for id in ["a/", "c/"] {
        window.toggle(id);
    }
    window.elements.refresh();
    window.answer();
    assert_eq!(window.rows(), ["-a/", "  +a/1/", "+b/", "-c/", "  +c/1/"]);

    // Fewer elements than expanded ids.
    window.set(TOP, &["c/"]);
    window.elements.refresh();
    window.answer();
    assert_eq!(window.rows(), ["-c/", "  +c/1/"]);
}

/// REL-1: whatever a plugin answers and in whatever order, the rows can be drawn.
#[test]
fn ru4_rel1_any_order_of_answers_and_actions_leaves_the_rows_whole() {
    const IDS: [&str; 8] = ["a/", "b/", "c/", "d/", "e", "f", "g", "h"];
    let mut seed = 1_u64;
    let mut random = |below: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        ((seed >> 33) as usize) % below
    };
    let mut elements = Elements::new();
    let mut requests = Vec::new();
    for _ in 0..20_000 {
        let row = random(elements.row_count());
        match random(10) {
            0 => elements.refresh(),
            1 => {
                let ids = [IDS[random(IDS.len())], IDS[random(IDS.len())]];
                elements.refresh_nodes(&ids.map(str::to_owned).into());
            }
            2 => elements.retry(),
            3 => drop(elements.select_next()),
            4 => drop(elements.select_previous()),
            5 => drop(elements.expand_selected()),
            6 => drop(elements.collapse_selected()),
            7 => drop(elements.toggle(row)),
            8 => drop(elements.select(row)),
            _ if requests.is_empty() => {}
            _ => {
                let request = requests.swap_remove(random(requests.len()));
                let ids: Vec<_> = IDS.iter().filter(|_| random(2) == 0).copied().collect();
                let answer = match random(4) {
                    0 => Err("broken".into()),
                    _ => Ok(level(&ids)),
                };
                elements.loaded(request, answer);
            }
        }
        requests.extend(elements.take_requests());
        elements.take_garbage();

        let shown = rows(&elements);
        let selected: Vec<_> = shown.iter().filter(|row| row.ends_with('*')).collect();
        assert_eq!(selected.len(), elements.selected_row().iter().count());
        assert!(
            shown.len() <= IDS.len() * IDS.len() + IDS.len(),
            "{shown:?}"
        );
        if let Some(row) = elements.selected_row() {
            let id = &elements.element_at(row).expect("an element").id;
            assert_eq!(elements.selected.as_ref(), Some(id));
        }
        assert_eq!(elements.levels.len(), elements.by_parent.len());
    }
}

/// QA-1: the benchmark waits for it.
#[test]
fn ru4_pl9_there_is_content_when_the_top_level_is_there() {
    assert!(!Elements::new().has_content(), "nobody was asked");
    let failed = Window::new(&[]);
    assert!(!failed.elements.has_content(), "an error");
    let empty = Window::new(&[(TOP, &[])]);
    assert!(
        empty.elements.has_content(),
        "the plugin has nothing to show"
    );

    let mut window = Window::new(&[(TOP, &["a/", "b"])]);
    assert!(window.elements.has_content());
    window.act(|elements| elements.toggle(0));
    assert!(window.elements.has_content(), "a level below failed");
    window.elements.refresh();
    assert!(window.elements.has_content(), "the old content is shown");
}

/// PL-9: a group the plugin marks `expanded` is shown expanded at once, its children are asked for, and
/// it stays the way the user leaves it, also after a refresh.
#[test]
fn ru4_pl9_a_node_that_wants_to_be_expanded_is_until_the_user_collapses_it() {
    let mut window = Window::new(&[
        (TOP, &["a+/", "b/", "c+"]),
        ("a+/", &["a+/x+/", "a+/y"]),
        ("a+/x+/", &["a+/x+/z"]),
    ]);
    assert_eq!(
        window.rows(),
        ["-a+/", "  -a+/x+/", "    a+/x+/z", "  a+/y", "+b/", "c+"],
        "a leaf is never expanded"
    );
    assert_eq!(window.take_asked(), [TOP, "a+/", "a+/x+/"]);

    assert_eq!(window.toggle("a+/"), None, "collapsed");
    assert_eq!(window.rows(), ["+a+/", "+b/", "c+"]);
    window.elements.refresh();
    window.answer();
    assert_eq!(window.rows(), ["+a+/", "+b/", "c+"], "after a refresh too");
    assert_eq!(window.toggle("a+/"), expanded("a+/"));
    assert_eq!(window.rows()[..2], ["-a+/", "  -a+/x+/"]);
}

fn span(start: u32, end: u32) -> Span {
    Span { start, end }
}

/// PL-9: the parts of a label that stand out are byte ranges of what is shown, in UTF-16 units of the
/// contract: Cyrillic and emoji count as one and two.
#[test]
fn ru4_pl9_the_matches_of_a_label_are_found_in_its_text() {
    let label = "файл😀name.ts";
    let (shown, ranges) = shown_part(label, &[span(0, 2), span(4, 6), span(6, 10)]);
    assert_eq!(shown, label);
    let parts: Vec<_> = ranges.iter().map(|range| &label[range.clone()]).collect();
    assert_eq!(parts, ["фа", "😀", "name"]);

    // Out of the label, empty, not in order: left out.
    let (_, ranges) = shown_part("abc", &[span(1, 1), span(2, 9), span(1, 2), span(0, 1)]);
    assert_eq!(ranges, vec![1..2_usize; 1]);
}

/// PL-9: of a label longer than 500 UTF-16 units the part around the first match is shown.
#[test]
fn ru4_pl9_a_long_label_is_cut_around_its_first_match() {
    let label = format!("{}needle{}", "a".repeat(700), "b".repeat(700));
    let (shown, ranges) = shown_part(&label, &[span(700, 706)]);
    assert!(shown.starts_with('…') && shown.ends_with('…'), "{shown}");
    let inner = shown.trim_start_matches('…').trim_end_matches('…');
    assert_eq!(positions::utf16_len(inner), LABEL_LIMIT);
    assert_eq!(&shown[ranges[0].clone()], "needle");
    assert!(inner.starts_with(&"a".repeat(100)) && inner[100..].starts_with("needle"));

    // Without matches, the start; a match near the end, the end.
    let (shown, ranges) = shown_part(&label, &[]);
    assert!(!shown.starts_with('…') && shown.ends_with('…'));
    assert!(ranges.is_empty());
    let (shown, ranges) = shown_part(&label, &[span(1400, 1406)]);
    assert!(shown.starts_with('…') && !shown.ends_with('…'));
    assert_eq!(&shown[ranges[0].clone()], "bbbbbb");
    // A match that is cut is shown in part: from its start, 100 units after the cut, to the end.
    let (shown, ranges) = shown_part(&label, &[span(650, 1300)]);
    assert_eq!(ranges.len(), 1);
    assert_eq!(ranges[0].len(), 400, "{shown}");
}

/// `tool-windows.select` (PL-9): the element is selected and the ones above it are expanded, also when
/// the core dropped the levels above it after the user collapsed them; one the core never had is selected
/// when it comes. The plugin is not told, the user's own choice wins.
#[test]
fn ru4_pl9_the_plugin_selects_an_element_and_the_ones_above_it_are_expanded() {
    let mut window = Window::new(&[
        (TOP, &["a/", "b/"]),
        ("a/", &["a/x", "a/y/"]),
        ("a/y/", &["a/y/z"]),
        ("b/", &["b/w"]),
    ]);
    window.toggle("a/");
    window.toggle("a/y/");
    window.toggle("a/");
    assert_eq!(window.rows(), ["+a/", "+b/"]);
    // Asked again meanwhile: the core keeps nothing below the collapsed element but whose they were.
    window.elements.refresh();
    window.answer();
    window.take_asked();
    window.act(|elements| {
        elements.select_id("a/y/z");
        None
    });
    assert_eq!(
        window.rows(),
        ["-a/", "  a/x", "  -a/y/", "    a/y/z*", "+b/"]
    );
    assert_eq!(window.take_asked(), ["a/", "a/y/"]);
    assert!(window.elements.is_selection_fresh());

    // One that the core never had is selected when it comes; the user's choice wins.
    window.act(|elements| {
        elements.select_id("b/w");
        None
    });
    assert_eq!(
        window.rows(),
        ["-a/", "  a/x", "  -a/y/", "    a/y/z", "+b/"]
    );
    window.toggle("b/");
    assert_eq!(
        window.rows(),
        ["-a/", "  a/x", "  -a/y/", "    a/y/z", "-b/", "  b/w*"]
    );
    window.elements.select_id("nowhere");
    assert_eq!(window.select("a/x"), selected("a/x"));
    window.answer();
    assert!(window.rows().contains(&"  a/x*".to_owned()));
}

/// U31, PL-9: an element that the core never had comes under one that the plugin says is expanded: that one is expanded
/// also when the person collapsed it. What the person collapses after that stays so.
#[test]
fn u31_pl9_the_way_to_a_new_element_is_expanded() {
    let mut window = Window::new(&[(TOP, &["a+/", "b/"]), ("a+/", &["a+/x"])]);
    window.toggle("a+/");
    window.set("a+/", &["a+/new", "a+/x"]);
    window.elements.refresh();
    window.answer();
    assert_eq!(window.rows(), ["+a+/", "+b/"]);
    window.act(|elements| {
        elements.select_id("a+/new");
        elements.refresh();
        None
    });
    assert_eq!(window.rows(), ["-a+/", "  a+/new*", "  a+/x", "+b/"]);

    window.elements.select_id("nowhere");
    window.toggle("a+/");
    window.elements.refresh();
    window.answer();
    assert_eq!(window.rows(), ["+a+/", "+b/"]);
}

/// PL-9: the check box of a tree node or a list item (`tree-node.check`).
#[test]
fn ru4_pl9_a_check_box_of_an_element_is_checked_at_once_and_the_plugin_is_told() {
    let mut elements = Elements::new();
    let request = elements.take_requests().remove(0);
    let element = |id: &str, check| Element {
        id: SharedString::new(id),
        label: SharedString::new(id),
        check,
        ..Element::default()
    };
    let level = [element("a", Some(false)), element("b", None)];
    elements.loaded(request, Ok(level.into_iter().collect()));
    let checked = |id: &str, checked| {
        Some(ToolWindowEvent::Checked(CheckChange {
            element: id.into(),
            cell: None,
            checked,
        }))
    };
    assert_eq!(elements.toggle_check(0), checked("a", true));
    let Some(RowView::Element { element, .. }) = elements.row(0) else {
        panic!("an element");
    };
    assert_eq!(element.check, Some(true));
    assert_eq!(elements.toggle_check(1), None, "no check box");
    assert_eq!(elements.toggle_selected_check(), None, "nothing selected");
    elements.select(0);
    assert_eq!(elements.toggle_selected_check(), checked("a", false));
}

/// UI-13: Expand Selected expands the node and every node below it as their levels come; no more elements than the
/// limit are shown below it, and the folders past it stay collapsed.
#[test]
fn ru4_ui13_expand_selected_expands_what_is_below_the_node_up_to_a_limit() {
    let levels: [(&str, &[&str]); 6] = [
        (TOP, &["a/", "b/"]),
        ("a/", &["a/x/", "a/y/", "a/f"]),
        ("a/x/", &["a/x/1", "a/x/2"]),
        ("a/y/", &["a/y/z/"]),
        ("a/y/z/", &["a/y/z/3"]),
        ("b/", &["b/c"]),
    ];
    let mut window = Window::new(&levels);
    window.select("a/");
    window.act(|elements| elements.unfold_selected(100));
    assert_eq!(
        window.rows(),
        [
            "-a/*",
            "  -a/x/",
            "    a/x/1",
            "    a/x/2",
            "  -a/y/",
            "    -a/y/z/",
            "      a/y/z/3",
            "  a/f",
            "+b/"
        ]
    );

    // Three of the first level, then two: the one of `a/y/` does not fit in 5, so `a/y/` is collapsed again.
    assert_eq!(
        unfolded(&levels, 5),
        [
            "-a/*",
            "  -a/x/",
            "    a/x/1",
            "    a/x/2",
            "  +a/y/",
            "  a/f",
            "+b/"
        ]
    );
    // Three, then the two of `a/x/` do not fit in 1: no more is shown, also what would fit.
    assert_eq!(
        unfolded(&levels, 4),
        ["-a/*", "  +a/x/", "  +a/y/", "  a/f", "+b/"]
    );
    // The level of the node itself is shown, as when the person expands it.
    assert_eq!(
        unfolded(&levels, 2),
        ["-a/*", "  +a/x/", "  +a/y/", "  a/f", "+b/"]
    );

    // Nothing is selected, or a leaf: nothing to do.
    let mut window = Window::new(&levels);
    assert_eq!(window.act(|elements| elements.unfold_selected(100)), None);
    assert_eq!(window.rows(), ["+a/", "+b/"]);
}

/// The rows after Expand Selected on `a/` with a limit.
fn unfolded(levels: &[(&'static str, &[&'static str])], limit: usize) -> Vec<String> {
    let mut window = Window::new(levels);
    window.select("a/");
    window.act(|elements| elements.unfold_selected(limit));
    window.rows()
}

/// UI-13: Collapse All collapses every node, also one the plugin wants expanded, and keeps the selection in sight.
#[test]
fn ru4_ui13_collapse_all_collapses_every_node_and_keeps_the_selection_in_sight() {
    let mut window = Window::new(&[
        (TOP, &["root+/"]),
        ("root+/", &["a/", "b/"]),
        ("a/", &["a/x/"]),
        ("a/x/", &["a/x/1"]),
    ]);
    window.toggle("a/");
    window.toggle("a/x/");
    window.select("a/x/1");
    assert_eq!(
        window.rows(),
        ["-root+/", "  -a/", "    -a/x/", "      a/x/1*", "  +b/"]
    );
    assert_eq!(window.act(Elements::collapse_all), selected("root+/"));
    assert_eq!(window.rows(), ["+root+/*"]);
    // The plugin says again that it wants the root expanded: the person collapsed it.
    window.elements.refresh();
    window.answer();
    assert_eq!(window.rows(), ["+root+/*"]);
    // Expanded again, its children are collapsed.
    window.toggle("root+/");
    assert_eq!(window.rows(), ["-root+/*", "  +a/", "  +b/"]);
}

/// UI-13: the person is told once that Expand Selected stopped at its limit, not for each level that comes past it,
/// and not when it did not stop.
#[test]
fn ru4_ui13_expand_selected_says_once_that_it_stopped() {
    let levels: [(&str, &[&str]); 5] = [
        (TOP, &["a/", "b/"]),
        ("a/", &["a/x/", "a/y/", "a/f"]),
        ("a/x/", &["a/x/1", "a/x/2"]),
        ("a/y/", &["a/y/z/"]),
        ("a/y/z/", &["a/y/z/3"]),
    ];
    let mut window = Window::new(&levels);
    window.select("a/");
    window.act(|elements| elements.unfold_selected(100));
    assert!(!window.elements.take_unfold_stopped(), "all of it fit");

    // The levels come one by one, as from a plugin: `a/x/` does not fit in 1, `a/y/` comes after the stop.
    let mut window = Window::new(&levels);
    window.select("a/");
    window.elements.unfold_selected(4);
    let mut told = 0;
    loop {
        let requests = window.elements.take_requests();
        if requests.is_empty() {
            break;
        }
        for request in requests {
            let parent = request.parent.as_deref().unwrap_or(TOP).to_owned();
            let ids = window.levels[&parent].clone();
            window.elements.loaded(request, Ok(level(&ids)));
            told += usize::from(window.elements.take_unfold_stopped());
        }
    }
    assert_eq!(told, 1, "once: {:?}", window.rows());
    assert_eq!(
        window.rows(),
        ["-a/*", "  +a/x/", "  +a/y/", "  a/f", "+b/"]
    );
}

/// REL-3, UI-13 (docs/decisions/0140): what is kept of a tree is the expanded elements — the ones in sight in their
/// order first, so a cut list keeps the top —, the ones the plugin wants expanded that the person collapsed, and the
/// selection; no more than the limit of each.
#[test]
fn ru4_ui13_rel3_a_tree_is_kept_from_the_top() {
    let mut window = Window::new(&[
        (TOP, &["root+/"]),
        ("root+/", &["a/", "b/"]),
        ("a/", &["a/x/"]),
        ("a/x/", &["a/x/1"]),
        ("b/", &["b/1"]),
    ]);
    window.toggle("a/");
    window.toggle("a/x/");
    window.toggle("b/");
    window.select("a/x/1");
    // `a/` collapsed hides `a/x/`, which stays expanded: it comes after the ones in sight.
    window.toggle("a/");
    let kept = window.elements.kept(10);
    assert_eq!(kept.expanded, ["root+/", "b/", "a/x/"]);
    assert_eq!(kept.collapsed, ["a/"]);
    assert_eq!(kept.selected.as_deref(), Some("a/"));
    assert_eq!(window.elements.kept(2).expanded, ["root+/", "b/"]);

    window.toggle("root+/");
    let kept = window.elements.kept(10);
    assert_eq!(kept.collapsed, ["a/", "root+/"]);
    assert!(!kept.expanded.contains(&"root+/".to_owned()), "{kept:?}");
}

/// REL-3, UI-13 (docs/decisions/0140): a kept tree comes back as its levels come — the folders expanded, the root the
/// person collapsed collapsed, the selection —; an id that is not there any more is never found and changes nothing.
#[test]
fn ru4_ui13_rel3_a_kept_tree_comes_back_as_its_levels_come() {
    let levels: [(&str, &[&str]); 4] = [
        (TOP, &["root+/"]),
        ("root+/", &["a/", "b/"]),
        ("a/", &["a/x/"]),
        ("a/x/", &["a/x/1"]),
    ];
    let mut window = Window::new(&levels);
    assert_eq!(window.rows(), ["-root+/", "  +a/", "  +b/"]);
    let kept = KeptTree {
        expanded: vec!["a/".into(), "a/x/".into(), "gone/".into()],
        collapsed: Vec::new(),
        selected: Some("a/x/1".into()),
    };
    window.act(|elements| {
        elements.restore(&kept);
        None
    });
    assert_eq!(
        window.rows(),
        ["-root+/", "  -a/", "    -a/x/", "      a/x/1*", "  +b/"]
    );

    // The root that the person collapsed stays collapsed, though the plugin wants it expanded.
    let mut window = Window::new(&levels);
    let kept = KeptTree {
        expanded: vec!["a/".into()],
        collapsed: vec!["root+/".into()],
        selected: None,
    };
    window.act(|elements| {
        elements.restore(&kept);
        None
    });
    assert_eq!(window.rows(), ["+root+/"]);
    window.toggle("root+/");
    assert_eq!(window.rows(), ["-root+/", "  -a/", "    +a/x/", "  +b/"]);

    // A selection made before stays.
    let mut window = Window::new(&levels);
    window.select("b/");
    window.act(|elements| {
        elements.restore(&KeptTree {
            selected: Some("a/".into()),
            ..KeptTree::default()
        });
        None
    });
    assert_eq!(window.rows(), ["-root+/", "  +a/", "  +b/*"]);
}

/// `a`, `b/` with `b1` and `b2`, `c`, `d`; `b/` is expanded.
fn several() -> Window {
    let mut window = Window::new(&[(TOP, &["a", "b/", "c", "d"]), ("b/", &["b1", "b2"])]);
    window.toggle("b/");
    window
}

/// U10: ⌘ and a press add an element to the selected ones and take it out; the last one stays. The one that was pressed is
/// the one that a command of one element gets, and the plugin hears of it.
#[test]
fn u10_a_press_with_cmd_adds_an_element_and_takes_it_out() {
    let mut window = several();
    window.select("b1");
    assert_eq!(window.chosen(), "b1!");
    assert!(
        window.elements.several_selected().is_empty(),
        "one is not several"
    );
    assert_eq!(window.also("d"), selected("d"));
    assert_eq!(window.also("a"), selected("a"));
    assert_eq!(window.chosen(), "a! b1 d", "from the top down");
    assert_eq!(window.rows(), ["a*", "-b/", "  b1*", "  b2", "c", "d*"]);
    assert_eq!(window.also("b1"), None, "another one leaves");
    assert_eq!(window.chosen(), "a! d");
    // The one below takes the place of the one that leaves, the one above when nothing is below.
    assert_eq!(window.also("a"), selected("d"));
    assert_eq!(window.chosen(), "d!");
    assert_eq!(window.also("d"), None);
    assert_eq!(window.chosen(), "d!", "the only one stays");
    window.also("b1");
    window.also("c");
    window.also("d");
    assert_eq!(window.chosen(), "b1 c!");
    window.also("d");
    assert_eq!(window.chosen(), "b1 c d!");
    assert_eq!(window.also("d"), selected("c"));
    assert_eq!(window.chosen(), "b1 c!");
    // A press without ⌘ selects one.
    assert_eq!(window.select("c"), None, "it was the one already");
    assert_eq!(window.chosen(), "c!");
}

/// U10: ⇧ selects from the element that was chosen without it: the next press with ⇧ begins there again. ⇧↑ and ⇧↓ do the
/// same by a row.
#[test]
fn u10_shift_selects_from_the_element_that_was_chosen_without_it() {
    let mut window = several();
    window.select("b2");
    assert_eq!(window.up_to("d"), selected("d"));
    assert_eq!(window.chosen(), "b2 c d!");
    assert_eq!(window.up_to("b/"), selected("b/"));
    assert_eq!(window.chosen(), "b/! b1 b2");
    let step = |window: &mut Window, is_down| {
        window.act(|elements| elements.select_up_to_next(is_down));
        window.chosen()
    };
    assert_eq!(step(&mut window, true), "b1! b2");
    assert_eq!(step(&mut window, true), "b2!");
    assert_eq!(step(&mut window, true), "b2 c!");
    assert_eq!(step(&mut window, true), "b2 c d!");
    assert_eq!(step(&mut window, true), "b2 c d!", "the end");
    // From the one that ⌘ added.
    window.select("a");
    window.also("c");
    window.up_to("d");
    assert_eq!(window.chosen(), "c d!");
    // The arrows alone select one again.
    window.act(Elements::select_previous);
    assert_eq!(window.chosen(), "c!");
    // Nothing is selected yet.
    let mut window = several();
    assert_eq!(step(&mut window, false), "a!");
    assert_eq!(window.up_to("b1"), selected("b1"));
    assert_eq!(window.chosen(), "a b/ b1!");
}

/// U10: the menu on a selected element is about all of them, on another one about that one alone.
#[test]
fn u10_the_menu_keeps_the_selection_it_opens_on() {
    let mut window = several();
    window.select("a");
    window.also("c");
    let menu = |window: &mut Window, id: &str| {
        window.act(|elements| elements.select_for_menu(elements.row_of(id).expect(id)))
    };
    assert_eq!(menu(&mut window, "a"), selected("a"));
    assert_eq!(window.chosen(), "a! c");
    assert_eq!(menu(&mut window, "a"), None);
    assert_eq!(window.chosen(), "a! c");
    assert_eq!(menu(&mut window, "d"), selected("d"));
    assert_eq!(window.chosen(), "d!");
}

/// U10: the selection is of elements and not of rows: it is where they are when rows come above, and an element that is gone
/// or out of sight is not in it, so that no command gets what a person does not see.
#[test]
fn u10_the_selection_follows_its_elements() {
    let mut window = several();
    window.select("b1");
    window.also("b2");
    window.also("c");
    window.also("d");
    window.set(TOP, &["0", "a", "b/", "c"]);
    window.elements.refresh();
    window.answer();
    assert_eq!(window.rows(), ["0", "a", "-b/", "  b1*", "  b2*", "c*"]);
    assert_eq!(window.chosen(), "b1! b2 c", "`d` is gone");
    window.toggle("b/");
    assert_eq!(window.chosen(), "c!", "the others are out of sight");
    window.toggle("b/");
    assert_eq!(window.chosen(), "c!");
    // The plugin selects one.
    window.select("a");
    window.also("c");
    window.act(|elements| {
        elements.select_id("0");
        None
    });
    assert_eq!(window.chosen(), "0!");
}

/// PL-16, AR-4 (docs/decisions/0216): a tree of a third-party plugin each node of which is expanded, with children like
/// itself, is not opened without end: some hundreds of levels, then the nodes stay collapsed, and the person opens them. A
/// window of the program opens what its plugin says.
#[test]
fn s7_pl16_a_tree_of_a_third_party_plugin_does_not_open_without_end() {
    let answered = |elements: &mut Elements, most: usize| {
        let mut asked = 0;
        loop {
            let requests = elements.take_requests();
            if requests.is_empty() || asked >= most {
                return asked;
            }
            for request in requests {
                asked += 1;
                let ids = [format!("{asked}a+/"), format!("{asked}b+/")];
                let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
                elements.loaded(request, Ok(level(&ids)));
            }
        }
    };
    let mut elements = Elements::of_a_third_party();
    let asked = answered(&mut elements, 5_000);
    assert!(
        (LEVELS_BY_THEMSELVES / 2..=LEVELS_BY_THEMSELVES + 1).contains(&asked),
        "{asked} levels"
    );
    // One that stayed collapsed opens when the person wants it, and is asked for.
    let row = rows(&elements)
        .iter()
        .position(|row| row.trim_start().starts_with('+'))
        .expect("some stay collapsed");
    elements.select(row);
    assert!(elements.toggle(row).is_some());
    assert_eq!(elements.take_requests().len(), 1);

    let mut own = Elements::new();
    let more = LEVELS_BY_THEMSELVES + 100;
    assert!(answered(&mut own, more) >= more, "a window of the program");
}

/// The same for a level of nodes that are all expanded: they are not all asked for at once.
#[test]
fn s7_pl16_a_wide_level_does_not_ask_for_all_of_its_nodes_at_once() {
    let ids: Vec<String> = (0..20_000).map(|i| format!("{i}+/")).collect();
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    let mut elements = Elements::of_a_third_party();
    let request = elements.take_requests().remove(0);
    elements.loaded(request, Ok(level(&ids)));
    let asked = elements.take_requests().len();
    assert!(asked <= LEVELS_BY_THEMSELVES, "{asked} questions at once");
    assert_eq!(
        rows(&elements).len(),
        20_000 + asked,
        "every node has its row"
    );
}
