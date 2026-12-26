//! Which schema a file has (LG-062, docs/decisions/0207): the one it names itself, the one its name is known by, the one
//! its content is of, and the ones of the list of the Schema Store. The addresses are told, nothing is read here.

use serde_json::Value as Json;

use super::{Tree, Value};

/// The list of the Schema Store: which files it has schemas for.
pub const CATALOG: &str = "https://www.schemastore.org/api/json/catalog.json";

const STORE: &str = "https://json.schemastore.org/";

/// The files of a project of the web by the names that every project has: patterns of the path from the root and the
/// address, or a name in the Schema Store.
const BY_NAME: [(&[&str], &str); 26] = [
    (&["package.json"], "package.json"),
    (&["tsconfig.json", "tsconfig.*.json"], "tsconfig.json"),
    (&["jsconfig.json", "jsconfig.*.json"], "jsconfig.json"),
    (&[".eslintrc", ".eslintrc.{json,yml,yaml}"], "eslintrc.json"),
    (
        &[".prettierrc", ".prettierrc.{json,yml,yaml}"],
        "prettierrc.json",
    ),
    (
        &[".babelrc", ".babelrc.json", "babel.config.json"],
        "babelrc.json",
    ),
    (&[".swcrc"], "swcrc.json"),
    (
        &[".stylelintrc", ".stylelintrc.{json,yml,yaml}"],
        "stylelintrc.json",
    ),
    (
        &[".commitlintrc", ".commitlintrc.{json,yml,yaml}"],
        "commitlintrc.json",
    ),
    (&[".mocharc.{json,jsonc,yml,yaml}"], "mocharc.json"),
    (&["nest-cli.json"], "nest-cli.json"),
    (&["nodemon.json"], "nodemon.json"),
    (&["lerna.json"], "lerna.json"),
    (&["*.webmanifest"], "web-manifest-combined.json"),
    (&["composer.json"], "https://getcomposer.org/schema.json"),
    (&["turbo.json"], "https://turborepo.com/schema.json"),
    (&["vercel.json"], "https://openapi.vercel.sh/vercel.json"),
    (
        &["renovate.json", ".renovaterc", ".renovaterc.json"],
        "https://docs.renovatebot.com/renovate-schema.json",
    ),
    (
        &["**/.github/workflows/*.{yml,yaml}"],
        "github-workflow.json",
    ),
    (&["**/.github/dependabot.{yml,yaml}"], "dependabot-2.0.json"),
    (&["action.{yml,yaml}"], "github-action.json"),
    (&[".pre-commit-config.{yml,yaml}"], "pre-commit-config.json"),
    (&["Chart.yaml"], "chart.json"),
    (&["kustomization.{yml,yaml}"], "kustomization.json"),
    (
        &[".gitlab-ci.{yml,yaml}", "*.gitlab-ci.{yml,yaml}"],
        "https://gitlab.com/gitlab-org/gitlab/-/raw/master/app/assets/javascripts/editor/schema/ci.json",
    ),
    (
        &[
            "compose.{yml,yaml}",
            "compose.*.{yml,yaml}",
            "docker-compose.{yml,yaml}",
            "docker-compose.*.{yml,yaml}",
        ],
        "https://raw.githubusercontent.com/compose-spec/compose-spec/main/schema/compose-spec.json",
    ),
];

/// The address a file names itself: the key `$schema` of its object.
pub fn named_in(tree: &Tree) -> Option<&str> {
    let schema = tree.get(tree.root()?, "$schema")?;
    tree.text(schema)
        .map(str::trim)
        .filter(|address| !address.is_empty())
}

/// The files known by their names, each with the address of its schema: what a person chooses from.
pub fn names() -> impl Iterator<Item = (String, String)> {
    BY_NAME.iter().map(|(patterns, address)| {
        // `package.json`, `compose.yml`, `.github/workflows`: the first pattern says it, as the name of a file.
        let name = patterns[0].trim_start_matches("**/");
        let name = match (name.split_once("/*"), name.split_once(".{")) {
            (Some((directory, _)), _) => directory.to_owned(),
            (None, Some((name, endings))) => {
                let first = endings.split([',', '}']).next().unwrap_or_default();
                format!("{name}.{first}")
            }
            (None, None) => name.to_owned(),
        };
        (name, whole(address))
    })
}

/// No schema, whatever the name of the file says.
pub const NONE: &str = "none";

