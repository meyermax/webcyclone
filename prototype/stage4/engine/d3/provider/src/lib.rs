//! The provider module of variant D3: QuickJS of Javy, shared by the small modules of plugins (dynamic
//! linking). Javy does not know WIT: a plugin module calls `invoke(bytecode, "run")` without arguments, so
//! the probe adds its own protocol on top, by hand:
//!
//! - the host writes the input (JSON) with `webcyclone-input` and reads the output with `webcyclone-output`;
//! - JavaScript has `webcyclone.input()`, `webcyclone.output(text)` and `webcyclone.call(service, argument)`;
//! - `call` is one import of the host, `webcyclone.call(name, argument) -> length`, the answer is copied with
//!   `webcyclone.answer(pointer)`.

use std::cell::RefCell;

use javy_plugin_api::{
    Config, import_namespace,
    javy::{
        Runtime,
        quickjs::{Function, Object},
    },
};

import_namespace!("webcyclone-probe-v1");

thread_local! {
    static INPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static OUTPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

#[link(wasm_import_module = "webcyclone")]
unsafe extern "C" {
    /// Calls a service of the host; returns the length of the answer, -1 for an error.
    fn call(name: *const u8, name_length: usize, argument: *const u8, argument_length: usize) -> i32;
    /// Copies the answer of the last `call` to `destination`.
    fn answer(destination: *mut u8);
    fn log(message: *const u8, length: usize);
}

fn host_call(name: &str, argument: &str) -> Result<String, String> {
    let length = unsafe { call(name.as_ptr(), name.len(), argument.as_ptr(), argument.len()) };
    let mut buffer = vec![0u8; length.unsigned_abs() as usize];
    unsafe { answer(buffer.as_mut_ptr()) };
    let text = String::from_utf8(buffer).unwrap_or_default();
    if length < 0 { Err(text) } else { Ok(text) }
}

fn config() -> Config {
    let mut config = Config::default();
    config.event_loop(true);
    config
}

fn modify_runtime(runtime: Runtime) -> Runtime {
    runtime.context().with(|ctx| {
        let host = Object::new(ctx.clone()).unwrap();
        host.set(
            "input",
            Function::new(ctx.clone(), || INPUT.with_borrow(|input| String::from_utf8_lossy(input).into_owned()))
                .unwrap(),
        )
        .unwrap();
        host.set(
            "output",
            Function::new(ctx.clone(), |text: String| OUTPUT.with_borrow_mut(|output| *output = text.into_bytes()))
                .unwrap(),
        )
        .unwrap();
        host.set(
            "call",
            Function::new(ctx.clone(), |name: String, argument: String| host_call(&name, &argument).unwrap_or_else(|error| format!("error: {error}")))
                .unwrap(),
        )
        .unwrap();
        host.set(
            "log",
            Function::new(ctx.clone(), |message: String| unsafe { log(message.as_ptr(), message.len()) }).unwrap(),
        )
        .unwrap();
        ctx.globals().set("webcyclone", host).unwrap();
    });
    runtime
}

#[unsafe(export_name = "initialize-runtime")]
pub extern "C" fn initialize_runtime() {
    javy_plugin_api::initialize_runtime(config, modify_runtime).unwrap()
}

/// A buffer of `length` bytes for the input of the next call; the host writes into it.
#[unsafe(export_name = "webcyclone-input")]
pub extern "C" fn input(length: usize) -> *mut u8 {
    INPUT.with_borrow_mut(|input| {
        input.clear();
        input.resize(length, 0);
        input.as_mut_ptr()
    })
}

/// Where the output of the last call is: the pointer; its length is `webcyclone-output-length`.
#[unsafe(export_name = "webcyclone-output")]
pub extern "C" fn output() -> *const u8 {
    OUTPUT.with_borrow(|output| output.as_ptr())
}

#[unsafe(export_name = "webcyclone-output-length")]
pub extern "C" fn output_length() -> usize {
    OUTPUT.with_borrow(|output| output.len())
}
