//! Which versions of a package a range of `package.json` allows, as npm reads it: `^1.2`, `>=1 <3 || 5.x`, `1.2.3 - 2`.

use std::cmp::Ordering;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    numbers: [u64; 3],
    /// `beta.1` of `1.0.0-beta.1`, by its parts.
    before: Vec<String>,
}

impl Version {
    /// A whole version: `1.2.3`, also with `v` before it and the number of a build after it.
    pub fn of(text: &str) -> Option<Self> {
        let written = Partial::of(text)?;
        let [Some(major), Some(minor), Some(patch)] = written.numbers else {
            return None;
        };
        Some(Self {
            numbers: [major, minor, patch],
            before: written.before,
        })
    }

    pub fn is_before_a_release(&self) -> bool {
        !self.before.is_empty()
    }

    fn new(numbers: [u64; 3]) -> Self {
        Self {
            numbers,
            before: Vec::new(),
        }
    }

    /// Before every version with these numbers, also the ones before a release: `<2` leaves out `2.0.0-beta`.
    fn lowest(numbers: [u64; 3]) -> Self {
        Self {
            numbers,
            before: vec!["0".into()],
        }
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        let by_part = |a: &String, b: &String| match (a.parse::<u64>(), b.parse::<u64>()) {
            (Ok(a), Ok(b)) => a.cmp(&b),
            // A number is before a word.
            (Ok(_), Err(_)) => Ordering::Less,
            (Err(_), Ok(_)) => Ordering::Greater,
            (Err(_), Err(_)) => a.cmp(b),
        };
        let of_before = || match (self.before.is_empty(), other.before.is_empty()) {
            // A release is after everything before it.
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => {
                let mut parts = self.before.iter().zip(&other.before);
                let differ = parts.find_map(|(a, b)| Some(by_part(a, b)).filter(|it| it.is_ne()));
                differ.unwrap_or(self.before.len().cmp(&other.before.len()))
            }
        };
        self.numbers.cmp(&other.numbers).then_with(of_before)
    }
}

/// A version with less than three numbers: `1`, `1.x`, `*`.
struct Partial {
    numbers: [Option<u64>; 3],
    before: Vec<String>,
}

impl Partial {
    fn of(text: &str) -> Option<Self> {
        let text = text.trim_start_matches(['v', '=']);
        let text = text.split('+').next()?;
        let (numbers, before) = match text.split_once('-') {
            Some((numbers, before)) => (numbers, before.split('.').map(str::to_owned).collect()),
            None => (text, Vec::new()),
        };
        let mut parts = numbers.split('.');
        let mut read = [None; 3];
        let mut is_open = false;
        for number in &mut read {
            let Some(part) = parts.next() else {
                break;
            };
            // What is after an `x` says nothing.
            is_open |= matches!(part, "" | "x" | "X" | "*");
            if !is_open {
                *number = Some(part.parse().ok()?);
            }
        }
        let is_all = parts.next().is_none();
        is_all.then_some(Self {
            numbers: read,
            before,
        })
    }

    /// The first version it stands for.
    fn first(&self) -> Version {
        Version {
            numbers: self.numbers.map(Option::unwrap_or_default),
            before: self.before.clone(),
        }
    }

    /// The first version after all it stands for; `None`: it stands for any.
    fn after(&self) -> Option<[u64; 3]> {
        match self.numbers {
            [Some(major), Some(minor), Some(patch)] => Some([major, minor, next(patch)]),
            [Some(major), Some(minor), None] => Some([major, next(minor), 0]),
            [Some(major), None, _] => Some([next(major), 0, 0]),
            [None, ..] => None,
        }
    }

    fn is_whole(&self) -> bool {
        self.numbers.iter().all(Option::is_some)
    }
}

