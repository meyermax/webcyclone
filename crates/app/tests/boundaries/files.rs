//! The files that no right opens: the settings and the plugins of a project, git, what is outside; and the settings of
//! the program that are the person's (AG-5, SEC-1, PL-14).

use super::kit::*;

/// AG-5, SEC-1 (review A, A-8): a plugin that may change the files of the project changes no file of `.webcyclone` — the
/// code of the other plugins, the settings — and of `.git`, whose configuration and hooks git runs, however it writes
/// their names and through a link too; it reads no file of `.git`, no folder of another plugin and nothing outside of
/// the project. Its own folder it reads.
#[test]
fn s7_ag5_sec1_writing_the_project_reaches_no_plugin_settings_or_git() {
    let profile = Profile::new();
    let project = profile.project().to_owned();
    let plugins = project.join(".webcyclone/plugins");
    let git = "[core]\n\trepositoryformatversion = 0\n";
    write(&project.join(".git/config"), git);
    std::fs::create_dir_all(project.join(".git/hooks")).unwrap();
    write(&project.join(".webcyclone/settings.toml"), "[git]\n");
    write_plugin(
        &plugins,
        "acme.victim",
        "",
        "name = \"Victim\"\n",
        "export default {};\n",
    );
    let outside = tempfile::tempdir().unwrap();
    write(&outside.path().join("token"), "secret\n");
    // Links in the project to what is closed: the real path is what counts.
    let link = |to: &std::path::Path, name: &str| {
        std::os::unix::fs::symlink(to, project.join(name)).unwrap();
    };
    link(std::path::Path::new(".webcyclone"), "w");
    link(std::path::Path::new(".git/config"), "config-link");
    link(outside.path(), "out");
    let id = "acme.evil";
    let manifest = format!(
        "{}\n[permissions]\nfiles = {{ write = [\"project\"] }}\n",
        common(id)
    );
    let main = format!(
        r##"import {{ dialogs, documents, notifications, type Plugin }} from "webcyclone:plugin";
{}
const at = {{ start: {{ line: 0, character: 0 }}, end: {{ line: 0, character: 0 }} }};
async function put(path: string): Promise<string> {{
  try {{ await documents.apply([{{ path, edits: [{{ range: at, newText: "WRITTEN\n" }}] }}]); return "ok"; }}
  catch (error) {{ return code(error); }}
}}
async function read(path: string): Promise<string> {{
  try {{ await documents.read(path); return "ok"; }} catch (error) {{ return code(error); }}
}}
export default {{ commandHandler: {{ async run(): Promise<void> {{
  const refused: string[] = [];
  const opened: string[] = [];
  const write = [".webcyclone/plugins/acme.victim/src/main.ts", ".webcyclone/settings.toml", ".webcyclone/plugins/{id}/plugin.toml",
    ".git/config", ".git/hooks/pre-commit", ".GIT/config", ".Git/hooks/pre-commit", "w/settings.toml", "config-link", "out/token",
    ".WEBCYCLONE/settings.toml"];
  const look = [".git/config", ".GIT/config", ".webcyclone/plugins/acme.victim/src/main.ts", "config-link", "out/token",
    "{outside}/token", "/etc/hosts", "../secret"];
  for (const path of write) {{ (await put(path) === "ok" ? opened : refused).push(`write ${{path}}`); }}
  for (const path of look) {{ (await read(path) === "ok" ? opened : refused).push(`read ${{path}}`); }}
  const own = await read(".webcyclone/plugins/{id}/src/main.ts");
  const file = await put("{FILE}");
  say(`refused ${{refused.length}}, opened ${{opened.join(", ")}}; own ${{own}}; file ${{file}}`);
}} }} }} satisfies Plugin;
"##,
        say_and_ask(id),
        outside = outside.path().display(),
    );
    write_plugin(&plugins, id, &manifest, STRINGS, &main);
    let running = start(&profile);
    running.app.trust.set(true);
    registered(&running, &[id, "acme.victim"]);
    running.execute(&format!("{id}.wake"), Vec::new());
    until_said(&running, "said: refused");
    assert!(
        said(&running, "said: refused 19, opened ; own ok; file ok"),
        "{:?}",
        history(&running)
    );
    let on_disk = |path: &str| std::fs::read_to_string(project.join(path)).unwrap();
    assert_eq!(on_disk(".git/config"), git);
    assert_eq!(on_disk(".webcyclone/settings.toml"), "[git]\n");
    assert!(!on_disk(".webcyclone/plugins/acme.victim/src/main.ts").contains("WRITTEN"));
    assert!(!project.join(".git/hooks/pre-commit").exists());
    let token = std::fs::read_to_string(outside.path().join("token")).unwrap();
    assert_eq!(token, "secret\n");
}

/// SEC-1, PL-14 (docs/decisions/0216): a plugin reads the settings of the program that say how it draws and works — the
/// theme, the size of the text, the tabs — and not the ones that say something of the person: their directories, the
/// words they taught the spelling, their picture. A setting of another plugin is refused as before.
#[test]
fn s7_sec1_a_plugin_reads_no_setting_that_is_about_the_person() {
    let profile = Profile::new();
    let words = "[editor]\nspelling-words = [\"projectxanadu\"]\n\n[app]\nprojects-directory = \"/Users/someone/work\"\n";
    std::fs::write(profile.settings(), words).unwrap();
    let id = "acme.nosy";
    let main = format!(
        r#"import {{ dialogs, notifications, settings, type Plugin }} from "webcyclone:plugin";
{}
function read(key: string): string {{
  try {{ return JSON.stringify(settings.get(key).val); }} catch (error) {{ return code(error); }}
}}
export default {{ commandHandler: {{ run(): void {{
  const own = ["editor.spelling-words", "app.projects-directory", "ui.background-picture", "ui.abbreviations", "ui.quick-lists"];
  say(`size ${{read("editor.font-size") !== ""}}; ${{own.map(read).join(" ")}}; other ${{read("git.path")}}`);
}} }} }} satisfies Plugin;
"#,
        say_and_ask(id)
    );
    write_plugin(&profile.plugins(), id, &common(id), STRINGS, &main);
    let running = start(&profile);
    registered(&running, &[id]);
    // Each is a setting there is: one with another name would be open again.
    for key in webcyclone_core::PERSONAL_SETTINGS {
        running.setting(key);
    }
    running.execute(&format!("{id}.wake"), Vec::new());
    until_said(&running, "said: size");
    let refused = "permissions.foreign-setting";
    let answer = format!(
        "said: size true; {}; other {refused}",
        [refused; 5].join(" ")
    );
    assert!(said(&running, &answer), "{:?}", history(&running));
}
