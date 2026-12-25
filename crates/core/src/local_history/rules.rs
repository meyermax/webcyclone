//! Which files a history leaves out (U18, docs/decisions/0193): the ones that git ignores, by the files `.gitignore` of the
//! project and `.git/info/exclude`, in a repository or not; the ones that usually hold secrets; the masks of the person.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use ignore::{
    Match,
    gitignore::{Gitignore, GitignoreBuilder},
};

/// What git keeps for itself.
const GIT: &str = ".git";
pub const GITIGNORE: &str = ".gitignore";
const EXCLUDE: &str = ".git/info/exclude";

/// The files that usually hold passwords, keys and tokens, whatever git says of them. A template of one, such as
/// `.env.example`, is no secret.
const SECRETS: &str = "\
.env
.env.*
*.env
!.env.example
!.env.sample
!.env.template
!.env.dist
.envrc
*.pem
*.key
*.p8
*.p12
*.pfx
*.jks
*.keystore
*.kdbx
*.ovpn
id_rsa*
id_dsa*
id_ecdsa*
id_ed25519*
.npmrc
.yarnrc
.yarnrc.yml
.netrc
_netrc
.pypirc
.pgpass
.my.cnf
.htpasswd
.git-credentials
.dockercfg
credentials
credentials.json
credentials.toml
credentials.yml
credentials.yaml
secret.json
secret.toml
secret.txt
secret.yml
secret.yaml
secrets.json
secrets.toml
secrets.txt
secrets.yml
secrets.yaml
.secret
.secrets
service-account*.json
*.tfvars
*.tfstate
*.tfstate.*
";

/// The directories that hold them. Code has directories called `secrets` and `credentials` too, so these are not here.
const DIRECTORIES_OF_SECRETS: [&str; 5] = [".aws", ".docker", ".gnupg", ".kube", ".ssh"];

/// The rules of a project. The files are read once; [`Rules::read_again`] forgets them.
pub struct Rules {
    root: PathBuf,
    secrets: Gitignore,
    of_the_person: Gitignore,
    /// By the directory they are in.
    of_git: HashMap<String, Option<Arc<Gitignore>>>,
}

fn matcher<'a>(lines: impl Iterator<Item = &'a str>, any_case: bool) -> Gitignore {
    let mut builder = GitignoreBuilder::new("");
    let _ = builder.case_insensitive(any_case);
    for line in lines {
        // A line that is no rule is left out, as git does.
        let _ = builder.add_line(None, line);
    }
    builder.build().unwrap_or_else(|_| Gitignore::empty())
}

impl Rules {
    /// `without`: masks of the person, as the lines of a `.gitignore`.
    pub fn new(root: &Path, without: &[String]) -> Self {
        Self {
            root: root.to_owned(),
            secrets: matcher(SECRETS.lines(), true),
            of_the_person: matcher(without.iter().map(String::as_str), true),
            of_git: HashMap::new(),
        }
    }

    /// Forgets the files; the rules as they were are given back.
    pub fn read_again(&mut self) -> Self {
        Self {
            root: self.root.clone(),
            secrets: self.secrets.clone(),
            of_the_person: self.of_the_person.clone(),
            of_git: std::mem::take(&mut self.of_git),
        }
    }

    /// Whether a file or a directory of the project is left out, by itself or with a directory above it.
    pub fn leave_out(&mut self, path: &str, is_directory: bool) -> bool {
        let above = path.match_indices('/').map(|(at, _)| (&path[..at], true));
        let mut all = above.chain([(path, is_directory)]);
        all.any(|(path, is_directory)| self.leaves_out_itself(path, is_directory))
    }

    /// The same for one whose directories are not left out.
    pub fn leaves_out_itself(&mut self, path: &str, is_directory: bool) -> bool {
        let name = path.rsplit('/').next().unwrap_or(path);
        if name == GIT {
            return true;
        }
        let of = |rules: &Gitignore| rules.matched(Path::new(path), is_directory).is_ignore();
        let is_secret = match is_directory {
            true => DIRECTORIES_OF_SECRETS.contains(&name),
            false => of(&self.secrets),
        };
        is_secret || of(&self.of_the_person) || self.is_ignored(path, is_directory)
    }

