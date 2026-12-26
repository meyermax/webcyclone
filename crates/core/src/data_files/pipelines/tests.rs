use super::*;
use crate::data_files::yaml;

fn tree(text: &str) -> Tree {
    yaml::parse(text).documents.remove(0).tree
}

/// The names that are offered at `¦`, but the ones of the table.
fn own(kind: Kind, marked: &str) -> Vec<String> {
    let names = all(kind, marked).into_iter();
    let own = names.filter(|name| name.words.is_none());
    own.map(|name| name.name).collect()
}

fn all(kind: Kind, marked: &str) -> Vec<Name> {
    let at = marked.find('¦').unwrap();
    let text = marked.replacen('¦', "", 1);
    let found = offers(kind, &text, &tree(&text), at);
    found.map(|(_, names)| names).unwrap_or_default()
}

const CI: &str = "\
variables:
  IMAGE: node
  LEVEL: a
one:
  variables:
    LEVEL: b
    OWN: c
  script:
    - echo $
two:
  script: [echo]
";

/// GT-194: behind `$` are the variables of the job, then the ones of the file, then the ones that GitLab gives.
#[test]
fn g53_gt194_the_variables_of_gitlab() {
    let of_one = CI.replace("echo $", "echo $¦");
    assert_eq!(own(Kind::GitLab, &of_one), ["LEVEL", "OWN", "IMAGE"]);
    let in_braces = CI.replace("echo $", "echo \"${LE¦}\"");
    assert_eq!(own(Kind::GitLab, &in_braces).len(), 3);
    let of_two = CI.replace("[echo]", "[\"$¦\"]");
    assert_eq!(own(Kind::GitLab, &of_two), ["IMAGE", "LEVEL"]);
    let names = all(Kind::GitLab, &of_two);
    let sha = names.iter().find(|name| name.name == "CI_COMMIT_SHA");
    assert_eq!(sha.unwrap().words, Some("The id of the commit"));
    for other in ["echo $$¦", "echo A¦", "# echo $¦"] {
        let marked = CI.replace("- echo $", &format!("- a\n    {other}"));
        assert_eq!(all(Kind::GitLab, &marked), [], "{other}");
    }

    let text = CI.replace("echo $", "echo $LEVEL $IMAGE $CI_JOB_ID $NOTHING");
    let at = |what: &str| text.find(what).unwrap() + 2;
    let name = |what: &str| {
        let found = name_at(Kind::GitLab, &text, &tree(&text), at(what))?;
        Some((found.1.range.start, found.1.words.is_some()))
    };
    let of_the_job = text.find("LEVEL: b").unwrap();
    assert_eq!(name("$LEVEL"), Some((of_the_job, false)));
    assert_eq!(name("$IMAGE"), Some((text.find("IMAGE").unwrap(), false)));
    assert_eq!(name("$CI_JOB_ID"), Some((0, true)));
    assert_eq!(name("$NOTHING"), None);
}

const WORKFLOW: &str = "\
on:
  workflow_dispatch:
    inputs:
      target: {type: string}
env:
  LEVEL: a
jobs:
  build:
    runs-on: ubuntu-latest
    outputs:
      version: ${{ steps.meta.outputs.version }}
    strategy:
      matrix:
        node: [20, 22]
        include:
          - extra: 1
    steps:
      - uses: actions/checkout@v4
      - id: meta
        run: |
          echo \"version=1\" >> \"$GITHUB_OUTPUT\"
      - run: echo IN_BUILD
        env:
          OWN: ${{ secrets.TOKEN }}
  lint:
    runs-on: ubuntu-latest
    steps: []
  ship:
    needs: [build]
    if: github.ref == 'refs/heads/main'
    runs-on: ubuntu-latest
    steps:
      - run: IN_SHIP
";