/// A person may type any number.
fn next(number: u64) -> u64 {
    number.saturating_add(1)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Is {
    Less,
    AtMost,
    More,
    AtLeast,
    Same,
}

type Bound = (Is, Version);

/// Whether the range allows the version; `None`: it is no range of versions, such as a tag, a folder or an address.
pub fn allows(range: &str, version: &str) -> Option<bool> {
    let version = Version::of(version)?;
    let mut is_allowed = false;
    for alternative in range.split("||") {
        let bounds = bounds_of(alternative.trim())?;
        is_allowed |= are_kept(&bounds, &version);
    }
    Some(is_allowed)
}

fn are_kept(bounds: &[Bound], version: &Version) -> bool {
    let is_kept = |(is, bound): &Bound| {
        let order = version.cmp(bound);
        match is {
            Is::Less => order.is_lt(),
            Is::AtMost => order.is_le(),
            Is::More => order.is_gt(),
            Is::AtLeast => order.is_ge(),
            Is::Same => order.is_eq(),
        }
    };
    // One before a release is only for who names one of the same numbers.
    let is_named = |(_, bound): &Bound| {
        !bound.before.is_empty() && bound.before != ["0"] && bound.numbers == version.numbers
    };
    let is_offered = version.before.is_empty() || bounds.iter().any(is_named);
    is_offered && bounds.iter().all(is_kept)
}

fn bounds_of(alternative: &str) -> Option<Vec<Bound>> {
    if let Some((from, to)) = alternative.split_once(" - ") {
        let (from, to) = (Partial::of(from.trim())?, Partial::of(to.trim())?);
        let mut bounds = vec![(Is::AtLeast, from.first())];
        match to.is_whole() {
            true => bounds.push((Is::AtMost, to.first())),
            false => bounds.extend(to.after().map(|after| (Is::Less, Version::lowest(after)))),
        }
        return Some(bounds);
    }
    let mut bounds = Vec::new();
    let mut words = alternative.split_whitespace();
    while let Some(word) = words.next() {
        let version = word.trim_start_matches(['<', '>', '=', '^', '~']);
        let sign = &word[..word.len() - version.len()];
        // `>= 1.2` is `>=1.2`.
        let version = match version.is_empty() && !sign.is_empty() {
            true => words.next()?,
            false => version,
        };
        bounds.extend(bounds_of_one(sign, &Partial::of(version)?)?);
    }
    Some(bounds)
}

fn bounds_of_one(sign: &str, version: &Partial) -> Option<Vec<Bound>> {
    let first = version.first();
    let up_to = |end: Option<[u64; 3]>| {
        let end = end.map(|end| (Is::Less, Version::lowest(end)));
        Vec::from_iter([(Is::AtLeast, first.clone())].into_iter().chain(end))
    };
    Some(match sign {
        "" | "=" if version.is_whole() => vec![(Is::Same, first)],
        "" | "=" => up_to(version.after()),
        "~" | "~>" => up_to(match version.numbers {
            [Some(major), Some(minor), _] => Some([major, next(minor), 0]),
            _ => version.after(),
        }),
        // The first number that is not zero stays.
        "^" => up_to(match version.numbers {
            [Some(0), Some(0), Some(patch)] => Some([0, 0, next(patch)]),
            [Some(0), Some(minor), _] => Some([0, next(minor), 0]),
            [Some(major), ..] => Some([next(major), 0, 0]),
            [None, ..] => None,
        }),
        ">=" => vec![(Is::AtLeast, first)],
        "<" if version.before.is_empty() => vec![(Is::Less, Version::lowest(first.numbers))],
        "<" => vec![(Is::Less, first)],
        ">" => match (version.is_whole(), version.after()) {
            (true, _) => vec![(Is::More, first)],
            (false, Some(after)) => vec![(Is::AtLeast, Version::new(after))],
            // Nothing is after any version.
            (false, None) => vec![(Is::Less, Version::lowest([0; 3]))],
        },
        "<=" => match (version.is_whole(), version.after()) {
            (true, _) => vec![(Is::AtMost, first)],
            (false, after) => after
                .map(|after| (Is::Less, Version::lowest(after)))
                .into_iter()
                .collect(),
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RN-87: the ranges of the documentation of npm, each with a version it allows and one it does not.
    #[test]
    fn r26_rn87_the_ranges_of_npm() {
        for (range, allowed, refused) in [
            ("1.2.3", "1.2.3", "1.2.4"),
            ("=1.2.3", "1.2.3", "1.2.2"),
            ("v1.2.3", "1.2.3+build.5", "1.2.2"),
            ("^1.2.3", "1.9.0", "2.0.0"),
            ("^1.2.3", "1.2.3", "1.2.2"),
            ("^0.2.3", "0.2.9", "0.3.0"),
            ("^0.0.3", "0.0.3", "0.0.4"),
            ("^0.0", "0.0.9", "0.1.0"),
            ("^1.x", "1.0.0", "2.0.0"),
            ("~1.2.3", "1.2.9", "1.3.0"),
            ("~1", "1.9.0", "2.0.0"),
            ("1.2", "1.2.9", "1.3.0"),
            ("1.x", "1.3.0", "2.0.0"),
            (">=1.2.7 <1.3.0", "1.2.99", "1.3.0"),
            (">= 1.2.7 < 1.3", "1.2.7", "1.2.6"),
            (">1.2", "1.3.0", "1.2.9"),
            (">1.2.3", "1.2.4", "1.2.3"),
            ("<=1.2", "1.2.9", "1.3.0"),
            ("<=1.2.3", "1.2.3", "1.2.4"),
            ("1.2.3 - 2.3.4", "2.3.4", "2.3.5"),
            ("1.2 - 2.3", "2.3.9", "2.4.0"),
            ("^16 || ^18.2.0", "18.3.1", "17.0.2"),
            ("^1.2.3-beta.2", "1.2.3-beta.10", "1.2.3-beta.1"),
            ("^1.2.3-beta.2", "1.2.3", "1.2.4-beta.2"),
            ("^1.2.3", "1.3.0", "1.3.0-beta.1"),
            ("<2.0.0", "1.9.9", "2.0.0-beta.1"),
        ] {
            assert_eq!(allows(range, allowed), Some(true), "{range} {allowed}");
            assert_eq!(allows(range, refused), Some(false), "{range} {refused}");
        }
        assert_eq!(allows("*", "3.1.0"), Some(true));
        assert_eq!(allows("", "3.1.0"), Some(true));
    }

    #[test]
    fn r26_what_is_no_range() {
        for range in [
            "latest",
            "file:../a",
            "workspace:*",
            "git+https://example.com/a.git",
            "someone/repository",
            "1.2.3.4",
            "><1",
        ] {
            assert_eq!(allows(range, "1.0.0"), None, "{range}");
        }
        assert_eq!(allows("^1", "not a version"), None);
        let longest = u64::MAX;
        assert_eq!(allows(&format!("^{longest}"), "1.0.0"), Some(false));
    }

    #[test]
    fn r26_the_order_of_the_versions() {
        let mut versions = [
            "1.0.0",
            "1.0.0-rc.1",
            "1.0.0-beta.11",
            "1.0.0-beta.2",
            "1.0.0-beta",
            "1.0.0-1",
            "0.9.9",
        ]
        .map(|text| (Version::of(text).unwrap(), text));
        versions.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            versions.map(|(_, text)| text),
            [
                "0.9.9",
                "1.0.0-1",
                "1.0.0-beta",
                "1.0.0-beta.2",
                "1.0.0-beta.11",
                "1.0.0-rc.1",
                "1.0.0",
            ]
        );
    }
}