/// What the person says of a file: lines such as `config/*.json = ./schemas/config.json`, the later one first. `Some`
/// of [`NONE`]: the file has no schema.
pub fn mapped<'a>(lines: &'a [String], path: &str) -> Option<&'a str> {
    let pairs = lines.iter().filter_map(|line| line.split_once('='));
    let mut pairs = pairs
        .map(|(pattern, address)| (pattern.trim(), address.trim()))
        .rev();
    let found = pairs.find(|(pattern, address)| {
        !pattern.is_empty() && !address.is_empty() && fits(pattern, path)
    });
    found.map(|(_, address)| address)
}

/// The lines with another schema for one file; `None`: its name says it again.
pub fn mapped_with(lines: &[String], path: &str, address: Option<&str>) -> Vec<String> {
    // With a slash the pattern is this very file.
    let own = format!("/{path}");
    let is_of_it = |line: &&String| {
        line.split_once('=')
            .is_some_and(|(pattern, _)| pattern.trim() == own)
    };
    let others = lines.iter().filter(|line| !is_of_it(line)).cloned();
    others
        .chain(address.map(|address| format!("{own} = {address}")))
        .collect()
}

/// The end of an address, for a person: `package.json`.
pub fn short(address: &str) -> &str {
    let address = address.split(['#', '?']).next().unwrap_or(address);
    let mut names = address.trim_end_matches('/').rsplit('/');
    names
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(address)
}

/// The address for a file by its name, or by what is in it: a file of Kubernetes and one of OpenAPI may have any name.
pub fn of_file(path: &str, tree: &Tree) -> Option<String> {
    let known = BY_NAME
        .iter()
        .find(|(patterns, _)| patterns.iter().any(|own| fits(own, path)));
    if let Some((_, address)) = known {
        return Some(whole(address));
    }
    of_the_content(tree)
}

fn whole(address: &str) -> String {
    match address.contains("://") {
        true => address.to_owned(),
        false => format!("{STORE}{address}"),
    }
}

fn of_the_content(tree: &Tree) -> Option<String> {
    let root = tree.root()?;
    let text = |key: &str| {
        let value = tree.get(root, key)?;
        match &tree.nodes[value].value {
            Value::Text(text) => Some(text.clone()),
            // `swagger: 2.0` without quotes is a number of YAML.
            Value::Number(number) => Some(format!("{number:.1}")),
            _ => None,
        }
    };
    if let Some(version) = text("openapi") {
        return Some(match version.starts_with("3.1") {
            true => "https://spec.openapis.org/oas/3.1/schema/2022-10-07".to_owned(),
            false => "https://spec.openapis.org/oas/3.0/schema/2021-09-28".to_owned(),
        });
    }
    if text("swagger").is_some_and(|version| version == "2.0") {
        return Some(whole("swagger-2.0.json"));
    }
    let (group, kind) = (text("apiVersion")?, text("kind")?);
    kubernetes(&group, &kind)
}

/// The schema of a kind of Kubernetes itself: `apps/v1` and `Deployment`. The kinds that others add are in no list.
fn kubernetes(group: &str, kind: &str) -> Option<String> {
    let (group, version) = match group.split_once('/') {
        Some((group, version)) => (Some(group), version),
        None => (None, group),
    };
    let is_a_word =
        |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_alphanumeric());
    let group = match group {
        None => String::new(),
        // `networking.k8s.io` is `networking` there.
        Some(group) => {
            let (own, rest) = group.split_once('.').unwrap_or((group, ""));
            let is_of_kubernetes =
                rest.is_empty() || rest == "k8s.io" || rest == "authorization.k8s.io";
            if !is_of_kubernetes || !is_a_word(own) {
                return None;
            }
            format!("{own}-")
        }
    };
    if !is_a_word(kind) || !is_a_word(version) {
        return None;
    }
    let kind = kind.to_ascii_lowercase();
    Some(format!(
        "https://raw.githubusercontent.com/yannh/kubernetes-json-schema/master/master-standalone/{kind}-{group}{version}.json"
    ))
}

/// The list of the Schema Store, read.
#[derive(Clone, Debug, Default)]
pub struct Catalog(Vec<(Vec<String>, String)>);

