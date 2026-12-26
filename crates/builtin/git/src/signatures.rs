//! The signatures of the commits (G56, GT-174, docs/decisions/0199): which commits the log marks as verified, not verified
//! or bad, as `git log --format=%G?` says — git asks gpg, or ssh, with the keys of the person —, and Configure GPG Key…,
//! which writes the choice into the configuration of the repository, where every other git reads it.
//!
//! Reading a commit with `gix` says only that it has a signature. What it is worth is asked of git for the commits in
//! sight alone, some at a time: each one is a start of gpg.

use std::collections::HashMap;

use gix::{ObjectId, bstr::ByteSlice as _};
use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    errors::ApiError,
    manifest::Contribution,
    notifications::Notification,
    pick_lists::{PickAnchor, PickItem, PickList},
    search::CommandTarget,
    texts::{Label, Message},
    values::{Value, ValueKind},
};

use crate::{
    Git,
    operations::{Operation, Told},
    run::{Access, GitRun, Target},
};

/// Shows the keys of the person.
pub const CONFIGURE: &str = "git.configure-gpg-key";
/// The answer: the id of a key, or nothing for commits without a signature.
pub const CHOOSE: &str = "git.gpg-key-chosen";
pub const KEYS: &str = "git.gpg-keys";
const KEY: &str = "key";

const NO_REPOSITORY: &str = "git.gpg-no-repository";
const NO_KEYS: &str = "git.gpg-no-keys";
const NO_PROGRAM: &str = "git.gpg-missing";
const SIGNS: &str = "git.gpg-signs";
const SIGNS_NOT: &str = "git.gpg-signs-not";

/// How many commits one run of git checks.
pub(crate) const AT_ONCE: usize = 50;

/// What a signature is worth.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// It is good, by a key that the person trusts.
    Verified,
    /// It is good and the key is not trusted or is out of date, or it cannot be checked, as without the key.
    Unverified,
    /// The commit is not what was signed, or the key was taken back.
    Bad,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signature {
    pub standing: Standing,
    /// Who signed it and the id of the key, as far as git knows them.
    pub signer: String,
    pub key: String,
}

/// The signatures of commits that have one.
pub type Signatures = HashMap<ObjectId, Signature>;

impl Standing {
    /// From the letter of `%G?`; `None`: there is no signature.
    fn of(letter: &str) -> Option<Self> {
        match letter {
            "G" => Some(Self::Verified),
            "B" | "R" => Some(Self::Bad),
            "U" | "X" | "Y" | "E" => Some(Self::Unverified),
            _ => None,
        }
    }

    /// The key of its word.
    pub fn text(self) -> &'static str {
        match self {
            Self::Verified => "signatures.verified",
            Self::Unverified => "signatures.unverified",
            Self::Bad => "signatures.bad",
        }
    }
}

impl Signature {
    /// What the panel of the commit says of it.
    pub fn message(&self) -> Message {
        let signer = [self.signer.as_str(), self.key.as_str()];
        let signer: Vec<&str> = signer.into_iter().filter(|it| !it.is_empty()).collect();
        let key = match (self.standing, signer.is_empty()) {
            (Standing::Verified, _) => "signatures.verified-by",
            (Standing::Unverified, false) => "signatures.unverified-by",
            (Standing::Unverified, true) => "signatures.unverified-by-nobody",
            (Standing::Bad, _) => "signatures.bad-by",
        };
        Message::new(key).with("signer", signer.join(", "))
    }
}

/// Whether the commit has a signature.
pub(crate) fn is_signed(commit: &gix::objs::CommitRef<'_>) -> bool {
    // `gpgsig`, or `gpgsig-sha256`: a signature of GPG, of SSH or of X.509.
    let mut headers = commit.extra_headers.iter();
    headers.any(|(name, _)| name.starts_with(b"gpgsig"))
}

const FORMAT: &str = "--format=%H%x00%G?%x00%GS%x00%GK";

/// The lines of [`FORMAT`].
fn parse(output: &str) -> Signatures {
    let lines = output.lines().filter_map(|line| {
        let mut parts = line.split('\0');
        let id = ObjectId::from_hex(parts.next()?.as_bytes()).ok()?;
        let standing = Standing::of(parts.next()?)?;
        let mut words = || parts.next().unwrap_or_default().trim().to_owned();
        let (signer, key) = (words(), words());
        Some((
            id,
            Signature {
                standing,
                signer,
                key,
            },
        ))
    });
    lines.collect()
}

