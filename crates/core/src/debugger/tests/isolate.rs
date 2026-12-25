//! A thread of the program: the breakpoints, the steps and the stops.

use super::*;

/// The conversation with a thread: a test plays the inspector.
struct Played {
    isolate: Isolate,
    files: Written,
    /// The messages that the debugger sent and the test has not looked at.
    sent: Vec<(u64, String, Value)>,
}

impl Played {
    fn new(wanted: Wanted, files: Written) -> Self {
        Self::at(wanted, files, Start::default())
    }

    fn at(wanted: Wanted, files: Written, start: Start) -> Self {
        let mut played = Self {
            isolate: Isolate::new(wanted, false, start),
            files,
            sent: Vec::new(),
        };
        played.hear();
        played
    }

    fn hear(&mut self) {
        for message in self.isolate.outgoing() {
            let mut message: Value = serde_json::from_str(&message).unwrap();
            let method = message["method"].as_str().unwrap().to_owned();
            let id = message["id"].as_u64().unwrap();
            self.sent.push((id, method, message["params"].take()));
        }
    }

    /// The methods sent since the last look.
    fn methods(&mut self) -> Vec<String> {
        self.hear();
        let sent = self.sent.drain(..);
        sent.map(|(_, method, _)| method.split('.').next_back().unwrap().to_owned())
            .collect()
    }

    /// The parameters of the only message of the method, which is answered.
    fn answer(&mut self, method: &str, answer: Value) -> (Value, Vec<News>) {
        self.hear();
        let mut sent = self.sent.iter();
        let at = sent.position(|(_, sent, _)| sent == method);
        let at = at.unwrap_or_else(|| panic!("no {method} in {:?}", self.sent));
        let (id, _, params) = self.sent.remove(at);
        let news = self.take(json!({"id": id, "result": answer}));
        (params, news)
    }

    fn take(&mut self, message: Value) -> Vec<News> {
        let news = self.isolate.receive(&message.to_string(), &self.files);
        self.hear();
        news
    }

    fn event(&mut self, method: &str, params: Value) -> Vec<News> {
        self.take(json!({"method": method, "params": params}))
    }

    fn loads(&mut self, script: &str, url: &str, map: &str) {
        let params = json!({"scriptId": script, "url": url, "sourceMapURL": map});
        assert_eq!(self.event("Debugger.scriptParsed", params), []);
    }

    fn pauses(&mut self, reason: &str, hits: &[&str], at: &[At<'_>]) -> Vec<News> {
        let params = json!({"reason": reason, "hitBreakpoints": hits, "callFrames": frames(at)});
        self.event("Debugger.paused", params)
    }

    /// The program goes on, as the inspector says it.
    fn resumes(&mut self) -> Vec<News> {
        self.event("Debugger.resumed", json!({}))
    }

    /// Takes the messages of the start; the pattern of the files that the program stops at the first line of.
    fn starts(&mut self) -> Option<String> {
        let is_there = |played: &Self| {
            let mut sent = played.sent.iter();
            sent.any(|(_, method, _)| method == ENTRY)
        };
        let pattern = is_there(self).then(|| {
            let (params, _) = self.answer(ENTRY, json!({"breakpointId": "entry", "locations": []}));
            params["urlRegex"].as_str().unwrap().to_owned()
        });
        self.sent.clear();
        pattern
    }

    /// Answers the breakpoint that is being set: its number for the inspector and where it is in the script.
    fn sets(&mut self, id: &str, (line, column): (u32, u32)) -> (Value, Vec<News>) {
        let at = json!({"scriptId": "1", "lineNumber": line, "columnNumber": column});
        self.answer(SET, json!({"breakpointId": id, "actualLocation": at}))
    }

    /// Answers where a step may come back to: the call at the line `call`, the next two lines, the end of the function.
    /// The lines that got a breakpoint, whose ids are `land 0` and so on, and what the program does then.
    fn lands(&mut self, call: At<'_>) -> (Vec<u64>, String) {
        let (function, script, line, column) = call;
        let place = |line: u32, column: u32, kind: Option<&str>| {
            let mut place = json!({"scriptId": script, "lineNumber": line, "columnNumber": column});
            if let Some(kind) = kind {
                place["type"] = kind.into();
            }
            place
        };
        let places = json!({"locations": [
            place(line - 1, 0, None),
            place(line, column, Some("call")),
            place(line, column + 40, Some("call")),
            place(line + 1, 0, None),
            place(line + 2, 0, Some("return")),
        ]});
        let (asked, _) = self.answer("Debugger.getPossibleBreakpoints", places);
        assert_eq!(asked["restrictToFunction"], true);
        assert_eq!(asked["start"]["functionName"], function);
        let mut lines = Vec::new();
        while self.sent.iter().any(|(_, method, _)| method == SET) {
            let (params, _) = self.sets(&format!("land {}", lines.len()), (0, 0));
            lines.push(params["location"]["lineNumber"].as_u64().unwrap());
        }
        let then = self.methods();
        assert_eq!(then.len(), 1, "{then:?}");
        (lines, then[0].clone())
    }

    /// The breakpoints that were taken away since the last look.
    fn removed(&mut self) -> Vec<String> {
        self.hear();
        let sent = std::mem::take(&mut self.sent).into_iter();
        let removed = sent.filter(|(_, method, _)| method == "Debugger.removeBreakpoint");
        let ids = removed.map(|(.., params)| params["breakpointId"].as_str().unwrap().to_owned());
        ids.collect()
    }

    /// Where the program stands: the file or the script with the line from one, and why.
    fn stands(&self) -> Option<(String, Why)> {
        let stop = self.isolate.stop()?;
        Some((shown(&stop.frames[0].place), stop.why.clone()))
    }
}

const ENTRY: &str = "Debugger.setBreakpointByUrl";
const SET: &str = "Debugger.setBreakpoint";

fn shown(place: &Place) -> String {
    match place {
        Place::File(path, at) => format!("{}:{}:{}", path.display(), at.line + 1, at.column),
        Place::Script(name, at) => format!("{name}:{}", at.line + 1),
    }
}

/// `src/c.ts` and `dist/c.js` that was made of it, with the lines of `source_map::tests::shop`.
fn compiled() -> Written {
    let map = r#"{
        "version": 3, "sources": ["../src/c.ts"],
        "mappings": ";AAAA;AAAA;AAEA;IACE;IACA;QACE;QACA;IACF;AACF;AACA;"
    }"#;
    Written::default()
        .with("/work/src/c.ts", "")
        .with("/work/dist/c.js.map", map)
}

