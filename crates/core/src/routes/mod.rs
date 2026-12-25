//! The routes of the servers of a project (R29, RN-106, NV-192, LG-043, docs/decisions/0205), out of the text of its files:
//! the decorators of NestJS, the calls of Express, Fastify, Hono and Koa, the files of Next.js. A file says its own part
//! ([`of_file`]); a prefix that another file gives is put before it when all of them are known ([`endpoints`]). Nothing
//! is run, so what a program makes up while it starts is not known: it stays as it is in the code, in braces.

mod calls;
mod nest;
mod next;
mod project;
mod scan;

use crate::api::{positions, text::Position};
use scan::{Kind, Token, inside};

pub use project::{Endpoint, endpoints, request_of};

/// Who answers a route.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Framework {
    NestJs,
    Express,
    Fastify,
    Hono,
    Koa,
    NextJs,
}

impl Framework {
    pub const ALL: [Self; 6] = [
        Self::NestJs,
        Self::Express,
        Self::Fastify,
        Self::Hono,
        Self::Koa,
        Self::NextJs,
    ];

    /// The name it has itself, in every language.
    pub fn name(self) -> &'static str {
        match self {
            Self::NestJs => "NestJS",
            Self::Express => "Express",
            Self::Fastify => "Fastify",
            Self::Hono => "Hono",
            Self::Koa => "Koa",
            Self::NextJs => "Next.js",
        }
    }
}

/// A route as its file says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    /// `GET`; `ANY` for every method; `MESSAGE` and `EVENT` of a NestJS service without HTTP.
    pub method: String,
    /// From the beginning of what the file knows: with the path of its controller.
    pub path: String,
    pub framework: Framework,
    /// The function that answers, if it has a name.
    pub handler: Option<String>,
    /// The class of a controller, or the variable with the router.
    pub owner: Option<String>,
    /// The version of a controller of NestJS or of its method.
    version: Option<String>,
    /// Where it is said.
    pub at: Position,
}

/// Requests under a prefix go to another router: `app.use('/api', users)`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Mount {
    /// The router that sends them on.
    on: String,
    prefix: String,
    router: String,
}

/// What a file says of the routes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileRoutes {
    pub routes: Vec<Route>,
    mounts: Vec<Mount>,
    /// The names that come from other files of the project, with the file as the import says it.
    imports: Vec<(String, String)>,
    /// `setGlobalPrefix('api')` of NestJS.
    prefix: Option<String>,
    /// `enableVersioning()` of NestJS that puts the version into the path.
    has_versions: bool,
}

impl FileRoutes {
    /// Whether the file says nothing of any route.
    pub fn is_empty(&self) -> bool {
        self.routes.is_empty()
            && self.mounts.is_empty()
            && self.prefix.is_none()
            && !self.has_versions
    }
}

/// The lines that a file with something of a route has: a regular expression for the search in the project.
pub const LINES: &str = r"@Controller\s*\(|\b(setGlobalPrefix|enableVersioning)\s*\(|['\x22](express|fastify|hono|@hono/zod-openapi|koa-router|@koa/router)['\x22]|\bexport\s+(async\s+)?(function|const)\s+(GET|POST|PUT|PATCH|DELETE|HEAD|OPTIONS)\b|\bas\s+(GET|POST|PUT|PATCH|DELETE)\b|\bexport\s+default\b.*\b(handler|req)\b";
/// The files that may have one.
pub const FILES: [&str; 6] = ["*.ts", "*.tsx", "*.mts", "*.js", "*.mjs", "*.cjs"];

/// What a file says. `path`: from the root of the project, with `/`.
pub fn of_file(path: &str, text: &str) -> FileRoutes {
    let mut file = FileRoutes::default();
    // Not a line of anybody's program.
    if path.ends_with(".d.ts") {
        return file;
    }
    let source = Source {
        text,
        tokens: scan::tokens(text),
    };
    nest::read(&source, &mut file);
    calls::read(&source, &mut file);
    next::read(path, &source, &mut file);
    file.routes.sort_by_key(|route| route.at);
    file
}

/// A text with its tokens.
struct Source<'a> {
    text: &'a str,
    tokens: Vec<Token<'a>>,
}

impl Source<'_> {
    fn position(&self, offset: usize) -> Position {
        positions::position(self.text, offset)
    }

    /// The paths an argument names: one string, several in brackets, or `path` of an object. What the file does not say
    /// itself is in braces.
    fn paths(&self, argument: Option<&[Token<'_>]>) -> Vec<String> {
        let Some(argument) = argument else {
            return vec![String::new()];
        };
        match argument {
            [] => vec![String::new()],
            [first, ..] if first.is('[') => {
                let parts = inside(argument, 0).into_iter();
                parts.flat_map(|part| self.paths(Some(part))).collect()
            }
            [first, ..] if first.is('{') => self.paths(member(argument, "path")),
            _ => vec![self.text_of(argument)],
        }
    }

    /// What an expression says: a string, a constant of the file, or its own code in braces.
    fn text_of(&self, expression: &[Token<'_>]) -> String {
        match expression {
            [token] => match &token.kind {
                Kind::Text(said) => return said.clone(),
                Kind::Name => {
                    if let Some(said) = self.constant(token.text) {
                        return said;
                    }
                }
                _ => {}
            },
            // `'users' as const`.
            [token, as_, ..] if as_.is_name("as") => {
                if let Kind::Text(said) = &token.kind {
                    return said.clone();
                }
            }
            _ => {}
        }
        let (Some(first), Some(last)) = (expression.first(), expression.last()) else {
            return String::new();
        };
        let code = self.text[first.start..last.end()].split_whitespace();
        format!("{{{}}}", code.collect::<Vec<_>>().join(" "))
    }

    /// `const NAME = 'text'`.
    fn constant(&self, name: &str) -> Option<String> {
        let mut places = self.tokens.windows(4);
        places.find_map(|place| match place {
            [declares, own, equals, value]
                if declares.is_name("const") && own.is_name(name) && equals.is('=') =>
            {
                match &value.kind {
                    Kind::Text(said) => Some(said.clone()),
                    _ => None,
                }
            }
            _ => None,
        })
    }
}

/// The value of a member of an object that begins with its bracket: `path: 'users'`.
fn member<'t, 'a>(object: &'t [Token<'a>], name: &str) -> Option<&'t [Token<'a>]> {
    inside(object, 0).into_iter().find_map(|part| match part {
        [key, colon, value @ ..] if key.is_name(name) && colon.is(':') => Some(value),
        _ => None,
    })
}

/// Puts the parts of a path together: one slash between them, one before them, none at the end.
fn joined<'a>(parts: impl IntoIterator<Item = &'a str>) -> String {
    let mut whole = String::new();
    for part in parts {
        for piece in part.split('/').filter(|piece| !piece.is_empty()) {
            whole.push('/');
            whole.push_str(piece);
        }
    }
    match whole.is_empty() {
        true => "/".to_owned(),
        false => whole,
    }
}
