//! The servers whose routes are calls: `router.get('/users', list)` of Express, Fastify, Hono and Koa. A file has them when
//! it imports one of these; the same call on another object is a request of a client.

use super::{
    FileRoutes, Framework, Mount, Route, Source, joined, member,
    scan::{Kind, Token, closing, inside},
};

const PACKAGES: [(&str, Framework); 6] = [
    ("express", Framework::Express),
    ("fastify", Framework::Fastify),
    ("hono", Framework::Hono),
    ("@hono/zod-openapi", Framework::Hono),
    ("koa-router", Framework::Koa),
    ("@koa/router", Framework::Koa),
];
const METHODS: [&str; 8] = [
    "get", "post", "put", "patch", "delete", "head", "options", "all",
];
/// What makes a router.
const MAKERS: [&str; 7] = [
    "express",
    "Router",
    "fastify",
    "Fastify",
    "Hono",
    "OpenAPIHono",
    "KoaRouter",
];
/// What a router is called that comes as an argument.
const USUAL: [&str; 6] = ["app", "router", "server", "fastify", "api", "routes"];

pub(super) fn read(source: &Source<'_>, file: &mut FileRoutes) {
    let tokens = &source.tokens;
    let Some(framework) = framework_of(tokens) else {
        return;
    };
    read_the_imports(tokens, file);
    let made = made(tokens);
    let is_a_router = |name: &str| USUAL.contains(&name) || made.contains(&name);
    for (at, place) in tokens.windows(4).enumerate() {
        let [router, dot, does, open] = place else {
            continue;
        };
        let is_a_call = router.kind == Kind::Name
            && dot.is('.')
            && does.kind == Kind::Name
            && open.is('(')
            && is_a_router(router.text);
        if !is_a_call {
            continue;
        }
        let call = Call {
            source,
            framework,
            router: router.text,
            open: at + 3,
            arguments: inside(tokens, at + 3),
        };
        match does.text {
            "route" => call.route(file),
            "use" | "register" => file.mounts.extend(call.mount()),
            name if METHODS.contains(&name) && call.arguments.len() > 1 => {
                let path = call.arguments[0];
                call.add(file, name, path, call.arguments.last().copied());
            }
            _ => {}
        }
    }
}

/// `from 'express'`, `import 'express'`, `require('express')`.
fn framework_of(tokens: &[Token<'_>]) -> Option<Framework> {
    tokens.iter().enumerate().find_map(|(at, token)| {
        let Kind::Text(said) = &token.kind else {
            return None;
        };
        let (_, framework) = PACKAGES.iter().find(|(name, _)| name == said)?;
        is_a_module(tokens, at).then_some(*framework)
    })
}

/// Whether a string names a module that the file takes something from.
fn is_a_module(tokens: &[Token<'_>], at: usize) -> bool {
    match tokens[..at] {
        [.., ref last] if last.is_name("from") || last.is_name("import") => true,
        [.., ref requires, ref open] => requires.is_name("require") && open.is('('),
        _ => false,
    }
}

/// The names that come from the other files of the project.
fn read_the_imports(tokens: &[Token<'_>], file: &mut FileRoutes) {
    for (at, token) in tokens.iter().enumerate() {
        let Kind::Text(said) = &token.kind else {
            continue;
        };
        if !said.starts_with('.') || !is_a_module(tokens, at) {
            continue;
        }
        // Back to `import` or to `const` of the same statement.
        let before = tokens[..at].iter().rev();
        let names = before
            .take_while(|token| {
                !["import", "const", "let", "var"]
                    .iter()
                    .any(|word| token.is_name(word))
                    && !token.is(';')
            })
            .filter(|token| token.kind == Kind::Name)
            .filter(|token| !["from", "as", "type", "require"].contains(&token.text));
        let names = names.map(|name| (name.text.to_owned(), said.clone()));
        file.imports.extend(names);
    }
}

/// The variables that a router was made for: `const users: Router = express.Router()`.
fn made<'a>(tokens: &[Token<'a>]) -> Vec<&'a str> {
    let makers = tokens.iter().enumerate().filter(|(at, token)| {
        let is_a_call = tokens
            .get(at + 1)
            .is_some_and(|next| next.is('(') || next.is('<'));
        token.kind == Kind::Name && MAKERS.contains(&token.text) && is_a_call
    });
    let names = makers.filter_map(|(at, _)| {
        // Back over `express.`, `new` and `await` to the sign of the assignment.
        let before = &tokens[..at];
        let words = before.iter().rev().take_while(|token| {
            token.is('.')
                || ["express", "new", "await"]
                    .iter()
                    .any(|word| token.is_name(word))
        });
        let before = &before[..at - words.count()];
        let (equals, before) = before.split_last()?;
        if !equals.is('=') {
            return None;
        }
        // The type may stand between the name and the sign.
        let declares = before.iter().rev().take(12).position(|token| {
            ["const", "let", "var"]
                .iter()
                .any(|word| token.is_name(word))
        })?;
        let name = before.get(before.len() - declares)?;
        (name.kind == Kind::Name).then_some(name.text)
    });
    names.collect()
}

