//! The instances of grammars live as long as their documents (PL-11, REL-1, AR-4): a hundred documents opened
//! and closed leave nothing behind; two grammars of two plugins colour at once; a grammar that hangs holds no
//! other document.

use super::{colours::JSON, hostile::resident_bytes, *};

/// PL-11, REL-1: a hundred documents opened, coloured and closed leave no instance and no memory: the instance of
/// a document goes with it.
#[test]
fn pl11_rel1_a_hundred_documents_opened_and_closed_leave_no_instance() {
    let host = host(limits());
    let fixture = fixture(&host, "json.wasm", JSON, None);
    let text = big_json(500);
    let open_and_close = || {
        let session = fixture.grammar.open();
        let colours = colour(&session, Vec::new(), &text).expect("the colours");
        assert!(!colours.runs.is_empty());
    };
    // The first ones compile the module and grow the allocators of the process.
    for _ in 0..10 {
        open_and_close();
    }
    let until = Instant::now() + Duration::from_secs(30);
    while host.instances() > 0 {
        assert!(
            Instant::now() < until,
            "the instances end with their sessions"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let before = resident_bytes();
    for _ in 0..100 {
        open_and_close();
    }
    let until = Instant::now() + Duration::from_secs(30);
    while host.instances() > 0 {
        assert!(
            Instant::now() < until,
            "{} instances left",
            host.instances()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let grown = resident_bytes().saturating_sub(before);
    eprintln!("a hundred documents: {} KiB more", grown >> 10);
    assert!(grown < 16 << 20, "the process grew by {} MiB", grown >> 20);
    assert_eq!(host.made(), 110);
}

/// PL-11: two languages of two plugins, each with its grammar: every document is coloured by its own one, at
/// the same time.
#[test]
fn pl11_two_grammars_of_two_plugins_colour_at_once() {
    let host = host(limits());
    let json = fixture(&host, "json.wasm", JSON, None);
    let css = fixture(
        &host,
        "css.wasm",
        "(property_name) @property\n(comment) @comment\n",
        None,
    );
    let first = json.grammar.open();
    let second = css.grammar.open();
    let json_text = big_json(2000);
    let css_text = "a {\n  color: red;\n}\n/* c */\n".repeat(500);
    let json_answer = first.colour(Vec::new(), json_text.clone());
    let css_answer = second.colour(Vec::new(), css_text.clone());
    let wait = |answer: async_channel::Receiver<_>| {
        futures_lite::future::block_on(answer.recv()).expect("an answer")
    };
    let json_colours: Colours = wait(json_answer).expect("the colours of JSON");
    let css_colours: Colours = wait(css_answer).expect("the colours of CSS");
    let json_painted = Painted::of(&json_colours);
    let css_painted = Painted::of(&css_colours);
    assert_eq!(
        json_painted.at(json_text.find("true").unwrap()),
        ["boolean"]
    );
    assert_eq!(
        css_painted.at(css_text.find("color").unwrap()),
        ["property"]
    );
    assert_eq!(css_painted.at(css_text.find("c */").unwrap()), ["comment"]);
    assert!(
        !css_colours.captures.contains(&"boolean".to_owned()),
        "each with its own query"
    );
}

/// AR-4: a document whose grammar never returns holds no other document: their instances are apart.
#[test]
fn ar4_a_grammar_that_hangs_holds_no_other_document() {
    let host = host(GrammarLimits {
        call: Duration::from_secs(20),
        ..limits()
    });
    let hostile = fixture(&host, "hostile.wasm", JSON, None);
    let json = fixture(&host, "json.wasm", JSON, None);
    let hanging = hostile.grammar.open();
    let other = json.grammar.open();
    colour(&other, Vec::new(), "{}").expect("compiled and started");
    let hung = hanging.colour(Vec::new(), "[\"\u{221E}\"]".to_owned());
    // The other document is coloured many times while the first one hangs.
    for n in 0..20 {
        let text = format!("{{\"n\": {n}}}");
        let colours = colour(&other, Vec::new(), &text).expect("the other document");
        assert!(!colours.runs.is_empty());
    }
    assert!(hung.try_recv().is_err(), "the hostile one still hangs");
    drop(hanging);
}

/// Review A, finding A-18 (PL-16, REL-1): an instance of a grammar is made for each open document, and the memory of
/// all the instances of the grammars of one plugin together has a limit: a document over it is not coloured
/// (`grammar.too-big`), the memory of the instances that are there stays theirs, and a closed document gives its
/// memory back.
#[test]
fn pl16_rel1_the_grammars_of_a_plugin_have_one_limit_of_memory_together() {
    let text = "{\"a\": [1, 2, 3]}\n";
    // What one instance takes, measured in a host without the limit.
    let measuring = host(limits());
    let one = fixture(&measuring, "json.wasm", JSON, None);
    let session = one.grammar.open();
    colour(&session, Vec::new(), text).expect("coloured");
    let each = measuring.memory_of("acme.data");
    assert!(each > 0, "an instance takes memory");
    drop(session);
    // The instance ends on its own thread.
    let given_back = |host: &GrammarHost, at_most: usize| {
        let until = Instant::now() + Duration::from_secs(20);
        while host.memory_of("acme.data") > at_most {
            assert!(
                Instant::now() < until,
                "the memory of the closed documents is not given back"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    given_back(&measuring, 0);

    let host = host(GrammarLimits {
        plugin_memory_bytes: each * 2 + each / 2,
        ..limits()
    });
    let fixture = fixture(&host, "json.wasm", JSON, None);
    let first = fixture.grammar.open();
    let second = fixture.grammar.open();
    colour(&first, Vec::new(), text).expect("the first document");
    colour(&second, Vec::new(), text).expect("the second document");
    // Opened after the two: an instance is made when a document opens, on a thread of its own, so three opened at
    // once share the memory in the order their threads come (review B, a flaky order of this test).
    let third = fixture.grammar.open();
    let refused = colour(&third, Vec::new(), text).expect_err("the third one is over the limit");
    assert_eq!(refused.code, "grammar.too-big", "{refused}");
    assert!(host.memory_of("acme.data") <= each * 2 + each / 2);
    drop((first, second));
    given_back(&host, each);
    let fourth = fixture.grammar.open();
    colour(&fourth, Vec::new(), text).expect("the memory of the closed ones is free again");
}
