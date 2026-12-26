//! `webcyclone ctl`: the command of an agent (step 3 of stage 5, docs/decisions/0093). What it sends, prints and how
//! it chooses the process is `webcyclone_control_api::ctl`; here are the texts of its help, from the string resources
//! as the other texts of the command line (QA-4), with the methods, their texts and parameters from the table.
//!
//! `main` comes here before anything else: no GPUI, no wasmtime, no window starts on this path.

use std::{ffi::OsString, fmt::Write as _};

use rust_i18n::t;
use webcyclone_control_api::{
    Kind, Method, Scope,
    ctl::{self, Command},
    errors, hook, mcp, table,
};

/// Runs `webcyclone ctl` with the arguments after `ctl`; the code of the exit.
pub fn run(args: &[OsString]) -> u8 {
    let mut texts = Vec::new();
    for arg in args {
        match arg.to_str() {
            Some(text) => texts.push(text.to_owned()),
            None => {
                let error = ctl::usage(
                    format!("{} is not UTF-8", arg.to_string_lossy()),
                    "name the project and the values in UTF-8",
                );
                return ctl::fail(errors::class_of(&error.code), &error);
            }
        }
    }
    let command = match ctl::parse(&texts) {
        Ok(command) => command,
        Err(error) => return ctl::fail(errors::class_of(&error.code), &error),
    };
    let data_dir = || ctl::data_dir();
    match command {
        Command::Help => {
            print!("{}", help());
            ctl::OK
        }
        Command::MethodHelp(method) => {
            print!("{}", method_help(method));
            ctl::OK
        }
        Command::Mcp(target) => match data_dir() {
            Ok(dir) => mcp::serve(dir, target),
            Err(error) => ctl::fail(errors::class_of(&error.code), &error),
        },
        // An agent goes on without what it could not hear.
        Command::Hook { target, event } => {
            if let Ok(dir) = data_dir() {
                hook::run(&dir, &target, &event);
            }
            ctl::OK
        }
        Command::Call {
            target,
            method,
            params,
        } => match data_dir() {
            Ok(dir) => ctl::call(&dir, &target, &method, params),
            Err(error) => ctl::fail(errors::class_of(&error.code), &error),
        },
    }
}

/// `webcyclone ctl --help`: what it does, then the methods that answer in this build.
pub fn help() -> String {
    let mut text = t!("ctl.help").into_owned();
    text.push('\n');
    let mut methods = table::answering().peekable();
    if methods.peek().is_none() {
        text.push_str(&t!("ctl.no_methods"));
        text.push('\n');
    }
    for method in methods {
        let _ = writeln!(text, "  {:<20} {}", method.name, method.summary);
    }
    text
}

/// `webcyclone ctl <method> --help`: from its row of the table.
pub fn method_help(method: &Method) -> String {
    let schema = method.input_schema();
    let required: Vec<&str> = schema["required"]
        .as_array()
        .map(|names| names.iter().filter_map(|name| name.as_str()).collect())
        .unwrap_or_default();
    let mut line = String::new();
    let mut described = String::new();
    if let Some(properties) = schema["properties"].as_object() {
        let mut names: Vec<&String> = properties.keys().collect();
        names.sort();
        for name in names {
            let flag = name.replace('_', "-");
            let kind = ctl::parameter_type(&schema, name);
            let needed = required.contains(&name.as_str());
            match needed {
                true => {
                    let _ = write!(line, " --{flag} <{kind}>");
                }
                false => {
                    let _ = write!(line, " [--{flag} <{kind}>]");
                }
            }
            let about = properties[name]["description"].as_str().unwrap_or("");
            let needed = match needed {
                true => t!("ctl.required"),
                false => t!("ctl.optional"),
            };
            let _ = writeln!(described, "  --{flag} <{kind}>  {needed}. {about}");
        }
    }
    if described.is_empty() {
        described = format!("{}\n", t!("ctl.no_parameters"));
    }
    let kind = match method.kind {
        Kind::Read(sources) => {
            let what: Vec<&str> = sources.iter().map(|source| source.words()).collect();
            t!("ctl.reads", what = what.join(", "))
        }
        Kind::Act(effects) => {
            let what: Vec<&str> = effects.iter().map(|effect| effect.words()).collect();
            t!("ctl.acts", what = what.join(", "))
        }
    };
    let mut text = format!(
        "{}\n\n{}\n\n{}\n{kind}\n",
        t!("ctl.method_usage", method = method.name, parameters = line),
        method.summary,
        method.text,
    );
    if method.scope == Scope::Project {
        let _ = writeln!(text, "{}", t!("ctl.of_project"));
    }
    let _ = write!(
        text,
        "\n{}\n{described}\n{}\n  webcyclone ctl {} --json '{}'\n  {}\n",
        t!("ctl.parameters"),
        t!("ctl.example"),
        method.name,
        method.example.input,
        method.example.answer(),
    );
    text
}

#[cfg(test)]
mod tests {
    use webcyclone_control_api::{app::AppInfo, table::Spec as _};

    use super::*;

    /// AG-1, QA-4: the help of `ctl` names exactly the methods that answer, with their lines from the table, and its
    /// own words come from the string resources.
    #[test]
    fn ag1_qa4_the_help_of_ctl_names_the_methods_that_answer_from_the_table() {
        let help = help();
        assert!(help.starts_with("Usage: webcyclone ctl "), "{help}");
        let listed: Vec<&str> = help
            .lines()
            .skip_while(|line| *line != "Methods:")
            .skip(1)
            .filter_map(|line| line.split_whitespace().next())
            .collect();
        let answering: Vec<&str> = table::answering().map(|method| method.name).collect();
        assert_eq!(listed, answering, "{help}");
        for method in table::answering() {
            assert!(help.contains(method.summary), "{}: {help}", method.name);
        }
        let one = method_help(&AppInfo::METHOD);
        assert!(one.starts_with("Usage: webcyclone ctl app.info"), "{one}");
        assert!(one.contains(AppInfo::METHOD.text), "{one}");
        assert!(one.contains(&AppInfo::METHOD.example.answer()), "{one}");
        assert!(one.contains(webcyclone_control_api::API_VERSION), "{one}");
        assert!(!one.contains("ctl."), "a key of the resources shows: {one}");
    }
}
