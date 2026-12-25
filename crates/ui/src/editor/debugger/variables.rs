//! The variables of the frame that the person looks at (R9, RN-48, docs/decisions/0203): the tree of the window Debug. A
//! node is the way of names to a value, `s0/order/items/0`: a step makes every object of the program unknown, and the
//! nodes that were open are open again with the objects of the new stop.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use rust_i18n::t;
use webcyclone_core::{
    api::{
        BoxFuture,
        diagnostics::Severity,
        errors::ApiError,
        icons::{ActionIcon, Icon},
        languages::SymbolKind,
        texts::Label,
        tool_windows::TreeNode,
    },
    debugger::{
        Property, Remote, Session, Stop, ThreadKey,
        inspect::{Manner, Place, path_to},
        values::Of,
    },
};

use super::expression::without_types;

/// A list with more elements has nodes for each hundred of them.
const TOGETHER: usize = 100;
/// So many signs of a value are shown.
const SHOWN: usize = 300;

/// The node of what the person asked for in the field over the tree (R10), and the one of the popup in the text.
pub const RESULT: &str = "e";
pub const QUICK: &str = "q";
/// The program works on a watch no longer than this at each stop.
const OF_A_WATCH: Duration = Duration::from_secs(5);
/// The kind of a value that is the error of its expression: no kind of the language.
const FAILED: &str = "failed";

/// Where the person looks, as the tree reads it: the window sets it, the handler of the tree reads it on the threads of
/// the core.
#[derive(Clone, Default)]
pub struct Looking(Arc<Mutex<Inside>>);

#[derive(Default)]
struct Inside {
    at: Option<At>,
    /// What the nodes are, as far as they were read at this stop.
    known: HashMap<String, Value>,
    /// The values of expressions, by their nodes: they are not read again, an expression may do something each time.
    worked_out: HashMap<String, Value>,
    /// How many times something in the program was changed since it stopped.
    changes: u64,
    /// The expressions that the program works out at every stop (R21), and whether it is asked for them for now.
    watches: Vec<(u64, String)>,
    is_paused: bool,
    /// The parts of an object are in the order of their names.
    is_sorted: bool,
}

/// The node of a watch.
pub fn watch_node(id: u64) -> String {
    format!("w{id}")
}

/// The watch that a node is of; `None`: the node is another one, or a part of the value of a watch.
pub fn watch_of(node: &str) -> Option<u64> {
    node.strip_prefix('w')?.parse().ok()
}

/// A frame of a program that stands.
#[derive(Clone)]
pub struct At {
    pub session: Session,
    pub thread: ThreadKey,
    pub stop: Arc<Stop>,
    pub frame: usize,
}

impl At {
    fn is(&self, other: &Self) -> bool {
        (&self.thread, self.stop.number, self.frame)
            == (&other.thread, other.stop.number, other.frame)
            && Arc::ptr_eq(&self.stop, &other.stop)
    }
}

/// What stands at a node.
#[derive(Clone, Debug, PartialEq)]
pub struct Value {
    pub name: String,
    pub value: Remote,
    /// How the code names it: `order.items[0]`; empty for a scope.
    pub path: String,
    /// Where another value goes; `None`: it cannot have one.
    pub place: Option<Place>,
}

impl Looking {
    fn lock(&self) -> MutexGuard<'_, Inside> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The person looks at another frame, or at none. Whether it is another one.
    pub fn look(&self, at: Option<At>) -> bool {
        let mut inside = self.lock();
        let is_same = match (&inside.at, &at) {
            (Some(now), Some(new)) => now.is(new),
            (None, None) => true,
            _ => false,
        };
        if !is_same {
            // Another call of the same stop: what the inspector said of it is as old.
            let is_of_the_stop = match (&inside.at, &at) {
                (Some(now), Some(new)) => Arc::ptr_eq(&now.stop, &new.stop),
                _ => false,
            };
            *inside = Inside {
                at,
                known: HashMap::new(),
                worked_out: HashMap::new(),
                changes: if is_of_the_stop { inside.changes } else { 0 },
                watches: std::mem::take(&mut inside.watches),
                is_paused: inside.is_paused,
                is_sorted: inside.is_sorted,
            };
        }
        !is_same
    }

