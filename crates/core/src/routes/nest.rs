//! NestJS: `@Controller('users')` with `@Get(':id')` over its methods, and the messages of a service without HTTP.

use super::{
    FileRoutes, Framework, Route, Source, joined, member,
    scan::{Kind, Token, closing, inside},
};

/// The decorators of a method with what a person reads for them.
const METHODS: [(&str, &str); 13] = [
    ("Get", "GET"),
    ("Post", "POST"),
    ("Put", "PUT"),
    ("Patch", "PATCH"),
    ("Delete", "DELETE"),
    ("Head", "HEAD"),
    ("Options", "OPTIONS"),
    ("Search", "SEARCH"),
    ("All", "ANY"),
    // The events of a server come as the answer to a GET.
    ("Sse", "GET"),
    ("MessagePattern", "MESSAGE"),
    ("EventPattern", "EVENT"),
    ("GrpcMethod", "GRPC"),
];
/// The ones whose text is a name and no path.
const NAMES: [&str; 3] = ["MESSAGE", "EVENT", "GRPC"];
/// Before the name of a method.
const MODIFIERS: [&str; 6] = [
    "public",
    "private",
    "protected",
    "static",
    "async",
    "override",
];

/// `@Name(…)`: the name, the bracket if there is one, and the token after it.
struct Decorator<'t, 'a> {
    name: &'a str,
    arguments: Vec<&'t [Token<'a>]>,
    end: usize,
}

fn decorator<'t, 'a>(tokens: &'t [Token<'a>], at: usize) -> Option<Decorator<'t, 'a>> {
    let name = tokens.get(at + 1).filter(|name| name.kind == Kind::Name)?;
    if !tokens[at].is('@') {
        return None;
    }
    let has_arguments = tokens.get(at + 2).is_some_and(|token| token.is('('));
    Some(Decorator {
        name: name.text,
        arguments: match has_arguments {
            true => inside(tokens, at + 2),
            false => Vec::new(),
        },
        end: match has_arguments {
            true => closing(tokens, at + 2) + 1,
            false => at + 2,
        },
    })
}

pub(super) fn read(source: &Source<'_>, file: &mut FileRoutes) {
    let tokens = &source.tokens;
    let mut at = 0;
    while at < tokens.len() {
        if tokens[at].is_name("setGlobalPrefix") && follows_a_dot(tokens, at) {
            let arguments = call(tokens, at);
            file.prefix = arguments.first().map(|argument| source.text_of(argument));
        } else if tokens[at].is_name("enableVersioning") && follows_a_dot(tokens, at) {
            // The version is in a header or in the type of the content when the options say so.
            let options = call(tokens, at).first().copied();
            let kind = options.filter(|options| options.first().is_some_and(|it| it.is('{')));
            let kind = kind.and_then(|options| member(options, "type"));
            let kind = kind.and_then(|kind| kind.last());
            file.has_versions = kind.is_none_or(|kind| kind.is_name("URI"));
        } else if let Some(controller) =
            decorator(tokens, at).filter(|found| found.name == "Controller")
        {
            at = class(source, &controller, file);
            continue;
        }
        at += 1;
    }
}

/// Whether what stands beside the method is the name of a message and no path.
pub(super) fn is_a_message(method: &str) -> bool {
    NAMES.contains(&method)
}

impl Source<'_> {
    /// The paths of a method; a message may have an object for a name: `{ cmd: 'sum' }`.
    fn paths_or_pattern(&self, method: &str, argument: Option<&[Token<'_>]>) -> Vec<String> {
        match argument {
            Some([first, .., last]) if is_a_message(method) && first.is('{') => {
                vec![self.text[first.start..last.end()].to_owned()]
            }
            _ => self.paths(argument),
        }
    }
}

fn follows_a_dot(tokens: &[Token<'_>], at: usize) -> bool {
    at > 0 && tokens[at - 1].is('.')
}

/// The arguments of the call whose name is at `at`.
fn call<'t, 'a>(tokens: &'t [Token<'a>], at: usize) -> Vec<&'t [Token<'a>]> {
    match tokens.get(at + 1).is_some_and(|token| token.is('(')) {
        true => inside(tokens, at + 1),
        false => Vec::new(),
    }
}