/// GT-200: an expression has the contexts and the functions; behind a context are its own names, as the job and the step
/// see them.
#[test]
fn g53_gt200_the_names_of_an_expression() {
    let here = |typed: &str| {
        let marked = WORKFLOW.replace("IN_BUILD", &format!("${{{{ {typed} }}}}"));
        own(Kind::Workflow, &marked)
    };
    let there = |typed: &str| {
        let marked = WORKFLOW.replace("IN_SHIP", &format!("${{{{ {typed} }}}}"));
        own(Kind::Workflow, &marked)
    };
    assert_eq!(here("steps.¦"), ["meta"]);
    assert_eq!(here("steps.meta.outputs.¦"), ["version"]);
    assert_eq!(here("matrix.n¦"), ["node", "extra"]);
    assert_eq!(here("env.¦"), ["OWN", "LEVEL"]);
    assert_eq!(there("env.¦"), ["LEVEL"]);
    assert_eq!(here("inputs.¦"), ["target"]);
    assert_eq!(here("secrets.¦"), ["TOKEN"]);
    assert_eq!(here("secrets.NE¦"), ["TOKEN"], "not the one that is typed");
    assert_eq!(there("needs.¦"), ["build"], "and not lint");
    assert_eq!(there("needs.build.outputs.¦"), ["version"]);
    assert_eq!(there("steps.¦"), [""; 0]);
    assert_eq!(here("a 'steps.¦'"), [""; 0], "in a text");

    let known = |typed: &str| -> Vec<String> {
        let marked = WORKFLOW.replace("IN_BUILD", typed);
        let names = all(Kind::Workflow, &marked).into_iter();
        names.map(|name| name.name).collect()
    };
    assert!(
        known("${{ ¦").contains(&"github".to_owned()),
        "not closed yet"
    );
    let functions = all(Kind::Workflow, &WORKFLOW.replace("IN_BUILD", "${{ ¦"));
    assert!(
        functions
            .iter()
            .any(|name| name.name == "contains" && name.is_a_function)
    );
    assert!(known("${{ github.re¦").contains(&"ref_name".to_owned()));
    assert_eq!(
        known("${{ steps.meta.¦"),
        ["conclusion", "outcome", "outputs"]
    );
    for other in ["¦", "${{ a }} ¦", "github.¦"] {
        assert_eq!(known(other), [""; 0], "{other}");
    }
    let condition = WORKFLOW.replace("if: github", "if: git¦hub");
    assert!(
        all(Kind::Workflow, &condition).len() > 10,
        "no braces there"
    );
}

/// GT-200: a name leads to what it is: a step, a job, a key; a name of GitHub has its words.
#[test]
fn g53_gt200_a_name_leads_to_its_place() {
    let text = WORKFLOW.replace(
        "IN_SHIP",
        "a ${{ needs.build.outputs.version }} ${{ github.sha }} ${{ env.LEVEL }}",
    );
    let tree = tree(&text);
    let place = |chain: &str, name: &str| {
        let at = text.rfind(chain).unwrap() + chain.find(name).unwrap();
        let (_, found) = name_at(Kind::Workflow, &text, &tree, at)?;
        Some((text[found.range.clone()].to_owned(), found.range.start))
    };
    let of = |what: &str| Some(text.find(what).unwrap());
    let start = |found: Option<(String, usize)>| found.map(|(_, start)| start);
    assert_eq!(start(place("needs.build.outputs", "build")), of("build:"));
    assert_eq!(
        start(place("outputs.version }} ${{ g", "version")),
        of("version:")
    );
    assert_eq!(start(place("env.LEVEL", "LEVEL")), of("LEVEL"));
    let at = text.find("github.sha").unwrap() + 8;
    let (range, sha) = name_at(Kind::Workflow, &text, &tree, at).unwrap();
    assert_eq!(
        (&text[range], sha.words),
        ("sha", Some("The commit that started the run"))
    );
    let step = text.find("steps.meta").unwrap() + 7;
    let (_, step) = name_at(Kind::Workflow, &text, &tree, step).unwrap();
    assert_eq!(step.range.start, text.find("id: meta").unwrap() + 4);
}