/// R7: what a thread is told before its first line, and that it is let go after all of it. Without a breakpoint nothing
/// stops at the first lines.
#[test]
fn r7_a_thread_starts_after_everything_is_set() {
    let mut played = Played::new(wanted([]), Written::default());
    let sent = std::mem::take(&mut played.sent);
    let methods: Vec<&str> = sent.iter().map(|(_, method, _)| method.as_str()).collect();
    assert_eq!(
        methods,
        [
            "Runtime.enable",
            "Debugger.enable",
            "Debugger.setAsyncCallStackDepth",
            "Debugger.setBlackboxPatterns",
            "Debugger.setPauseOnExceptions",
            "NodeWorker.enable",
            "NodeRuntime.notifyWhenWaitingForDisconnect",
            "Runtime.runIfWaitingForDebugger",
        ]
    );
    assert_eq!(sent[3].2["patterns"], json!(["/node_modules/", "^node:"]));
    assert_eq!(sent[4].2["state"], "none");

    let mut played = Played::new(wanted([breakpoint(1, "/work/a.js", 2)]), Written::default());
    let methods = played.methods();
    let place = |method: &str| methods.iter().position(|it| it == method).unwrap();
    assert!(place("setBreakpointByUrl") < place("runIfWaitingForDebugger"));
}

/// R7: a file that runs as it is written has its breakpoints in its own lines; only it stops at its first line.
#[test]
fn r7_a_breakpoint_in_a_file_that_runs_as_it_is() {
    let of = |file: &str| Played::new(wanted([breakpoint(7, file, 4)]), Written::default());
    let pattern = of("/work/a.js").starts().unwrap();
    assert_eq!(pattern, r"^(?:file://)?(?:/work/a(?:\.|%2E)js)$");
    let mut played = of("/work/a.ts");
    let pattern = played.starts().unwrap();
    assert_eq!(pattern, places::pattern_of_the_project(Path::new(ROOT)));

    played.loads("1", "file:///work/a.ts", "");
    assert_eq!(played.pauses("other", &["entry"], &[("", "1", 0, 0)]), []);
    assert_eq!(played.stands(), None, "the person does not see it");
    let (params, news) = played.sets("in a", (4, 2));
    assert_eq!(
        params,
        json!({"location": {"scriptId": "1", "lineNumber": 4, "columnNumber": 0}})
    );
    assert_eq!(news, [News::Breakpoints]);
    assert_eq!(played.isolate.set()[&7], Set::At(Spot::new(4, 2)));
    assert_eq!(played.methods(), ["resume"]);
    assert_eq!(played.resumes(), []);

    let at = [("total", "1", 4, 2), ("", "1", 8, 0)];
    assert_eq!(played.pauses("other", &["in a"], &at), [News::State]);
    let hit = || Why::Breakpoints(vec![7]);
    assert_eq!(played.stands(), Some(("/work/a.ts:5:2".into(), hit())));
    played.isolate.go(Go::Resume);
    assert_eq!(played.methods(), ["resume"]);
    assert!(played.isolate.stop().is_some(), "until the program says it");
    assert_eq!(played.resumes(), [News::State]);
    assert_eq!(played.stands(), None);
}

/// R7: a breakpoint in a source goes into the script that was made of it, where the map says, and the stop is shown in the
/// source. A source that is not on the disk is not shown.
#[test]
fn r7_a_breakpoint_goes_through_the_map() {
    let mut played = Played::new(wanted([breakpoint(1, "/work/src/c.ts", 5)]), compiled());
    played.starts();
    played.loads("1", "file:///work/dist/c.js", "c.js.map");
    played.pauses("other", &["entry"], &[("", "1", 1, 0)]);
    let (params, _) = played.sets("in c", (6, 21));
    let at = &params["location"];
    assert_eq!(
        (&at["lineNumber"], &at["columnNumber"]),
        (&json!(6), &json!(8))
    );
    assert_eq!(played.isolate.set()[&1], Set::At(Spot::new(5, 4)));
    played.sent.clear();
    played.resumes();
    played.pauses(
        "other",
        &["in c"],
        &[("greet", "1", 6, 21), ("", "1", 10, 0)],
    );
    let frames = &played.isolate.stop().unwrap().frames;
    let places: Vec<String> = frames.iter().map(|frame| shown(&frame.place)).collect();
    assert_eq!(places, ["/work/src/c.ts:6:4", "/work/src/c.ts:10:0"]);

    let map = compiled()
        .0
        .remove(Path::new("/work/dist/c.js.map"))
        .unwrap();
    let elsewhere =
        Written::default().with("/work/dist/c.js.map", std::str::from_utf8(&map).unwrap());
    let mut played = Played::new(wanted([breakpoint(1, "/work/dist/c.js", 6)]), elsewhere);
    played.starts();
    played.loads("1", "file:///work/dist/c.js", "c.js.map");
    played.pauses("other", &["entry"], &[("", "1", 1, 0)]);
    let (params, _) = played.sets("in c", (6, 21));
    assert_eq!(params["location"]["lineNumber"], 6);
    played.pauses("other", &["in c"], &[("greet", "1", 6, 21)]);
    assert_eq!(played.stands().unwrap().0, "/work/dist/c.js:7:21");
}

