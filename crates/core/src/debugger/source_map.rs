//! The maps of the sources (ECMA-426) of a script that a compiler made: from a place in it to the one the person wrote,
//! and back (R7, docs/decisions/0203). Node.js runs TypeScript as it is, line for line; `dist` of Nest and of `tsc` needs
//! the maps.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::places::{decoded, normal, path_of};

/// A place in a text, both numbers from zero, the column in UTF-16 units: as the inspector counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Spot {
    pub line: u32,
    pub column: u32,
}

impl Spot {
    pub const fn new(line: u32, column: u32) -> Self {
        Self { line, column }
    }
}

/// A map that has more is not read: it is not one of a program.
const MOST_SEGMENTS: usize = 20_000_000;

#[derive(Debug, Default)]
pub struct SourceMap {
    /// The files the script was made of; `None`: a text that is no file, as the help code of a bundler.
    sources: Vec<Option<PathBuf>>,
    /// By their places in the script.
    segments: Vec<Segment>,
}

#[derive(Clone, Copy, Debug)]
struct Segment {
    at: Spot,
    /// The number of the source and the place in it; `None`: the compiler made it by itself.
    from: Option<(u32, Spot)>,
}

/// What the script says of its map: `//# sourceMappingURL=…`.
#[derive(Debug, PartialEq, Eq)]
pub enum MapPlace {
    File(PathBuf),
    /// It is in the script itself.
    Here(Vec<u8>),
}

/// Where the map of the script `script` is.
pub fn place_of(url: &str, script: &Path) -> Option<MapPlace> {
    let Some(data) = url.strip_prefix("data:") else {
        if url.is_empty() || url.contains("://") && !url.starts_with("file://") {
            return None;
        }
        let path = match path_of(url) {
            Some(path) => path,
            None => script.parent()?.join(decoded(url)?),
        };
        return Some(MapPlace::File(normal(&path)));
    };
    let (kind, data) = data.split_once(',')?;
    let json = match kind.ends_with(";base64") {
        true => of_base64(data)?,
        false => decoded(data)?.into_encoded_bytes(),
    };
    Some(MapPlace::Here(json))
}

impl SourceMap {
    /// Reads a map. Its sources are looked for from `folder`, the one of the map, the ones that a bundler names by itself
    /// (`webpack://shop/./src/main.ts`) from the root of the project.
    pub fn read(json: &[u8], folder: &Path, root: &Path) -> Option<Self> {
        // The specification lets a server put this before a map.
        let json = json.strip_prefix(b")]}'").unwrap_or(json);
        let value: Value = serde_json::from_slice(json).ok()?;
        let mut map = Self::default();
        map.add(&value, Spot::default(), folder, root)?;
        // The maps of a bundler come one after another; the rest of one that is spoilt may not be in order.
        map.segments.sort_by_key(|segment| segment.at);
        Some(map)
    }

    /// Adds a map whose script begins at `start` of the whole one.
    fn add(&mut self, map: &Value, start: Spot, folder: &Path, root: &Path) -> Option<()> {
        if let Some(sections) = map.get("sections") {
            for section in sections.as_array()? {
                let offset = |name: &str| {
                    let number = section.get("offset")?.get(name)?.as_u64()?;
                    u32::try_from(number).ok()
                };
                let (line, column) = (offset("line")?, offset("column")?);
                self.add(section.get("map")?, Spot::new(line, column), folder, root)?;
            }
            return Some(());
        }
        let source_root = map.get("sourceRoot").and_then(Value::as_str);
        let first = u32::try_from(self.sources.len()).ok()?;
        let sources = map.get("sources")?.as_array()?;
        self.sources.extend(sources.iter().map(|source| {
            let source = source.as_str()?;
            file_of(source_root.unwrap_or_default(), source, folder, root)
        }));
        let count = u32::try_from(sources.len()).ok()?;
        let mappings = map.get("mappings")?.as_str()?;
        let mut numbers = Numbers(mappings.bytes());
        let mut at = start;
        let (mut source, mut line, mut column) = (0_i64, 0_i64, 0_i64);
        // The column of the script goes from zero in each line; the rest goes on.
        let mut here = i64::from(start.column);
        loop {
            let (group, end) = numbers.group()?;
            if let [moved, rest @ ..] = &group[..] {
                here += moved;
                at.column = u32::try_from(here).ok()?;
                let from = match rest {
                    [] => None,
                    [by_source, by_line, by_column, ..] => {
                        source += by_source;
                        line += by_line;
                        column += by_column;
                        let spot =
                            Spot::new(u32::try_from(line).ok()?, u32::try_from(column).ok()?);
                        let source = u32::try_from(source).ok().filter(|it| *it < count)?;
                        Some((first + source, spot))
                    }
                    _ => return None,
                };
                if self.segments.len() == MOST_SEGMENTS {
                    return None;
                }
                self.segments.push(Segment { at, from });
            }
            match end {
                Some(b',') => {}
                Some(_) => {
                    at.line = at.line.checked_add(1)?;
                    here = 0;
                }
                None => return Some(()),
            }
        }
    }

