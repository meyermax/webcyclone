//! The refusals that `git` 2.50.1 wrote in the probe, `docs/plans/stage-3/evidence/step-1-git-writes.md`:
//! the number of each case is the one there; `<root>` stands for the directory of the probe.

use super::*;

fn failure(arguments: &str, code: i32, stdout: &str, stderr: &str) -> Failure {
    let arguments: Vec<String> = arguments.split(' ').map(str::to_owned).collect();
    Failure::of_run(&arguments, Some(code), stdout.as_bytes(), stderr.as_bytes())
}

fn reason_of(arguments: &str, code: i32, stdout: &str, stderr: &str) -> Reason {
    failure(arguments, code, stdout, stderr).reason
}

/// GIT-2: the refusals of a commit (cases 2–7, 18).
#[test]
fn git2_the_refusals_of_a_commit_are_told_apart() {
    assert_eq!(
        reason_of(
            "-c color.ui=false commit -q -F /dev/null --only -- new.txt",
            1,
            "",
            "error: pathspec 'new.txt' did not match any file(s) known to git\n"
        ),
        Reason::UnknownPath
    );
    assert_eq!(
        reason_of(
            "commit -q -F - --only -- a.txt",
            1,
            "",
            "Aborting commit due to empty commit message.\n"
        ),
        Reason::EmptyMessage
    );
    // Who makes the commit: git with `user.useConfigOnly`, or without an account to make it up from.
    let unknown = "Author identity unknown\n\n*** Please tell me who you are.\n\nRun\n\n  \
        git config --global user.email \"you@example.com\"\n\n\
        fatal: no email was given and auto-detection is disabled\n";
    assert_eq!(
        reason_of("commit -F -", 128, "", unknown),
        Reason::NoIdentity
    );
    assert_eq!(
        reason_of(
            "commit -F -",
            128,
            "",
            "fatal: empty ident name (for <t@e.org>) not allowed\n"
        ),
        Reason::NoIdentity
    );
    let hook = failure("commit -F -", 1, "", "lint: 2 errors in a.txt\n");
    assert_eq!(hook.reason, Reason::HookRejected);
    assert_eq!(
        hook.text, "lint: 2 errors in a.txt",
        "the words of the hook"
    );
    assert_eq!(
        reason_of(
            "commit -F -",
            1,
            "",
            "commit-msg: the message must start with a ticket like ABC-1\n"
        ),
        Reason::HookRejected
    );
    let locked = "fatal: Unable to create '<root>/commit/.git/index.lock': File exists.\n\
        Another git process seems to be running in this repository, e.g.\n\
        an editor opened by 'git commit'. Please make sure all processes\n\
        are terminated then try again. If it still fails, a git process\n\
        may have crashed in this repository earlier:\n\
        remove the file manually to continue.\n";
    assert_eq!(
        reason_of("commit -q -F -", 128, "", locked),
        Reason::Locked {
            lock: "<root>/commit/.git/index.lock".into()
        }
    );
    let nothing = failure(
        "commit -q -F -",
        1,
        "On branch main\nnothing to commit, working tree clean\n",
        "",
    );
    assert_eq!(nothing.reason, Reason::NothingToCommit);
    assert_eq!(
        nothing.text,
        "On branch main\nnothing to commit, working tree clean"
    );
    let unmerged = "error: Committing is not possible because you have unmerged files.\n\
        hint: Fix them up in the work tree, and then use 'git add/rm <file>'\n\
        hint: as appropriate to mark resolution and make a commit.\n\
        fatal: Exiting because of an unresolved conflict.\n";
    assert_eq!(
        reason_of("commit --no-edit", 128, "U\ta.txt\n", unmerged),
        Reason::Unmerged
    );
}