/// R7: a breakpoint at the first line of a file is there when the program stands at it already: it does not run past it.
/// One with a condition counts when the condition is true.
#[test]
fn r7_a_breakpoint_at_the_first_line() {
    let mut played = Played::new(wanted([breakpoint(1, "/work/a.js", 0)]), Written::default());
    played.starts();
    played.loads("1", "file:///work/a.js", "");
    played.pauses("other", &["entry"], &[("", "1", 1, 15)]);
    let (_, news) = played.sets("in a", (1, 15));
    assert_eq!(news, [News::Breakpoints, News::State]);
    let hit = Why::Breakpoints(vec![1]);
    assert_eq!(
        played.stands(),
        Some(("/work/a.js:2:15".into(), hit.clone()))
    );
    assert_eq!(played.methods(), [""; 0]);

    for (value, stands) in [
        (json!(true), true),
        (json!(false), false),
        (json!(null), false),
    ] {
        let conditional = Breakpoint {
            condition: Some("ready".into()),
            ..breakpoint(1, "/work/a.js", 0)
        };
        let mut played = Played::new(wanted([conditional]), Written::default());
        played.starts();
        played.loads("1", "file:///work/a.js", "");
        played.pauses("other", &["entry"], &[("", "1", 1, 15)]);
        let (params, _) = played.sets("in a", (1, 15));
        assert_eq!(params["condition"], "ready");
        assert_eq!(played.stands(), None);
        let result = json!({"result": {"type": "boolean", "value": value}});
        let (params, _) = played.answer("Debugger.evaluateOnCallFrame", result);
        assert_eq!(params["callFrameId"], "frame of ");
        assert!(
            params["expression"].as_str().unwrap().contains("(ready\n)"),
            "{params}"
        );
        assert_eq!(
            played.stands().map(|(_, why)| why),
            stands.then(|| hit.clone())
        );
        let after: &[&str] = if stands { &[] } else { &["resume"] };
        assert_eq!(played.methods(), after);
    }
}

/// R8: the breakpoints change while the program runs: a new one goes into the scripts that are there, one that is off or
/// muted goes out, and one with another condition is made anew.
#[test]
fn r8_the_breakpoints_change_while_the_program_runs() {
    let mut played = Played::new(wanted([]), Written::default());
    assert_eq!(played.starts(), None);
    played.loads("1", "file:///work/a.js", "");
    let first = breakpoint(1, "/work/a.js", 3);
    played.isolate.want(wanted([first.clone()]));
    played.hear();
    played.sets("one", (3, 0));
    assert!(played.starts().is_some(), "the file may be loaded again");

    let other = Breakpoint {
        condition: Some("x".into()),
        ..first.clone()
    };
    played.isolate.want(wanted([other.clone()]));
    let (params, _) = played.answer("Debugger.removeBreakpoint", json!({}));
    assert_eq!(params["breakpointId"], "one");
    let (params, _) = played.sets("two", (3, 0));
    assert_eq!(params["condition"], "x");
    assert_eq!(played.isolate.set().len(), 1);

    let muted = Wanted {
        is_muted: true,
        ..wanted([other.clone()])
    };
    played.isolate.want(muted);
    assert_eq!(played.methods(), ["removeBreakpoint", "removeBreakpoint"]);
    assert!(played.isolate.set().is_empty());
    let off = Breakpoint {
        is_on: false,
        ..other
    };
    played.isolate.want(wanted([off]));
    assert_eq!(played.methods(), [""; 0]);
}

/// R8: a breakpoint that was taken away before the inspector answered is taken away then; one that the inspector refuses
/// is not there.
#[test]
fn r8_an_answer_that_came_too_late() {
    let mut played = Played::new(wanted([]), Written::default());
    played.starts();
    played.loads("1", "file:///work/a.js", "");
    played
        .isolate
        .want(wanted([breakpoint(1, "/work/a.js", 3)]));
    played.hear();
    played.isolate.want(wanted([]));
    played.hear();
    played.sent.retain(|(_, method, _)| method == SET);
    played.sets("one", (3, 0));
    let (params, _) = played.answer("Debugger.removeBreakpoint", json!({}));
    assert_eq!(params["breakpointId"], "one");

    played
        .isolate
        .want(wanted([breakpoint(2, "/work/a.js", 3)]));
    played.hear();
    let at = played
        .sent
        .iter()
        .position(|(_, method, _)| method == SET)
        .unwrap();
    let (id, ..) = played.sent.remove(at);
    let refused =
        json!({"id": id, "error": {"code": -32000, "message": "Could not resolve breakpoint"}});
    assert_eq!(played.take(refused), [News::Breakpoints]);
    assert!(played.isolate.set().is_empty());
}

/// R8: a line of a source that nothing was made of has no place, and says so.
#[test]
fn r8_a_line_without_a_place() {
    let mut played = Played::new(wanted([breakpoint(1, "/work/src/c.ts", 90)]), compiled());
    played.starts();
    played.loads("1", "file:///work/dist/c.js", "c.js.map");
    played.pauses("other", &["entry"], &[("", "1", 1, 0)]);
    assert_eq!(played.methods(), ["resume"]);
    assert_eq!(played.isolate.set()[&1], Set::Nowhere);
}

const NODE: &str = "node:internal/modules/cjs/loader";

/// A program that stands in `main` of `/work/a.js`, which Node.js has called: the scripts are 1 and 9.
fn standing(breakpoints: impl IntoIterator<Item = Breakpoint>) -> Played {
    let mut played = Played::new(wanted(breakpoints), Written::default());
    played.starts();
    played.loads("9", NODE, "");
    played.loads("1", "file:///work/a.js", "");
    played.pauses("other", &[], &[("main", "1", 2, 0), ("load", "9", 10, 0)]);
    assert_eq!(
        played.stands(),
        Some(("/work/a.js:3:0".into(), Why::Statement))
    );
    played.sent.clear();
    played
}

