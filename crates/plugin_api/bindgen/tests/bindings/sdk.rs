//! WIT to the handlers of the SDK in Rust (`crates/plugin_sdk/src/handlers.rs`, AG-12, docs/decisions/0126).
//!
//! The world exports every handler, and `wit-bindgen` wants an implementation of each. The SDK has them all: each
//! calls the handler that the plugin gave in `Handlers`, the Rust form of `export default { … }` of TypeScript, and
//! answers as the engine of JavaScript answers for a method the plugin does not have: an event is nothing to do
//! (`world::is_event`), anything else is `plugin.missing-handler`. A handler the contract gets is one more builder
//! method here, without a change of the SDK by hand (AR-2).
//!
//! The name of a method of the builder is the interface without `-handler` and the function, in snake case:
//! `command-handler.run` is `command_run`; when both are one word, it is that word: `search-handler.search` is
//! `search`.

use std::fmt::Write as _;

use wit_parser::InterfaceId;

use crate::{
    engine::{rust_type_in, split_result},
    generator::{format, snake, write_docs},
    world::{World, is_event, lower_camel},
};

const HEADER: &str = "\
//! Generated from `crates/plugin_api/wit` (AR-2) by `crates/plugin_api/bindgen/tests/bindings/sdk.rs`. Do not edit:
//! change the WIT files and run `sh scripts/update-plugin-api.sh`.
//!
//! The handlers of a plugin, each optional, and the exports of the world that call them.

use std::{future::Future, rc::Rc};

use crate::{Answer, Exports, Plugin, api, call};
";

/// One handler of the world.
pub(crate) struct Handler {
    /// `command-handler.run`, as the contract and the recordings name it.
    pub(crate) name: String,
    /// The first sentence of its text in the contract.
    pub(crate) summary: String,
    /// `commandHandler.run`, as the engine names the methods.
    pub(crate) method: String,
    /// `command_run`.
    pub(crate) builder: String,
    /// `run`.
    function: String,
    /// `command_handler`.
    interface: String,
    pub(crate) params: Vec<(String, String)>,
    pub(crate) ok: String,
    pub(crate) is_event: bool,
    docs: String,
}

pub(crate) fn handlers(world: &World) -> Vec<Handler> {
    let mut handlers = Vec::new();
    for &interface in &world.exports {
        handlers.extend(of_interface(world, interface));
    }
    handlers
}

fn of_interface(world: &World, interface: InterfaceId) -> Vec<Handler> {
    let name = world.name(interface);
    let short = name.strip_suffix("-handler").unwrap_or(name);
    let mut handlers = Vec::new();
    for (function_name, function, is_async) in world.functions(interface) {
        assert!(
            is_async,
            "{name}.{function_name}: a handler is an async func"
        );
        let (ok, is_result) = split_result(world, function);
        assert!(
            is_result,
            "{name}.{function_name}: a handler returns result<…, api-error>"
        );
        let builder = match short == function_name {
            true => snake(short),
            false => format!("{}_{}", snake(short), snake(function_name)),
        };
        let params = function
            .params
            .iter()
            .map(|param| (snake(&param.name), rust_type_in(world, &param.ty, "api")))
            .collect();
        let mut docs = String::new();
        write_docs("    ///", &function.docs, &mut docs);
        handlers.push(Handler {
            name: format!("{name}.{function_name}"),
            summary: first_sentence(function.docs.contents.as_deref().unwrap_or_default()),
            method: format!("{}.{}", lower_camel(name), lower_camel(function_name)),
            builder,
            function: snake(function_name),
            interface: snake(name),
            params,
            ok: ok.map_or("()".to_owned(), |ty| rust_type_in(world, ty, "api")),
            is_event: is_event(function_name, ok),
            docs,
        });
    }
    handlers
}