    pub fn at(&self) -> Option<At> {
        self.lock().at.clone()
    }

    /// What stands at a node that was read.
    pub fn known(&self, node: &str) -> Option<Value> {
        let inside = self.lock();
        let known = inside.known.get(node);
        known.or_else(|| inside.worked_out.get(node)).cloned()
    }

    /// A value that is of no stop has a node from now on, for as long as it is needed (R21).
    pub fn hold(&self, node: &str, value: Remote) -> TreeNode {
        let value = Value {
            name: String::new(),
            value,
            path: String::new(),
            place: None,
        };
        let root = root(node, &value);
        self.lock().worked_out.insert(node.to_owned(), value);
        root
    }

    pub fn let_go(&self, node: &str) {
        let mut inside = self.lock();
        let of_it = format!("{node}/");
        inside.worked_out.remove(node);
        inside.known.retain(|id, _| !id.starts_with(&of_it));
    }

    /// The value of an expression has the node from now on, unless the program has gone on since.
    fn put(&self, at: &At, node: &str, value: Value) {
        let mut inside = self.lock();
        if inside.at.as_ref().is_some_and(|now| now.is(at)) {
            // What was in the value before is of the one before.
            let of_it = format!("{node}/");
            inside.known.retain(|id, _| !id.starts_with(&of_it));
            inside.worked_out.insert(node.to_owned(), value);
        }
    }

    /// A value of the program was changed: the nodes are read again.
    pub fn forget(&self) {
        let mut inside = self.lock();
        inside.known.clear();
        inside.worked_out.retain(|node, _| watch_of(node).is_none());
        inside.changes += 1;
    }

    /// The parts of the objects are in the order of their names from now on, or not. Whether they were otherwise.
    pub fn sort(&self, is_sorted: bool) -> bool {
        let mut inside = self.lock();
        std::mem::replace(&mut inside.is_sorted, is_sorted) != is_sorted
    }

    /// The watches of the project are these now.
    pub fn watch(&self, watches: Vec<(u64, String)>, is_paused: bool) {
        let mut inside = self.lock();
        inside.watches = watches;
        inside.is_paused = is_paused;
    }

    /// How many times the person has changed something since the program stopped.
    pub fn changes(&self) -> u64 {
        self.lock().changes
    }

    /// Keeps what was read, unless the program has gone on since.
    fn keep(&self, at: &At, values: impl IntoIterator<Item = (String, Value)>) {
        let mut inside = self.lock();
        if inside.at.as_ref().is_some_and(|now| now.is(at)) {
            inside.known.extend(values);
        }
    }
}

/// A name in the id of a node: without the sign between the names.
fn part_of_an_id(name: &str) -> String {
    name.replace('%', "%25")
        .replace('/', "%2F")
        .replace('#', "%23")
}

fn child(parent: &str, name: &str) -> String {
    format!("{parent}/{}", part_of_an_id(name))
}

/// The nodes under one, or the scopes of the frame.
pub async fn nodes(looking: &Looking, parent: Option<&str>) -> Result<Vec<TreeNode>, ApiError> {
    let Some(at) = looking.at() else {
        return Ok(Vec::new());
    };
    let read = match parent {
        None => {
            let result = looking.known(RESULT);
            let result = result.map(|result| root(RESULT, &result));
            let watches = watches(looking).await;
            let all = result.into_iter().chain(watches);
            Ok(all.chain(scopes(looking, &at)).collect())
        }
        Some(parent) => inside(looking, &at, parent).await,
    };
    match read {
        Ok(nodes) => Ok(nodes),
        // It went on while the tree was read: the next stop reads it again.
        Err(_) if looking.at().is_none_or(|now| !now.is(&at)) => Ok(Vec::new()),
        Err(message) => Err(ApiError {
            code: "debugger.no-value".into(),
            place: parent.unwrap_or("the variables").to_owned(),
            message,
            expected: "a program that stands".into(),
            fix: "stop the program again".into(),
            source: None,
        }),
    }
}