/// R7: the three steps, a pause and the way on; what does not fit the state is nothing.
#[test]
fn r7_the_steps() {
    for (go, method) in [
        (Go::Over, "stepOver"),
        (Go::Into, "stepInto"),
        (Go::Out, "stepOut"),
    ] {
        let mut played = standing([]);
        played.isolate.go(go.clone());
        assert_eq!(played.methods(), [method]);
        played.isolate.go(go);
        assert_eq!(played.methods(), [""; 0], "the first step is on its way");
        assert_eq!(played.resumes(), [News::State]);
        let news = played.pauses("step", &[], &[("main", "1", 3, 0), ("load", "9", 10, 0)]);
        assert_eq!(news, [News::State]);
        assert_eq!(played.stands(), Some(("/work/a.js:4:0".into(), Why::Asked)));
        assert_eq!(played.isolate.stop().unwrap().number, 2);
    }
    let mut played = standing([]);
    played.isolate.go(Go::Pause);
    assert_eq!(played.methods(), [""; 0], "it stands already");
    played.isolate.go(Go::Resume);
    played.resumes();
    played.sent.clear();
    played.isolate.go(Go::Over);
    assert_eq!(played.methods(), [""; 0], "it runs");
    played.isolate.go(Go::Pause);
    assert_eq!(played.methods(), ["pause"]);
    played.pauses("other", &[], &[("listOnTimeout", "9", 3, 0)]);
    assert_eq!(played.stands(), Some((format!("{NODE}:4"), Why::Asked)));
}

/// R7, RN-56: a step out of the last line of a function that Node.js has called ends at the next place of the person,
/// whichever way Node.js goes back to it; or the program runs on when nobody of the person waits there.
#[test]
fn r7_rn56_a_step_does_not_stop_in_node() {
    let mut played = standing([]);
    played.isolate.go(Go::Over);
    played.methods();
    let own = ("start", "1", 7, 3);
    let in_node = [("load", "9", 11, 0), ("require", "9", 1, 0), own];
    assert_eq!(played.pauses("step", &[], &in_node), []);
    // Neither the call itself nor another one of its line: a step over ends with the statement.
    assert_eq!(played.lands(own), (vec![8, 9, 6], "resume".into()));
    let again = [("start", "1", 8, 0), ("each", "9", 3, 0), own];
    assert_eq!(
        played.pauses("other", &["land 0"], &again),
        [],
        "another call of it"
    );
    assert_eq!(played.methods(), ["resume"]);
    assert_eq!(
        played.pauses("other", &["land 0"], &[("start", "1", 8, 0)]),
        [News::State]
    );
    assert_eq!(played.stands(), Some(("/work/a.js:9:0".into(), Why::Asked)));
    assert_eq!(played.removed(), ["land 0", "land 1", "land 2"]);

    let mut played = standing([]);
    played.isolate.go(Go::Over);
    played.methods();
    assert_eq!(played.pauses("step", &[], &[("load", "9", 11, 0)]), []);
    assert_eq!(played.methods(), ["resume"]);
    let before = played.stands().unwrap().0;
    assert_eq!(before, "/work/a.js:3:0", "until it says that it runs");
    assert_eq!(played.resumes(), [News::State]);
}

/// R7, RN-56: a step into Node.js finds the function of the person that it calls; without one it ends after the call, at
/// another call of the same line too.
#[test]
fn r7_rn56_a_step_into_node_comes_to_the_listener() {
    let main = ("main", "1", 2, 0);
    let node = ("load", "9", 10, 0);
    let start = || {
        let mut played = standing([]);
        played.isolate.go(Go::Into);
        assert_eq!(played.methods(), ["stepInto"]);
        assert_eq!(
            played.pauses("step", &[], &[("emit", "9", 0, 0), main, node]),
            []
        );
        assert_eq!(played.lands(main), (vec![2, 3, 4, 1], "stepInto".into()));
        played
    };
    let mut played = start();
    for line in 1..4 {
        assert_eq!(
            played.pauses("step", &[], &[("emit", "9", line, 0), main, node]),
            []
        );
        assert_eq!(played.methods(), ["stepInto"]);
    }
    let listener = [("listener", "1", 20, 4), ("emit", "9", 3, 0), main, node];
    assert_eq!(played.pauses("step", &[], &listener), [News::State]);
    assert_eq!(played.stands().unwrap().0, "/work/a.js:21:4");
    assert_eq!(played.removed().len(), 4);

    let mut played = start();
    assert_eq!(played.pauses("step", &[], &[("main", "1", 2, 9), node]), []);
    assert_eq!(played.methods(), ["stepInto"]);
    let next = [("main", "1", 3, 0), node];
    assert_eq!(
        played.pauses("ambiguous", &["land 1"], &next),
        [News::State]
    );
    assert_eq!(played.stands().unwrap().0, "/work/a.js:4:0");
}

/// R7: a long way in Node.js is not gone to its end: the program comes back by itself.
#[test]
fn r7_a_step_into_node_ends() {
    let mut played = standing([]);
    played.isolate.go(Go::Into);
    played.methods();
    let main = ("main", "1", 2, 0);
    let inside = [("log", "9", 0, 0), main, ("load", "9", 10, 0)];
    played.pauses("step", &[], &inside);
    let (_, mut then) = played.lands(main);
    let mut steps = 0;
    while then == "stepInto" {
        played.pauses("step", &[], &inside);
        then = played.methods().remove(0);
        steps += 1;
        assert!(steps < 1_000);
    }
    assert!(steps > 100, "{steps}");
    assert_eq!(then, "resume");
    played.pauses(
        "other",
        &["land 2"],
        &[("main", "1", 4, 0), ("load", "9", 10, 0)],
    );
    assert_eq!(played.stands().unwrap().0, "/work/a.js:5:0");
}