/// An action has its inputs and its steps, and nothing of the workflow that runs it.
#[test]
fn g53_gt200_the_names_of_an_action() {
    let action = "inputs:\n  level: {default: a}\nruns:\n  using: composite\n  steps:\n    - id: one\n      run: b\n    - run: ${{ ¦ }}\n";
    assert_eq!(
        own(Kind::Action, &action.replace('¦', "inputs.¦")),
        ["level"]
    );
    assert_eq!(own(Kind::Action, &action.replace('¦', "steps.¦")), ["one"]);
    let contexts = all(Kind::Action, action);
    assert!(contexts.iter().all(|name| name.name != "secrets"));
}

fn faults(kind: Kind, text: &str) -> Vec<(String, Fault)> {
    let found = flaws(kind, text, &tree(text)).into_iter();
    found
        .map(|flaw| (text[flaw.range].to_owned(), flaw.fault))
        .collect()
}

/// GT-194: a name that leads nowhere is wrong, and so are jobs that wait for each other. With `include` a name may be in
/// another file.
#[test]
fn g53_gt194_what_is_wrong_in_gitlab() {
    let text = "stages: [build, test]\n.base:\n  script: [a]\none:\n  stage: test\n  extends: .base\n  needs: [none, two]\n\
                two:\n  stage: deploy\n  script: [b]\n  dependencies: [gone]\nthree:\n  stage: build\n  script: [c]\n  \
                needs: [one, {job: old, optional: true}, {project: a/b, job: x}, $ANY]\nempty:\n  stage: .post\n";
    let said = |name: &str, fault: fn(String) -> Fault| (name.to_owned(), fault(name.to_owned()));
    assert_eq!(
        faults(Kind::GitLab, text),
        [
            said("none", Fault::NoJob),
            said("deploy", Fault::NoStage),
            said("gone", Fault::NoJob),
            said("one", Fault::LaterStage),
            said("empty", Fault::NoScript),
        ]
    );
    let with_others = format!("include: /b.yml\n{text}");
    assert_eq!(faults(Kind::GitLab, &with_others), []);
    // Without a list of stages there are the usual ones.
    let usual = "one:\n  stage: deploy\n  script: [a]\ntwo:\n  stage: ship\n  trigger: a/b\n";
    assert_eq!(faults(Kind::GitLab, usual), [said("ship", Fault::NoStage)]);
    // A job may wait for one of its own stage.
    let beside =
        "one:\n  stage: test\n  script: [a]\ntwo:\n  stage: test\n  script: [b]\n  needs: [one]\n";
    assert_eq!(faults(Kind::GitLab, beside), []);
}

#[test]
fn g53_jobs_that_wait_for_each_other() {
    let text = "a: {script: [x], needs: [b]}\nb: {script: [x], needs: [d, c]}\nc: {script: [x], needs: [a]}\nd: {script: [x]}\n\
                e: {script: [x], needs: [e]}\n";
    assert_eq!(
        faults(Kind::GitLab, text),
        [
            ("b".to_owned(), Fault::Circle("a → b → c → a".into())),
            ("e".to_owned(), Fault::Circle("e → e".into())),
        ],
        "each circle once"
    );
    let workflow = "jobs:\n  a: {runs-on: x, needs: b}\n  b: {runs-on: x, needs: a}\n";
    let said = faults(Kind::Workflow, workflow);
    assert_eq!(said, [("b".to_owned(), Fault::Circle("a → b → a".into()))]);
}

