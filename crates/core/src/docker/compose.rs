//! The services of a file of Compose (R30, RN-108): as much of YAML as their names and their places need. A file that is
//! being written has the services it has so far.

use std::ops::Range;

/// A service of the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Service {
    pub name: String,
    /// The name in the text.
    pub range: Range<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Compose {
    /// The word `services` in the text; `None`: the file has none.
    pub all: Option<Range<usize>>,
    pub services: Vec<Service>,
}

/// Whether a file is one of Compose, by its name: `compose.yaml`, `docker-compose.prod.yml`.
pub fn is_compose(path: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let stem = name
        .strip_suffix(".yaml")
        .or_else(|| name.strip_suffix(".yml"));
    let stem = stem.map(|stem| stem.strip_prefix("docker-").unwrap_or(stem));
    stem.is_some_and(|stem| stem == "compose" || stem.starts_with("compose."))
}

/// `name:` at the beginning of a line that is no comment: how deep it stands, and where it is.
fn key(line: &str, start: usize) -> Option<(usize, Range<usize>)> {
    let deep = line.len() - line.trim_start_matches(' ').len();
    let said = &line[deep..];
    if said.is_empty() || said.starts_with(['#', '-', '\t']) {
        return None;
    }
    let (name, _) = said
        .split_once(": ")
        .or_else(|| said.trim_end().strip_suffix(':').map(|name| (name, "")))?;
    let quote = name.starts_with(['"', '\'']);
    let own = name.trim_matches(['"', '\'']);
    let from = start + deep + usize::from(quote);
    Some((deep, from..from + own.len()))
}

pub fn services(text: &str) -> Compose {
    let mut compose = Compose::default();
    let mut start = 0;
    // How deep the names of the services stand: as the first one.
    let mut depth = None;
    for line in text.split_inclusive('\n') {
        let at = start;
        start += line.len();
        let Some((deep, range)) = key(line.trim_end_matches(['\n', '\r']), at) else {
            continue;
        };
        if deep == 0 {
            if compose.all.is_some() {
                break;
            }
            compose.all = (&text[range.clone()] == "services").then_some(range);
        } else if compose.all.is_some() && deep == *depth.get_or_insert(deep) {
            compose.services.push(Service {
                name: text[range.clone()].to_owned(),
                range,
            });
        }
    }
    compose
}

#[cfg(test)]
mod tests {
    use super::*;

    /// R30, RN-108: the services are the keys right inside of `services`, whatever stands inside of them and after them.
    #[test]
    fn r30_rn108_the_services_of_a_file() {
        let text = "\
name: shop
x-common: &common
  image: base
services:
  # the first
  api:
    build: .
    ports:
      - \"3000:3000\"
  \"db\":
    image: postgres
  cache: { image: redis }

volumes:
  data:
";
        let found = services(text);
        assert_eq!(&text[found.all.unwrap()], "services");
        let names = found.services.iter().map(|service| {
            assert_eq!(text[service.range.clone()], service.name);
            service.name.as_str()
        });
        assert_eq!(names.collect::<Vec<_>>(), ["api", "db", "cache"]);
        assert_eq!(services("volumes:\n  a:\n"), Compose::default());
        assert!(services("services:\n").services.is_empty());
        // Two spaces or four, and the end of a line of Windows.
        let four = services("services:\r\n    a:\r\n        image: b\r\n    c:\r\n");
        assert_eq!(four.services.len(), 2);
    }

    /// R30, RN-108: the names that Compose looks for, and the ones that people give beside them.
    #[test]
    fn r30_rn108_the_names_of_the_files() {
        for name in [
            "compose.yaml",
            "a/compose.yml",
            "docker-compose.yml",
            "docker-compose.prod.yml",
            "compose.override.yaml",
        ] {
            assert!(is_compose(name), "{name}");
        }
        for name in ["composer.yml", "compose.json", "decompose.yaml", "my.yaml"] {
            assert!(!is_compose(name), "{name}");
        }
    }
}
