use std::{collections::BTreeSet, path::Path};

use wit_parser::{Resolve, WorldItem};

use super::*;

/// `interface.function` of every function of every interface that the world `plugin` imports.
fn functions_of_the_world() -> BTreeSet<String> {
    let wit = Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugin_api/wit");
    let mut resolve = Resolve::default();
    let (package, _) = resolve.push_dir(&wit).expect("the WIT files parse");
    let world = resolve.packages[package].worlds["plugin"];
    let mut functions = BTreeSet::new();
    for item in resolve.worlds[world].imports.values() {
        let WorldItem::Interface { id, .. } = item else {
            panic!("the world imports only interfaces");
        };
        let interface = &resolve.interfaces[*id];
        let name = interface.name.as_deref().expect("an interface has a name");
        for function in interface.functions.keys() {
            functions.insert(format!("{name}.{function}"));
        }
    }
    functions
}

/// PL-14: the host, the guide and the window Plugins read one table, and it covers the whole world.
#[test]
fn pl14_every_function_of_the_world_has_a_rule() {
    let functions = functions_of_the_world();
    let rules: BTreeSet<String> = RULES.iter().map(|(name, _)| (*name).to_owned()).collect();
    assert_eq!(rules.len(), RULES.len(), "a function has two rules");
    let missing: Vec<_> = functions.difference(&rules).collect();
    assert!(
        missing.is_empty(),
        "functions without a rule in core::permissions::RULES: {missing:?}"
    );
    let unknown: Vec<_> = rules.difference(&functions).collect();
    assert!(
        unknown.is_empty(),
        "rules of functions that the world does not import: {unknown:?}"
    );
}

/// PL-14: the kinds of the specification and the sixth one, each needed somewhere (docs/decisions/0069).
#[test]
fn pl14_the_rules_use_every_kind_of_permission() {
    let needs: BTreeSet<Need> = RULES.iter().map(|(_, need)| *need).collect();
    for need in [
        Need::ReadFiles,
        Need::WriteFiles,
        Need::Network,
        Need::Process,
        Need::ReadClipboard,
        Need::WriteClipboard,
        Need::Secrets,
        Need::CommandOfOthers,
    ] {
        assert!(needs.contains(&need), "no function needs {need}");
    }
    assert_eq!(need_of("clipboard.write-text"), Some(Need::WriteClipboard));
    assert_eq!(need_of("vcs.watch"), Some(Need::BuiltInOnly));
    assert_eq!(
        need_of("command-handler.run"),
        None,
        "a handler is not called by the plugin"
    );
}

/// The commands that need no permission are commands of the core that `commands.wit` names.
#[test]
fn pl14_the_commands_that_only_show_something_are_the_ones_of_the_contract() {
    let commands = include_str!("../../../plugin_api/wit/commands.wit");
    for command in SHOWING_COMMANDS {
        assert!(commands.contains(&format!("`{command}`")), "{command}");
    }
}

/// PL-14: a host of `network` is the host itself; `*.domain` is its subdomains, not the domain; a link without a
/// host, a scheme only or a lookalike is not one of them.
#[test]
fn pl14_a_host_is_allowed_as_written_or_by_its_domain() {
    let granted = crate::api::manifest::Permissions {
        network: vec!["registry.npmjs.org".into(), "*.example.com".into()],
        ..Default::default()
    };
    for (url, allowed) in [
        ("https://registry.npmjs.org/typescript", true),
        ("https://REGISTRY.npmjs.org:443/x", true),
        ("https://user@registry.npmjs.org/x", true),
        ("https://docs.example.com/a", true),
        ("https://a.b.example.com", true),
        ("https://example.com/", false),
        ("https://badexample.com/", false),
        ("https://example.com.evil.org/", false),
        ("https://registry.npmjs.org.evil.org/", false),
        ("https://evil.org/?registry.npmjs.org", false),
        ("https://evil.org#registry.npmjs.org", false),
        ("mailto:someone@example.com", false),
        ("registry.npmjs.org", false),
    ] {
        let found = host_of(url).is_some_and(|host| allows_host(&granted, &host));
        assert_eq!(found, allowed, "{url}");
    }
}

