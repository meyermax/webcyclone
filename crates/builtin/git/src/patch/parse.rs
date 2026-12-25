//! A patch as its files (G42, GT-67, docs/decisions/0196): the ones of `git diff` and `git format-patch`, and the plain
//! ones of `diff -u`. Each file keeps its own part of the text as it is, so a patch of some of the files is these parts
//! together, and git reads them itself.

/// What the patch does with a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatchKind {
    Added,
    Modified,
    Deleted,
    Renamed,
}

/// A file of a patch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatchedFile {
    /// The names of the two sides as the patch has them, with the `a/` and `b/` of git; `None`: there is no such side.
    pub old: Option<String>,
    pub new: Option<String>,
    /// Its part of the patch.
    pub text: String,
}

/// A name without its first directories; all but the last part of a shorter one.
pub fn stripped(name: &str, strip: usize) -> &str {
    let mut rest = name;
    for _ in 0..strip {
        match rest.split_once('/') {
            Some((_, inside)) => rest = inside,
            None => return rest,
        }
    }
    rest
}

impl PatchedFile {
    pub fn kind(&self) -> PatchKind {
        match (&self.old, &self.new) {
            (None, _) => PatchKind::Added,
            (_, None) => PatchKind::Deleted,
            (Some(old), Some(new)) if stripped(old, 1) == stripped(new, 1) => PatchKind::Modified,
            _ => PatchKind::Renamed,
        }
    }

    /// The file that is there before the patch, and the one after it; the other way around for a reversed one.
    pub fn paths(&self, strip: usize, reversed: bool) -> (Option<&str>, Option<&str>) {
        let old = self.old.as_deref().map(|name| stripped(name, strip));
        let new = self.new.as_deref().map(|name| stripped(name, strip));
        match reversed {
            true => (new, old),
            false => (old, new),
        }
    }

    /// The name a person reads.
    pub fn path(&self, strip: usize, reversed: bool) -> &str {
        let (before, after) = self.paths(strip, reversed);
        after.or(before).unwrap_or_default()
    }
}