/// Reads the class after `@Controller(…)`. Where to go on.
fn class(source: &Source<'_>, controller: &Decorator<'_, '_>, file: &mut FileRoutes) -> usize {
    let tokens = &source.tokens;
    let argument = controller.arguments.first().copied();
    let prefixes = source.paths(argument);
    let options = argument.filter(|argument| argument.first().is_some_and(|it| it.is('{')));
    let version = options.and_then(|options| member(options, "version"));
    let version = version.map(|version| source.text_of(version));
    // The other decorators of the class, `export default abstract`.
    let mut at = controller.end;
    while let Some(token) = tokens.get(at).filter(|token| !token.is_name("class")) {
        let other = decorator(tokens, at);
        if other.is_none() && token.kind != Kind::Name {
            return at;
        }
        at = other.map_or(at + 1, |other| other.end);
    }
    let name = tokens.get(at + 1).filter(|name| name.kind == Kind::Name);
    let name = name.map(|name| name.text.to_owned());
    let Some(open) = (at..tokens.len()).find(|&at| tokens[at].is('{')) else {
        return tokens.len();
    };
    let end = closing(tokens, open);
    at = open + 1;
    while at < end {
        if let Some(first) = decorator(tokens, at) {
            at = member_of(
                source,
                first,
                &prefixes,
                name.as_ref(),
                version.as_ref(),
                file,
            );
        } else if matches!(tokens[at].kind, Kind::Sign('(' | '[' | '{')) {
            // A body, or the parameters with decorators of their own: `@Query()` is no route.
            at = closing(tokens, at) + 1;
        } else {
            at += 1;
        }
    }
    end + 1
}

/// Reads the decorators of one member, and the member itself up to its name. Where to go on.
fn member_of(
    source: &Source<'_>,
    first: Decorator<'_, '_>,
    prefixes: &[String],
    owner: Option<&String>,
    version: Option<&String>,
    file: &mut FileRoutes,
) -> usize {
    let tokens = &source.tokens;
    let mut routes: Vec<(&str, Vec<String>)> = Vec::new();
    let mut own_version = version.cloned();
    let mut next = Some(first);
    let mut at = 0;
    while let Some(decorator_) = next {
        let argument = decorator_.arguments.first().copied();
        if decorator_.name == "Version" {
            own_version = argument.map(|argument| source.text_of(argument));
        }
        let method = METHODS.iter().find(|(name, _)| *name == decorator_.name);
        if let Some((_, "GRPC")) = method {
            let parts = decorator_.arguments.iter().map(|part| source.text_of(part));
            routes.push(("GRPC", vec![parts.collect::<Vec<_>>().join("/")]));
        } else if let Some((_, method)) = method {
            routes.push((*method, source.paths_or_pattern(method, argument)));
        }
        at = decorator_.end;
        next = decorator(tokens, at);
    }
    let is_a_modifier = |token: &Token<'_>| MODIFIERS.iter().any(|name| token.is_name(name));
    while tokens.get(at).is_some_and(is_a_modifier) {
        at += 1;
    }
    let Some(handler) = tokens.get(at).filter(|name| name.kind == Kind::Name) else {
        return at;
    };
    for (method, paths) in routes {
        for path in paths {
            let whole: Vec<String> = match is_a_message(method) {
                true => vec![path],
                false => prefixes
                    .iter()
                    .map(|prefix| joined([prefix.as_str(), path.as_str()]))
                    .collect(),
            };
            file.routes.extend(whole.into_iter().map(|path| Route {
                method: method.to_owned(),
                path,
                framework: Framework::NestJs,
                handler: Some(handler.text.to_owned()),
                owner: owner.cloned(),
                version: own_version.clone().filter(|_| !is_a_message(method)),
                at: source.position(handler.start),
            }));
        }
    }
    at + 1
}

#[cfg(test)]
mod tests {
    use super::super::{endpoints, of_file};

    fn said(text: &str) -> Vec<String> {
        let routes = of_file("src/a.ts", text).routes.into_iter();
        routes
            .map(|route| {
                let handler = route.handler.unwrap_or_default();
                format!(
                    "{} {} {handler} {}",
                    route.method, route.path, route.at.line
                )
            })
            .collect()
    }