/// PL-14, SEC-1: the host that is checked is the one the link goes to. A browser ends the name of the host at `\` as at `/`,
/// and has no host with a character that is in no name of one: such a link has no host here.
#[test]
fn s7_sec1_a_link_goes_to_the_host_that_is_checked() {
    let granted = crate::api::manifest::Permissions {
        network: vec!["allowed.example".into(), "*.allowed.example".into()],
        ..Default::default()
    };
    for (url, allowed) in [
        (r"https://evil.example\@allowed.example/", false),
        (r"https://evil.example\.allowed.example/", false),
        (r"https://allowed.example\@evil.example/", false),
        ("https://evil.example%5C.allowed.example/", false),
        ("https://evil.example%2F.allowed.example/", false),
        ("https://evil.example\u{ff0f}.allowed.example/", false),
        ("https://evil.example|.allowed.example/", false),
        ("https://allowed.example/a?b=c\\d", true),
        ("https://user:word@allowed.example:443/", true),
        ("https://b\u{fc}cher.allowed.example/", true),
        ("https://a_b-1.allowed.example/", true),
    ] {
        let found = host_of(url).is_some_and(|host| allows_host(&granted, &host));
        assert_eq!(found, allowed, "{url}");
    }
    assert_eq!(host_of("http://[::1]:80/").as_deref(), Some("::1"));
}

/// PL-14, PL-15: a permission is one line in the file of the answers and back; what is dangerous is what the
/// question warns about: every program — it runs what the plugin passes to it —, writing the clipboard and a
/// command of another plugin too (review A, findings A-6 and A-20, docs/decisions/0084).
#[test]
fn pl14_a_permission_is_one_line_and_some_are_dangerous() {
    for (line, dangerous) in [
        ("files.read:project", false),
        ("files.read:~/notes", true),
        ("files.write:project", true),
        ("files.write:/tmp/out", true),
        ("network:*.example.com", false),
        ("processes:eslint", true),
        ("processes:node_modules/.bin/eslint", true),
        ("processes:sh", true),
        ("processes:/bin/zsh", true),
        ("processes:node", true),
        ("clipboard.read", false),
        ("clipboard.write", true),
        ("secrets", true),
        ("commands:git.push", true),
    ] {
        let permission = Permission::parse(line).unwrap_or_else(|| panic!("{line}"));
        assert_eq!(permission.to_string(), line);
        assert_eq!(permission.is_dangerous(), dangerous, "{line}");
    }
    for line in ["", "files.read:", "network:", "everything", "secrets:yes"] {
        assert_eq!(Permission::parse(line), None, "{line:?}");
    }
}

/// PL-11, PL-14, docs/decisions/0077: the program and the download of a language server that a plugin describes
/// are checked by the registry, the one place the client of the server asks: a built-in plugin may, a third-party
/// one as a person allowed it, from the next question on; one that is not registered may not.
#[test]
fn pl11_pl14_a_language_server_runs_what_a_person_allowed() {
    use crate::{point::TrustLevel, registry::Registry, testing::plugin};

    let registry = Registry::new();
    registry
        .register(plugin("lsp", Vec::new()), TrustLevel::BuiltIn)
        .unwrap();
    let mut asking = plugin("acme.toml", Vec::new());
    let mut asked = crate::api::manifest::Permissions::default();
    asked.processes.push("taplo".into());
    asked.network.push("github.com".into());
    asking.manifest.permissions = Some(asked.clone());
    registry.register(asking, TrustLevel::ThirdParty).unwrap();

    assert_eq!(registry.may_run("lsp", "anything"), Ok(()));
    assert_eq!(registry.may_reach("lsp", "https://anywhere.org/x"), Ok(()));
    let refused = registry.may_run("acme.toml", "taplo").unwrap_err();
    assert_eq!(refused.code, "permissions.not-granted");
    assert!(
        refused.fix.contains("a person has not allowed it"),
        "{refused:?}"
    );
    let refused = registry
        .may_reach("acme.toml", "https://github.com/x.tgz")
        .unwrap_err();
    assert_eq!(refused.code, "permissions.not-granted");

    assert!(registry.set_granted("acme.toml", asked));
    assert_eq!(registry.may_run("acme.toml", "taplo"), Ok(()));
    assert_eq!(
        registry.may_reach("acme.toml", "https://github.com/x.tgz"),
        Ok(())
    );
    let other = registry
        .may_run("acme.toml", "/usr/local/bin/taplo")
        .unwrap_err();
    assert!(
        other.fix.contains("processes = [\"/usr/local/bin/taplo\"]"),
        "{other:?}"
    );
    assert_eq!(
        registry
            .may_reach("acme.toml", "https://objects.github.com/x")
            .unwrap_err()
            .code,
        "permissions.not-granted"
    );
    assert_eq!(
        registry.may_run("nobody", "taplo").unwrap_err().code,
        "plugin.unknown"
    );
    assert!(!registry.set_granted("nobody", Default::default()));
}

