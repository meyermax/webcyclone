//! The names nearest to one that is not known (AG-6): the `fix` of an error about an unknown id of a command, a
//! setting or a plugin names the ones that were most likely meant, as the refusal of an unknown page of the
//! documentation does.

/// At most `count` of `names` nearest to `name`, the nearest first: the ones whose last part — after the last dot — is
/// the same, then by how many characters to change ([`distance`]), then by name. `name` itself is not among them.
pub fn nearest<'a>(
    name: &str,
    names: impl IntoIterator<Item = &'a str>,
    count: usize,
) -> Vec<&'a str> {
    let last = |text: &str| text.rsplit('.').next().map(str::to_owned);
    let own_last = last(name);
    let mut scored: Vec<(bool, usize, &'a str)> = names
        .into_iter()
        .filter(|candidate| *candidate != name)
        .map(|candidate| {
            (
                last(candidate) != own_last,
                distance(name, candidate),
                candidate,
            )
        })
        .collect();
    scored.sort();
    scored.dedup_by(|a, b| a.2 == b.2);
    scored
        .into_iter()
        .take(count)
        .map(|(_, _, candidate)| candidate)
        .collect()
}

/// What a fix says of the nearest names: "the nearest are `a`, `b`", or that there are none.
pub fn the_nearest(names: &[&str]) -> String {
    match names {
        [] => "none is near it".to_owned(),
        [one] => format!("the nearest is `{one}`"),
        _ => format!("the nearest are {}", quoted(names)),
    }
}

/// `names` as a fix says them: "`a`, `b`, `c`".
pub fn quoted(names: &[&str]) -> String {
    let quoted: Vec<String> = names.iter().map(|name| format!("`{name}`")).collect();
    quoted.join(", ")
}

/// How many characters to insert, remove or change to make `a` into `b`.
pub fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut previous = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let replaced = previous + usize::from(ca != *cb);
            previous = row[j + 1];
            row[j + 1] = replaced.min(row[j] + 1).min(previous + 1);
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// AG-6: the names that were likely meant come first.
    #[test]
    fn ag6_the_nearest_names_are_the_likely_ones() {
        let names = [
            "editor.autosave",
            "editor.format-on-save",
            "editor.tab-size",
            "ui.double-tap-interval",
            "git.layout",
        ];
        assert_eq!(
            nearest("editor.tabsize", names, 2),
            ["editor.tab-size", "editor.autosave"]
        );
        assert_eq!(nearest("ui.autosave", names, 1), ["editor.autosave"]);
        assert_eq!(
            nearest("editor.autosave", names, 1),
            ["editor.tab-size"],
            "not itself"
        );
        assert_eq!(nearest("x", Vec::<&str>::new(), 3), Vec::<&str>::new());
        assert_eq!(distance("kitten", "sitting"), 3);
        assert_eq!(quoted(&["a", "b"]), "`a`, `b`");
        assert_eq!(the_nearest(&["a", "b"]), "the nearest are `a`, `b`");
        assert_eq!(the_nearest(&["a"]), "the nearest is `a`");
        assert_eq!(the_nearest(&[]), "none is near it");
    }
}