/// GIT-4: the refusals of the branches (cases 11, 13, 14, 21, 26).
#[test]
fn git4_the_refusals_of_the_branches_are_told_apart() {
    let not_merged = "error: the branch 'feature' is not fully merged\n\
        hint: If you are sure you want to delete it, run 'git branch -D feature'\n\
        hint: Disable this message with \"git config set advice.forceDeleteBranch false\"\n";
    assert_eq!(
        reason_of("branch -d feature", 1, "", not_merged),
        Reason::NotFullyMerged {
            branch: "feature".into()
        }
    );
    assert_eq!(
        reason_of(
            "branch -d main",
            1,
            "",
            "error: cannot delete branch 'main' used by worktree at '<root>/branches'\n"
        ),
        Reason::BranchInWorktree {
            branch: "main".into(),
            worktree: "<root>/branches".into()
        }
    );
    let switch = "error: Your local changes to the following files would be overwritten by checkout:\n\
        \ta.txt\n\
        \tsrc/Отчёт.md\n\
        Please commit your changes or stash them before you switch branches.\n\
        Aborting\n";
    assert_eq!(
        reason_of("switch other", 1, "", switch),
        Reason::LocalChanges {
            files: vec!["a.txt".into(), "src/Отчёт.md".into()]
        }
    );
    let merge = "error: Your local changes to the following files would be overwritten by merge:\n\
        \ta.txt\n\
        Please commit your changes or stash them before you merge.\n\
        Aborting\n\
        Merge with strategy ort failed.\n";
    assert_eq!(
        reason_of("merge --no-edit other", 2, "", merge),
        Reason::LocalChanges {
            files: vec!["a.txt".into()]
        }
    );
    let untracked = "error: The following untracked working tree files would be overwritten by checkout:\n\
        \tnew.txt\n\
        Please move or remove them before you switch branches.\n\
        Aborting\n";
    assert_eq!(
        reason_of("switch other", 1, "", untracked),
        Reason::UntrackedFiles {
            files: vec!["new.txt".into()]
        }
    );
    assert_eq!(
        reason_of(
            "rebase other",
            1,
            "",
            "error: cannot rebase: You have unstaged changes.\nerror: Please commit or stash them.\n"
        ),
        Reason::UnstagedChanges
    );
    // G9: something is staged, and `git reset --keep` that would take a change of a file.
    let staged = "error: your local changes would be overwritten by cherry-pick.\n\
        hint: commit your changes or stash them to proceed.\n\
        fatal: cherry-pick failed\n";
    assert_eq!(
        reason_of("cherry-pick topic", 128, "", staged),
        Reason::UnstagedChanges
    );
    let keep = "error: Entry 'src/a.txt' not uptodate. Cannot merge.\n\
        fatal: Could not reset index file to revision 'main~1'.\n";
    assert_eq!(
        reason_of("reset --keep main~1", 128, "", keep),
        Reason::LocalChanges {
            files: vec!["src/a.txt".into()]
        }
    );
    assert_eq!(
        reason_of(
            "switch -c feature",
            128,
            "",
            "fatal: a branch named 'feature' already exists\n"
        ),
        Reason::AlreadyExists
    );
}

/// GIT-7: conflicts of a merge, a rebase, `stash apply` and `stash pop` (cases 16, 22, 30, 33).
#[test]
fn git7_a_conflict_names_its_files() {
    let merge = failure(
        "merge --no-edit other",
        1,
        "Auto-merging a.txt\nCONFLICT (content): Merge conflict in a.txt\n\
         Automatic merge failed; fix conflicts and then commit the result.\n",
        "",
    );
    assert_eq!(
        merge.reason,
        Reason::Conflict {
            files: vec!["a.txt".into()]
        }
    );
    assert_eq!(merge.text, "CONFLICT (content): Merge conflict in a.txt");
    let rebase = failure(
        "rebase other",
        1,
        "Auto-merging a.txt\nCONFLICT (content): Merge conflict in a.txt\n",
        "Rebasing (1/1)\rerror: could not apply b545710... ours\n\
         hint: Resolve all conflicts manually, mark them as resolved with\n\
         Could not apply b545710... # ours\n",
    );
    assert_eq!(
        rebase.reason,
        Reason::Conflict {
            files: vec!["a.txt".into()]
        }
    );
    assert!(
        rebase
            .text
            .starts_with("CONFLICT (content): Merge conflict in a.txt\n"),
        "{}",
        rebase.text
    );
    let stash = "Auto-merging a.txt\nCONFLICT (content): Merge conflict in a.txt\nOn branch main\n\
        Unmerged paths:\n\tboth modified:   a.txt\n\n\
        no changes added to commit (use \"git add\" and/or \"git commit -a\")\n\
        The stash entry is kept in case you need it again.\n";
    assert_eq!(
        reason_of("stash pop", 1, stash, ""),
        Reason::Conflict {
            files: vec!["a.txt".into()]
        },
        "a conflict, not nothing to commit"
    );
    assert_eq!(
        reason_of(
            "merge other",
            1,
            "CONFLICT (modify/delete): gone.txt deleted in other and modified in HEAD.\n",
            ""
        ),
        Reason::Conflict {
            files: vec!["gone.txt".into()]
        }
    );
}