/// A secret key of the person.
#[derive(Clone, Debug, PartialEq, Eq)]
struct SecretKey {
    id: String,
    /// `Name <address>`.
    owner: String,
}

/// The keys that can sign, of `gpg --list-secret-keys --with-colons`: a line `sec` with the id and what the key can do
/// — `S` among the capital letters: the whole key signs —, then a line `uid` with its owner.
fn keys_of(output: &str) -> Vec<SecretKey> {
    let mut keys = Vec::new();
    let mut last: Option<SecretKey> = None;
    for line in output.lines() {
        let fields: Vec<&str> = line.split(':').collect();
        let field = |at: usize| fields.get(at).copied().unwrap_or_default();
        match field(0) {
            "sec" => {
                keys.extend(last.take());
                // Out of date, taken back or switched off.
                let is_dead = matches!(field(1), "e" | "r" | "d" | "i");
                let signs = field(11).contains('S');
                last = (signs && !is_dead).then(|| SecretKey {
                    id: field(4).to_owned(),
                    owner: String::new(),
                });
            }
            "uid" => {
                if let Some(key) = last.as_mut().filter(|key| key.owner.is_empty()) {
                    key.owner = field(9).replace("\\x3a", ":");
                }
            }
            _ => {}
        }
    }
    keys.extend(last);
    keys
}

/// What the configuration says of the signatures now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Configured {
    signs: bool,
    key: Option<String>,
    /// `gpg.format`, when it is not the one of gpg.
    format: Option<String>,
    program: Option<String>,
}

fn configured(repository: &gix::Repository) -> Configured {
    let config = repository.config_snapshot();
    let text = |key: &str| {
        let value = config.string(key)?;
        Some(value.to_str_lossy().trim().to_owned()).filter(|value| !value.is_empty())
    };
    Configured {
        signs: config.boolean("commit.gpgSign").unwrap_or_default(),
        key: text("user.signingKey"),
        format: text("gpg.format").filter(|format| format != "openpgp"),
        program: text("gpg.program").or_else(|| text("gpg.openpgp.program")),
    }
}

/// Where gpg is looked for: the program of the configuration, on macOS the one of Homebrew, then `PATH`.
fn programs(configured: &Configured) -> Vec<String> {
    if let Some(program) = &configured.program {
        return vec![program.clone()];
    }
    let known = match cfg!(target_os = "macos") {
        true => &["/opt/homebrew/bin/gpg", "/usr/local/bin/gpg", "gpg"][..],
        false => &["gpg"][..],
    };
    known.iter().map(|program| (*program).to_owned()).collect()
}

const IN_USE: &str = "signatures.in-use";
const OTHERS: &str = "signatures.others";

/// The lines of the list: no signature and the keys; what the repository does now is the first one.
fn items(keys: &[SecretKey], now: &Configured) -> Vec<PickItem> {
    let item = |key: &str, label: Label, detail: Option<String>, is_current: bool| PickItem {
        label,
        detail,
        icon: None,
        group_key: Some(if is_current { IN_USE } else { OTHERS }.into()),
        pinned: false,
        command: CommandTarget {
            command: CHOOSE.into(),
            arguments: vec![Argument::new(KEY, key)],
        },
    };
    let none = Label::Message(Message::new("signatures.none"));
    let mut items = vec![item("", none, None, !now.signs)];
    items.extend(keys.iter().map(|key| {
        // The person writes a key by its short id, its long one or its whole print.
        let is_current = now.signs
            && now.format.is_none()
            && now.key.as_deref().is_some_and(|current| {
                let current = current.trim_end_matches('!');
                current.ends_with(&key.id) || key.id.ends_with(current)
            });
        let owner = Label::Data(key.owner.clone());
        item(&key.id, owner, Some(key.id.clone()), is_current)
    }));
    items.sort_by_key(|item| item.group_key.as_deref() != Some(IN_USE));
    items
}