/// The node of the value of an expression: what is in it is there at once.
pub fn root(id: &str, value: &Value) -> TreeNode {
    TreeNode {
        expanded: value.value.has_more(),
        ..node(id.to_owned(), value)
    }
}

/// Whether an expression only names a value: `order.items`. Another one may change something.
pub fn is_a_way(expression: &str) -> bool {
    let mut signs = expression.chars();
    signs.all(|sign| sign.is_alphanumeric() || matches!(sign, '_' | '$' | '.'))
}

/// Works an expression out in the call that the person looks at: the value, or why there is none, has the node from then
/// on. `None`: nothing stands.
pub async fn evaluate(
    looking: &Looking,
    id: &str,
    expression: &str,
    manner: Manner,
) -> Option<Result<Value, String>> {
    let at = looking.at()?;
    let frame = at.stop.frames.get(at.frame);
    let evaluated = at
        .session
        .evaluate(&at.thread, frame, expression, manner)
        .await;
    let is_a_way = is_a_way(expression);
    let value = |value: Remote| Value {
        name: expression.split_whitespace().collect::<Vec<_>>().join(" "),
        value,
        path: match is_a_way {
            true => expression.to_owned(),
            false => format!("({expression})"),
        },
        place: None,
    };
    let (there, answer) = match evaluated {
        Ok(remote) => {
            let value = value(remote);
            (value.clone(), Ok(value))
        }
        Err(error) => {
            let failed = Remote {
                kind: FAILED.into(),
                text: error.clone(),
                ..Remote::default()
            };
            (value(failed), Err(error))
        }
    };
    looking.put(&at, id, there);
    Some(answer)
}

/// The watches with their values: each is worked out once at a stop, and again after the person has changed something.
async fn watches(looking: &Looking) -> Vec<TreeNode> {
    let (watches, is_paused) = {
        let inside = looking.lock();
        (inside.watches.clone(), inside.is_paused)
    };
    let mut nodes = Vec::new();
    for (id, expression) in watches {
        let node_of_it = watch_node(id);
        if !is_paused {
            value_of_a_watch(looking, id, &expression).await;
        }
        let watch = match looking.known(&node_of_it).filter(|_| !is_paused) {
            Some(value) => node(node_of_it, &value),
            None => TreeNode {
                id: node_of_it,
                label: Label::Data(expression),
                matches: Vec::new(),
                detail: Some(t!("editor.debugger.not_worked_out").into_owned()),
                icon: None,
                expandable: false,
                expanded: false,
                busy: false,
                path: None,
                check: None,
            },
        };
        nodes.push(TreeNode {
            icon: match watch.icon {
                Some(Icon::Severity(severity)) => Some(Icon::Severity(severity)),
                _ => Some(Icon::Action(ActionIcon::Search)),
            },
            ..watch
        });
    }
    nodes
}

/// The value of a watch at this stop.
pub async fn value_of_a_watch(looking: &Looking, id: u64, expression: &str) -> Option<Value> {
    let node = watch_node(id);
    if looking.known(&node).is_none() {
        let manner = Manner {
            within: Some(OF_A_WATCH),
            ..Manner::default()
        };
        evaluate(looking, &node, &without_types(expression), manner).await;
    }
    looking.known(&node)
}

/// The names of the variables of the call that the person looks at, the innermost first.
pub async fn names(looking: &Looking) -> Vec<String> {
    let Some(at) = looking.at() else {
        return Vec::new();
    };
    let Some(frame) = at.stop.frames.get(at.frame) else {
        return Vec::new();
    };
    let mut names = vec!["this".to_owned()];
    // The global ones are asked for as the names of an object.
    for scope in frame.scopes.iter().filter(|scope| scope.kind != "global") {
        let Some(object) = &scope.object.object else {
            continue;
        };
        let there = at.session.parts(&at.thread, object).await;
        names.extend(there.unwrap_or_default().into_iter().map(|part| part.name));
    }
    names
}