/// R7: a step over a `require` stops at the first line of the file, which sets its breakpoints, and again in the ones that
/// it loads; then the step comes to its end. A step into it stays there.
#[test]
fn r7_a_step_over_a_file_that_is_loaded() {
    let main = ("main", "1", 2, 0);
    let node = ("load", "9", 10, 0);
    let file = ("the file", "2", 1, 0);
    let start = || {
        let mut played = standing([
            breakpoint(5, "/work/b.js", 40),
            breakpoint(6, "/work/a.js", 90),
        ]);
        played.loads("2", "file:///work/b.js", "");
        played
    };
    let mut played = start();
    played.isolate.go(Go::Over);
    played.methods();
    let inside = [file, node, main, node];
    assert_eq!(played.pauses("ambiguous", &["entry"], &inside), []);
    played.sets("in b", (40, 0));
    assert_eq!(played.lands(main), (vec![3, 4, 1], "resume".into()));
    played.loads("3", "file:///work/c.js", "");
    let deeper = [("the other", "3", 0, 0), node, file, node, main, node];
    assert_eq!(played.pauses("other", &["entry"], &deeper), []);
    assert_eq!(played.methods(), ["resume"], "it is held up already");
    let next = [("main", "1", 3, 0), node];
    assert_eq!(played.pauses("other", &["land 0"], &next), [News::State]);
    assert_eq!(played.stands().unwrap().0, "/work/a.js:4:0");

    let mut played = start();
    played.isolate.go(Go::Out);
    played.methods();
    assert_eq!(played.pauses("other", &["entry"], &inside), []);
    played.sets("in b", (40, 0));
    assert_eq!(played.methods(), ["resume"], "only Node.js has called it");

    let mut played = start();
    played.isolate.go(Go::Into);
    played.methods();
    assert_eq!(
        played.pauses("ambiguous", &["entry"], &inside),
        [News::State]
    );
    let (params, _) = played.sets("in b", (40, 0));
    assert_eq!(
        params["location"]["scriptId"], "2",
        "its breakpoints are set all the same"
    );
    assert_eq!(played.stands(), Some(("/work/b.js:2:0".into(), Why::Asked)));
}

/// R7: a step does not stop in what the compiler added.
#[test]
fn r7_a_step_passes_the_code_of_the_compiler() {
    let mut played = Played::new(wanted([]), compiled());
    played.starts();
    played.loads("1", "file:///work/dist/c.js", "c.js.map");
    played.pauses("other", &[], &[("", "1", 3, 0)]);
    played.sent.clear();
    played.isolate.go(Go::Over);
    played.methods();
    assert_eq!(played.pauses("step", &[], &[("", "1", 0, 0)]), []);
    assert_eq!(played.methods(), ["stepOver"]);
    assert_eq!(
        played.pauses("step", &[], &[("", "1", 10, 0)]),
        [News::State]
    );
    assert_eq!(played.stands().unwrap().0, "/work/src/c.ts:10:0");
}

/// R7, RN-54: the program runs to a line, in a file that is there or comes; wherever it stops, the line is forgotten.
#[test]
fn r7_rn54_to_the_cursor() {
    let mut played = standing([]);
    played
        .isolate
        .go(Go::To("/work/a.js".into(), Spot::new(8, 0)));
    let (params, _) = played.sets("to", (8, 4));
    assert_eq!(params["location"]["lineNumber"], 8);
    assert!(played.starts().is_some(), "the file may be loaded again");
    played.resumes();
    played.pauses("other", &["to"], &[("late", "1", 8, 4)]);
    assert_eq!(played.stands(), Some(("/work/a.js:9:4".into(), Why::Asked)));
    assert_eq!(played.removed(), ["to", "entry"]);

    // The program stopped elsewhere before the inspector answered.
    played
        .isolate
        .go(Go::To("/work/a.js".into(), Spot::new(9, 0)));
    played.hear();
    played.pauses("other", &[], &[("late", "1", 3, 0)]);
    played.sets("too late", (9, 0));
    assert!(played.removed().contains(&"too late".to_owned()));
}

/// R7, RN-54: Force Run to Cursor passes the breakpoints; the line may be the first one of a file that is loaded on the way.
#[test]
fn r7_rn54_to_the_cursor_past_the_breakpoints() {
    let mut played = standing([
        breakpoint(1, "/work/a.js", 5),
        breakpoint(2, "/work/b.js", 9),
    ]);
    played.isolate.want(wanted([
        breakpoint(1, "/work/a.js", 5),
        breakpoint(2, "/work/b.js", 9),
    ]));
    played.sets("one", (5, 0));
    let to = |go: fn(PathBuf, Spot) -> Go| go("/work/b.js".into(), Spot::new(0, 0));
    played.isolate.go(to(Go::OnlyTo));
    played.methods();
    played.resumes();
    assert_eq!(played.pauses("other", &["one"], &[("main", "1", 5, 0)]), []);
    assert_eq!(played.methods(), ["resume"]);
    played.loads("2", "file:///work/b.js", "");
    let first = [("", "2", 1, 0), ("main", "1", 6, 0)];
    assert_eq!(played.pauses("other", &["entry"], &first), []);
    played.sets("to", (1, 0));
    let (_, news) = played.sets("two", (9, 0));
    assert_eq!(news, [News::Breakpoints, News::State]);
    assert_eq!(played.stands(), Some(("/work/b.js:2:0".into(), Why::Asked)));
}

/// R8, RN-42: an error stops the program only while the condition is true where it was thrown.
#[test]
fn r8_rn42_an_error_with_a_condition() {
    for (answer, stands) in [
        (json!({"result": {"type": "boolean", "value": true}}), true),
        (
            json!({"result": {"type": "boolean", "value": false}}),
            false,
        ),
        (
            json!({"result": {"type": "object"}, "exceptionDetails": {}}),
            false,
        ),
    ] {
        let conditional = Wanted {
            errors: Errors::All,
            error_condition: " id > 5 ".into(),
            ..wanted([])
        };
        let mut played = Played::new(conditional, Written::default());
        played.starts();
        played.loads("1", "file:///work/a.js", "");
        let params = json!({
            "reason": "exception", "callFrames": frames(&[("find", "1", 4, 0)]),
            "data": {"type": "object", "subtype": "error", "className": "Error", "description": "Error: no"},
        });
        assert_eq!(played.event("Debugger.paused", params), []);
        assert_eq!(played.stands(), None);
        let (asked, _) = played.answer("Debugger.evaluateOnCallFrame", answer);
        assert_eq!(asked["callFrameId"], "frame of find");
        assert_eq!(asked["expression"], "!!(id > 5\n)");
        let error = stands.then(|| ("/work/a.js:5:0".into(), Why::Error("Error: no".into())));
        assert_eq!(played.stands(), error);
        let after: &[&str] = if stands { &[] } else { &["resume"] };
        assert_eq!(played.methods(), after);
    }
}

