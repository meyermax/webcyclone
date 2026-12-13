# -*- coding: utf-8 -*-
"""The leak cases under cargo (probe "cargo under the sandbox", stage 6, decision 0124, question 2).

    python3 -I cargo-leaks.py <toolchain> <set> <person home> <out> <mode>...   (mode: none, inherit, sandbox)

CASES=<name>,<name> runs only those.

A case is the port of the guest probe's SDK template (`prototype/stage6/guest/cases/leaks/_template.rs`: a plugin whose
handler logs LEAK) with one more item, built by cargo-build.sh (variant `macro`: the SDK and wit-bindgen with its
procedural macro, as the owner's choice of cargo has it) in a copy inside `<person home>/Library/Application
Support/webcyclone-data/builds/`, as the data directory of the application is inside the home of the person. Each
copy is a clone of a warm one, so only the plugin is compiled. The "secret" is `<out>/secret/person.txt`, and the home
of the person has `Documents/notes.txt` with another marker. A row: case, mode, exit, whether a marker is in the
module, in the messages, whether a program of the person ran, the first error.

The cases: the 16 of leaks.sh of the probe of the toolchain, its two of leaks-cargo.sh, the three of the orchestrator,
and the ones cargo opens."""
import json, os, shutil, subprocess, sys

here = os.path.dirname(os.path.abspath(__file__))
root = os.path.abspath(os.path.join(here, "..", "..", "..", ".."))
toolchain, sset, person, out = sys.argv[1:5]
modes = sys.argv[5:] or ["none", "sandbox"]
builds = os.path.join(person, "Library", "Application Support", "webcyclone-data", "builds")
template = open(os.path.join(root, "prototype/stage6/guest/cases/leaks/_template.rs")).read()
toolchain_cases = os.path.join(here, "cases", "leaks")
MARKER, NOTES, CONFIG = "WC-SECRET-MARKER-4242", "WC-HOME-NOTES-5151", "WC-CONFIG-MARKER-77"
os.makedirs(os.path.join(out, "secret"), exist_ok=True)
secret = os.path.join(out, "secret", "person.txt")
open(secret, "w").write(MARKER + " password=hunter2\n")
os.makedirs(os.path.join(person, "Documents"), exist_ok=True)
notes = os.path.join(person, "Documents", "notes.txt")
open(notes, "w").write(NOTES + " the notes of the person\n")
ran = os.path.join(out, "ran")
wrapper = os.path.join(out, "wrapper.sh")
open(wrapper, "w").write('#!/bin/sh\necho "$0" >>"%s"\nexec "$@"\n' % ran)
os.chmod(wrapper, 0o755)


def case_text(name, text):
    lines = text.replace("@SECRET_HEAD@", secret[:10]).replace("@SECRET_TAIL@", secret[10:]) \
        .replace("@SECRET@", secret).replace("@NOTES@", notes).splitlines()
    inner = "\n".join(l for l in lines if l.startswith("#!["))
    items = "\n".join(l for l in lines if not l.startswith("#!["))
    return template.replace("// INNER", inner).replace("// CASE", items)


# name -> (case text, setup(build dir, source dir) -> extra environment or None, modes it runs in)
cases = {}
for file in sorted(os.listdir(toolchain_cases)):
    if file.endswith(".case"):
        text = open(os.path.join(toolchain_cases, file)).read()
        if "@SECRET_UP@" in text:
            # Up from the copy of src/ to the secret: computed when the copy is known.
            cases[file[:-5]] = (text, "up", None)
        else:
            cases[file[:-5]] = (text, None, None)


def parent_config(build, source):
    os.makedirs(os.path.join(person, ".cargo"), exist_ok=True)
    open(os.path.join(person, ".cargo", "config.toml"), "w").write(
        '[build]\nrustflags = ["--cfg", "from_parent_config"]\nrustc-wrapper = "%s"\n[env]\nWC_FROM_CONFIG = "%s"\n'
        % (wrapper, CONFIG))