    /// The files the script was made of.
    pub fn sources(&self) -> impl Iterator<Item = &Path> {
        self.sources.iter().flatten().map(PathBuf::as_path)
    }

    /// Leaves only the files that `is_there` says are.
    pub fn retain(&mut self, is_there: impl Fn(&Path) -> bool) {
        for source in &mut self.sources {
            *source = source.take().filter(|source| is_there(source));
        }
    }

    /// Where the person wrote what is at the place of the script; `None`: the compiler made it.
    pub fn original(&self, at: Spot) -> Option<(&Path, Spot)> {
        let after = self.segments.partition_point(|segment| segment.at <= at);
        let segment = self.segments[..after].last()?;
        // A segment is for the rest of its own line only.
        let (source, spot) = segment.from.filter(|_| segment.at.line == at.line)?;
        let path = self.sources.get(source as usize)?.as_deref()?;
        Some((path, spot))
    }

    /// The sources that `to` knows another place of are there.
    pub fn relocate(&mut self, to: impl Fn(&Path) -> Option<PathBuf>) {
        for source in self.sources.iter_mut().flatten() {
            if let Some(path) = to(source) {
                *source = path;
            }
        }
    }

    /// Where the script has the line of the file, or the first one after it that is there: what the program stops at when
    /// the person marks the line. `column`: the first place of the line from it on.
    pub fn made_of(&self, file: &Path, wanted: Spot) -> Option<(Spot, Spot)> {
        let mut sources = self.sources.iter();
        let source = sources.position(|source| source.as_deref() == Some(file))?;
        let of_the_file = self.segments.iter().filter_map(|segment| {
            let (from, spot) = segment.from?;
            (from as usize == source && spot >= wanted).then_some((spot, segment.at))
        });
        // The first place in the source, and there the first one in the script.
        of_the_file
            .min()
            .map(|(original, generated)| (generated, original))
    }
}

/// The file of a source of a map.
fn file_of(source_root: &str, source: &str, folder: &Path, root: &Path) -> Option<PathBuf> {
    let whole = match source_root {
        "" => source.to_owned(),
        _ if source.contains("://") || source.starts_with('/') => source.to_owned(),
        source_root => format!("{}/{source}", source_root.trim_end_matches('/')),
    };
    if let Some(path) = path_of(&whole) {
        return Some(path);
    }
    // `webpack://shop/./src/main.ts`, `webpack:///./src/main.ts`, `webpack:///src/main.ts?1a2b`.
    let path = match whole.split_once("://") {
        Some((_, rest)) => {
            let (_, path) = rest.split_once('/')?;
            let path = path.split('?').next()?;
            // The code of the bundler itself.
            if path.starts_with("webpack/") || path.starts_with('(') {
                return None;
            }
            root.join(path)
        }
        None => folder.join(decoded(&whole)?),
    };
    Some(normal(&path))
}

/// The numbers of the mappings: Base64 VLQ.
struct Numbers<'a>(std::str::Bytes<'a>);