/// AG-5, SEC-1 (part 2 of finding 1 of review A, docs/decisions/0102): when an agent changed the code of a plugin, what
/// lets it read what the person has — the clipboard both ways, the secrets — is taken back and asked for again; the
/// rest of what the person allowed stays.
#[test]
fn ag5_sec1_a_change_of_the_code_by_an_agent_takes_back_the_clipboard_and_the_secrets() {
    use crate::api::manifest::{ClipboardAccess, FilePermissions, FileScope, Permissions};
    let requested = Permissions {
        files: FilePermissions {
            read: vec![FileScope::Project],
            write: Vec::new(),
        },
        clipboard: vec![ClipboardAccess::Read, ClipboardAccess::Write],
        secrets: true,
        ..Permissions::default()
    };
    let mut grant = Grant::new("acme.one", GrantPlace::Global);
    grant.allow(&requested, "0c");
    grant.forget_for_agent();
    assert_eq!(
        grant.granted,
        [Permission::ReadFiles(Scope::Project)]
            .into_iter()
            .collect()
    );
    match decide(Some(&grant), &requested, "0c") {
        Answer::Ask { new, meanwhile, .. } => {
            assert_eq!(
                new,
                [
                    Permission::ReadClipboard,
                    Permission::WriteClipboard,
                    Permission::Secrets
                ]
                .into_iter()
                .collect()
            );
            assert!(meanwhile.is_some(), "it runs with the rest meanwhile");
        }
        other => panic!("{other:?}"),
    }
}

fn asks_for(lines: &[&str]) -> (crate::api::manifest::Permissions, BTreeSet<Permission>) {
    let all: BTreeSet<Permission> = lines
        .iter()
        .map(|line| Permission::parse(line).unwrap())
        .collect();
    (Permission::permissions(&all), all)
}

/// PL-15 (docs/decisions/0214): a person answers about each thing apart: what they leave out is not allowed, also when it
/// was before, and is not asked again until the request changes.
#[test]
fn s7_pl15_each_permission_has_its_answer() {
    let (requested, all) = asks_for(&["files.read:project", "processes:sh", "secrets"]);
    let (_, some) = asks_for(&["files.read:project", "secrets"]);
    let mut grant = Grant::new("acme.one", GrantPlace::Global);
    assert!(
        matches!(
            decide(Some(&grant), &requested, "a"),
            Answer::Ask {
                meanwhile: None,
                ..
            }
        ),
        "a line of the file without an answer is none"
    );
    grant.answer(&requested, &some, "a");
    let runs_with = |grant: &Grant, requested| match decide(Some(grant), requested, "a") {
        Answer::Load(granted) => Permission::all(&granted),
        asked => panic!("{asked:?}"),
    };
    assert_eq!(runs_with(&grant, &requested), some);
    let (_, less) = asks_for(&["secrets"]);
    grant.answer(&requested, &less, "a");
    assert_eq!(runs_with(&grant, &requested), less);
    // What is not asked for any more stays allowed, and what is asked for more is asked.
    let (narrow, _) = asks_for(&["processes:sh"]);
    grant.answer(&narrow, &BTreeSet::new(), "a");
    let (wide, _) = asks_for(&[
        "files.read:project",
        "processes:sh",
        "secrets",
        "network:a.b",
    ]);
    match decide(Some(&grant), &wide, "a") {
        Answer::Ask {
            new,
            before,
            meanwhile,
        } => {
            assert_eq!(new.len(), 3);
            assert!(before.is_empty(), "the code is the same");
            assert_eq!(Permission::all(&meanwhile.unwrap()), less);
        }
        loaded => panic!("{loaded:?}"),
    }
    grant.answer(&requested, &all, "a");
    assert_eq!(grant.refused, None);
}