/// `"a/\321\204.ts"` as git writes a name with signs of its own, or the name as it is.
fn unquoted(name: &str) -> String {
    let inner = name
        .strip_prefix('"')
        .and_then(|name| name.strip_suffix('"'));
    let Some(inner) = inner else {
        return name.to_owned();
    };
    let mut bytes = Vec::new();
    let mut signs = inner.bytes().peekable();
    while let Some(sign) = signs.next() {
        if sign != b'\\' {
            bytes.push(sign);
            continue;
        }
        match signs.next() {
            Some(b'n') => bytes.push(b'\n'),
            Some(b't') => bytes.push(b'\t'),
            Some(digit @ b'0'..=b'3') => {
                let mut value = u32::from(digit - b'0');
                for _ in 0..2 {
                    if let Some(digit) = signs.next_if(|sign| (b'0'..=b'7').contains(sign)) {
                        value = value * 8 + u32::from(digit - b'0');
                    }
                }
                bytes.push(u8::try_from(value).unwrap_or(b'?'));
            }
            Some(other) => bytes.push(other),
            None => {}
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// The name in `--- a/x.ts` or `+++ b/x.ts`: `diff -u` has a time after a tab.
fn name_in(line: &str) -> Option<String> {
    let name = match line.starts_with('"') {
        true => line,
        false => line.split('\t').next().unwrap_or(line).trim_end(),
    };
    (name != "/dev/null").then(|| unquoted(name))
}

/// The two names of `diff --git a/x b/x`, which are the same after their first directory: a file whose text stays has them
/// nowhere else.
fn names_of_git(line: &str) -> (Option<String>, Option<String>) {
    let quoted = line.strip_prefix('"').and_then(|rest| rest.find("\" "));
    if let Some(end) = quoted {
        // With both of its quotes.
        let (old, new) = line.split_at(end + 2);
        return (Some(unquoted(old)), Some(unquoted(new.trim_start())));
    }
    let middles = line.match_indices(' ').map(|(at, _)| at);
    for at in middles {
        let (old, new) = (&line[..at], &line[at + 1..]);
        if stripped(old, 1) == stripped(new, 1) {
            return (Some(old.to_owned()), Some(new.to_owned()));
        }
    }
    (None, None)
}

/// The lines on each side of a group: `@@ -1,3 +1 @@`.
fn counts(line: &str) -> Option<(usize, usize)> {
    let rest = line.strip_prefix("@@ -")?;
    let (old, rest) = rest.split_once(" +")?;
    let (new, _) = rest.split_once(" @@")?;
    let count = |range: &str| match range.split_once(',') {
        Some((_, count)) => count.parse().ok(),
        None => Some(1),
    };
    Some((count(old)?, count(new)?))
}

/// The file that is being read.
#[derive(Default)]
struct Reading {
    old: Option<String>,
    new: Option<String>,
    is_new: bool,
    is_gone: bool,
    /// The names came with `---` and `+++`.
    has_names: bool,
    text: String,
}

impl Reading {
    fn ended(self) -> Option<PatchedFile> {
        let file = PatchedFile {
            old: self.old.filter(|_| !self.is_new),
            new: self.new.filter(|_| !self.is_gone),
            text: self.text,
        };
        (file.old.is_some() || file.new.is_some()).then_some(file)
    }
}

/// The files of a patch in their order; none when the text is no patch.
pub fn parse(text: &str) -> Vec<PatchedFile> {
    let mut files = Vec::new();
    let mut now: Option<Reading> = None;
    // What of a group is still to come: a line in it is no header, whatever it says.
    let (mut old_left, mut new_left) = (0_usize, 0_usize);
    let mut lines = text.split_inclusive('\n').peekable();
    while let Some(line) = lines.next() {
        let bare = line.trim_end_matches(['\n', '\r']);
        if old_left > 0 || new_left > 0 {
            match bare.as_bytes().first() {
                Some(b'-') => old_left = old_left.saturating_sub(1),
                Some(b'+') => new_left = new_left.saturating_sub(1),
                Some(b'\\') => {}
                _ => {
                    old_left = old_left.saturating_sub(1);
                    new_left = new_left.saturating_sub(1);
                }
            }
        } else if let Some(names) = bare.strip_prefix("diff --git ") {
            files.extend(now.take().and_then(Reading::ended));
            let (old, new) = names_of_git(names);
            now = Some(Reading {
                old,
                new,
                ..Reading::default()
            });
        } else if let Some(old) = bare.strip_prefix("--- ")
            && let Some(new) = lines.peek().and_then(|next| next.strip_prefix("+++ "))
        {
            if now.as_ref().is_none_or(|now| now.has_names) {
                files.extend(now.take().and_then(Reading::ended));
                now = Some(Reading::default());
            }
            if let Some(now) = &mut now {
                now.has_names = true;
                now.old = name_in(old);
                now.new = name_in(new.trim_end_matches(['\n', '\r']));
            }
        } else if let (Some((old, new)), Some(_)) = (counts(bare), &now) {
            (old_left, new_left) = (old, new);
        } else if let Some(now) = &mut now {
            now.is_new |= bare.starts_with("new file mode ");
            now.is_gone |= bare.starts_with("deleted file mode ");
            // These have no `a/` and `b/`.
            if let Some(from) = bare.strip_prefix("rename from ") {
                now.old = Some(format!("a/{}", unquoted(from)));
            } else if let Some(to) = bare.strip_prefix("rename to ") {
                now.new = Some(format!("b/{}", unquoted(to)));
            }
        }
        if let Some(now) = &mut now {
            now.text.push_str(line);
        }
    }
    files.extend(now.and_then(Reading::ended));
    files
}

/// How many directories the names of a patch have before the ones of the repository: so many that the most of the files it
/// changes are `known`; the one of git where it does not matter.
pub fn strip_for(files: &[PatchedFile], known: &dyn Fn(&str) -> bool) -> usize {
    let depth = |file: &PatchedFile| {
        let names = [&file.old, &file.new].into_iter().flatten();
        names.map(|name| name.matches('/').count()).max()
    };
    let deepest = files.iter().filter_map(depth).max().unwrap_or(0);
    let found = |strip: usize| {
        let old = files.iter().filter_map(|file| file.old.as_deref());
        let there =
            old.filter(|name| name.matches('/').count() >= strip && known(stripped(name, strip)));
        there.count()
    };
    let mut best = (found(1), 1);
    for strip in 0..=deepest {
        let count = found(strip);
        if count > best.0 {
            best = (count, strip);
        }
    }
    best.1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Vec<(PatchKind, String)> {
        let files = parse(text);
        assert_eq!(
            files
                .iter()
                .map(|file| file.text.as_str())
                .collect::<String>(),
            text,
            "nothing is lost"
        );
        let files = files.iter();
        files
            .map(|file| (file.kind(), file.path(1, false).to_owned()))
            .collect()
    }

    /// GT-67: what `git diff` writes of every kind of a change, with names of its own.
    #[test]
    fn g42_the_files_of_a_patch_of_git() {
        let patch = "\
diff --git a/src/a b.ts b/src/a b.ts
index 1..2 100644
--- a/src/a b.ts
+++ b/src/a b.ts
@@ -1,3 +1,3 @@
 one
--- not a header
+++ nor this
 three
diff --git a/new.ts b/new.ts
new file mode 100644
--- /dev/null
+++ b/new.ts
@@ -0,0 +1 @@
+diff --git a/x b/x
diff --git a/gone.ts b/gone.ts
deleted file mode 100644
--- a/gone.ts
+++ /dev/null
@@ -1 +0,0 @@
-gone
\\ No newline at end of file
diff --git a/old.ts b/dir/moved.ts
similarity index 100%
rename from old.ts
rename to dir/moved.ts
diff --git a/run.sh b/run.sh
old mode 100644
new mode 100755
diff --git a/empty b/empty
new file mode 100644
index 0..0
diff --git \"a/\\321\\204.ts\" \"b/\\321\\204.ts\"
--- \"a/\\321\\204.ts\"
+++ \"b/\\321\\204.ts\"
@@ -1 +1 @@
-a
+b
";
        use PatchKind::{Added, Deleted, Modified, Renamed};
        let expected = [
            (Modified, "src/a b.ts"),
            (Added, "new.ts"),
            (Deleted, "gone.ts"),
            (Renamed, "dir/moved.ts"),
            (Modified, "run.sh"),
            (Added, "empty"),
            (Modified, "ф.ts"),
        ];
        let expected = expected.map(|(kind, path)| (kind, path.to_owned()));
        assert_eq!(read(patch), expected);
        let renamed = &parse(patch)[3];
        assert_eq!(
            renamed.paths(1, false),
            (Some("old.ts"), Some("dir/moved.ts"))
        );
        assert_eq!(
            renamed.paths(1, true),
            (Some("dir/moved.ts"), Some("old.ts"))
        );
        assert_eq!(renamed.path(1, true), "old.ts");
    }

    /// GT-67: a plain patch has a time after the name; what is before the first file is no part of one, and a text that is no
    /// patch has none.
    #[test]
    fn g42_a_plain_patch_and_no_patch() {
        let patch = "\
--- lib/a.c\t2026-01-01 10:00:00
+++ lib/a.c\t2026-01-02 10:00:00
@@ -1 +1 @@
-a
+b
--- lib/b.c
+++ lib/b.c
@@ -1 +1 @@
-a
+b
";
        let names: Vec<String> = read(patch).into_iter().map(|(_, name)| name).collect();
        assert_eq!(names, ["a.c", "b.c"]);
        let mail =
            format!("From 12ab\nSubject: [PATCH] x\n---\n lib/a.c | 2 +-\n\n{patch}-- \n2.50\n");
        let files = parse(&mail);
        assert_eq!(files.len(), 2);
        assert!(files[0].text.starts_with("--- lib/a.c"));
        for text in ["", "just a text\n", "--- a\n", "@@ -1 +1 @@\n-a\n+b\n"] {
            assert!(parse(text).is_empty(), "{text:?}");
        }
    }

    /// GT-67: the directories before the ones of the repository are found out by the files that are there.
    #[test]
    fn g42_how_many_directories_are_not_ours() {
        let of = |name: &str| PatchedFile {
            old: Some(name.into()),
            new: Some(name.into()),
            text: String::new(),
        };
        let known = |path: &str| ["src/a.ts", "src/b.ts", "README"].contains(&path);
        let strip = |names: &[&str]| {
            let files: Vec<PatchedFile> = names.iter().map(|name| of(name)).collect();
            strip_for(&files, &known)
        };
        assert_eq!(strip(&["a/src/a.ts", "a/new.ts"]), 1);
        assert_eq!(strip(&["src/a.ts"]), 0);
        assert_eq!(
            strip(&["a/packages/app/src/a.ts", "a/packages/app/src/b.ts"]),
            3
        );
        assert_eq!(strip(&["a/nothing/like/it.ts"]), 1);
        assert_eq!(strip(&["a/README", "x/y/README", "x/z/README"]), 2);
        assert_eq!(strip(&[]), 1);
        assert_eq!(stripped("a/b", 5), "b");
    }
}