impl Catalog {
    pub fn read(document: &Json) -> Self {
        let schemas = document.get("schemas").and_then(Json::as_array);
        let schemas = schemas.into_iter().flatten().filter_map(|schema| {
            let files = schema.get("fileMatch")?.as_array()?.iter();
            let files: Vec<String> = files
                .filter_map(|file| file.as_str())
                // What a schema leaves out is left to the others.
                .filter(|file| !file.starts_with('!'))
                .map(str::to_owned)
                .collect();
            let address = schema.get("url")?.as_str()?.to_owned();
            (!files.is_empty()).then_some((files, address))
        });
        Self(schemas.collect())
    }

    pub fn of_file(&self, path: &str) -> Option<&str> {
        let mut known = self.0.iter();
        let found = known.find(|(files, _)| files.iter().any(|file| fits(file, path)));
        found.map(|(_, address)| address.as_str())
    }
}

/// Whether a path is of a pattern: `*` is any letters of a name, `**` is any directories, `?` is a letter, `{a,b}` is one
/// of them. A pattern without a `/` is about the name of the file only.
pub fn fits(pattern: &str, path: &str) -> bool {
    if let Some(open) = pattern.find('{')
        && let Some(close) = pattern[open..].find('}')
    {
        let (before, after) = (&pattern[..open], &pattern[open + close + 1..]);
        let mut choices = pattern[open + 1..open + close].split(',');
        return choices.any(|choice| fits(&format!("{before}{choice}{after}"), path));
    }
    let path = path.trim_start_matches('/');
    let pattern = pattern.strip_prefix("./").unwrap_or(pattern);
    if !pattern.contains('/') {
        return fits_name(pattern, path.rsplit('/').next().unwrap_or(path));
    }
    let names: Vec<&str> = pattern.trim_start_matches('/').split('/').collect();
    let path: Vec<&str> = path.split('/').collect();
    fits_names(&names, &path)
}

fn fits_names(pattern: &[&str], path: &[&str]) -> bool {
    match (pattern, path) {
        ([], []) => true,
        (["**", rest @ ..], _) => (0..=path.len()).any(|taken| fits_names(rest, &path[taken..])),
        ([own, rest @ ..], [name, others @ ..]) => fits_name(own, name) && fits_names(rest, others),
        _ => false,
    }
}

