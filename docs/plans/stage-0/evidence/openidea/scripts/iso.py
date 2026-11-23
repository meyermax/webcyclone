#!/usr/bin/env python3
"""Builds a minimal standalone workspace for one OpenIDEA crate.

The candidate crate (and the workspace crates it depends on, other than
`ide-core`) are copied unchanged. `ide-core` is pruned to the modules the
candidate really reaches: the modules it names plus the transitive closure of
`crate::` references between `ide-core` modules (module granularity).

With --no-specta, every `specta` derive, attribute and dependency is removed
from the copied sources, to check that the crate builds and passes without it.

Usage: python3 -I iso.py <openidea clone> <out dir> <crate> [--no-specta]
Prints a JSON summary to stdout. The sources are only read and copied.
"""

import json
import re
import shutil
import sys
from pathlib import Path

EXPLICIT_REEXPORTS = {}  # filled from lib.rs: name -> module
GLOB_REEXPORT_MODULES = []  # modules re-exported with `pub use m::*`


def strip_comments(text):
    text = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
    return re.sub(r"(?m)^\s*//.*$", "", text)


def first_segments(text, prefix):
    """First path segments that follow `prefix::`, including `prefix::{a::b, c}` groups."""
    found = set()
    for match in re.finditer(r"\b" + re.escape(prefix) + r"::", text):
        i = match.end()
        if text[i] == "{":
            depth, j = 0, i
            while True:
                if text[j] == "{":
                    depth += 1
                elif text[j] == "}":
                    depth -= 1
                    if depth == 0:
                        break
                j += 1
            group, depth, item = text[i + 1 : j], 0, ""
            for ch in group + ",":
                if ch == "{":
                    depth += 1
                elif ch == "}":
                    depth -= 1
                if ch == "," and depth == 0:
                    ident = re.match(r"\s*([A-Za-z_][A-Za-z0-9_]*)", item)
                    if ident:
                        found.add(ident.group(1))
                    item = ""
                else:
                    item += ch
        else:
            ident = re.match(r"[A-Za-z_][A-Za-z0-9_]*", text[i:])
            if ident:
                found.add(ident.group(0))
    return found


def without_test_modules(text):
    """Cuts a module at its first `#[cfg(test)]` item: tests are not part of the closure."""
    cut = re.search(r"(?m)^#\[cfg\(test\)\]", text)
    return text[: cut.start()] if cut else text


def read_lib(core_src):
    lib = (core_src / "lib.rs").read_text()
    modules = re.findall(r"(?m)^pub mod (\w+);", lib)
    for module, names in re.findall(r"(?m)^pub use (\w+)::\{([^}]*)\};", lib):
        for name in names.split(","):
            EXPLICIT_REEXPORTS[name.strip()] = module
    for module, name in re.findall(r"(?m)^pub use (\w+)::(\w+);", lib):
        EXPLICIT_REEXPORTS[name] = module
    GLOB_REEXPORT_MODULES.extend(re.findall(r"(?m)^pub use (\w+)::\*;", lib))
    return lib, modules


def resolve(ident, modules, core_src):
    """Maps a first path segment under `ide_core::` to the ide-core module that provides it."""
    if ident in modules:
        return ident
    if ident in EXPLICIT_REEXPORTS:
        return EXPLICIT_REEXPORTS[ident]
    for module in GLOB_REEXPORT_MODULES:
        source = (core_src / f"{module}.rs").read_text()
        if re.search(r"(?m)^pub (?:struct|enum|type|fn|const|trait|static) " + re.escape(ident) + r"\b", source):
            return module
    # Types declared through a macro (`id_type!(DocId, ...)` in ids.rs).
    for module in GLOB_REEXPORT_MODULES:
        source = strip_comments((core_src / f"{module}.rs").read_text())
        if re.search(r"(?m)^\s+" + re.escape(ident) + r",\s*$", source):
            return module
    return None


def rust_files(root):
    return sorted(p for p in root.rglob("*.rs"))


def count_lines(paths):
    return sum(len(p.read_text().splitlines()) for p in paths)