pub(crate) fn contributions() -> Vec<Contribution> {
    let notification = |id: &str, text_key: &str, severity| -> Contribution {
        Notification {
            id: id.into(),
            severity,
            text_key: text_key.into(),
            actions: Vec::new(),
        }
        .into()
    };
    vec![
        Command {
            id: CONFIGURE.into(),
            title_key: "commands.configure-gpg-key".into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into(),
        Command {
            id: CHOOSE.into(),
            title_key: "commands.gpg-key-chosen".into(),
            condition: None,
            parameters: vec![Parameter {
                name: KEY.into(),
                kind: ValueKind::Text,
                required: true,
            }],
        }
        .into(),
        PickList {
            id: KEYS.into(),
            title_key: "signatures.title".into(),
            placeholder_key: Some("signatures.filter".into()),
        }
        .into(),
        notification(NO_REPOSITORY, "signatures.no-repository", Severity::Warning),
        notification(NO_KEYS, "signatures.no-keys", Severity::Warning),
        notification(NO_PROGRAM, "signatures.no-program", Severity::Warning),
        notification(SIGNS, "signatures.signs", Severity::Information),
        notification(SIGNS_NOT, "signatures.signs-not", Severity::Information),
    ]
}

impl Git {
    /// What the signatures of these commits are worth; nothing for the ones that git says nothing of.
    pub(crate) async fn signatures(&self, commits: &[ObjectId]) -> Signatures {
        // Git starts the `gpg.program` of the configuration, which may be a program of the repository (SEC-2).
        if !self.host.project.is_trusted() {
            return Signatures::new();
        }
        let mut all = Signatures::new();
        for (opened, commits) in self.by_repository(commits).await {
            all.extend(self.signatures_in(&opened.target(), &commits).await);
        }
        all
    }

    async fn signatures_in(&self, target: &Target, commits: &[ObjectId]) -> Signatures {
        let ids: Vec<String> = commits.iter().map(ObjectId::to_string).collect();
        let run = GitRun {
            input: (ids.join("\n") + "\n").into_bytes(),
            ..GitRun::new(
                Access::Read,
                ["log", "--no-walk=unsorted", FORMAT, "--stdin"],
            )
        };
        match self.queue.run(target, run).await {
            Ok(output) => parse(&String::from_utf8_lossy(&output.stdout)),
            // The console of the window Git has the words of git.
            Err(_) => Signatures::new(),
        }
    }

    pub(crate) async fn signature_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        match command {
            CONFIGURE => {
                if self.known_repository().await.is_none() {
                    self.tell(Told::new(NO_REPOSITORY));
                    return Some(Ok(()));
                }
                let lists = &self.host.pick_lists;
                Some(lists.show(KEYS.into(), None, PickAnchor::Center))
            }
            CHOOSE => {
                let key = arguments
                    .iter()
                    .find_map(|argument| match &argument.value {
                        Value::Text(key) if argument.name == KEY => Some(key.clone()),
                        _ => None,
                    })?;
                let key = Some(key).filter(|key| !key.is_empty());
                Some(self.enqueue(Operation::Sign(key)))
            }
            _ => None,
        }
    }

    /// The items of the list of the keys.
    pub(crate) async fn signature_items(
        &self,
        list: &str,
    ) -> Option<Result<Vec<PickItem>, ApiError>> {
        if list != KEYS {
            return None;
        }
        let now = self.read_now(|repository| Ok(configured(repository))).await;
        let mut now = now.unwrap_or_default();
        // A program that the repository names runs in a trusted project only (SEC-2).
        now.program = now.program.filter(|_| self.host.project.is_trusted());
        let mut found = None;
        for program in programs(&now) {
            let arguments = ["--batch", "--list-secret-keys", "--with-colons"];
            if let Some(output) = self.queue.output_of(&program, &arguments).await {
                found = Some(keys_of(&String::from_utf8_lossy(&output)));
                break;
            }
        }
        match &found {
            None => self.tell(Told::new(NO_PROGRAM)),
            Some(keys) if keys.is_empty() => self.tell(Told::new(NO_KEYS)),
            Some(_) => {}
        }
        Some(Ok(items(&found.unwrap_or_default(), &now)))
    }

    /// The commits are signed with the key from now on, or are not signed: in the configuration of the repository.
    pub(crate) async fn sign_with(&self, operation: &Operation, key: Option<&str>) -> Option<Told> {
        let now = self.read_now(|repository| Ok(configured(repository))).await;
        let now = now.unwrap_or_default();
        let mut lines = Vec::new();
        if let Some(key) = key {
            lines.push(["user.signingKey", key]);
            if now.format.is_some() {
                lines.push(["gpg.format", "openpgp"]);
            }
        }
        lines.push([
            "commit.gpgSign",
            if key.is_some() { "true" } else { "false" },
        ]);
        for [name, value] in lines {
            let run = GitRun::new(Access::Write, ["config", "--local", name, value]);
            if let Err(failure) = self.queue.run(&self.target()?, run).await {
                return Some(self.failed(&failure, operation));
            }
        }
        Some(match key {
            Some(key) => Told::new(SIGNS).with("key", key),
            None => Told::new(SIGNS_NOT),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GT-174: a commit without a signature is not in the answer; a key that is not trusted does not verify.
    #[test]
    fn g56_gt174_the_words_of_git_about_signatures() {
        let id = |digit: char| digit.to_string().repeat(40);
        let line = |digit: char, rest: &str| format!("{}\0{rest}\n", id(digit));
        let output = [
            line('1', "G\0Ann <ann@example.com>\0AAAA1111"),
            line('2', "N\0\0"),
            line('3', "E\0\0BBBB2222"),
            line('4', "B\0Ann\0AAAA1111"),
            line('5', "U\0Bob\0CCCC3333"),
        ];
        let found = parse(&output.concat());
        let of = |digit: char| {
            let id = ObjectId::from_hex(id(digit).as_bytes()).unwrap();
            found.get(&id).cloned()
        };
        let signature = |standing, signer: &str, key: &str| {
            Some(Signature {
                standing,
                signer: signer.into(),
                key: key.into(),
            })
        };
        let ann = "Ann <ann@example.com>";
        assert_eq!(of('1'), signature(Standing::Verified, ann, "AAAA1111"));
        assert_eq!(of('2'), None);
        assert_eq!(of('3'), signature(Standing::Unverified, "", "BBBB2222"));
        assert_eq!(of('4'), signature(Standing::Bad, "Ann", "AAAA1111"));
        assert_eq!(of('5'), signature(Standing::Unverified, "Bob", "CCCC3333"));
        assert_eq!(Standing::of("X"), Some(Standing::Unverified));
        assert_eq!(Standing::of("R"), Some(Standing::Bad));
    }

    /// GT-174: the keys that can sign, by their first owner; not the ones that are out of date or only decrypt.
    #[test]
    fn g56_gt174_the_secret_keys_of_the_person() {
        let output = "\
sec:u:255:22:AAAAAAAA11111111:1700000000:::u:::scESC:::+::ed25519:::0:
fpr:::::::::000000000000000000000000AAAAAAAA11111111:
uid:u::::1700000000::HASH::Ann\\x3a A <ann@example.com>::::::::::0:
uid:u::::1700000000::HASH::Ann <other@example.com>::::::::::0:
ssb:u:255:18:DDDDDDDD:1700000000::::::e:::+::cv25519::
sec:e:255:22:BBBBBBBB22222222:1600000000:1650000000::u:::sc:::+::ed25519:::0:
uid:e::::1600000000::HASH::Old <old@example.com>::::::::::0:
sec:u:255:22:CCCCCCCC33333333:1700000000:::u:::cEC:::+::ed25519:::0:
uid:u::::1700000000::HASH::Reads <reads@example.com>::::::::::0:
";
        let ann = SecretKey {
            id: "AAAAAAAA11111111".into(),
            owner: "Ann: A <ann@example.com>".into(),
        };
        assert_eq!(keys_of(output), [ann]);
        // Out of date, taken back or switched off, whatever the key could do.
        for letter in ["e", "r", "d", "i"] {
            let dead = output.replace("sec:u:", &format!("sec:{letter}:"));
            assert_eq!(keys_of(&dead), [], "{letter}");
        }
        assert_eq!(keys_of(""), []);
    }

    /// GT-174: the list marks what the repository does now, whatever length of the key the person wrote.
    #[test]
    fn g56_gt174_the_list_marks_the_key_in_use() {
        let keys = [SecretKey {
            id: "AAAAAAAA11111111".into(),
            owner: "Ann".into(),
        }];
        let current = |signs: bool, key: Option<&str>, format: Option<&str>| {
            let now = Configured {
                signs,
                key: key.map(Into::into),
                format: format.map(Into::into),
                program: None,
            };
            let first = items(&keys, &now).remove(0);
            let is_in_use = first.group_key.as_deref() == Some(IN_USE);
            is_in_use.then(|| first.detail.unwrap_or_default())
        };
        let (nothing, ann) = (Some(String::new()), Some("AAAAAAAA11111111".to_owned()));
        assert_eq!(current(false, Some("11111111"), None), nothing);
        assert_eq!(current(true, Some("11111111"), None), ann);
        assert_eq!(current(true, Some("0000AAAAAAAA11111111!"), None), ann);
        assert_eq!(current(true, Some("22222222"), None), None);
        assert_eq!(current(true, Some("11111111"), Some("ssh")), None);
    }
}