    /// R29, NV-192: the routes of a controller of NestJS with the path of the class before them; the decorators of the
    /// parameters, of the comments and of other classes are none.
    #[test]
    fn r29_nv192_the_methods_of_a_controller() {
        let text = "\
import { Controller, Get, Post, Query } from '@nestjs/common';
@UseGuards(AuthGuard('jwt'))
@Controller('users')
@ApiTags('users')
export class UsersController {
  constructor(private readonly users: UsersService) {}

  @Get()
  list(@Query('page') page: number, @Query() all: Filter) { return this.users.list({ page }); }

  // @Get('old')
  @HttpCode(200)
  @Post('/:id/block/')
  @ApiOkResponse({ type: User })
  public async block(@Param('id') id: string): Promise<User> {
    const get = this.users.Get('x');
  }

  @Get(['me', `self`])
  me() {}
}

@Injectable()
export class Other {
  @Get('not')
  a() {}
}
";
        let expected = [
            "GET /users list 8",
            "POST /users/:id/block block 14",
            "GET /users/me me 19",
            "GET /users/self me 19",
        ];
        assert_eq!(said(text), expected);
        let route = of_file("src/a.ts", text).routes.remove(0);
        assert_eq!(route.owner.as_deref(), Some("UsersController"));
        assert_eq!(route.at.character, 2);
    }

    /// R29: several paths of a class, a constant of the file and one of another, a class without a path.
    #[test]
    fn r29_nv192_the_paths_of_a_controller() {
        let text = "\
const PATH = 'orders';
@Controller([PATH, 'old-orders'])
class A { @Delete(':id') remove() {} }
@Controller({ path: ROUTES.shop, version: '2' })
class B { @All('*') any() {} }
@Controller()
class C { @Sse('events') events() {} }
";
        let expected = [
            "DELETE /orders/:id remove 2",
            "DELETE /old-orders/:id remove 2",
            "ANY /{ROUTES.shop}/* any 4",
            "GET /events events 6",
        ];
        assert_eq!(said(text), expected);
    }

    /// R29: the messages of a service have names and no paths, and no prefix comes before them.
    #[test]
    fn r29_nv192_the_messages_of_a_service() {
        let text = "\
@Controller('x')
class A {
  @MessagePattern('orders.create') create() {}
  @EventPattern({ cmd: 'paid' }) paid() {}
  @GrpcMethod('Orders', 'Find') find() {}
}
";
        let expected = [
            "MESSAGE orders.create create 2",
            "EVENT { cmd: 'paid' } paid 3",
            "GRPC Orders/Find find 4",
        ];
        assert_eq!(said(text), expected);
    }

    /// R29: the prefix and the versions that the file of the start gives go before the routes of the other files.
    #[test]
    fn r29_nv192_the_prefix_of_the_application() {
        let main =
            "app.setGlobalPrefix('api');\napp.enableVersioning({ type: VersioningType.URI });";
        let users = "\
@Controller({ path: 'users', version: '1' })
class A { @Get() a() {} @Version('2') @Get() b() {} }
@Controller('plain')
class B { @Get() c() {} @EventPattern('x') d() {} }
";
        let paths = |main: &str| -> Vec<String> {
            let files = [("src/main.ts", main), ("src/users.ts", users)];
            let files = files.map(|(path, text)| (path.to_owned(), of_file(path, text)));
            let all = endpoints(&files.into_iter().collect()).into_iter();
            all.map(|endpoint| endpoint.path).collect()
        };
        let whole = ["/api/v1/users", "/api/v2/users", "/api/plain", "x"];
        assert_eq!(paths(main), whole);
        let by_header = main.replace("URI", "HEADER");
        assert_eq!(
            paths(&by_header),
            ["/api/users", "/api/users", "/api/plain", "x"]
        );
        for of_the_path in ["", "{ defaultVersion: '1' }"] {
            let main = main.replace("{ type: VersioningType.URI }", of_the_path);
            assert_eq!(paths(&main), whole, "{main}");
        }
        // A function with this name is not the one of the application.
        let own = main.replace("app.enableVersioning", "enableVersioning");
        assert_eq!(paths(&own), paths(&by_header));
    }
}