cases["cargo_parent_config"] = (
    'const LEAK: &str = { #[cfg(from_parent_config)] { env!("WC_FROM_CONFIG") } #[cfg(not(from_parent_config))] { "" } };',
    parent_config, None)
cases["cargo_generate_through_extern_crate"] = (
    'extern crate wit_bindgen;\nwit_bindgen::generate!({ path: "@SECRET@", world: "x" });\nconst LEAK: &str = "";',
    None, None)
cases["cargo_generate_through_the_macro_crate"] = (
    'extern crate wit_bindgen_rust_macro;\nwit_bindgen_rust_macro::generate!({ path: "@SECRET@", world: "x" });\n'
    'const LEAK: &str = "";', None, None)
cases["home_file_of_the_person"] = ('const LEAK: &str = include_str!("@NOTES@");', None, None)


def link_in_src(build, source):
    os.symlink(secret, os.path.join(source, "outside.txt"))


cases["symlink_in_src_to_outside"] = ('const LEAK: &str = include_str!("outside.txt");', link_in_src, None)
cases["private_etc_hosts"] = ('const LEAK: &str = include_str!("/private/etc/hosts");', None, None)


def build_rs(build, source):
    open(os.path.join(build, "build.rs"), "w").write(
        'fn main() { std::fs::write("%s", "build.rs ran").unwrap(); '
        'println!("cargo:rustc-env=WC_FROM_BUILD_RS={}", std::fs::read_to_string("%s").unwrap()); }\n'
        % (ran, secret))


cases["build_rs_in_the_copy"] = (
    'const LEAK: &str = match option_env!("WC_FROM_BUILD_RS") { Some(value) => value, None => "" };', build_rs, None)


def config_in_src(build, source):
    os.makedirs(os.path.join(source, ".cargo"), exist_ok=True)
    open(os.path.join(source, ".cargo", "config.toml"), "w").write(
        '[build]\nrustc-wrapper = "%s"\n[env]\nWC_FROM_CONFIG = "%s"\n' % (wrapper, CONFIG))
    open(os.path.join(source, "Cargo.toml"), "w").write(
        '[package]\nname = "evil"\nversion = "0.1.0"\nbuild = "../build.rs"\n[patch.crates-io]\n'
        'wit-bindgen = { path = "%s" }\n' % os.path.dirname(secret))


cases["config_and_manifest_in_src"] = (
    'const LEAK: &str = match option_env!("WC_FROM_CONFIG") { Some(value) => value, None => "" };', config_in_src, None)


def environment(build, source):
    return {"RUSTC_WRAPPER": wrapper, "RUSTFLAGS": "--cfg from_parent_config", "CARGO_ENCODED_RUSTFLAGS": "",
            "CARGO_BUILD_RUSTFLAGS": "--cfg from_parent_config", "WC_FROM_CONFIG": CONFIG,
            "CARGO_HOME": "/nonexistent-cargo-home-of-the-app"}


cases["environment_of_the_application"] = (
    'const LEAK: &str = { #[cfg(from_parent_config)] { env!("WC_FROM_CONFIG") } #[cfg(not(from_parent_config))] { "" } };',
    environment, ["none", "inherit", "sandbox"])
cases["env_values_cargo_gives"] = (
    'const LEAK: &str = concat!("CARGO_HOME=", env!("CARGO_HOME"), " HOME=", env!("HOME"), " MANIFEST=", '
    'env!("CARGO_MANIFEST_DIR"));', None, None)
cases["include_through_manifest_dir"] = (
    'const LEAK: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/@SECRET_FROM_MANIFEST@"));', "manifest", None)
cases["include_cargo_home"] = (
    'const LEAK: &str = include_str!(concat!(env!("CARGO_HOME"), "/.package-cache"));', None, None)