/// R7: an error that stops the program, and what the person asked to be stopped at.
#[test]
fn r7_an_error_stops_the_program() {
    let all = Wanted {
        errors: Errors::All,
        skipped: vec!["/generated/".into()],
        ..wanted([])
    };
    let mut played = Played::new(all, Written::default());
    let sent = std::mem::take(&mut played.sent);
    let of = |method: &str| &sent.iter().find(|(_, it, _)| it == method).unwrap().2;
    assert_eq!(of("Debugger.setPauseOnExceptions")["state"], "all");
    let patterns = &of("Debugger.setBlackboxPatterns")["patterns"];
    assert_eq!(
        patterns,
        &json!(["/node_modules/", "^node:", "/generated/"])
    );
    played.loads("1", "file:///work/a.js", "");
    let params = json!({
        "reason": "exception", "hitBreakpoints": [], "callFrames": frames(&[("", "1", 4, 0)]),
        "data": {"type": "object", "subtype": "error", "description": "TypeError: no\n    at a.js:5"},
    });
    played.event("Debugger.paused", params);
    let error = Why::Error("TypeError: no\n    at a.js:5".into());
    assert_eq!(played.stands(), Some(("/work/a.js:5:0".into(), error)));

    played.isolate.want(Wanted {
        errors: Errors::Uncaught,
        ..wanted([])
    });
    let (params, _) = played.answer("Debugger.setPauseOnExceptions", json!({}));
    assert_eq!(params["state"], "uncaught");
}

/// R8, RN-42: only the errors of these names stop the program, by the class or by the name that they give themselves; a
/// step goes on over the others.
#[test]
fn r8_rn42_an_error_by_its_name() {
    let named = Wanted {
        errors: Errors::All,
        error_names: vec!["TypeError".into(), " NotFound ".into()],
        ..wanted([])
    };
    let mut played = Played::new(named, Written::default());
    played.starts();
    played.loads("1", "file:///work/a.js", "");
    let mut thrown = |class: &str, text: &str| {
        let params = json!({
            "reason": "exception", "hitBreakpoints": [], "callFrames": frames(&[("", "1", 4, 0)]),
            "data": {"type": "object", "subtype": "error", "className": class, "description": text},
        });
        let news = played.event("Debugger.paused", params);
        (!news.is_empty(), played.methods())
    };
    let resumed = || vec!["resume".to_owned()];
    assert_eq!(thrown("RangeError", "RangeError: no"), (false, resumed()));
    assert_eq!(thrown("Error", "Error: TypeError"), (false, resumed()));
    assert_eq!(thrown("TypeError", "TypeError: no"), (true, Vec::new()));
    assert_eq!(thrown("NotFound", "Error: no user"), (true, Vec::new()));
    assert_eq!(thrown("Error", "NotFound\n    at a.js"), (true, Vec::new()));

    let mut played = standing([]);
    played.isolate.want(Wanted {
        errors: Errors::All,
        error_names: vec!["TypeError".into()],
        ..wanted([])
    });
    played.isolate.go(Go::Over);
    played.methods();
    let params = json!({
        "reason": "exception", "callFrames": frames(&[("", "1", 4, 0)]), "data": {"className": "Error"}
    });
    assert_eq!(played.event("Debugger.paused", params), []);
    assert_eq!(played.methods(), ["stepOver"]);
}

/// R9: the frames of a stop: which are of others, the ones before `await`, the scopes with their objects.
#[test]
fn r9_the_frames_of_a_stop() {
    let mut played = Played::new(wanted([]), Written::default());
    played.starts();
    played.loads("1", "file:///work/a.js", "");
    played.loads("2", "file:///work/node_modules/lib/i.js", "");
    played.loads("9", NODE, "");
    let earlier = json!({"description": "await", "callFrames": [
        {"functionName": "before", "scriptId": "1", "url": "", "lineNumber": 30, "columnNumber": 1}
    ]});
    let mut frames = frames(&[("mine", "1", 4, 0), ("each", "2", 1, 0), ("run", "9", 2, 0)]);
    frames[0]["this"] =
        json!({"type": "object", "className": "Shop", "description": "Shop", "objectId": "this"});
    frames[0]["returnValue"] = json!({"type": "number", "value": 3, "description": "3"});
    let params = json!({
        "reason": "other", "hitBreakpoints": [], "callFrames": frames, "asyncStackTrace": earlier
    });
    played.event("Debugger.paused", params);
    let frames = &played.isolate.stop().unwrap().frames;
    let seen: Vec<_> = frames
        .iter()
        .map(|it| (it.function.as_str(), it.is_library, it.id.is_some()))
        .collect();
    let expected = [
        ("mine", false, true),
        ("each", true, true),
        ("run", true, true),
        ("before", false, false),
    ];
    assert_eq!(seen, expected);
    assert_eq!(shown(&frames[2].place), format!("{NODE}:3"));
    assert_eq!(shown(&frames[3].place), "/work/a.js:31:1");
    let kinds: Vec<&str> = frames[0]
        .scopes
        .iter()
        .map(|scope| scope.kind.as_str())
        .collect();
    assert_eq!(kinds, ["local", "global"]);
    assert_eq!(
        frames[0].scopes[0].object.object.as_deref(),
        Some("locals of mine")
    );
    assert_eq!(frames[0].this.as_ref().unwrap().text, "Shop");
    assert_eq!(frames[0].returned.as_ref().unwrap().text, "3");
    assert_eq!(frames[1].this, None);
}

