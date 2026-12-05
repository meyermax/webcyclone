//! What the application is started with: a project and the files of the user, always the same ones.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process,
    sync::atomic::{AtomicU32, Ordering},
};

use crate::{large_project, plugins, source};

const DIRECTORIES: usize = 40;
const FILES_IN_DIRECTORY: usize = 25;
/// With the directories they fill the tree from top to bottom.
const FILES_IN_ROOT: usize = 20;

/// The user chose a theme and changed a key, so both files are read and have an effect.
const SETTINGS: &str = "[ui]\ntheme = \"themes.dark\"\n";
const KEYMAP: &str = "[[bindings]]\nkeys = \"f6\"\ncommand = \"ui.find-action\"\n";

/// Directories in the temporary directory. They are removed when this is dropped.
pub struct Fixture {
    root: PathBuf,
    /// Written for a person ([`Fixture::kept`]): it stays.
    is_kept: bool,
}

/// The directories of the user of the measures of stage 4 and the project of the grammar (docs/decisions/0083).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginPlaces {
    /// The three examples of the SDK, what they ask for granted.
    pub examples: PathBuf,
    /// [`plugins::SMALL`] small plugins.
    pub small: PathBuf,
    /// The plugin that loops at each edit.
    pub looping: PathBuf,
    /// The plugin with the grammar of JSON Lines.
    pub grammar: PathBuf,
    /// A project with [`source::LINES`] only.
    pub grammar_project: PathBuf,
}

impl Fixture {
    pub fn new() -> io::Result<Self> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("webcyclone-benchmark-{}-{count}", process::id());
        Self::at(env::temp_dir().join(name), false)
    }

    /// The same in a directory that stays: for the runs of a person without the screen (`--fixture`).
    pub fn kept(root: PathBuf) -> io::Result<Self> {
        Self::at(root, true)
    }

    fn at(root: PathBuf, is_kept: bool) -> io::Result<Self> {
        let this = Self { root, is_kept };
        fs::create_dir_all(this.config())?;
        fs::write(this.config().join("settings.toml"), SETTINGS)?;
        fs::write(this.config().join("keymap.toml"), KEYMAP)?;
        for directory in 0..DIRECTORIES {
            let directory = this.project().join(format!("package-{directory:02}"));
            fs::create_dir_all(&directory)?;
            for file in 0..FILES_IN_DIRECTORY {
                let text = format!("export const value = {file};\n");
                fs::write(directory.join(format!("module-{file:02}.ts")), text)?;
            }
        }
        for file in 0..FILES_IN_ROOT {
            fs::write(this.project().join(format!("file-{file:02}.json")), "{}\n")?;
        }
        for file in source::FILES {
            fs::write(this.project().join(file.path), file.text())?;
        }
        Ok(this)
    }

    pub fn project(&self) -> PathBuf {
        self.root.join("project")
    }

    pub fn config(&self) -> PathBuf {
        self.root.join("config")
    }

    /// The files of the user for `project`, which they trust: the mark is the one the application writes
    /// when the user says so (docs/decisions/0025), so nothing asks on the screen. With `downloads`, the
    /// language server is downloaded already. Each call makes a directory of its own.
    pub fn trusting_config(&self, project: &Path, downloads: Option<&Path>) -> io::Result<PathBuf> {
        let name = match downloads {
            Some(_) => "config-with-server",
            None => "config-without-server",
        };
        self.trusting_config_named(name, project, downloads)
    }

    /// The same in a directory of the name (stage 3: the repository, the project of stage 1).
    pub fn trusting_config_named(
        &self,
        name: &str,
        project: &Path,
        downloads: Option<&Path>,
    ) -> io::Result<PathBuf> {
        let config = self.root.join(name);
        fs::create_dir_all(&config)?;
        fs::write(config.join("settings.toml"), SETTINGS)?;
        fs::write(config.join("keymap.toml"), KEYMAP)?;
        let project = fs::canonicalize(project)?;
        let project = project.to_str().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "the path of the project is not UTF-8",
            )
        })?;
        let trusted = format!("projects = [{}]\n", toml_string(project));
        fs::write(config.join("trusted-projects.toml"), trusted)?;
        if let Some(downloads) = downloads {
            // A relative link would be relative to this directory.
            std::os::unix::fs::symlink(fs::canonicalize(downloads)?, config.join("downloads"))?;
        }
        Ok(config)
    }

    /// The file that `cat` writes into the terminal again and again (`measurement::STREAM_FILE`, beside the
    /// project): 100 MB of lines with colours, as the probe of the terminal had (docs/plans/stage-3/report-step-9.md).
    pub fn stream_file(&self) -> io::Result<PathBuf> {
        let line = "0123456789 \x1b[31mred\x1b[0m the quick brown fox jumps over the lazy dog, again and again\n";
        let file = self.root.join("stream.txt");
        fs::write(&file, line.repeat(100 * 1024 * 1024 / line.len()))?;
        Ok(file)
    }

    /// The directories of the user with the third-party plugins of stage 4, each with the files of the user of
    /// [`Fixture::config`], and the project of the grammar; the plugins are copied from `repository`.
    pub fn plugin_places(&self, repository: &Path) -> io::Result<PluginPlaces> {
        let config = |name: &str| -> io::Result<PathBuf> {
            let config = self.root.join(name);
            fs::create_dir_all(&config)?;
            fs::write(config.join("settings.toml"), SETTINGS)?;
            fs::write(config.join("keymap.toml"), KEYMAP)?;
            Ok(config)
        };
        let places = PluginPlaces {
            examples: config("config-examples")?,
            small: config("config-small-plugins")?,
            looping: config("config-looping-plugin")?,
            grammar: config("config-grammar")?,
            grammar_project: self.root.join("project-of-a-grammar"),
        };
        plugins::write_examples(&places.examples, repository)?;
        plugins::write_small(&places.small)?;
        plugins::write_looping(&places.looping, repository)?;
        plugins::write_grammar(&places.grammar, repository)?;
        fs::create_dir_all(&places.grammar_project)?;
        let lines = places.grammar_project.join(source::LINES.path);
        fs::write(lines, source::LINES.text())?;
        Ok(places)
    }

    /// The project of 100 thousand files (`large_project`), or of its first `files` for a quick run.
    pub fn large_project(&self, files: usize) -> io::Result<PathBuf> {
        let root = self.root.join("large-project");
        large_project::write_first(&root, files, large_project::Contents::Empty)?;
        Ok(root)
    }
}