fn fits_name(pattern: &str, name: &str) -> bool {
    let mut signs = pattern.chars();
    match signs.next() {
        None => name.is_empty(),
        Some('*') => {
            let rest = signs.as_str();
            let mut ends = name.char_indices().map(|(at, _)| at).chain([name.len()]);
            ends.any(|at| fits_name(rest, &name[at..]))
        }
        Some(sign) => {
            let mut letters = name.chars();
            let letter = letters.next();
            let is_it = letter.is_some_and(|letter| sign == '?' || letter == sign);
            is_it && fits_name(signs.as_str(), letters.as_str())
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{super::json::parse, *};

    fn of(path: &str, text: &str) -> Option<String> {
        of_file(path, &parse(text, true).tree)
    }

    /// LG-062, LG-064: the files that every project has are known by their names, the others by what is in them.
    #[test]
    fn l3_lg062_the_schema_of_a_file() {
        let store = |name: &str| Some(format!("https://json.schemastore.org/{name}"));
        for (path, wanted) in [
            ("package.json", store("package.json")),
            ("packages/a/package.json", store("package.json")),
            ("tsconfig.build.json", store("tsconfig.json")),
            (".eslintrc", store("eslintrc.json")),
            (".eslintrc.yml", store("eslintrc.json")),
            (".github/workflows/ci.yml", store("github-workflow.json")),
            (
                "sub/.github/workflows/ci.yaml",
                store("github-workflow.json"),
            ),
            (".github/ci.yml", None),
            ("my-package.json", None),
        ] {
            assert_eq!(of(path, "{}"), wanted, "{path}");
        }
        for (path, host) in [
            (".gitlab-ci.yml", "gitlab.com"),
            ("ci/build.gitlab-ci.yml", "gitlab.com"),
            ("docker-compose.override.yaml", "compose-spec"),
            ("compose.yaml", "compose-spec"),
        ] {
            assert!(
                of(path, "{}").is_some_and(|found| found.contains(host)),
                "{path}"
            );
        }
        let in_kubernetes = |group: &str, kind: &str| {
            let text = json!({"apiVersion": group, "kind": kind}).to_string();
            let found = of("a.yaml", &text)?;
            Some(found.rsplit('/').next().unwrap_or_default().to_owned())
        };
        let name = |name: &str| Some(name.to_owned());
        assert_eq!(in_kubernetes("v1", "Service"), name("service-v1.json"));
        assert_eq!(
            in_kubernetes("apps/v1", "Deployment"),
            name("deployment-apps-v1.json")
        );
        assert_eq!(
            in_kubernetes("networking.k8s.io/v1", "Ingress"),
            name("ingress-networking-v1.json")
        );
        assert_eq!(in_kubernetes("traefik.io/v1", "IngressRoute"), None);
        assert_eq!(in_kubernetes("v1", "../../x"), None);
        for (text, part) in [
            ("{\"openapi\": \"3.1.0\"}", "oas/3.1/"),
            ("{\"openapi\": \"3.0.3\"}", "oas/3.0/"),
            ("{\"swagger\": \"2.0\"}", "swagger-2.0"),
            ("{\"swagger\": 2.0}", "swagger-2.0"),
        ] {
            assert!(
                of("a.json", text).is_some_and(|found| found.contains(part)),
                "{text}"
            );
        }
        let own = parse("{\"$schema\": \" ./a.json \"}", false).tree;
        assert_eq!(named_in(&own), Some("./a.json"));
        assert_eq!(named_in(&parse("[1]", false).tree), None);
    }

    #[test]
    fn l3_lg062_the_list_of_the_schema_store() {
        let list = json!({"schemas": [
            {"name": "none", "url": "https://a/none.json"},
            {"fileMatch": ["!no.foo.json", "*.foo.json", "**/deep/*.json"], "url": "https://a/foo.json"},
        ]});
        let catalog = Catalog::read(&list);
        assert_eq!(catalog.of_file("x/a.foo.json"), Some("https://a/foo.json"));
        assert_eq!(catalog.of_file("x/deep/b.json"), Some("https://a/foo.json"));
        assert_eq!(catalog.of_file("x/b.json"), None);
        assert_eq!(Catalog::read(&json!([])).of_file("a.foo.json"), None);
    }

    #[test]
    fn l3_lg062_the_patterns_of_paths() {
        for (pattern, path, is) in [
            ("*.json", "a/b.json", true),
            ("a.{yml,yaml}", "a.yaml", true),
            ("a.{yml,yaml}", "a.json", false),
            ("**/a/*.json", "a/b.json", true),
            ("**/a/*.json", "x/y/a/b.json", true),
            ("a/*.json", "x/a/b.json", false),
            ("a/**/b.json", "a/b.json", true),
            ("./a/b.json", "a/b.json", true),
            (".github/x.yml", ".github/x.yml", true),
            ("/a/b.json", "a/b.json", true),
            ("a?.json", "ab.json", true),
            ("a?.json", "a.json", false),
        ] {
            assert_eq!(fits(pattern, path), is, "{pattern} {path}");
        }
    }

    /// LG-063: the person says which schema a file has, or that it has none.
    #[test]
    fn l22_lg063_the_schemas_of_the_person() {
        let lines = [
            "config/*.json = ./a.json",
            "broken",
            "config/b.json=none",
            " = x",
            "*.yaml = https://a/b.json",
        ];
        let lines = lines.map(str::to_owned);
        assert_eq!(mapped(&lines, "config/a.json"), Some("./a.json"));
        assert_eq!(mapped(&lines, "config/b.json"), Some(NONE));
        assert_eq!(mapped(&lines, "x/y.yaml"), Some("https://a/b.json"));
        assert_eq!(mapped(&lines, "a.json"), None);
        let one = mapped_with(&[], "a.json", Some("b.json"));
        assert_eq!(one, ["/a.json = b.json"]);
        assert_eq!(mapped(&one, "a.json"), Some("b.json"));
        assert_eq!(mapped(&one, "x/a.json"), None);
        assert_eq!(mapped_with(&one, "a.json", Some(NONE)), ["/a.json = none"]);
        assert_eq!(mapped_with(&one, "a.json", None), [""; 0]);
        assert_eq!(short("https://a.b/c/d.json#/e"), "d.json");
        for known in [
            "package.json",
            "compose.yml",
            ".mocharc.json",
            ".github/workflows",
        ] {
            assert!(names().any(|(name, _)| name == known), "{known}");
        }
        assert!(names().all(|(name, _)| !name.contains(['{', '*']) || name.starts_with("*.")));
    }
}