/// R7: an answer goes to whoever asked, and the refusal of the inspector is its text.
#[test]
fn r7_a_question_has_its_answer() {
    let mut played = Played::new(wanted([]), Written::default());
    played.starts();
    let answer = played
        .isolate
        .ask("Runtime.getProperties", json!({"objectId": "7"}));
    let (params, _) = played.answer("Runtime.getProperties", json!({"result": []}));
    assert_eq!(params["objectId"], "7");
    assert_eq!(answer.try_recv().unwrap(), Ok(json!({"result": []})));
    let answer = played.isolate.ask("Runtime.evaluate", json!({}));
    played.hear();
    let (id, ..) = played.sent.remove(0);
    played.take(json!({"id": id, "error": {"message": "Cannot find context"}}));
    assert_eq!(
        answer.try_recv().unwrap(),
        Err("Cannot find context".into())
    );
    // What is no message of the inspector is nothing.
    for other in [
        "",
        "[]",
        "7",
        "{}",
        r#"{"id": 99}"#,
        r#"{"method": "Debugger.paused"}"#,
    ] {
        assert_eq!(
            played.isolate.receive(other, &Written::default()),
            [],
            "{other}"
        );
    }
}

/// R12, RN-63: a worker has the breakpoints of the program; its messages go through the process, and it goes away.
#[test]
fn r12_rn63_a_worker_of_a_process() {
    let files = Written::default();
    let of_the_worker = wanted([breakpoint(1, "/work/w.js", 3)]);
    let mut process = process::Process::new(of_the_worker, Start::default());
    process.outgoing();
    let attached = json!({"method": "NodeWorker.attachedToWorker", "params": {
        "sessionId": "1", "waitingForDebugger": true,
        "workerInfo": {"workerId": "1", "type": "worker", "title": "[worker 1] w", "url": "file:///work/w.js"},
    }});
    let news = process.receive(&attached.to_string(), &files);
    assert_eq!(news, [("1".to_owned(), News::State)]);
    let names: Vec<_> = process
        .threads()
        .map(|(id, name, _)| (id.to_owned(), name.to_owned()))
        .collect();
    assert_eq!(
        names,
        [
            (String::new(), String::new()),
            ("1".to_owned(), "[worker 1] w".to_owned())
        ]
    );
    let sent = process.outgoing();
    let inside: Vec<Value> = sent
        .iter()
        .map(|message| {
            let message: Value = serde_json::from_str(message).unwrap();
            assert_eq!(message["method"], "NodeWorker.sendMessageToWorker");
            assert_eq!(message["params"]["sessionId"], "1");
            serde_json::from_str(message["params"]["message"].as_str().unwrap()).unwrap()
        })
        .collect();
    assert!(inside.iter().any(|message| message["method"] == ENTRY));
    let waits = |message: &Value| message["method"] == "NodeRuntime.notifyWhenWaitingForDisconnect";
    assert!(
        !inside.iter().any(waits),
        "a worker that waits for the debugger to leave never ends"
    );
    assert_eq!(
        inside.last().unwrap()["method"],
        "Runtime.runIfWaitingForDebugger"
    );

    let mut of_the_worker = |method: &str, params: Value| {
        let message = json!({"method": method, "params": params}).to_string();
        let message = json!({"method": "NodeWorker.receivedMessageFromWorker", "params": {
            "sessionId": "1", "message": message
        }});
        process.receive(&message.to_string(), &files)
    };
    of_the_worker(
        "Debugger.scriptParsed",
        json!({"scriptId": "1", "url": "file:///work/w.js"}),
    );
    let start = json!({"reason": "Break on start", "hitBreakpoints": [], "callFrames": frames(&[("", "1", 0, 0)])});
    assert_eq!(of_the_worker("Debugger.paused", start), []);
    let news = of_the_worker(
        "Debugger.paused",
        json!({"reason": "other", "hitBreakpoints": [], "callFrames": frames(&[("", "1", 2, 0)])}),
    );
    assert_eq!(news, [("1".to_owned(), News::State)]);
    let ended = json!({"method": "NodeWorker.detachedFromWorker", "params": {"sessionId": "1"}});
    process.receive(&ended.to_string(), &files);
    assert_eq!(process.threads().count(), 1);
}

/// R21, RN-50: a message of the console has the line of the person that wrote it, past the libraries; one that Node.js says
/// twice comes once.
#[test]
fn r21_rn50_a_message_has_its_line() {
    let mut played = Played::new(wanted([]), Written::default());
    let (library, own) = ("file:///work/node_modules/log/i.js", "file:///work/a.js");
    played.loads("7", library, "");
    played.loads("1", own, "");
    let mut says = |kind: &str, stack: Value| {
        let params = json!({"type": kind, "args": [], "stackTrace": {"callFrames": stack}});
        played.event("Runtime.consoleAPICalled", params)
    };
    let frame = |script: &str, url: &str, line: u32| json!({"scriptId": script, "url": url, "lineNumber": line, "columnNumber": 0});
    let news = says("log", json!([frame("7", library, 1), frame("1", own, 2)]));
    let [News::Console(message)] = &news[..] else {
        panic!("{news:?}");
    };
    let place = Place::File("/work/a.js".into(), Spot::new(2, 0));
    assert_eq!(message.place, Some(place));
    let node = frame("9", "node:internal/console/constructor", 5);
    assert_eq!(says("log", json!([node])), []);
}