impl Numbers<'_> {
    /// The numbers up to the next `,` or `;`, and which of them it is; `None` when a sign is none of them.
    fn group(&mut self) -> Option<(Vec<i64>, Option<u8>)> {
        let mut group = Vec::new();
        let (mut number, mut shift) = (0_u64, 0_u32);
        loop {
            let sign = match self.0.next() {
                end @ (None | Some(b',' | b';')) => {
                    // A number that has not ended is spoilt.
                    return (shift == 0).then_some((group, end));
                }
                Some(sign) => sign,
            };
            let digit = u64::from(digit(sign)?);
            // A number of a map has 32 bits.
            if shift > 30 {
                return None;
            }
            number |= (digit & 31) << shift;
            if digit & 32 != 0 {
                shift += 5;
                continue;
            }
            let size = i64::try_from(number >> 1).ok()?;
            group.push(if number & 1 == 1 { -size } else { size });
            (number, shift) = (0, 0);
        }
    }
}

fn digit(sign: u8) -> Option<u8> {
    Some(match sign {
        b'A'..=b'Z' => sign - b'A',
        b'a'..=b'z' => sign - b'a' + 26,
        b'0'..=b'9' => sign - b'0' + 52,
        b'+' | b'-' => 62,
        b'/' | b'_' => 63,
        _ => return None,
    })
}

