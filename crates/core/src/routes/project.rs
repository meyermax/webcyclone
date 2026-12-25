//! The routes of all the files together: a router and an application are often made in other files than the routes.

use std::collections::BTreeMap;

use super::{FileRoutes, Framework, Mount, Route, joined, nest::is_a_message};
use crate::api::text::Position;

/// A router may be used by a router of another file, so deep.
const DEEPEST: usize = 6;
/// What an import leaves out at the end of a file.
const ENDINGS: [&str; 6] = [".ts", ".tsx", ".mts", ".js", ".mjs", ".cjs"];

/// A route with its whole path, and where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub file: String,
    pub at: Position,
    pub method: String,
    pub path: String,
    pub framework: Framework,
    pub handler: Option<String>,
    pub owner: Option<String>,
}

type Files = BTreeMap<String, FileRoutes>;

/// A file `.http` with a request to a route (RN-106): the address of the server and the parts of the path that the route
/// gives a name are variables, and what is sent with a method that has a body is an empty object.
pub fn request_of(endpoint: &Endpoint) -> String {
    let mut names = Vec::new();
    let pieces = endpoint.path.split('/').skip(1).map(|piece| {
        let Some(name) = piece.strip_prefix(':') else {
            return piece.to_owned();
        };
        let name = name.trim_end_matches(|letter: char| !letter.is_alphanumeric());
        // `:id(\d+)` of Express.
        let name = name.split('(').next().unwrap_or(name);
        names.push(name.to_owned());
        format!("{{{{{name}}}}}")
    });
    let path = pieces.collect::<Vec<_>>().join("/");
    let method = match endpoint.method.as_str() {
        "ANY" => "GET",
        method => method,
    };
    let mut text = "@host = http://localhost:3000\n".to_owned();
    for name in names {
        text.push_str(&format!("@{name} = 1\n"));
    }
    text.push_str(&format!(
        "\n### {method} {}\n{method} {{{{host}}}}/{path}\n",
        endpoint.path
    ));
    if ["POST", "PUT", "PATCH"].contains(&method) {
        text.push_str("Content-Type: application/json\n\n{}\n");
    }
    text
}

/// Every route of the files, in the order of the files and of their text.
pub fn endpoints(files: &Files) -> Vec<Endpoint> {
    let mut all = Vec::new();
    for (path, file) in files {
        let start = start_of(files, path);
        for route in &file.routes {
            let prefixes = match (route.framework, &route.owner) {
                (Framework::NestJs, _) => vec![prefix_of_nest(route, start)],
                (_, Some(owner)) => prefixes(files, path, owner, DEEPEST),
                (_, None) => vec![String::new()],
            };
            all.extend(prefixes.into_iter().map(|prefix| Endpoint {
                file: path.clone(),
                at: route.at,
                method: route.method.clone(),
                path: match is_a_message(&route.method) {
                    true => route.path.clone(),
                    false => joined([prefix.as_str(), route.path.as_str()]),
                },
                framework: route.framework,
                handler: route.handler.clone(),
                owner: route.owner.clone(),
            }));
        }
    }
    all
}

/// The file that starts the application of NestJS a file is a part of: the nearest one of a repository with several.
fn start_of<'a>(files: &'a Files, path: &str) -> Option<&'a FileRoutes> {
    let starts = files.iter();
    let starts = starts.filter(|(_, file)| file.prefix.is_some() || file.has_versions);
    let starts: Vec<(&String, &FileRoutes)> = starts.collect();
    let together = |other: &str| {
        let (own, other) = (
            directory_of(path).split('/'),
            directory_of(other).split('/'),
        );
        let pairs = own.zip(other);
        pairs
            .take_while(|(one, two)| one == two && !one.is_empty())
            .count()
    };
    let near = starts.iter().map(|(other, file)| (together(other), *file));
    let near = near.max_by_key(|(together, _)| *together);
    near.filter(|(together, _)| *together > 0 || starts.len() == 1)
        .map(|(_, file)| file)
}

fn prefix_of_nest(route: &Route, start: Option<&FileRoutes>) -> String {
    let prefix = start.and_then(|start| start.prefix.as_deref());
    let has_versions = start.is_some_and(|start| start.has_versions);
    let version = route.version.as_ref().filter(|_| has_versions);
    let version = version.map(|version| format!("v{version}"));
    joined(prefix.into_iter().chain(version.as_deref()))
}