/// The values of some variables of the call that the person looks at, by their names: each of the innermost scope that has
/// it. Functions and classes are none, what they are is said by the code.
pub async fn values_of(looking: &Looking, names: &HashSet<&str>) -> HashMap<String, Remote> {
    let mut values: HashMap<String, Remote> = HashMap::new();
    let mut waiting = names.clone();
    let Some(at) = looking.at() else {
        return values;
    };
    let Some(frame) = at.stop.frames.get(at.frame) else {
        return values;
    };
    scopes(looking, &at);
    for (number, scope) in frame.scopes.iter().enumerate() {
        if waiting.is_empty() || scope.kind == "global" {
            break;
        }
        let id = format!("s{number}");
        let Some(whole) = looking.known(&id) else {
            break;
        };
        let parts = parts_of(looking, &at, &id, &whole).await;
        for (_, part) in parts.unwrap_or_default() {
            if part.of != Of::Own || !waiting.remove(part.name.as_str()) {
                continue;
            }
            if let Some(value) = part.value.filter(|value| value.value.kind != "function") {
                values.insert(part.name, value.value);
            }
        }
    }
    values
}

/// The scopes of the frame, the value it gives back and `this`.
fn scopes(looking: &Looking, at: &At) -> Vec<TreeNode> {
    let Some(frame) = at.stop.frames.get(at.frame) else {
        return Vec::new();
    };
    let mut nodes = Vec::new();
    let mut values = Vec::new();
    let mut add = |id: String, name: &str, value: &Remote, path: &str| {
        let value = Value {
            name: name.to_owned(),
            value: value.clone(),
            path: path.to_owned(),
            place: None,
        };
        nodes.push(node(id.clone(), &value));
        values.push((id, value));
    };
    if let Some(returned) = &frame.returned {
        add(
            "returned".into(),
            &t!("editor.debugger.returned"),
            returned,
            "",
        );
    }
    if let Some(this) = &frame.this {
        add("this".into(), "this", this, "this");
    }
    let mut is_first = true;
    for (number, scope) in frame.scopes.iter().enumerate() {
        let id = format!("s{number}");
        let value = Value {
            name: name_of_a_scope(&scope.kind, scope.name.as_deref()),
            value: scope.object.clone(),
            path: String::new(),
            place: None,
        };
        nodes.push(TreeNode {
            detail: None,
            // What is around the function is seldom looked at.
            expanded: is_first || matches!(scope.kind.as_str(), "local" | "block" | "catch"),
            ..node(id.clone(), &value)
        });
        values.push((id, value));
        is_first = false;
    }
    looking.keep(at, values);
    nodes
}

fn name_of_a_scope(kind: &str, function: Option<&str>) -> String {
    let name = match kind {
        "local" => t!("editor.debugger.scopes.local"),
        "block" => t!("editor.debugger.scopes.block"),
        "closure" => t!("editor.debugger.scopes.closure"),
        "catch" => t!("editor.debugger.scopes.catch"),
        "module" => t!("editor.debugger.scopes.module"),
        "script" => t!("editor.debugger.scopes.script"),
        "global" => t!("editor.debugger.scopes.global"),
        other => return other.to_owned(),
    };
    match function.filter(|function| kind == "closure" && !function.is_empty()) {
        Some(function) => format!("{name} ({function})"),
        None => name.into_owned(),
    }
}

/// What a node of a hundred elements has: `s0/list#200`.
fn hundred_of(id: &str) -> (&str, Option<usize>) {
    match id.rsplit_once('#') {
        Some((list, first)) => (list, first.parse().ok()),
        None => (id, None),
    }
}