/// The source of `handlers.rs` of the SDK, formatted.
pub fn generate(world: &World) -> String {
    let handlers = handlers(world);
    let mut source = HEADER.to_owned();
    writeln!(
        source,
        "\n/// The version of the contract the SDK is made for. The host loads a module of this version only: one of \
         another\n/// version is refused with `port.other-contract`, and the plugin is ported again.\n\
         pub const API_VERSION: &str = \"{}\";\n",
        world.version()
    )
    .unwrap();

    writeln!(
        source,
        "/// The handlers of a plugin, each optional: the Rust form of the methods of `export default {{ … }}` of \
         TypeScript.\n\
         /// [`Plugin::activate`] gives them: `Handlers::new().command_run(run).tool_window_list_items(items)`.\n\
         ///\n\
         /// A handler is a function of the arguments of the contract that returns a future of `Result<T, ApiError>`, \
         such as\n\
         /// an `async fn`. The host calls only the handlers the contributions of `plugin.toml` need; one they need \
         and the\n\
         /// plugin does not give ends with `plugin.missing-handler`, and an event the plugin does not listen to is \
         nothing.\n\
         #[derive(Default)]\npub struct Handlers {{"
    )
    .unwrap();
    for handler in &handlers {
        let types: Vec<&str> = handler.params.iter().map(|(_, ty)| ty.as_str()).collect();
        writeln!(
            source,
            "    {}: Option<Rc<dyn Fn({}) -> Answer<{}>>>,",
            handler.builder,
            types.join(", "),
            handler.ok
        )
        .unwrap();
    }
    writeln!(source, "}}\n").unwrap();

    writeln!(source, "impl Handlers {{").unwrap();
    writeln!(
        source,
        "    /// No handler: a plugin that only does something at its top level.\n    \
         pub fn new() -> Self {{\n        Self::default()\n    }}\n"
    )
    .unwrap();
    writeln!(
        source,
        "    /// The methods it has, as the engine of JavaScript names them: `commandHandler.run`. The host compares \
         them with\n    /// what the contributions of `plugin.toml` need.\n    \
         pub fn methods(&self) -> Vec<String> {{\n        let mut methods = Vec::new();"
    )
    .unwrap();
    for handler in &handlers {
        writeln!(
            source,
            "        if self.{}.is_some() {{ methods.push(\"{}\".to_owned()); }}",
            handler.builder, handler.method
        )
        .unwrap();
    }
    writeln!(source, "        methods\n    }}\n").unwrap();
    for handler in &handlers {
        let types: Vec<&str> = handler.params.iter().map(|(_, ty)| ty.as_str()).collect();
        let names: Vec<&str> = handler
            .params
            .iter()
            .map(|(name, _)| name.as_str())
            .collect();
        source.push_str(&handler.docs);
        writeln!(source, "    ///").unwrap();
        let absent = match handler.is_event {
            true => "without it the plugin does not listen",
            false => "without it a call ends with `plugin.missing-handler`",
        };
        writeln!(
            source,
            "    /// The method `{}` of `export default` in TypeScript; {absent}.",
            handler.method
        )
        .unwrap();
        writeln!(
            source,
            "    pub fn {}<F, R>(mut self, handler: F) -> Self\n    where\n        F: Fn({}) -> R + 'static,\n        \
             R: Future<Output = Result<{}, api::errors::ApiError>> + 'static,\n    {{\n        \
             self.{} = Some(Rc::new(move |{}| Box::pin(handler({})) as Answer<{}>));\n        self\n    }}\n",
            handler.builder,
            types.join(", "),
            handler.ok,
            handler.builder,
            names.join(", "),
            names.join(", "),
            handler.ok
        )
        .unwrap();
    }
    writeln!(source, "}}\n").unwrap();

    writeln!(
        source,
        "impl std::fmt::Debug for Handlers {{\n    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> \
         std::fmt::Result {{\n        f.debug_struct(\"Handlers\").field(\"methods\", &self.methods()).finish()\n    \
         }}\n}}\n"
    )
    .unwrap();

    let mut interface = String::new();
    for handler in &handlers {
        if handler.interface != interface {
            if !interface.is_empty() {
                writeln!(source, "}}\n").unwrap();
            }
            interface = handler.interface.clone();
            writeln!(
                source,
                "impl<P: Plugin + 'static> crate::bindings::exports::webcyclone::plugin::{interface}::Guest for \
                 Exports<P> {{"
            )
            .unwrap();
        }
        let params: Vec<String> = handler
            .params
            .iter()
            .map(|(name, ty)| format!("{name}: {ty}"))
            .collect();
        let names: Vec<&str> = handler
            .params
            .iter()
            .map(|(name, _)| name.as_str())
            .collect();
        let nothing = match handler.is_event {
            true => "Some(())",
            false => "None",
        };
        writeln!(
            source,
            "    async fn {}({}) -> Result<{}, api::errors::ApiError> {{\n        call(\"{}\", {nothing}, move \
             |handlers| handlers.{}.as_ref().map(|handler| handler({}))).await\n    }}",
            handler.function,
            params.join(", "),
            handler.ok,
            handler.method,
            handler.builder,
            names.join(", ")
        )
        .unwrap();
    }
    if !interface.is_empty() {
        writeln!(source, "}}").unwrap();
    }
    format(&source)
}

/// The first sentence of a text of the contract, on one line.
fn first_sentence(docs: &str) -> String {
    let text = docs.split_whitespace().collect::<Vec<_>>().join(" ");
    match text.find(". ") {
        Some(end) => text[..=end].to_owned(),
        None => text,
    }
}