/// The paths a router is under: more than one when it is used more than once.
fn prefixes(files: &Files, path: &str, router: &str, depth: usize) -> Vec<String> {
    let none = vec![String::new()];
    let Some(file) = files.get(path).filter(|_| depth > 0) else {
        return none;
    };
    let mounts = |of: &'_ FileRoutes, is_it: &dyn Fn(&Mount) -> bool| -> Vec<Mount> {
        let mounts = of.mounts.iter().filter(|mount| is_it(mount));
        mounts.cloned().collect()
    };
    let own = mounts(file, &|mount| mount.router == router && mount.on != router);
    let mut found: Vec<(String, Mount)> = Vec::new();
    found.extend(own.into_iter().map(|mount| (path.to_owned(), mount)));
    if found.is_empty() {
        for (other, of) in files.iter().filter(|(other, _)| *other != path) {
            let is_it = |mount: &Mount| {
                let mut imports = of.imports.iter();
                imports.any(|(name, from)| *name == mount.router && is_the_file(from, other, path))
            };
            let theirs = mounts(of, &is_it).into_iter();
            found.extend(theirs.map(|mount| (other.clone(), mount)));
        }
    }
    let whole = found.iter().flat_map(|(at, mount)| {
        let above = prefixes(files, at, &mount.on, depth - 1).into_iter();
        above.map(|above| joined([above.as_str(), mount.prefix.as_str()]))
    });
    let whole: Vec<String> = whole.collect();
    match whole.is_empty() {
        true => none,
        false => whole,
    }
}

fn directory_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(directory, _)| directory)
}

/// Whether the import `from` in the file `other` is the file `path`.
fn is_the_file(from: &str, other: &str, path: &str) -> bool {
    let mut pieces: Vec<&str> = directory_of(other).split('/').collect();
    pieces.retain(|piece| !piece.is_empty());
    for piece in from.split('/') {
        match piece {
            "" | "." => {}
            ".." => {
                pieces.pop();
            }
            piece => pieces.push(piece),
        }
    }
    let wanted = pieces.join("/");
    let without_ending = |path: &str| {
        let ending = ENDINGS.iter().find_map(|ending| path.strip_suffix(ending));
        ending.unwrap_or(path).to_owned()
    };
    let own = without_ending(path);
    // `./users.js` is the file `users.ts` too.
    let wanted_name = without_ending(&wanted);
    own == wanted_name || own == wanted || own == joined([wanted.as_str(), "index"])[1..]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// R29: an import finds its file by any of its forms.
    #[test]
    fn r29_the_file_of_an_import() {
        let is_it = |from: &str| is_the_file(from, "src/app.ts", "src/users/index.ts");
        assert!(is_it("./users") && is_it("./users/index") && is_it("./users/index.js"));
        assert!(!is_it("./user") && !is_it("../users"));
        assert!(is_the_file("../b", "src/a/x.ts", "src/b.ts"));
        assert!(is_the_file("./b.routes", "x.ts", "b.routes.ts"));
    }

    /// R29, RN-106: the request to a route is one that the client reads, and only the address of the server is left to say.
    #[test]
    fn r29_rn106_the_request_of_a_route() {
        let text = "@Controller('users') class A { @Put(':id/pets/:pet') a() {} }";
        let files = Files::from([("a.ts".to_owned(), super::super::of_file("a.ts", text))]);
        let text = request_of(&endpoints(&files)[0]);
        let expected = "\
@host = http://localhost:3000
@id = 1
@pet = 1

### PUT /users/:id/pets/:pet
PUT {{host}}/users/{{id}}/pets/{{pet}}
Content-Type: application/json

{}
";
        assert_eq!(text, expected);
        let read = crate::http::parse(&text);
        assert_eq!((read.requests.len(), read.variables.len()), (1, 3));
        assert_eq!(read.requests[0].headers.len(), 1);
    }

    /// R29: a repository with two applications gives each route the prefix of its own one.
    #[test]
    fn r29_the_application_of_a_file() {
        let of = |path: &str, text: &str| (path.to_owned(), super::super::of_file(path, text));
        let controller = "@Controller('x') class A { @Get() a() {} }";
        let files = Files::from([
            of("apps/one/main.ts", "app.setGlobalPrefix('one');"),
            of("apps/one/src/a.ts", controller),
            of("apps/two/main.ts", "app.setGlobalPrefix('/two/');"),
            of("apps/two/src/a.ts", controller),
        ]);
        let paths = endpoints(&files).into_iter().map(|endpoint| endpoint.path);
        assert_eq!(paths.collect::<Vec<_>>(), ["/one/x", "/two/x"]);
    }
}