/// GT-200: the names of the expressions are looked at too; what an expression makes is not known.
#[test]
fn g53_gt200_what_is_wrong_in_a_workflow() {
    assert_eq!(faults(Kind::Workflow, WORKFLOW), []);
    let text = WORKFLOW
        .replace("IN_BUILD", "${{ steps.gone.outputs.a }} ${{ matrix.os }} ${{ matrix.node }} ${{ inputs.no }}")
        .replace("IN_SHIP", "${{ needs.lint.result }} ${{ needs.no.result }} ${{ format('{0} steps.x', needs.build.result) }}")
        .replace("needs: [build]", "needs: [build, nobody]")
        .replace("if: github.ref", "if: steps.late.outcome == 'a' && github.ref")
        .replace("  lint:\n    runs-on: ubuntu-latest\n", "  lint:\n");
    let said = |name: &str, fault: fn(String) -> Fault| (name.to_owned(), fault(name.to_owned()));
    assert_eq!(
        faults(Kind::Workflow, &text),
        [
            said("gone", Fault::NoStep),
            said("os", Fault::NoValueOfTheMatrix),
            said("no", Fault::NoInput),
            said("lint", Fault::NoRunner),
            said("nobody", Fault::NoJob),
            said("late", Fault::NoStep),
            said("lint", Fault::NotNeeded),
            said("no", Fault::NoJob),
        ]
    );
    let twice = WORKFLOW.replace("- run: echo IN_BUILD", "- id: meta\n        run: a");
    assert_eq!(
        faults(Kind::Workflow, &twice),
        [said("meta", Fault::SameStep)]
    );
    let made = "jobs:\n  a:\n    runs-on: x\n    strategy:\n      matrix: ${{ fromJSON('{}') }}\n    steps:\n      - run: ${{ matrix.any }}\n";
    assert_eq!(faults(Kind::Workflow, made), []);
}

/// The files that a pipeline and Compose name; what is on another server or in another project leads nowhere.
#[test]
fn g53_gt194_the_files_of_a_pipeline() {
    let files = |path: &str, marked: &str| {
        let at = marked.find('¦').unwrap();
        let text = marked.replacen('¦', "", 1);
        files_at(path, &tree(&text), at)
    };
    let gitlab = |marked: &str| files(".gitlab-ci.yml", marked);
    assert_eq!(gitlab("include: /ci/¦a.yml\n"), ["ci/a.yml"]);
    assert_eq!(gitlab("include:\n  - local: 'ci/¦a.yml'\n"), ["ci/a.yml"]);
    assert_eq!(
        gitlab("a:\n  trigger:\n    include: b/¦a.yml\n"),
        ["b/a.yml"]
    );
    for other in [
        "include: https://a.b/¦c.yml\n",
        "include:\n  - project: a/¦b\n    file: /c.yml\n",
        "include: ci/¦*.yml\n",
        "a:\n  script: ci/¦a.yml\n",
    ] {
        assert_eq!(gitlab(other), [""; 0], "{other}");
    }
    let uses = |what: &str| {
        let text = format!("jobs:\n  a:\n    steps:\n      - uses: {what}\n");
        files(".github/workflows/a.yml", &text)
    };
    let names = [
        "ci/setup/action.yml",
        "ci/setup/action.yaml",
        "ci/setup/Dockerfile",
    ];
    assert_eq!(uses("./ci/¦setup"), names);
    assert_eq!(
        uses("./.github/¦workflows/b.yml"),
        [".github/workflows/b.yml"]
    );
    assert_eq!(uses("actions/¦checkout@v4"), [""; 0]);
    let compose = |marked: &str| files("deploy/compose.yaml", marked);
    let service = |rest: &str| compose(&format!("services:\n  a:\n    {rest}\n"));
    assert_eq!(service("env_file: ../¦.env"), [".env"]);
    assert_eq!(service("env_file: [./¦b.env]"), ["deploy/b.env"]);
    assert_eq!(service("image: ./¦b"), [""; 0]);
    assert_eq!(
        service("env_file: ../../¦.env"),
        [""; 0],
        "outside of the project"
    );

    let of = |text: &str| included(&tree(text));
    assert_eq!(of("a: 1\n"), (Vec::new(), false));
    assert_eq!(of("include: a.yml\n"), (vec!["a.yml".to_owned()], false));
    let mixed = "include:\n  - local: /a.yml\n  - template: Auto.yml\n  - b.yml\n";
    assert_eq!(of(mixed), (vec!["a.yml".to_owned(), "b.yml".into()], true));
}

#[test]
fn g53_the_table_has_no_line_that_is_not_read() {
    let lines = include_str!("known.txt").lines().count();
    assert_eq!(KNOWN.len(), lines);
    let mut seen = std::collections::HashSet::new();
    for (context, name, words) in KNOWN.iter() {
        assert!(seen.insert((context, name)), "{context} {name} twice");
        assert!(
            words
                .chars()
                .next()
                .is_some_and(|sign| !sign.is_whitespace())
        );
    }
}