/// The parts of the value at a node.
async fn inside(looking: &Looking, at: &At, id: &str) -> Result<Vec<TreeNode>, String> {
    let (whole, first) = hundred_of(id);
    let value = value_at(looking, at, whole).await?;
    let parts = parts_of(looking, at, whole, &value).await?;
    let elements = parts.iter().filter(|(_, part)| is_an_element(&part.name));
    let count = elements.count();
    let is_long = count > TOGETHER;
    let mut nodes = Vec::new();
    match first {
        Some(first) => {
            let there = parts.iter().filter(|(_, part)| is_an_element(&part.name));
            let there = there.skip(first).take(TOGETHER);
            nodes.extend(there.map(|(id, part)| part.node(id)));
        }
        None => {
            for first in (0..count).step_by(TOGETHER).filter(|_| is_long) {
                let last = (first + TOGETHER).min(count) - 1;
                nodes.push(TreeNode {
                    id: format!("{whole}#{first}"),
                    label: Label::Data(format!("[{first} … {last}]")),
                    matches: Vec::new(),
                    detail: None,
                    icon: None,
                    expandable: true,
                    expanded: false,
                    busy: false,
                    path: None,
                    check: None,
                });
            }
            let there = parts.iter();
            let there = there.filter(|(_, part)| !is_long || !is_an_element(&part.name));
            nodes.extend(there.map(|(id, part)| part.node(id)));
        }
    }
    Ok(nodes)
}

fn is_an_element(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_digit())
}

/// The value at a node: the one that was read, or the way to it is gone from the scope on. After a step the tree asks for
/// the open nodes before anybody has read what they are in.
fn value_at<'a>(
    looking: &'a Looking,
    at: &'a At,
    id: &'a str,
) -> BoxFuture<'a, Result<Value, String>> {
    Box::pin(async move {
        if let Some(value) = looking.known(id) {
            return Ok(value);
        }
        let gone = || format!("there is no {id} any more");
        let Some((parent, _)) = id.rsplit_once('/') else {
            scopes(looking, at);
            return looking.known(id).ok_or_else(gone);
        };
        let whole = value_at(looking, at, parent).await?;
        let parts = parts_of(looking, at, parent, &whole).await?;
        let found = parts.into_iter().find(|(part, _)| part == id);
        found.and_then(|(_, part)| part.value).ok_or_else(gone)
    })
}

/// A part of a value: a function may have to work its value out.
struct Part {
    name: String,
    /// `None`: it has none yet, as a `const` before its line, or [`Self::is_worked_out`].
    value: Option<Value>,
    is_worked_out: bool,
    of: Of,
}

impl Part {
    fn node(&self, id: &str) -> TreeNode {
        match &self.value {
            Some(value) => node(id.to_owned(), value),
            None => TreeNode {
                id: id.to_owned(),
                label: Label::Data(self.name.clone()),
                matches: Vec::new(),
                detail: Some(match self.is_worked_out {
                    true => t!("editor.debugger.works_out").into_owned(),
                    false => t!("editor.debugger.no_value").into_owned(),
                }),
                icon: Some(Icon::Symbol(match self.is_worked_out {
                    true => SymbolKind::Method,
                    false => SymbolKind::Variable,
                })),
                expandable: false,
                expanded: false,
                busy: false,
                path: None,
                check: None,
            },
        }
    }
}

/// Reads the parts of a value, with the ids of their nodes.
async fn parts_of(
    looking: &Looking,
    at: &At,
    id: &str,
    whole: &Value,
) -> Result<Vec<(String, Part)>, String> {
    let Some(object) = &whole.value.object else {
        return Ok(Vec::new());
    };
    let mut properties = at.session.parts(&at.thread, object).await?;
    let scope = id
        .strip_prefix('s')
        .and_then(|number| number.parse::<usize>().ok());
    let is_changed = looking.changes() > 0;
    if let Some(scope) = scope.filter(|_| is_changed) {
        bring_up_to_date(at, scope, &mut properties).await;
    }
    let mut parts: Vec<(String, Part)> = properties
        .into_iter()
        .map(|property| part(id, whole, object, scope, property))
        .collect();
    let is_a_list = whole.value.subtype.as_deref() == Some("array");
    let is_sorted = looking.lock().is_sorted && !is_a_list;
    if scope.is_some() || is_sorted {
        // The variables of a scope come in no order that the code has.
        parts.sort_by_cached_key(|(_, part)| (part.of, part.name.to_lowercase()));
    }
    // What a function has worked out stays until the program goes on.
    for (id, part) in &mut parts {
        if part.value.is_none() {
            part.value = looking.known(id);
        }
    }
    let values = parts.iter();
    let values = values.filter_map(|(id, part)| Some((id.clone(), part.value.clone()?)));
    looking.keep(at, values);
    Ok(parts)
}