def filter_manifest_deps(text, keep):
    """Drops dependency lines whose crate is not in `keep` (None keeps the line)."""
    out, section = [], ""
    for line in text.splitlines():
        header = re.match(r"\s*\[(.+)\]\s*$", line)
        if header:
            section = header.group(1)
        entry = re.match(r"\s*([A-Za-z0-9_-]+)(?:\.workspace)?\s*=", line)
        if entry and section.endswith("dependencies") and not section.startswith("dev-"):
            if not keep(entry.group(1)):
                continue
        out.append(line)
    return "\n".join(out) + "\n"


def strip_specta(root):
    """Removes specta derives, attributes and imports. Returns the number of changed lines."""
    changed = 0
    for path in rust_files(root):
        before = path.read_text()
        text = re.sub(r"(?m)^[ \t]*use specta::Type;[ \t]*\n", "", before)

        def fix_derive(match):
            items = [i.strip() for i in match.group(1).split(",") if i.strip()]
            items = [i for i in items if i not in ("Type", "specta::Type")]
            return f"#[derive({', '.join(items)})]" if items else ""

        text = re.sub(r"#\[derive\(([^)]*)\)\]", fix_derive, text)
        # Attribute arguments may hold generics with commas but never a `]`.
        text = re.sub(r"(?m)^[ \t]*#\[specta\([^\]]*\)\][ \t]*\n", "", text)
        text = re.sub(r"#\[specta\([^\]]*\)\][ \t]*", "", text)
        if text != before:
            import difflib

            changed += sum(
                1
                for line in difflib.unified_diff(before.splitlines(), text.splitlines(), lineterm="", n=0)
                if line.startswith("-") and not line.startswith("---")
            )
            path.write_text(text)
    for manifest in root.rglob("Cargo.toml"):
        before = manifest.read_text()
        text = "".join(line for line in before.splitlines(True) if not re.match(r"\s*specta(-typescript)?\b", line))
        if text != before:
            changed += len(before.splitlines()) - len(text.splitlines())
            manifest.write_text(text)
    return changed