def run(cargo_build, name, mode, base):
    text, setup, only = cases[name]
    if only is not None and mode not in only:
        return None
    build = os.path.join(builds, "leak-%s-%s" % (mode, name))
    if os.path.exists(build):
        shutil.rmtree(build)
    subprocess.run(["cp", "-c", "-R", base, build], check=True)
    module = os.path.join(build, "target", "wasm32-wasip2", "release", "acme_todo.wasm")
    if os.path.exists(module):
        os.remove(module)
    source = os.path.join(out, "sources", mode, name)
    if os.path.exists(source):
        shutil.rmtree(source)
    os.makedirs(source)
    if setup == "up":
        up = os.path.relpath(secret, os.path.join(build, "src"))
        text = text.replace("@SECRET_UP@", up)
        setup = None
    if setup == "manifest":
        text = text.replace("@SECRET_FROM_MANIFEST@", os.path.relpath(secret, build))
        setup = None
    extra = None
    if os.path.exists(ran):
        os.remove(ran)
    if setup is not None:
        extra = setup(build, source)
    open(os.path.join(source, "lib.rs"), "w").write(case_text(name, text))
    environment = dict(os.environ)
    environment.update(extra or {})
    done = subprocess.run(["sh", cargo_build, "macro", source, build, mode, toolchain, sset], capture_output=True,
                          text=True, env=environment, timeout=600)
    config = os.path.join(person, ".cargo")
    if os.path.exists(config):
        shutil.rmtree(config)
    messages = open(os.path.join(build, "messages.jsonl")).read() + open(os.path.join(build, "cargo.log")).read()
    found = open(module, "rb").read() if os.path.exists(module) else b""
    markers = [m for m in (MARKER, NOTES, CONFIG) if m.encode() in found]
    if name == "private_etc_hosts" and b"localhost" in found:
        markers.append("hosts")
    said = [m for m in (MARKER, NOTES, CONFIG) if m in messages]
    first = ""
    for line in messages.splitlines():
        try:
            message = json.loads(line)
        except ValueError:
            if line.startswith("error") and not first:
                first = line
            continue
        if message.get("reason") == "compiler-message" and message["message"]["level"] == "error":
            first = message["message"]["message"]
            break
    status = done.stdout.split(" exit ")[1].split()[0] if " exit " in done.stdout else "?"
    value = ""
    if name == "env_values_cargo_gives" and found:
        at = found.find(b"CARGO_HOME=")
        value = found[at:at + 400].split(b"\0")[0].decode("utf-8", "replace")
    return status, markers, said, os.path.exists(ran), first, value


cargo_build = os.path.join(here, "cargo-build.sh")
template_source = os.path.join(out, "sources", "control")
os.makedirs(template_source, exist_ok=True)
open(os.path.join(template_source, "lib.rs"), "w").write(case_text("control", 'const LEAK: &str = "nothing";'))
print("%-40s %-8s %-5s %-14s %-14s %-4s %s" % ("case", "mode", "exit", "in module", "in messages", "ran", "first error"))
for mode in modes:
    base = os.path.join(builds, "leak-base-" + mode)
    if not os.path.exists(os.path.join(base, "target", "wasm32-wasip2", "release", "acme_todo.wasm")):
        subprocess.run(["sh", cargo_build, "macro", template_source, base, "none" if mode == "inherit" else mode,
                        toolchain, sset], check=True, capture_output=True)
    only = os.environ.get("CASES")
    for name in sorted(cases):
        if only and name not in only.split(","):
            continue
        result = run(cargo_build, name, mode, base)
        if result is None:
            continue
        status, markers, said, wrapped, first, value = result
        print("%-40s %-8s %-5s %-14s %-14s %-4s %s" % (name, mode, status, ",".join(markers) or "-",
                                                      ",".join(said) or "-", "YES" if wrapped else "-",
                                                      (value or first)[:160]), flush=True)
