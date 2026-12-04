# -*- coding: utf-8 -*-
"""Puts vscode-json-languageserver and its dependencies into <dir>/node_modules: tarballs downloaded straight
from https://registry.npmjs.org and checked against the sha512 of json-server.lock (stage 4, step 1: npm of this
machine points to a private mirror, so npm is not used). Without the lock the versions are resolved from the
metadata of the registry (highest that satisfies ^/~/exact) and the lock is written.

python3 -I fetch-json-server.py <dir>
"""
import base64, hashlib, io, json, os, re, sys, tarfile, urllib.request

ROOT = "vscode-json-languageserver"
ROOT_VERSION = "1.3.4"
REGISTRY = "https://registry.npmjs.org"
LOCK = os.path.join(os.path.dirname(os.path.abspath(__file__)), "json-server.lock")


def get(url, accept=None):
    request = urllib.request.Request(url, headers={"Accept": accept} if accept else {})
    for attempt in range(3):
        try:
            with urllib.request.urlopen(request, timeout=120) as response:
                return response.read()
        except OSError as error:
            print(f"{url}: {error}, again", file=sys.stderr)
    sys.exit(f"{url}: cannot download")


def parse(version):
    core = version.split("-")[0].split("+")[0]
    return tuple(int(part) for part in core.split("."))


def satisfies(version, spec):
    if "-" in version:
        return False  # no prereleases
    v = parse(version)
    spec = spec.strip()
    if spec in ("", "*", "latest"):
        return True
    if spec.startswith(">="):
        return v >= parse(spec[2:])
    plain = spec.replace(".x", "")
    if re.fullmatch(r"\d+(\.\d+)?", plain):
        wanted = tuple(int(part) for part in plain.split("."))
        return v[: len(wanted)] == wanted
    if spec.startswith("^"):
        base = parse(spec[1:])
        if v < base:
            return False
        if base[0] > 0:
            return v[0] == base[0]
        if base[1] > 0:
            return v[0] == 0 and v[1] == base[1]
        return v[:3] == base[:3]
    if spec.startswith("~"):
        base = parse(spec[1:])
        return v >= base and v[:2] == base[:2]
    return v == parse(spec)


def resolve():
    packages = {}  # (name, version) -> {tarball, integrity, dependencies}
    metadata = {}
    todo = [(ROOT, ROOT_VERSION)]
    tree = []  # (parent path, name, version)
    while todo:
        name, spec = todo.pop()
        if name not in metadata:
            print(f"metadata of {name}", file=sys.stderr)
            metadata[name] = json.loads(get(f"{REGISTRY}/{name}", "application/vnd.npm.install-v1+json"))
        versions = [v for v in metadata[name]["versions"] if satisfies(v, spec)]
        version = max(versions, key=parse)
        if (name, version) in packages:
            continue
        manifest = metadata[name]["versions"][version]
        dependencies = manifest.get("dependencies", {})
        packages[(name, version)] = {
            "name": name,
            "version": version,
            "tarball": manifest["dist"]["tarball"],
            "integrity": manifest["dist"]["integrity"],
            "dependencies": dependencies,
        }
        todo.extend(dependencies.items())
    return sorted(packages.values(), key=lambda p: (p["name"], parse(p["version"])))


def layout(packages):
    """npm's flat layout: the highest version of a name at the top, others under the package that needs them."""
    by_name = {}
    for package in packages:
        by_name.setdefault(package["name"], []).append(package)
    top = {name: max(versions, key=lambda p: parse(p["version"])) for name, versions in by_name.items()}
    root = top[ROOT]
    places = [(root, f"node_modules/{ROOT}")]
    queue = list(places)
    placed = {id(root)}
    while queue:
        package, path = queue.pop(0)
        for name, spec in package["dependencies"].items():
            if satisfies(top[name]["version"], spec):
                chosen, place = top[name], f"node_modules/{name}"
            else:
                chosen = max((p for p in by_name[name] if satisfies(p["version"], spec)), key=lambda p: parse(p["version"]))
                place = f"{path}/node_modules/{name}"
            if (id(chosen), place) in {(id(p), q) for p, q in places}:
                continue
            places.append((chosen, place))
            queue.append((chosen, place))
    return places


def main():
    directory = sys.argv[1]
    if os.path.exists(LOCK):
        with open(LOCK) as file:
            packages = json.load(file)
    else:
        packages = resolve()
        with open(LOCK, "w") as file:
            json.dump(packages, file, indent=1)
            file.write("\n")
    total = 0
    for package, place in layout(packages):
        data = get(package["tarball"])
        algorithm, expected = package["integrity"].split("-", 1)
        assert algorithm == "sha512", package
        actual = base64.b64encode(hashlib.sha512(data).digest()).decode()
        if actual != expected:
            sys.exit(f"{package['name']}@{package['version']}: sha512 {actual} is not {expected}")
        target = os.path.join(directory, place)
        with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as archive:
            for member in archive.getmembers():
                if not (member.isfile() or member.isdir()):
                    continue
                parts = member.name.split("/", 1)
                if len(parts) < 2 or ".." in parts[1].split("/"):
                    continue
                path = os.path.join(target, parts[1])
                if member.isdir():
                    os.makedirs(path, exist_ok=True)
                    continue
                os.makedirs(os.path.dirname(path), exist_ok=True)
                with open(path, "wb") as out:
                    out.write(archive.extractfile(member).read())
        total += len(data)
        print(f"{place}: {package['version']} sha512 ok, {len(data)} bytes")
    print(f"{len(packages)} packages, {total} bytes")


main()