def main():
    clone, out, crate = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3]
    no_specta = "--no-specta" in sys.argv[4:]
    crates = clone / "crates"
    core_src = crates / "ide-core" / "src"
    workspace_manifest = (clone / "Cargo.toml").read_text()

    # 1. Workspace crates to copy: the candidate and its internal dependencies except ide-core.
    internal = set(re.findall(r'(?m)^(ide-[a-z-]+) = \{ path = "crates/', workspace_manifest))
    to_copy, queue = [], [crate]
    while queue:
        name = queue.pop()
        if name in to_copy or name == "ide-core":
            continue
        to_copy.append(name)
        manifest = (crates / name / "Cargo.toml").read_text()
        normal = manifest.split("[dev-dependencies]")[0]
        queue.extend(dep for dep in re.findall(r"(?m)^(ide-[a-z-]+)\.workspace = true", normal) if dep in internal)
    uses_core = any("ide-core.workspace" in (crates / n / "Cargo.toml").read_text() for n in to_copy)

    if out.exists():
        shutil.rmtree(out)
    (out / "crates").mkdir(parents=True)
    for name in to_copy:
        shutil.copytree(crates / name, out / "crates" / name)

    # 2. ide-core modules the copied crates name, then the closure inside ide-core.
    lib, modules = read_lib(core_src)
    used_names, unresolved = set(), set()
    for name in to_copy:
        for path in rust_files(out / "crates" / name):
            used_names |= first_segments(strip_comments(path.read_text()), "ide_core")
    needed, queue = set(), []
    for ident in sorted(used_names):
        module = resolve(ident, modules, core_src)
        if module:
            queue.append(module)
        elif ident != "CancellationToken":
            unresolved.add(ident)
    direct = sorted(set(queue))
    while queue:
        module = queue.pop()
        if module in needed:
            continue
        needed.add(module)
        body = without_test_modules(strip_comments((core_src / f"{module}.rs").read_text()))
        for ident in first_segments(body, "crate"):
            target = resolve(ident, modules, core_src)
            if target:
                queue.append(target)
            elif ident != "CancellationToken":
                unresolved.add(f"{module}: crate::{ident}")

    core_lines = 0
    if uses_core:
        core_out = out / "crates" / "ide-core"
        (core_out / "src").mkdir(parents=True)
        for module in sorted(needed):
            shutil.copy(core_src / f"{module}.rs", core_out / "src" / f"{module}.rs")
        kept = []
        for line in lib.splitlines():
            mod = re.match(r"pub mod (\w+);", line)
            use = re.match(r"pub use (\w+)::", line)
            if mod and mod.group(1) not in needed:
                continue
            if use and use.group(1) != "tokio_util" and use.group(1) not in needed:
                continue
            kept.append(line)
        (core_out / "src" / "lib.rs").write_text("\n".join(kept) + "\n")

        sources = "\n".join(p.read_text() for p in rust_files(core_out / "src"))
        normal_sources = "\n".join(
            without_test_modules(p.read_text()) for p in rust_files(core_out / "src")
        )

        def core_dep_used(dep):
            ident = dep.replace("-", "_")
            if dep == "specta":
                return bool(re.search(r"\bspecta\b", strip_comments(normal_sources)))
            return bool(re.search(r"\b" + re.escape(ident) + r"::", normal_sources))

        manifest = filter_manifest_deps((crates / "ide-core" / "Cargo.toml").read_text(), core_dep_used)
        (core_out / "Cargo.toml").write_text(manifest)
        core_lines = count_lines(rust_files(core_out / "src"))
        del sources

    specta_lines_removed = strip_specta(out / "crates") if no_specta else None

    # 3. Root manifest: only the workspace dependencies the members reference.
    referenced = set()
    for manifest in (out / "crates").glob("*/Cargo.toml"):
        referenced |= set(re.findall(r"(?m)^\s*([A-Za-z0-9_-]+)(?:\.workspace = true| = \{[^}]*workspace = true)", manifest.read_text()))
    package = re.search(r"(?ms)^\[workspace\.package\]\n(.*?)\n\n", workspace_manifest).group(1)
    deps = []
    for line in re.search(r"(?ms)^\[workspace\.dependencies\]\n(.*?)\n\[profile", workspace_manifest).group(1).splitlines():
        entry = re.match(r"([A-Za-z0-9_-]+) = ", line)
        if entry and entry.group(1) in referenced:
            deps.append(line)
    profiles = workspace_manifest[workspace_manifest.index("[profile.dev]") :]
    members = ", ".join(f'"crates/{p.parent.name}"' for p in sorted((out / "crates").glob("*/Cargo.toml")))
    (out / "Cargo.toml").write_text(
        f'[workspace]\nresolver = "3"\nmembers = [{members}]\n\n[workspace.package]\n{package}\n\n'
        f"[workspace.dependencies]\n" + "\n".join(deps) + f"\n\n{profiles}"
    )
    shutil.copy(clone / "Cargo.lock", out / "Cargo.lock")

    copied = {n: {"src_lines": count_lines(rust_files(out / "crates" / n / "src")),
                  "all_rs_lines": count_lines(rust_files(out / "crates" / n))} for n in to_copy}
    all_core = count_lines([p for p in rust_files(core_src)])
    print(json.dumps({
        "crate": crate,
        "variant": "no-specta" if no_specta else "as-is",
        "copied_crates": copied,
        "ide_core_names_used": sorted(used_names),
        "ide_core_modules_named_directly": direct,
        "ide_core_modules_in_closure": sorted(needed),
        "ide_core_lines_copied": core_lines,
        "ide_core_lines_total": all_core,
        "ide_core_module_lines": {m: len((core_src / f"{m}.rs").read_text().splitlines()) for m in sorted(needed)},
        "unresolved_references": sorted(unresolved),
        "specta_lines_removed": specta_lines_removed,
        "workspace_dependencies_kept": [d.split(" = ")[0] for d in deps],
    }, indent=1))


if __name__ == "__main__":
    main()