/// PL-15, SEC-1 (docs/decisions/0214): an answer is for the content it was given for. One that repeats for another content
/// is for both; one that differs is for the last alone. An answer of an older WebCyclone is for none.
#[test]
fn s7_pl15_sec1_an_answer_is_for_the_content_it_was_given_for() {
    let (requested, all) = asks_for(&["files.read:project", "secrets"]);
    let (_, less) = asks_for(&["secrets"]);
    let asks_again = |grant: &Grant, code: &str| match decide(Some(grant), &requested, code) {
        Answer::Load(_) => false,
        Answer::Ask {
            before, meanwhile, ..
        } => {
            assert!(!before.is_empty());
            assert_eq!(meanwhile, Some(Default::default()), "nothing until then");
            true
        }
    };
    let mut grant = Grant::new("acme.one", GrantPlace::Global);
    grant.allow(&requested, "a");
    assert!(!asks_again(&grant, "a") && asks_again(&grant, "b"));
    grant.allow(&requested, "b");
    assert!(!asks_again(&grant, "a") && !asks_again(&grant, "b"));
    grant.answer(&requested, &less, "b");
    assert!(asks_again(&grant, "a") && !asks_again(&grant, "b"));
    // To refuse other code takes what the code before it had; the code that has something keeps it.
    grant.refuse(&requested, "b");
    assert_eq!(grant.granted, less);
    grant.refuse(&requested, "c");
    assert!(grant.granted.is_empty());
    assert_eq!(
        decide(Some(&grant), &requested, "d"),
        Answer::Load(Default::default()),
        "a refusal is about the request: edits do not ask again"
    );
    // Only so many contents are remembered, the last ones.
    grant.allow(&requested, "a");
    for number in 0..20 {
        grant.allow(&requested, &number.to_string());
    }
    assert!(asks_again(&grant, "a") && asks_again(&grant, "3"));
    assert!(!asks_again(&grant, "4") && !asks_again(&grant, "19"));

    grant.follows_edits = true;
    assert!(!asks_again(&grant, "never seen"));
    grant.revoke(&requested, "e");
    assert!(!grant.follows_edits && grant.granted.is_empty());

    let mut old = Grant::new("acme.old", GrantPlace::Global);
    old.granted = all;
    assert!(asks_again(&old, "a"));
}

/// PL-15, SEC-1: a refusal gives nothing, whatever was allowed before. Writing a place gives reading it, and what the
/// question did not show is not given by the answer to it.
#[test]
fn s7_sec1_an_answer_gives_only_what_its_question_showed() {
    let (writes, _) = asks_for(&["files.read:project", "files.write:project"]);
    let (reads, read) = asks_for(&["files.read:project"]);
    let nothing = Answer::Load(Default::default());

    let mut grant = Grant::new("acme.one", GrantPlace::Global);
    grant.allow(&writes, "a");
    grant.refuse(&reads, "b");
    assert_eq!(decide(Some(&grant), &reads, "b"), nothing);

    // The same code or code that an answer follows: what is refused is not given by the rest that was allowed.
    let mut grant = Grant::new("acme.one", GrantPlace::Global);
    grant.allow(&writes, "a");
    grant.follows_edits = true;
    grant.answer(&reads, &BTreeSet::new(), "b");
    assert_eq!(decide(Some(&grant), &reads, "b"), nothing);

    // An answer for the later code of a plugin is about what the person saw then.
    let (wide, _) = asks_for(&["files.read:project", "secrets"]);
    let mut grant = Grant::new("acme.one", GrantPlace::Global);
    grant.allow(&wide, "a");
    grant.answer(&reads, &read, "b");
    grant.follows_edits = true;
    match decide(Some(&grant), &wide, "c") {
        Answer::Ask { new, meanwhile, .. } => {
            assert_eq!(new, [Permission::Secrets].into());
            assert_eq!(meanwhile, Some(reads));
        }
        loaded => panic!("{loaded:?}"),
    }
}

/// PL-15 (docs/decisions/0214): the file keeps which code an answer is for; a file of an older WebCyclone is read.
#[test]
fn s7_pl15_the_file_keeps_what_an_answer_is_for() {
    let folder = tempfile::tempdir().unwrap();
    let file = GrantsFile::new(folder.path().join(GRANTS_FILE));
    let (requested, _) = asks_for(&["secrets"]);
    let allowing = requested.clone();
    let changed = file.change(
        "acme.one",
        &GrantPlace::Global,
        std::sync::Arc::new(move |grant: &mut Grant| {
            grant.allow(&allowing, "0a");
            grant.follows_edits = true;
        }),
    );
    futures_lite::future::block_on(changed).unwrap().unwrap();
    let kept = file.find("acme.one", &GrantPlace::Global).unwrap().unwrap();
    assert_eq!(
        (kept.code, kept.follows_edits),
        (vec!["0a".to_owned()], true)
    );
    std::fs::write(
        file.path(),
        "format = 1\n[[plugin]]\nid = \"acme.one\"\nplace = \"global\"\ngranted = [\"secrets\"]\n",
    )
    .unwrap();
    let old = file.find("acme.one", &GrantPlace::Global).unwrap().unwrap();
    assert!(old.code.is_empty() && !old.follows_edits);
}