/// GIT-5: the refusals of push, pull and fetch on a local bare repository and on the network (cases 36, 38–40,
/// 43–45, 59, 63, 64).
#[test]
fn git5_the_refusals_of_the_network_are_told_apart() {
    let push = |line: &str| {
        reason_of(
            "push --porcelain --progress origin main",
            1,
            &format!("To <root>/origin.git\n{line}\nDone\n"),
            "error: failed to push some refs to '<root>/origin.git'\n",
        )
    };
    assert_eq!(
        push("!\trefs/heads/main:refs/heads/main\t[rejected] (fetch first)"),
        Reason::FetchFirst
    );
    assert_eq!(
        push("!\trefs/heads/main:refs/heads/main\t[rejected] (stale info)"),
        Reason::FetchFirst
    );
    assert_eq!(
        push("!\trefs/heads/main:refs/heads/main\t[rejected] (non-fast-forward)"),
        Reason::NonFastForward
    );
    assert_eq!(
        push("!\trefs/heads/main:refs/heads/main\t[remote rejected] (pre-receive hook declined)"),
        Reason::RemoteRejected
    );
    let pre_push = reason_of(
        "push --porcelain origin main",
        1,
        "",
        "pre-push: tests fail\nerror: failed to push some refs to '<root>/origin.git'\n",
    );
    assert_eq!(pre_push, Reason::HookRejected);
    let divergent = "hint: You have divergent branches and need to specify how to reconcile them.\n\
        fatal: Need to specify how to reconcile divergent branches.\n";
    assert_eq!(
        reason_of("pull --no-edit", 128, "", divergent),
        Reason::Diverged
    );
    assert_eq!(
        reason_of(
            "pull --ff-only",
            128,
            "",
            "fatal: Not possible to fast-forward, aborting.\n"
        ),
        Reason::Diverged
    );
    let missing = "fatal: '/nonexistent/repo.git' does not appear to be a git repository\n\
        fatal: Could not read from remote repository.\n\n\
        Please make sure you have the correct access rights\nand the repository exists.\n";
    assert_eq!(
        reason_of(
            "push --porcelain /nonexistent/repo.git main",
            128,
            "",
            missing
        ),
        Reason::RepositoryNotFound
    );
    assert_eq!(
        reason_of("fetch /nonexistent/repo.git", 128, "", missing),
        Reason::RepositoryNotFound
    );
    let password = "error: unable to read askpass response from '/usr/bin/false'\n\
        fatal: could not read Username for 'http://127.0.0.1:54651': terminal prompts disabled\n";
    assert_eq!(
        reason_of(
            "ls-remote http://127.0.0.1:54651/repo.git",
            128,
            "",
            password
        ),
        Reason::NoAccess
    );
    assert_eq!(
        reason_of(
            "fetch origin",
            128,
            "",
            "git@example.org: Permission denied (publickey).\nfatal: Could not read from remote repository.\n"
        ),
        Reason::NoAccess
    );
    let refused = "ssh: connect to host 127.0.0.1 port 1: Connection refused\r\n\
        fatal: Could not read from remote repository.\n";
    assert_eq!(
        reason_of("ls-remote ssh://git@127.0.0.1:1/repo.git", 128, "", refused),
        Reason::Unreachable
    );
    let unknown = "ssh: Could not resolve hostname nonexistent.invalid: nodename nor servname provided, or not \
        known\r\nfatal: Could not read from remote repository.\n";
    assert_eq!(
        reason_of("fetch origin", 128, "", unknown),
        Reason::Unreachable
    );
}