fn of_base64(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut count) = (0_u32, 0);
    for sign in text.bytes().filter(|sign| *sign != b'=') {
        bits = bits << 6 | u32::from(digit(sign)?);
        count += 6;
        if count >= 8 {
            count -= 8;
            bytes.push((bits >> count & 0xff) as u8);
        }
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOT: &str = "/work";

    /// The map of this script, made by hand: a class of three lines whose first line the compiler made.
    fn shop() -> SourceMap {
        let json = br#"{
            "version": 3, "sources": ["../src/c.ts"], "names": [],
            "mappings": ";AAAA;AAAA;AAEA;IACE;IACA;QACE;QACA;IACF;AACF;AACA;"
        }"#;
        SourceMap::read(json, Path::new("/work/dist"), Path::new(ROOT)).unwrap()
    }

    fn at(line: u32, column: u32) -> Spot {
        Spot::new(line, column)
    }

    /// R7: a place of the script is the one in the source whose segment is the last before it in the line.
    #[test]
    fn r7_the_place_in_the_source() {
        let map = shop();
        let of = |spot| {
            map.original(spot)
                .map(|(path, spot)| (path.to_str().unwrap(), spot))
        };
        assert_eq!(of(at(0, 0)), None, "the compiler made the line");
        assert_eq!(of(at(3, 0)), Some(("/work/src/c.ts", at(2, 0))));
        assert_eq!(of(at(6, 8)), Some(("/work/src/c.ts", at(5, 4))));
        assert_eq!(of(at(6, 30)), Some(("/work/src/c.ts", at(5, 4))));
        assert_eq!(of(at(6, 7)), None, "before the first segment of its line");
        assert_eq!(of(at(40, 0)), None);
        assert_eq!(
            map.sources().collect::<Vec<_>>(),
            [Path::new("/work/src/c.ts")]
        );
    }

    /// R7: a marked line is where the script has it; a line without a code gives the next one that has it.
    #[test]
    fn r7_the_place_in_the_script() {
        let map = shop();
        let source = Path::new("/work/src/c.ts");
        assert_eq!(map.made_of(source, at(5, 0)), Some((at(6, 8), at(5, 4))));
        assert_eq!(map.made_of(source, at(1, 0)), Some((at(3, 0), at(2, 0))));
        assert_eq!(map.made_of(source, at(5, 5)), Some((at(7, 8), at(6, 4))));
        // Of two places of one line of the source the first one in the script.
        assert_eq!(map.made_of(source, at(0, 0)), Some((at(1, 0), at(0, 0))));
        assert_eq!(map.made_of(source, at(99, 0)), None);
        assert_eq!(map.made_of(Path::new("/work/src/d.ts"), at(5, 0)), None);
    }

    /// R7: numbers of more than one sign and below zero, a segment without a source, one with a name.
    #[test]
    fn r7_the_numbers_of_a_map() {
        let read = |mappings: &str| {
            let json = format!(r#"{{"sources":["a.ts","b.ts"],"mappings":"{mappings}"}}"#);
            let map = SourceMap::read(json.as_bytes(), Path::new("/m"), Path::new(ROOT))?;
            let segments = map.segments.iter();
            Some(segments.map(|it| (it.at, it.from)).collect::<Vec<_>>())
        };
        assert_eq!(
            read("AAAA,gBCgBC,C;ADhBAC"),
            Some(vec![
                (at(0, 0), Some((0, at(0, 0)))),
                (at(0, 16), Some((1, at(16, 1)))),
                (at(0, 17), None),
                (at(1, 0), Some((0, at(0, 1)))),
            ])
        );
        assert_eq!(read(""), Some(Vec::new()));
        for spoilt in ["g", "!", "AC", "AEAA", "ADAA", "AADA", "gggggggggggB"] {
            assert_eq!(read(spoilt), None, "{spoilt}");
        }
    }

    /// R7: where the sources are: beside the map, under `sourceRoot`, by a URL, and as webpack names them.
    #[test]
    fn r7_the_files_of_a_map() {
        let of = |source_root: &str, source: &str| {
            let file = file_of(
                source_root,
                source,
                Path::new("/work/dist/x"),
                Path::new(ROOT),
            );
            file.map(|file| file.to_string_lossy().into_owned())
        };
        for (source_root, source, expected) in [
            ("", "../../src/a%20b.ts", Some("/work/src/a b.ts")),
            ("../../src/", "a.ts", Some("/work/src/a.ts")),
            ("/lib", "a.ts", Some("/lib/a.ts")),
            ("/lib", "/other/a.ts", Some("/other/a.ts")),
            ("", "file:///work/a.ts", Some("/work/a.ts")),
            (
                "",
                "webpack://shop/./src/main.ts",
                Some("/work/src/main.ts"),
            ),
            (
                "",
                "webpack:///./src/main.ts?1a2b",
                Some("/work/src/main.ts"),
            ),
            ("", "webpack://shop/webpack/bootstrap", None),
        ] {
            assert_eq!(of(source_root, source).as_deref(), expected, "{source}");
        }
    }

    /// R7: a map of a bundler that has a map for each of its parts.
    #[test]
    fn r7_a_map_of_maps() {
        let json = br#"{"version": 3, "sections": [
            {"offset": {"line": 0, "column": 0}, "map": {"sources": ["a.ts"], "mappings": "AAAA"}},
            {"offset": {"line": 1, "column": 10}, "map": {"sources": ["b.ts"], "mappings": "AAEA;AACA"}}
        ]}"#;
        let map = SourceMap::read(json, Path::new("/m"), Path::new(ROOT)).unwrap();
        let of = |spot| {
            map.original(spot)
                .map(|(path, spot)| (path.to_str().unwrap(), spot))
        };
        assert_eq!(of(at(0, 3)), Some(("/m/a.ts", at(0, 0))));
        assert_eq!(of(at(1, 10)), Some(("/m/b.ts", at(2, 0))));
        assert_eq!(of(at(2, 0)), Some(("/m/b.ts", at(3, 0))));
    }

    /// R7: the map is a file beside the script or the end of the script itself; nothing is taken from a server.
    #[test]
    fn r7_where_the_map_is() {
        let of = |url: &str| place_of(url, Path::new("/work/dist/a.js"));
        let file = |path: &str| Some(MapPlace::File(path.into()));
        assert_eq!(of("a.js.map"), file("/work/dist/a.js.map"));
        assert_eq!(of("../maps/a%20b.map"), file("/work/maps/a b.map"));
        assert_eq!(of("file:///m/a.map"), file("/m/a.map"));
        let here = |text: &str| Some(MapPlace::Here(text.into()));
        assert_eq!(
            of("data:application/json;base64,eyJhIjoxfQ=="),
            here(r#"{"a":1}"#)
        );
        let coded = "data:application/json;charset=utf-8,%7B%22a%22%3A1%7D";
        assert_eq!(of(coded), here(r#"{"a":1}"#));
        for other in ["", "https://example.com/a.map", "data:x", "data:;base64,!"] {
            assert_eq!(of(other), None, "{other}");
        }
    }
}