struct Call<'t, 'a> {
    source: &'t Source<'a>,
    framework: Framework,
    router: &'a str,
    /// The bracket of the arguments.
    open: usize,
    arguments: Vec<&'t [Token<'a>]>,
}

impl<'t, 'a> Call<'t, 'a> {
    fn add(
        &self,
        file: &mut FileRoutes,
        method: &str,
        path: &[Token<'_>],
        handler: Option<&[Token<'_>]>,
    ) {
        let Some(first) = path.first() else {
            return;
        };
        for path in self.source.paths(Some(path)) {
            file.routes.push(Route {
                method: match method {
                    "all" => "ANY".to_owned(),
                    method => method.to_uppercase(),
                },
                path: joined([path.as_str()]),
                framework: self.framework,
                handler: handler.and_then(name_of),
                owner: Some(self.router.to_owned()),
                version: None,
                at: self.source.position(first.start),
            });
        }
    }

    /// `route('/users').get(list).post(make)` of Express, `route({ method, url, handler })` of Fastify,
    /// `route('/users', users)` of Hono.
    fn route(&self, file: &mut FileRoutes) {
        let tokens = &self.source.tokens;
        match self.arguments[..] {
            [options] if options.first().is_some_and(|first| first.is('{')) => {
                let path = member(options, "url").or_else(|| member(options, "path"));
                let (Some(path), Some(method)) = (path, member(options, "method")) else {
                    return;
                };
                for method in self.source.paths(Some(method)) {
                    self.add(file, &method, path, member(options, "handler"));
                }
            }
            [path] => {
                let mut at = closing(tokens, self.open) + 1;
                while let Some([dot, does, open]) = tokens.get(at..at + 3)
                    && dot.is('.')
                    && open.is('(')
                {
                    if METHODS.contains(&does.text) {
                        let arguments = inside(tokens, at + 2);
                        self.add(file, does.text, path, arguments.last().copied());
                    }
                    at = closing(tokens, at + 2) + 1;
                }
            }
            [..] => file.mounts.extend(self.mount()),
        }
    }

    /// `use('/users', check, users)`, `register(users, { prefix: '/users' })`.
    fn mount(&self) -> Option<Mount> {
        let options = self.arguments.iter().find_map(|argument| {
            let is_an_object = argument.first().is_some_and(|first| first.is('{'));
            is_an_object.then(|| member(argument, "prefix")).flatten()
        });
        let first = self.arguments.first().copied()?;
        let is_a_path = matches!(first.first()?.kind, Kind::Text(_));
        let prefix = options.or(is_a_path.then_some(first));
        let routers = self.arguments.iter().rev();
        // `users`, or `users.routes()` of Koa.
        let mut routers = routers.filter_map(|argument| argument.first());
        let router = routers.find(|first| first.kind == Kind::Name)?;
        Some(Mount {
            on: self.router.to_owned(),
            prefix: prefix.map_or_else(String::new, |prefix| self.source.text_of(prefix)),
            router: router.text.to_owned(),
        })
    }
}

/// `list` or `users.list`; a function that is written in the call has no name.
fn name_of(handler: &[Token<'_>]) -> Option<String> {
    let is_a_part = |token: &Token<'_>| token.kind == Kind::Name || token.is('.');
    let last = handler.last().filter(|_| handler.iter().all(is_a_part))?;
    (last.kind == Kind::Name).then(|| last.text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::super::{endpoints, of_file};

    fn said(files: &[(&str, &str)]) -> Vec<String> {
        let files = files.iter();
        let files = files.map(|(path, text)| ((*path).to_owned(), of_file(path, text)));
        let all = endpoints(&files.collect()).into_iter();
        all.map(|route| {
            let handler = route.handler.unwrap_or_default();
            format!(
                "{} {} {handler} {}",
                route.method, route.path, route.at.line
            )
        })
        .collect()
    }

    /// R29, RN-106: the calls of a router of Express; a setting that is read, a request of a client and a call on another
    /// object are no routes.
    #[test]
    fn r29_rn106_the_calls_of_a_router() {
        let text = "\
const express = require('express');
const users = express.Router();
const app = express();
app.get('title');
users.get('/', list);
users.post('/:id', check, users.controller.save);
app.use('/users', users);
app.route('/about').get((req, res) => res.send('x')).put(change);
app.all(['/a', '/b'], any);
client.get('/remote', {});
";
        let expected = [
            "GET /users list 4",
            "POST /users/:id save 5",
            "GET /about  7",
            "PUT /about change 7",
            "ANY /a any 8",
            "ANY /b any 8",
        ];
        assert_eq!(said(&[("a.js", text)]), expected);
        // Without the package it is a client.
        assert!(said(&[("a.js", "app.get('/x', y);")]).is_empty());
    }

    /// R29, RN-106: a router of another file is under the path it is used with, also through a file between them.
    #[test]
    fn r29_rn106_a_router_of_another_file() {
        let files = [
            (
                "src/app.ts",
                "import express from 'express';\nimport { api } from './api';\nconst app = express();\napp.use('/api', api);",
            ),
            (
                "src/api/index.ts",
                "import { Router } from 'express';\nimport usersRouter from './users.js';\nexport const api: Router = Router();\napi.use('/users', usersRouter);\napi.get('/health', ok);",
            ),
            (
                "src/api/users.ts",
                "import { Router } from 'express';\nconst router = Router();\nrouter.get('/:id', find);\nexport default router;",
            ),
        ];
        assert_eq!(
            said(&files),
            ["GET /api/health ok 4", "GET /api/users/:id find 2"]
        );
    }

    /// R29, RN-106: the same for Fastify, Hono and Koa.
    #[test]
    fn r29_rn106_the_other_servers() {
        let fastify = "\
import type { FastifyInstance } from 'fastify';
export async function routes(fastify: FastifyInstance) {
  fastify.get('/items', { schema }, async () => []);
  fastify.route({ method: ['GET', 'HEAD'], url: '/one', handler: one });
}
";
        let main = "import Fastify from 'fastify';\nimport { routes } from './routes';\nconst server = Fastify({ logger: true });\nserver.register(routes, { prefix: '/v1' });";
        let expected = [
            "GET /v1/items  2",
            "GET /v1/one one 3",
            "HEAD /v1/one one 3",
        ];
        assert_eq!(said(&[("main.ts", main), ("routes.ts", fastify)]), expected);
        let hono = "import { Hono } from 'hono';\nconst books = new Hono<Env>();\nbooks.get('/', list);\nconst app = new Hono();\napp.route('/books', books);";
        assert_eq!(said(&[("a.ts", hono)]), ["GET /books list 2"]);
        let koa = "import Router from '@koa/router';\nconst pets = new Router();\npets.delete('/pets/:id', drop);\napp.use(pets.routes());";
        assert_eq!(said(&[("a.ts", koa)]), ["DELETE /pets/:id drop 2"]);
    }
}
