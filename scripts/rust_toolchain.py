# -*- coding: utf-8 -*-
"""The data of the toolchain of Rust for scripts/update-rust-toolchain.sh (docs/decisions/0127).

    python3 -I rust_toolchain.py urls <manifest>
    python3 -I rust_toolchain.py write <version> <manifest> <directory of the archives> <directory of the data>

`urls` prints the addresses of the three archives the manifest gives. `write` compares each archive with the sha256
of the manifest and writes toolchain.toml (with the sha512, the size, and the bytes its files take when laid out by
its manifest.in) and channel-rust.toml (the lines of the manifest they come from, as they are there)."""
import base64
import hashlib
import os
import sys
import tarfile

HOST = "aarch64-apple-darwin"
# The package and the target of each archive, in the order the application downloads them.
ARCHIVES = [("rustc", HOST), ("cargo", HOST), ("rust-std", "wasm32-wasip2")]


def sections(manifest):
    """The lines of each section of the manifest, by its name, and the lines before the first one."""
    found, name = {"": []}, ""
    for line in open(manifest, encoding="utf-8").read().splitlines():
        if line.startswith("["):
            name = line.strip("[]")
            found[name] = []
        elif line.strip():
            found[name].append(line)
    return found


def value(lines, key):
    for line in lines:
        if line.split("=", 1)[0].strip() == key:
            return line.split("=", 1)[1].strip().strip('"')
    raise SystemExit("no %s in the manifest" % key)


def installed(archive):
    """What the files of an archive take when they are laid out by its manifest.in."""
    total = 0
    with tarfile.open(archive) as tar:
        members = {member.name: member for member in tar.getmembers()}
        top = os.path.basename(archive)[: -len(".tar.gz")]
        components = tar.extractfile(top + "/components").read().decode().split()
        for component in components:
            manifest = tar.extractfile("%s/%s/manifest.in" % (top, component)).read().decode()
            for line in manifest.splitlines():
                kind, path = line.split(":", 1)
                prefix = "%s/%s/%s" % (top, component, path)
                if kind == "file":
                    total += members[prefix].size
                else:
                    total += sum(m.size for n, m in members.items() if n.startswith(prefix + "/") and m.isfile())
    return total


def digest(path, name):
    hasher = hashlib.new(name)
    with open(path, "rb") as file:
        for chunk in iter(lambda: file.read(1 << 20), b""):
            hasher.update(chunk)
    return hasher


def main():
    command, manifest = sys.argv[1], sys.argv[2] if sys.argv[1] == "urls" else sys.argv[3]
    found = sections(manifest)
    if command == "urls":
        for package, target in ARCHIVES:
            print(value(found["pkg.%s.target.%s" % (package, target)], "url"))
        return
    version, directory, data = sys.argv[2], sys.argv[4], sys.argv[5]
    archives = []
    for package, target in ARCHIVES:
        lines = found["pkg.%s.target.%s" % (package, target)]
        if value(lines, "available") != "true":
            raise SystemExit("%s for %s is not available" % (package, target))
        url, sha256 = value(lines, "url"), value(lines, "hash")
        archive = os.path.join(directory, os.path.basename(url))
        if digest(archive, "sha256").hexdigest() != sha256:
            raise SystemExit("the sha256 of %s differs from the manifest" % archive)
        archives.append(
            "[[archive]]\npackage = \"%s\"\ntarget = \"%s\"\nurl = \"%s\"\nsha256 = \"%s\"\nsha512 = \"%s\"\n"
            "bytes = %d\ninstalled-bytes = %d\n"
            % (
                package,
                target,
                url,
                sha256,
                base64.b64encode(digest(archive, "sha512").digest()).decode(),
                os.path.getsize(archive),
                installed(archive),
            )
        )
    header = open(os.path.join(data, "toolchain.toml"), encoding="utf-8").read().split("\nversion = ", 1)[0]
    with open(os.path.join(data, "toolchain.toml"), "w", encoding="utf-8") as out:
        out.write('%s\nversion = "%s"\nhost = "%s"\n\n%s' % (header, version, HOST, "\n".join(archives)))
    sha = open(manifest + ".sha256", encoding="utf-8").read().split()[0]
    kept = []
    for package in sorted({package for package, _ in ARCHIVES}):
        kept.append("[pkg.%s]" % package)
        kept += [line for line in found["pkg." + package] if line.split("=")[0].strip() in ("version", "git_commit_hash")]
        kept.append("")
        target = dict(ARCHIVES)[package]
        kept.append("[pkg.%s.target.%s]" % (package, target))
        kept += found["pkg.%s.target.%s" % (package, target)]
        kept.append("")
    with open(os.path.join(data, "channel-rust.toml"), "w", encoding="utf-8") as out:
        out.write(
            "# The lines of https://static.rust-lang.org/dist/channel-rust-%s.toml (its sha256 in the .sha256 next to it:\n"
            "# %s) that toolchain.toml comes from, as they are there.\n"
            "# Written by scripts/update-rust-toolchain.sh; the test of freshness compares toolchain.toml with them without the network.\n"
            % (version, sha)
        )
        out.write("\n".join(found[""]) + "\n\n" + "\n".join(kept))


main()