/// The variables of a scope as they are now: the inspector says how they were when the program stopped, so once something
/// was changed the program is asked for each by its name. One that an inner scope has too has no name to ask by.
async fn bring_up_to_date(at: &At, scope: usize, properties: &mut [Property]) {
    let Some(frame) = at.stop.frames.get(at.frame) else {
        return;
    };
    // The object of the global scope is the one that the program has.
    if frame.scopes.get(scope).is_none_or(|it| it.kind == "global") {
        return;
    }
    let mut hidden = HashSet::new();
    for inner in &frame.scopes[..scope] {
        let Some(object) = &inner.object.object else {
            continue;
        };
        let there = at.session.parts(&at.thread, object).await;
        hidden.extend(there.unwrap_or_default().into_iter().map(|it| it.name));
    }
    let names = properties.iter().map(|property| property.name.as_str());
    let names: Vec<&str> = names.filter(|name| !hidden.contains(*name)).collect();
    // What cannot be read again stays as it was.
    let now = at.session.variables(&at.thread, frame, &names).await;
    for new in now.unwrap_or_default() {
        let mut same = properties.iter_mut();
        if let Some(old) = same.find(|old| old.name == new.name) {
            old.value = new.value;
        }
    }
}

fn part(
    parent: &str,
    whole: &Value,
    object: &str,
    scope: Option<usize>,
    property: Property,
) -> (String, Part) {
    let Property {
        name,
        of,
        value,
        getter,
        is_writable,
    } = property;
    let place = match (scope, of) {
        (Some(scope), Of::Own) => Some(Place::Variable {
            scope,
            name: name.clone(),
        }),
        (None, Of::Own) if is_writable => Some(Place::Part {
            object: object.to_owned(),
            name: name.clone(),
        }),
        _ => None,
    };
    let path = match of {
        Of::Internal => String::new(),
        Of::Own | Of::Private => path_to(&whole.path, &name),
    };
    let value = value.map(|value| Value {
        name: name.clone(),
        value,
        path,
        place,
    });
    let id = child(parent, &name);
    let part = Part {
        name,
        value,
        is_worked_out: getter.is_some(),
        of,
    };
    (id, part)
}

/// The value that a function works out, when the person asks for it.
pub async fn work_out(looking: &Looking, id: &str) -> Result<(), String> {
    let (Some(at), Some((parent, _))) = (looking.at(), id.rsplit_once('/')) else {
        return Ok(());
    };
    let whole = value_at(looking, &at, parent).await?;
    let parts = parts_of(looking, &at, parent, &whole).await?;
    let found = parts.into_iter().find(|(part, _)| part == id);
    let (Some((_, part)), Some(object)) = (found, &whole.value.object) else {
        return Ok(());
    };
    if part.value.is_some() || !part.is_worked_out {
        return Ok(());
    }
    let worked_out = at.session.part(&at.thread, object, &part.name).await;
    let value = Value {
        path: path_to(&whole.path, &part.name),
        name: part.name,
        // An error of the function is what it says.
        value: worked_out.unwrap_or_else(|error| Remote {
            kind: "undefined".into(),
            text: error,
            ..Remote::default()
        }),
        place: None,
    };
    looking.keep(&at, [(id.to_owned(), value)]);
    Ok(())
}

/// A value as a person reads it: `"text"`, `Order {id: 5, …}`.
pub fn shown(value: &Remote) -> String {
    let text = match (&value.preview, value.kind.as_str()) {
        // A plain object is what is in it.
        (Some(preview), _) if value.text == "Object" => preview.clone(),
        (Some(preview), _) => format!("{} {preview}", value.text),
        (None, "function") => {
            let first = value.text.lines().next().unwrap_or_default();
            format!("ƒ {}", first.trim_end_matches('{').trim())
        }
        (None, _) => value.as_code(),
    };
    let text = text.replace('\n', "↵");
    match text.char_indices().nth(SHOWN) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text,
    }
}

