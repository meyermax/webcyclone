//! Review A of stage 5 (step 10): ways out of a recording (AG-10) the recording of step 7 did not try. A test marked
//! `#[ignore = "review A: …"]` fails now and passes after the fix the report `docs/plans/stage-5/review-a.md`
//! proposes; the others close what was not checked and stay. Each looks for the value in the bytes of the file.

use webcyclone_core::api::{commands::Argument, values::Value};

use crate::{MAIN, World, said, services, write, write_plugin};

const TOKEN: &str = "s3cr3t-token-of-review-a-0123456789";

/// AG-10 (review A): the content of a file outside of the project is a length and a fingerprint in a recording. Read
/// through a link in the project that points out of it — a place the person allowed the plugin to read —, it is
/// recorded whole: the recording looks at the path the plugin named, the permissions at the real one.
#[test]
#[ignore = "review A: a file outside of the project read through a link in the project is recorded whole"]
fn ag10_review_a_a_file_outside_read_through_a_link_in_the_project_is_kept_out() {
    let outside = tempfile::tempdir().unwrap();
    let real = std::fs::canonicalize(outside.path()).unwrap();
    let content = "the first line of a private note\nthe second line, also private\n";
    write(&real.join("note.txt"), content);
    let permissions: &'static str = Box::leak(
        format!(
            "files = {{ read = [\"project\", {{ path = \"{}\" }}] }}",
            real.display()
        )
        .into_boxed_str(),
    );
    let link_to = real.join("note.txt");
    let world = World::new(Box::new(move |global, project| {
        write_plugin(global, permissions, MAIN);
        std::fs::create_dir_all(project.join("src")).unwrap();
        std::os::unix::fs::symlink(&link_to, project.join("src/link.txt")).unwrap();
    }));
    world.ready("acme.rec");
    world.start("acme.rec", Some("linked")).unwrap();
    let path = Argument {
        name: "path".into(),
        value: Value::Text("src/link.txt".into()),
    };
    world.run_with("acme.rec.with-path", vec![path]).unwrap();
    let (_, text, recording) = world.stop_and_read("acme.rec");
    let read_answer = services(&recording)
        .into_iter()
        .find(|(function, ..)| function == "documents.read")
        .map(|(_, _, answer)| answer);
    for kept_out in ["private note", "the second line"] {
        assert!(
            !text.contains(kept_out),
            "{kept_out} is in the recording: documents.read answered {read_answer:?}"
        );
    }
}

/// The code of `acme.rec` for a value in the brackets of the marks.
const BRACKETS: &str = r#"import { notifications, secrets, type Plugin } from "webcyclone:plugin";
export default {
  commandHandler: {
    async run(): Promise<void> {
      const token = (await secrets.get("token")) ?? "";
      notifications.show("acme.rec.said", [{ name: "what", value: "bracketed" }, { name: "value", value: `⟨${token}⟩` }]);
    },
  },
} satisfies Plugin;
"#;

/// AG-10 (review A): a secret is replaced wherever it is — but a text that begins with `⟨` and ends with `⟩` is taken
/// for a mark of the recording and left as it is, the secret inside it too.
#[test]
#[ignore = "review A: a secret inside a text that looks like a mark is not replaced"]
fn ag10_review_a_a_secret_in_a_text_that_looks_like_a_mark_is_kept_out() {
    let world = World::new(Box::new(|global, _| {
        write_plugin(global, "secrets = true", BRACKETS);
    }));
    world.ready("acme.rec");
    world.secrets.put("token", TOKEN);
    world.start("acme.rec", Some("brackets")).unwrap();
    world.run("acme.rec.go").unwrap();
    let (_, text, recording) = world.stop_and_read("acme.rec");
    assert!(
        !text.contains(TOKEN),
        "the secret is in the recording: {:?}",
        said(&recording)
    );
}