/// GIT-5, AG-6: the text keeps the words of `git` and leaves out its progress.
#[test]
fn git5_the_text_has_no_progress() {
    let stderr = "remote: Enumerating objects: 4, done.        \n\
        remote: Counting objects:  50% (2/4)        \rremote: Counting objects: 100% (4/4), done.        \n\
        error: failed to push some refs to '<root>/origin.git'\n";
    let failure = failure("push --porcelain origin main", 1, "", stderr);
    assert_eq!(
        failure.text,
        "error: failed to push some refs to '<root>/origin.git'"
    );
    assert_eq!(failure.code, Some(1));
    assert_eq!(
        reason_of("status", 128, "", "fatal: something new\n"),
        Reason::Other
    );
    assert_eq!(
        reason_of("log", 128, "", "fatal: bad revision 'no-such-revision'\n"),
        Reason::UnknownPath
    );
}

/// QA-4: every reason has a text of its own, and the data the text names.
#[test]
fn qa4_every_reason_has_a_text_with_its_data() {
    let reasons = [
        Reason::NoGit,
        Reason::TooOld {
            version: "2.39.5".into(),
        },
        Reason::Untrusted,
        Reason::Locked {
            lock: "a.lock".into(),
        },
        Reason::NothingToCommit,
        Reason::EmptyMessage,
        Reason::HookRejected,
        Reason::Conflict {
            files: vec!["a".into(), "b".into()],
        },
        Reason::LocalChanges {
            files: vec!["a".into()],
        },
        Reason::UntrackedFiles {
            files: vec!["a".into()],
        },
        Reason::Unmerged,
        Reason::UnstagedChanges,
        Reason::NotFullyMerged {
            branch: "feature".into(),
        },
        Reason::BranchInWorktree {
            branch: "main".into(),
            worktree: "/w".into(),
        },
        Reason::AlreadyExists,
        Reason::Diverged,
        Reason::FetchFirst,
        Reason::NonFastForward,
        Reason::RemoteRejected,
        Reason::NoAccess,
        Reason::RepositoryNotFound,
        Reason::Unreachable,
        Reason::UnknownPath,
        Reason::Cancelled,
        Reason::CannotStart,
        Reason::TooMuchOutput,
        Reason::NoIdentity,
        Reason::NothingChosen,
        Reason::Unresolved {
            files: vec!["a".into()],
        },
        Reason::PartialNotPossible {
            files: vec!["a".into()],
        },
        Reason::NotSaved,
        Reason::HeadMoved,
        Reason::GroupsChanged {
            files: vec!["a".into()],
        },
        Reason::NothingToAmend,
        Reason::Checks {
            found: Vec::new(),
            push: false,
        },
        Reason::Other,
    ];
    let keys: Vec<&str> = reasons.iter().map(Reason::key).collect();
    assert_eq!(keys, ALL_KEYS, "a key for each reason, each once");
    let resources = include_str!("../../locales/en.toml");
    for reason in reasons {
        let message = Failure::new(reason, "").message();
        let key = message.key.strip_prefix("failures.").unwrap();
        let line = resources
            .lines()
            .find(|line| line.starts_with(&format!("{key} = ")))
            .unwrap_or_else(|| panic!("no text for {key}"));
        for argument in &message.arguments {
            let name = format!("%{{{}}}", argument.name);
            assert!(
                line.contains(&name),
                "the text of {key} has no {name}: {line}"
            );
        }
    }
    let conflict = Failure::new(
        Reason::Conflict {
            files: vec!["a".into(), "b".into()],
        },
        "",
    )
    .message();
    assert_eq!(conflict.arguments[0].value, "a, b");
}

/// GIT-5: a repository of the remote that may not be written, a directory without the rights (step 7): no
/// access, not a refused reference.
#[test]
fn git5_a_remote_without_the_rights_to_write_is_no_access() {
    let stderr = "error: remote unpack failed: unable to create temporary object directory\n\
                  error: failed to push some refs to '../ro.git'\n";
    let stdout =
        "To ../ro.git\n!\trefs/heads/main:refs/heads/main\t[remote rejected] (unpacker error)\n";
    let arguments = "push --porcelain --progress origin refs/heads/main:refs/heads/main";
    assert_eq!(reason_of(arguments, 1, stdout, stderr), Reason::NoAccess);
    let shared =
        "error: insufficient permission for adding an object to repository database ./objects\n";
    assert_eq!(reason_of("fetch origin", 1, "", shared), Reason::NoAccess);
}