    /// The deepest directory whose rules say something of it wins.
    fn is_ignored(&mut self, path: &str, is_directory: bool) -> bool {
        let mut directory = path;
        loop {
            directory = directory.rsplit_once('/').map_or("", |(above, _)| above);
            let relative = match directory {
                "" => path,
                directory => &path[directory.len() + 1..],
            };
            if let Some(rules) = self.of(directory) {
                match rules.matched(Path::new(relative), is_directory) {
                    Match::None => {}
                    Match::Ignore(_) => return true,
                    Match::Whitelist(_) => return false,
                }
            }
            if directory.is_empty() {
                return false;
            }
        }
    }

    fn of(&mut self, directory: &str) -> Option<Arc<Gitignore>> {
        if let Some(known) = self.of_git.get(directory) {
            return known.clone();
        }
        let read = |path: PathBuf| fs::read_to_string(path).ok();
        // The rules of the directory come after the ones of the repository, so they win.
        let exclude = directory.is_empty().then(|| self.root.join(EXCLUDE));
        let own = self.root.join(directory).join(GITIGNORE);
        let texts: Vec<String> = [exclude.and_then(read), read(own)]
            .into_iter()
            .flatten()
            .collect();
        let rules = matcher(texts.iter().flat_map(|text| text.lines()), false);
        let rules = (!rules.is_empty()).then(|| Arc::new(rules));
        self.of_git.insert(directory.to_owned(), rules.clone());
        rules
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(files: &[(&str, &str)]) -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        for (path, text) in files {
            let file = root.path().join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        root
    }

    /// The brief of U18: what git ignores is not written, by the rules of every directory.
    #[test]
    fn u18_ui159_ignored_files_are_left_out() {
        let root = project(&[
            (".gitignore", "node_modules/\n*.log\n/dist\n"),
            ("packages/app/.gitignore", "!keep.log\n/local\n"),
            (".git/info/exclude", "mine.txt\n"),
        ]);
        let mut rules = Rules::new(root.path(), &["*.snap".into()]);
        for (path, is_directory, is_out) in [
            ("src/a.ts", false, false),
            ("node_modules", true, true),
            ("node_modules/lib/index.js", false, true),
            ("src/deep/error.log", false, true),
            ("packages/app/keep.log", false, false),
            ("packages/app/local", false, true),
            ("packages/local", false, false),
            ("dist/a.js", false, true),
            ("src/dist/a.js", false, false),
            ("mine.txt", false, true),
            (".git", true, true),
            (".git/HEAD", false, true),
            (".gitignore", false, false),
            ("src/a.snap", false, true),
        ] {
            assert_eq!(rules.leave_out(path, is_directory), is_out, "{path}");
        }
        // The rules are read once, until somebody says that they changed.
        fs::write(root.path().join(GITIGNORE), "*.ts\n").unwrap();
        assert!(!rules.leave_out("src/a.ts", false));
        let mut old = rules.read_again();
        assert!(rules.leave_out("src/a.ts", false) && !old.leave_out("src/a.ts", false));
        assert!(!rules.leave_out("dist/a.js", false));
    }

    /// The brief of U18: the secrets are not written, whether git ignores them or not.
    #[test]
    fn u18_ui159_secrets_are_left_out() {
        let root = project(&[(".gitignore", "!.env\n!*.pem\n")]);
        let mut rules = Rules::new(root.path(), &[]);
        for secret in [
            ".env",
            ".env.local",
            "packages/api/.env.production",
            "prod.env",
            ".ENV",
            "certs/server.pem",
            "certs/Server.KEY",
            ".ssh/config",
            "home/.aws/credentials",
            "id_ed25519",
            "id_rsa.old",
            ".npmrc",
            "config/secrets.yml",
            "credentials.json",
            "service-account-prod.json",
            "infra/main.tfstate.backup",
        ] {
            assert!(rules.leave_out(secret, false), "{secret}");
        }
        for file in [
            ".env.example",
            "packages/api/.env.template",
            "src/env.ts",
            "src/key.ts",
            "src/secrets/index.ts",
            "src/credentials/index.ts",
            "src/secrets.module.ts",
            "src/credentials.service.ts",
            "tokens.css",
        ] {
            assert!(!rules.leave_out(file, false), "{file}");
        }
    }
}