/// The handlers of the SDK as the start of the port of a plugin writes them
/// (`crates/plugin_host/src/port/handlers.rs`, AG-12, docs/decisions/0130): the method of the builder, the parameters
/// and the answer of each, with the types a crate of a plugin names, from the same handlers as `handlers.rs` of the
/// SDK — a start that compiled against another SDK would be found by no test of the examples.
pub fn start(world: &World) -> String {
    let handlers = handlers(world);
    let mut source = String::from(
        "//! Generated from `crates/plugin_api/wit` (AR-2) by `crates/plugin_api/bindgen/tests/bindings/sdk.rs`, with \
         the\n//! handlers of the SDK in Rust (`crates/plugin_sdk/src/handlers.rs`). Do not edit: change the WIT files \
         and run\n//! `sh scripts/update-plugin-api.sh`.\n//!\n//! The handlers of the SDK as the start of a port \
         writes them (docs/decisions/0130).\n\n\
         /// A handler of the SDK of a plugin in Rust.\n\
         #[derive(Clone, Copy, Debug, PartialEq, Eq)]\n\
         pub struct SdkHandler {\n\
         /// `command-handler.run`: as the contract and the recordings name it.\n\
         pub name: &'static str,\n\
         /// `commandHandler.run`: the method of `export default` in TypeScript.\n\
         pub method: &'static str,\n\
         /// `command_run`: the method of `Handlers` of the SDK that gives it.\n\
         pub builder: &'static str,\n\
         /// Its parameters in snake case, with their types as a crate of a plugin names them: \
         `api::commands::Argument`.\n\
         pub params: &'static [(&'static str, &'static str)],\n\
         /// What it answers: the `T` of `Result<T, ApiError>`.\n\
         pub ok: &'static str,\n\
         /// An event: a plugin that does not listen to it does nothing.\n\
         pub is_event: bool,\n\
         /// The first sentence of its text in the contract.\n\
         pub summary: &'static str,\n\
         }\n\n",
    );
    writeln!(
        source,
        "/// Every handler of the SDK, in the order of the world.\npub const SDK_HANDLERS: [SdkHandler; {}] = [",
        handlers.len()
    )
    .unwrap();
    for handler in &handlers {
        let params: Vec<String> = handler
            .params
            .iter()
            .map(|(name, ty)| format!("({name:?}, {ty:?})"))
            .collect();
        writeln!(
            source,
            "    SdkHandler {{ name: {:?}, method: {:?}, builder: {:?}, params: &[{}], ok: {:?}, is_event: {}, \
             summary: {:?} }},",
            handler.name,
            handler.method,
            handler.builder,
            params.join(", "),
            handler.ok,
            handler.is_event,
            handler.summary
        )
        .unwrap();
    }
    writeln!(source, "];").unwrap();
    format(&source)
}

/// The bindings of the world `webcyclone:engine/plugin-engine` for the SDK (`crates/plugin_sdk/src/bindings.rs`), as
/// `wit_bindgen::generate!` would write them at every build with these options: written once per version of the
/// contract, so that the closed set needs neither the macro nor anything compiled for the machine
/// (docs/decisions/0124, addendum; 0126). The generator is the one of the runtime of the set, 0.63.0.
pub fn bindings(directories: &[std::path::PathBuf]) -> String {
    use wit_bindgen_core::{Files, WorldGenerator, wit_parser::Resolve};

    let mut resolve = Resolve::default();
    let mut packages = Vec::new();
    for directory in directories {
        let (package, _) = resolve
            .push_dir(directory)
            .unwrap_or_else(|error| panic!("{}: {error:#}", directory.display()));
        packages.push(package);
    }
    let world = resolve
        .select_world(&packages, Some("webcyclone:engine/plugin-engine"))
        .expect("the world of the engine");
    let options = wit_bindgen_rust::Opts {
        generate_all: true,
        pub_export_macro: true,
        export_macro_name: Some("export_world".into()),
        default_bindings_module: Some("::webcyclone_plugin_sdk::__exports".into()),
        format: true,
        ..Default::default()
    };
    let mut files = Files::default();
    options
        .build()
        .generate(&mut resolve, world, &mut files)
        .expect("the bindings are generated");
    let mut files = files.iter();
    let (_, contents) = files.next().expect("one file");
    assert!(files.next().is_none(), "one file");
    let text = String::from_utf8(contents.to_vec()).expect("UTF-8");
    format!(
        "// Generated from `crates/plugin_api/wit` and `crates/plugin_engine/wit` (AR-2) by \
         `crates/plugin_api/bindgen/tests/bindings/sdk.rs`\n// with wit-bindgen-rust 0.63.0. Do not edit: change the \
         WIT files and run `sh scripts/update-plugin-api.sh`.\n{text}"
    )
}
