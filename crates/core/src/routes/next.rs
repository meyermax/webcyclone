//! Next.js: the path of a route is the one of its file, `app/users/[id]/route.ts` and `pages/api/users.ts`.

use super::{
    FileRoutes, Framework, Route, Source, joined,
    scan::{Kind, Token},
};

const METHODS: [&str; 7] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];

pub(super) fn read(path: &str, source: &Source<'_>, file: &mut FileRoutes) {
    let pieces: Vec<&str> = path.split('/').collect();
    let Some((name, directories)) = pieces.split_last() else {
        return;
    };
    let stem = name.rsplit_once('.').map_or(*name, |(stem, _)| stem);
    let tokens = &source.tokens;
    let mut add = |method: &str, path: Vec<String>, at: &Token<'_>| {
        file.routes.push(Route {
            method: method.to_owned(),
            path: joined(path.iter().map(String::as_str)),
            framework: Framework::NextJs,
            handler: None,
            owner: None,
            version: None,
            at: source.position(at.start),
        });
    };
    if stem == "route"
        && let Some(app) = directories.iter().position(|directory| *directory == "app")
    {
        let of_the_path: Vec<String> = directories[app + 1..]
            .iter()
            // A group and a slot are no part of the address.
            .filter(|directory| !directory.starts_with(['(', '@']))
            .map(|directory| of_a_directory(directory))
            .collect();
        for method in exported(tokens) {
            add(method.text, of_the_path.clone(), method);
        }
    }
    let api = directories
        .windows(2)
        .position(|two| two == ["pages", "api"]);
    if let Some(pages) = api {
        let mut exports = tokens.windows(2);
        let default = exports.find(|two| two[0].is_name("export") && two[1].is_name("default"));
        if let Some([_, default]) = default {
            let last = Some(stem).filter(|stem| *stem != "index");
            let all = directories[pages + 1..].iter().copied().chain(last);
            add("ANY", all.map(of_a_directory).collect(), default);
        }
    }
}

/// The methods that a file exports: `export async function GET`, `export const GET =`, `export { handler as GET }`.
fn exported<'t, 'a>(tokens: &'t [Token<'a>]) -> Vec<&'t Token<'a>> {
    let methods = tokens.iter().enumerate().filter(|(at, token)| {
        let is_a_method = token.kind == Kind::Name && METHODS.contains(&token.text);
        is_a_method
            && match &tokens[..*at] {
                [.., export, declares] if declares.is_name("const") => export.is_name("export"),
                [.., export, async_, declares] if declares.is_name("function") => {
                    async_.is_name("export") || export.is_name("export") && async_.is_name("async")
                }
                [export, declares] => export.is_name("export") && declares.is_name("function"),
                [.., as_] => as_.is_name("as"),
                [] => false,
            }
    });
    methods.map(|(_, token)| token).collect()
}

/// `[id]` is `:id`, `[...rest]` is `:rest*`: as the other servers write it.
fn of_a_directory(name: &str) -> String {
    let inner = name.trim_start_matches('[').trim_end_matches(']');
    if inner == name {
        return name.to_owned();
    }
    match inner.strip_prefix("...") {
        Some(rest) => format!(":{rest}*"),
        None => format!(":{inner}"),
    }
}

#[cfg(test)]
mod tests {
    use super::super::of_file;

    fn said(path: &str, text: &str) -> Vec<String> {
        let routes = of_file(path, text).routes.into_iter();
        routes
            .map(|route| format!("{} {} {}", route.method, route.path, route.at.line))
            .collect()
    }

    /// R29, LG-043: the exported methods of a file `route.ts` under the path of its directories, and the files of
    /// `pages/api`; a file with another name has none.
    #[test]
    fn r29_lg043_the_files_of_next() {
        let text = "\
export const dynamic = 'force-dynamic';
export async function GET(request: Request) { return PATCH; }
export function POST() {}
const DELETE = 1;
export const PUT = handler;
export { handler as HEAD };
";
        let path = "apps/web/src/app/(shop)/users/[id]/[[...rest]]/route.ts";
        let at = "/users/:id/:rest*";
        let expected = [
            format!("GET {at} 1"),
            format!("POST {at} 2"),
            format!("PUT {at} 4"),
            format!("HEAD {at} 5"),
        ];
        assert_eq!(said(path, text), expected);
        assert!(said("src/app/users/page.tsx", text).is_empty());
        assert_eq!(
            said("app/route.js", "export function GET() {}"),
            ["GET / 0"]
        );
        let old = "export default function handler(req, res) {}";
        assert_eq!(
            said("pages/api/users/[id].ts", old),
            ["ANY /api/users/:id 0"]
        );
        assert_eq!(said("pages/api/index.ts", old), ["ANY /api 0"]);
        assert!(said("pages/about.tsx", old).is_empty());
    }
}