fn node(id: String, value: &Value) -> TreeNode {
    let icon = match value.value.kind.as_str() {
        "function" => Icon::Symbol(SymbolKind::Function),
        "object" if value.value.has_more() => Icon::Symbol(SymbolKind::Class),
        FAILED => Icon::Severity(Severity::Error),
        _ => Icon::Symbol(SymbolKind::Variable),
    };
    TreeNode {
        id,
        label: Label::Data(value.name.clone()),
        matches: Vec::new(),
        detail: Some(shown(&value.value)),
        icon: Some(icon),
        expandable: value.value.has_more(),
        expanded: false,
        busy: false,
        path: None,
        check: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remote(kind: &str, text: &str) -> Remote {
        Remote {
            kind: kind.into(),
            text: text.into(),
            ..Remote::default()
        }
    }

    /// R9: a value is one line: a text in quotes, a plain object by what is in it, another one with its class.
    #[test]
    fn r9_a_value_in_a_line() {
        assert_eq!(shown(&remote("string", "a\"b")), r#""a\"b""#);
        assert_eq!(shown(&remote("number", "-0")), "-0");
        let object = |text: &str| Remote {
            preview: Some("{id: 5}".into()),
            object: Some("7".into()),
            ..remote("object", text)
        };
        assert_eq!(shown(&object("Object")), "{id: 5}");
        assert_eq!(shown(&object("Order")), "Order {id: 5}");
        let error = remote("object", "Error: no\n    at a.js:1");
        assert_eq!(shown(&error), "Error: no↵    at a.js:1");
        let function = remote("function", "function sum(a, b) {\n  return a + b;\n}");
        assert_eq!(shown(&function), "ƒ function sum(a, b)");
        let long = shown(&remote("number", &"7".repeat(400)));
        assert_eq!(long.chars().count(), SHOWN + 1);
        assert!(long.ends_with('…'));
    }

    /// R21: a watch is known by its node, the parts of its value are not it.
    #[test]
    fn r21_the_node_of_a_watch() {
        assert_eq!(watch_of(&watch_node(12)), Some(12));
        for other in ["w12/id", "s0", "e", "w", "this"] {
            assert_eq!(watch_of(other), None, "{other}");
        }
    }

    /// R9: the ids of the nodes keep any name apart, and the hundreds of a long list have ids of their own.
    #[test]
    fn r9_the_ids_of_the_nodes() {
        assert_eq!(child("s0", "a/b#1%"), "s0/a%2Fb%231%25");
        assert_eq!(hundred_of("s0/list#200"), ("s0/list", Some(200)));
        assert_eq!(hundred_of("s0/a%23"), ("s0/a%23", None));
        assert!(is_an_element("12") && !is_an_element("") && !is_an_element("1a"));
    }

    /// R9: where another value goes: a variable by its scope, a part by its object; what the inspector says has no place.
    #[test]
    fn r9_the_place_of_a_part() {
        let whole = Value {
            name: "o".into(),
            value: Remote::default(),
            path: "o".into(),
            place: None,
        };
        let property = |name: &str, of: Of, is_writable: bool| Property {
            name: name.into(),
            of,
            value: Some(remote("number", "1")),
            getter: None,
            is_writable,
        };
        let place = |scope: Option<usize>, property: Property| {
            let (_, part) = part("x", &whole, "7", scope, property);
            let value = part.value.unwrap();
            (value.place, value.path)
        };
        let variable = Place::Variable {
            scope: 1,
            name: "n".into(),
        };
        let (found, _) = place(Some(1), property("n", Of::Own, true));
        assert_eq!(found, Some(variable));
        let of_the_object = Place::Part {
            object: "7".into(),
            name: "n".into(),
        };
        let writable = place(None, property("n", Of::Own, true));
        assert_eq!(writable, (Some(of_the_object), "o.n".into()));
        assert_eq!(place(None, property("n", Of::Own, false)).0, None);
        let internal = place(None, property("[[Prototype]]", Of::Internal, true));
        assert_eq!(internal, (None, String::new()));
    }
}