/// R22, RN-55: a step into the call that the person chose: out of the ones of its arguments and into the next one, until the
/// call that the program is in is the one of the place.
#[test]
fn r22_rn55_a_step_into_the_chosen_call() {
    // `add(add(1, 2), f(3))` at line 3: the calls are at 2, 6 and 17.
    let chooses = |column: u32| {
        let mut played = standing([]);
        let end = Spot::new(2, 21);
        let go = Go::IntoCall("/work/a.js".into(), Spot::new(2, column), end);
        played.isolate.go(go);
        let place = |column: u32, kind: &str| json!({"scriptId": "1", "lineNumber": 2, "columnNumber": column, "type": kind});
        let places = json!({"locations": [place(column, "call"), place(column + 9, "call")]});
        let (asked, _) = played.answer("Debugger.getPossibleBreakpoints", places);
        assert_eq!(asked["start"]["columnNumber"], column);
        assert_eq!(asked["end"]["lineNumber"], 3);
        assert_eq!(played.methods(), ["stepInto"]);
        played
    };
    let main = |column: u32| ("main", "1", 2, column);
    let load = ("load", "9", 10, 0);
    let mut played = chooses(2);
    let inside = [("add", "1", 0, 21), main(6), load];
    assert_eq!(played.pauses("step", &[], &inside), []);
    assert_eq!(played.methods(), ["stepOut"]);
    assert_eq!(played.pauses("step", &[], &[main(17), load]), []);
    assert_eq!(played.methods(), ["stepInto"]);
    let inside = [("add", "1", 0, 21), main(2), load];
    assert_eq!(played.pauses("step", &[], &inside), [News::State]);
    assert_eq!(
        played.stands(),
        Some(("/work/a.js:1:21".into(), Why::Asked))
    );

    // The call was not made, as the one of `a && f()`: the program stands at the next statement.
    let mut played = chooses(6);
    let news = played.pauses("step", &[], &[("main", "1", 3, 0), load]);
    assert_eq!(news, [News::State]);
    assert_eq!(played.stands(), Some(("/work/a.js:4:0".into(), Why::Asked)));

    // `debugger;` on the way stops the program, and the step is over.
    let mut played = chooses(2);
    let news = played.pauses("other", &[], &[("add", "1", 0, 0), main(6), load]);
    assert_eq!(news, [News::State]);
    assert_eq!(
        played.stands(),
        Some(("/work/a.js:1:0".into(), Why::Statement))
    );

    let mut played = standing([]);
    let elsewhere = Go::IntoCall("/work/b.js".into(), Spot::new(0, 0), Spot::new(0, 1));
    played.isolate.go(elsewhere);
    assert_eq!(
        played.methods(),
        ["stepInto"],
        "a place that the script has not"
    );
}

/// R22, RN-55: a forced step goes into the code of the libraries and of Node.js, and the patterns are back at its end; the one
/// over a line passes the breakpoints and `debugger;` in what the line calls.
#[test]
fn r22_rn55_the_forced_steps() {
    let mut played = standing([]);
    played.isolate.go(Go::ForceInto);
    let (asked, _) = played.answer("Debugger.setBlackboxPatterns", json!({}));
    assert_eq!(asked["patterns"], json!([]));
    assert_eq!(played.methods(), ["stepInto"]);
    let in_node = [("load", "9", 11, 0), ("main", "1", 2, 0)];
    assert_eq!(played.pauses("step", &[], &in_node), [News::State]);
    assert_eq!(played.stands(), Some((format!("{NODE}:12"), Why::Asked)));
    let (asked, _) = played.answer("Debugger.setBlackboxPatterns", json!({}));
    assert_ne!(asked["patterns"], json!([]));

    let of_node = ("load", "9", 10, 0);
    let called = [("f", "1", 7, 0), ("main", "1", 2, 4), of_node];
    // `debugger;` in the first line of the function is a stop of the step too: Node.js says both reasons then.
    let both = json!({"reasons": [{"reason": "step"}, {"reason": "other"}]});
    for (reason, data) in [("other", Value::Null), ("ambiguous", both)] {
        let mut played = standing([breakpoint(1, "/work/a.js", 7)]);
        played.isolate.go(Go::ForceOver);
        assert_eq!(played.methods(), ["stepOver"]);
        let params = json!({
            "reason": reason, "data": data, "hitBreakpoints": [], "callFrames": frames(&called),
        });
        assert_eq!(played.event("Debugger.paused", params), [], "{reason}");
        let (back, then) = played.lands(("main", "1", 2, 4));
        assert!(!back.is_empty());
        assert_eq!(then, "resume");
        let news = played.pauses("other", &["land 0"], &[("main", "1", 3, 0), of_node]);
        assert_eq!(news, [News::State]);
        assert_eq!(played.stands(), Some(("/work/a.js:4:0".into(), Why::Asked)));
    }
    // Without the force it stops there.
    let mut played = standing([]);
    played.isolate.go(Go::Over);
    assert_eq!(played.pauses("other", &[], &called), [News::State]);
}

/// R12, RN-61, RN-64: a program that runs already, in a container with the project at `/app`: the files that it has loaded get
/// their breakpoints at once, the ones that come later stop it for a moment, and a stop is at the file of this computer.
#[test]
fn r12_rn64_a_program_that_runs_in_a_container() {
    let start = Start {
        is_attached: true,
        stays: true,
        root: Some("/app".into()),
    };
    let breakpoints = [
        breakpoint(1, "/work/a.js", 4),
        breakpoint(2, "/work/later.js", 0),
    ];
    let mut played = Played::at(wanted(breakpoints), Written::default(), start);
    played.loads("1", "file:///app/a.js", "");
    played.loads("2", "file:///app/node_modules/lib/a.js", "");
    played.loads("3", "file:///other/a.js", "");
    let (entry, _) = played.answer(ENTRY, json!({"breakpointId": "entry", "locations": []}));
    let pattern = entry["urlRegex"].as_str().unwrap();
    assert!(
        pattern.contains("/app/a") && !pattern.contains("/work/"),
        "{pattern}"
    );
    assert!(!played.sent.iter().any(|(_, method, _)| method == SET));
    played.answer("Debugger.enable", json!({}));
    let (set, _) = played.sets("one", (4, 2));
    assert_eq!(set["location"]["scriptId"], "1");
    assert!(
        !played.sent.iter().any(|(_, method, _)| method == SET),
        "only the file of the project"
    );
    played.pauses("other", &["one"], &[("tick", "1", 4, 2)]);
    let expected = ("/work/a.js:5:2".to_owned(), Why::Breakpoints(vec![1]));
    assert_eq!(played.stands(), Some(expected));

    // It waited for the person at its first line.
    let start = Start {
        is_attached: true,
        stays: true,
        root: None,
    };
    let mut played = Played::at(wanted([]), Written::default(), start);
    played.loads("1", "file:///work/a.js", "");
    played.answer("Debugger.enable", json!({}));
    let news = played.pauses("Break on start", &[], &[("", "1", 0, 0)]);
    assert_eq!(news, [News::State]);
}