/// A basic string of TOML.
fn toml_string(text: &str) -> String {
    let mut quoted = String::from('"');
    for character in text.chars() {
        match character {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            character if character.is_control() => {
                quoted.push_str(&format!("\\u{:04X}", u32::from(character)));
            }
            character => quoted.push(character),
        }
    }
    quoted.push('"');
    quoted
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if !self.is_kept {
            let _ = fs::remove_dir_all(&self.root);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qa1_the_project_is_the_same_every_time_and_goes_away() {
        let (one, two) = (Fixture::new().unwrap(), Fixture::new().unwrap());
        assert_ne!(one.root, two.root);
        let names = |fixture: &Fixture| {
            let entries = fs::read_dir(fixture.project()).unwrap();
            let mut names: Vec<_> = entries.map(|entry| entry.unwrap().file_name()).collect();
            names.sort();
            names
        };
        assert_eq!(names(&one).len(), DIRECTORIES + FILES_IN_ROOT);
        assert_eq!(names(&one), names(&two));
        let package = one.project().join("package-39");
        assert_eq!(fs::read_dir(package).unwrap().count(), FILES_IN_DIRECTORY);

        for file in source::FILES {
            let text = fs::read_to_string(one.project().join(file.path)).unwrap();
            assert_eq!(text, file.text());
        }

        let root = one.root.clone();
        drop(one);
        assert!(!root.exists());
        assert!(two.config().join("settings.toml").exists());
    }

    /// The application reads the mark of trust by the real path of the project (docs/decisions/0025).
    #[test]
    fn qa1_the_project_of_the_benchmark_is_trusted_and_has_the_server_when_asked() {
        let fixture = Fixture::new().unwrap();
        let project = fixture.root.join("проект \"1\"");
        fs::create_dir_all(&project).unwrap();
        // Given as a path with a step back, as a relative one would be: the link is to the real place.
        fs::create_dir_all(fixture.root.join("downloads")).unwrap();
        let downloads = fs::canonicalize(fixture.root.join("downloads")).unwrap();
        let roundabout = project.join("..").join("downloads");
        let with = fixture
            .trusting_config(&project, Some(&roundabout))
            .unwrap();
        assert!(with.join("downloads").is_dir());
        let without = fixture.trusting_config(&project, None).unwrap();
        assert_ne!(with, without);
        let real = fs::canonicalize(&project).unwrap();
        let text = fs::read_to_string(with.join("trusted-projects.toml")).unwrap();
        let expected = real.display().to_string().replace('"', "\\\"");
        assert_eq!(text, format!("projects = [\"{expected}\"]\n"));
        assert_eq!(fs::read_link(with.join("downloads")).unwrap(), downloads);
        assert!(!without.join("downloads").exists());
        assert!(without.join("settings.toml").is_file());
        assert_eq!(toml_string("a\\b\u{1}"), "\"a\\\\b\\u0001\"");
    }

    /// Stage 4 (docs/decisions/0083): every set of plugins has files of the user of its own, so that one set is
    /// measured at a time; a fixture that is kept stays.
    #[test]
    fn qa1_the_plugins_of_stage_4_have_directories_of_their_own() {
        let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("kept");
        let places = {
            let fixture = Fixture::kept(root.clone()).unwrap();
            fixture.plugin_places(&repository).unwrap()
        };
        assert!(
            root.join("project/package-00/medium.ts").is_file(),
            "it stays"
        );
        let configs = [
            &places.examples,
            &places.small,
            &places.looping,
            &places.grammar,
        ];
        for config in configs {
            assert!(
                config.join("settings.toml").is_file(),
                "{}",
                config.display()
            );
            let plugins = fs::read_dir(config.join(plugins::FOLDER)).unwrap().count();
            assert!(plugins >= 1, "{}", config.display());
        }
        let count = |config: &Path| fs::read_dir(config.join(plugins::FOLDER)).unwrap().count();
        assert_eq!(count(&places.examples), plugins::EXAMPLES.len());
        assert_eq!(count(&places.small), plugins::SMALL);
        assert_eq!(count(&places.looping), 1);
        assert_eq!(count(&places.grammar), 1);
        assert!(
            !root.join("config").join(plugins::FOLDER).exists(),
            "stage 1 has none"
        );
        let lines = fs::read_to_string(places.grammar_project.join(source::LINES.path)).unwrap();
        assert_eq!(lines, source::LINES.text());
    }
}
