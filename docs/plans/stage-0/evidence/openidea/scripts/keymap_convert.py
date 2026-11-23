#!/usr/bin/env python3
"""Converts an OpenIDEA keymap preset (`Record<string, string[]>` in TypeScript)
into a JSON keymap in GPUI keystroke syntax and prints statistics.

The TypeScript source is treated as data: it is tokenized here, never executed.

Usage: python3 -I keymap_convert.py <preset.ts> <platform: macos|windows> <out.json>
"""

import json
import re
import sys
from collections import Counter

MODS = ["Ctrl", "Alt", "Shift", "Meta"]  # canonical order of keymap.ts
MOD_BY_LOWER = {m.lower(): m for m in MODS}

# Same grammar as keymap.ts (STROKE_RE, DOUBLE_RE, MOUSE_KEY_RE, WHEEL_KEY_RE).
STROKE_RE = re.compile(r"^(?:(?:Ctrl|Alt|Shift|Meta)\+)*[^\s+]+$|^(?:(?:Ctrl|Alt|Shift|Meta)\+)*\+$", re.I)
DOUBLE_RE = re.compile(r"^(Ctrl|Alt|Shift|Meta) (Ctrl|Alt|Shift|Meta)(?:\+([^\s+]+|\+))?$", re.I)
MOUSE_RE = re.compile(r"^Button(\d+)$", re.I)
WHEEL_RE = re.compile(r"^Wheel(Up|Down)$", re.I)
SWIPE_RE = re.compile(r"^Swipe(Left|Right)$", re.I)

# OpenIDEA key name -> GPUI key name. Letters, digits and punctuation map to themselves.
NAMED_KEYS = {
    "Up": "up", "Down": "down", "Left": "left", "Right": "right",
    "Enter": "enter", "Escape": "escape", "Tab": "tab", "Space": "space",
    "Backspace": "backspace", "Delete": "delete", "Insert": "insert",
    "Home": "home", "End": "end", "PageUp": "pageup", "PageDown": "pagedown",
}
# Keys with no settled GPUI name: kept, but reported so they get a manual decision.
UNCERTAIN_KEYS = {"NumpadAdd", "NumpadSubtract", "NumpadMultiply", "NumpadDivide", "ContextMenu", "Pause", "Cancel"}


def tokenize(source):
    """Yields ('str', value) and ('punct', char) tokens; skips comments and whitespace."""
    i, n = 0, len(source)
    while i < n:
        c = source[i]
        if c.isspace():
            i += 1
        elif source.startswith("//", i):
            i = source.find("\n", i)
            i = n if i < 0 else i
        elif source.startswith("/*", i):
            i = source.index("*/", i) + 2
        elif c in "\"'":
            j, out = i + 1, []
            while source[j] != c:
                if source[j] == "\\":
                    j += 1
                    out.append({"n": "\n", "t": "\t"}.get(source[j], source[j]))
                else:
                    out.append(source[j])
                j += 1
            yield ("str", "".join(out))
            i = j + 1
        elif c in "{}[]:,;=":
            yield ("punct", c)
            i += 1
        else:
            j = i
            while j < n and not source[j].isspace() and source[j] not in "{}[]:,;=\"'":
                j += 1
            yield ("word", source[i:j])
            i = j


def parse_preset(source):
    """Returns the ordered list of (action id, [bindings]) of the single exported record."""
    tokens = list(tokenize(source))
    start = next(i for i, t in enumerate(tokens) if t == ("punct", "=")) + 1
    assert tokens[start] == ("punct", "{"), tokens[start]
    entries, i = [], start + 1
    while tokens[i] != ("punct", "}"):
        kind, action = tokens[i]
        assert kind in ("str", "word"), tokens[i]
        assert tokens[i + 1] == ("punct", ":") and tokens[i + 2] == ("punct", "["), tokens[i : i + 3]
        i += 3
        bindings = []
        while tokens[i] != ("punct", "]"):
            if tokens[i] == ("punct", ","):
                i += 1
                continue
            assert tokens[i][0] == "str", tokens[i]
            bindings.append(tokens[i][1])
            i += 1
        i += 1
        if tokens[i] == ("punct", ","):
            i += 1
        entries.append((action, bindings))
    return entries


def split_stroke(stroke):
    """'Meta+Shift+O' -> (['Shift', 'Meta'] in canonical order, 'O'). Handles the '+' key."""
    if stroke.endswith("+") and (stroke == "+" or stroke.endswith("++")):
        mods, key = stroke[:-1].rstrip("+").split("+") if len(stroke) > 1 else [], "+"
    else:
        *mods, key = stroke.split("+")
    mods = [m for m in mods if m]
    for m in mods:
        if m.lower() not in MOD_BY_LOWER:
            raise ValueError(f"unknown modifier {m!r} in {stroke!r}")
    canonical = [m for m in MODS if any(x.lower() == m.lower() for x in mods)]
    if len(canonical) != len(mods):
        raise ValueError(f"repeated modifier in {stroke!r}")
    return canonical, key


def gpui_mods(mods, platform):
    names = {"Ctrl": "ctrl", "Alt": "alt", "Shift": "shift", "Meta": "cmd" if platform == "macos" else "win"}
    return [names[m] for m in ["Ctrl", "Alt", "Shift", "Meta"] if m in mods]


def gpui_key(key, uncertain):
    if key in NAMED_KEYS:
        return NAMED_KEYS[key]
    if re.fullmatch(r"F\d{1,2}", key):
        return key.lower()
    if len(key) == 1:
        return key.lower()
    uncertain[key] += 1
    return key.lower()


def convert_binding(raw, platform, uncertain):
    """Returns (kind, json entry). Raises ValueError on anything outside the grammar."""
    binding = raw.strip()
    double = DOUBLE_RE.match(binding)
    if double and double.group(1).lower() == double.group(2).lower():
        modifier = gpui_mods([MOD_BY_LOWER[double.group(1).lower()]], platform)[0]
        entry = {"type": "double", "modifier": modifier}
        if double.group(3):
            entry["then"] = gpui_key(double.group(3), uncertain)
            return "double+key", entry
        return "double", entry

    strokes = binding.split()
    if not 1 <= len(strokes) <= 2 or not all(STROKE_RE.match(s) for s in strokes):
        raise ValueError(f"not a valid binding: {raw!r}")

    parsed = [split_stroke(s) for s in strokes]
    pointer = [bool(MOUSE_RE.match(k) or WHEEL_RE.match(k) or SWIPE_RE.match(k)) for _, k in parsed]
    if any(pointer):
        if len(parsed) != 1:
            raise ValueError(f"pointer input inside a chord: {raw!r}")
        mods, key = parsed[0]
        if m := MOUSE_RE.match(key):
            return "mouse", {"type": "mouse", "mods": gpui_mods(mods, platform), "button": int(m.group(1))}
        if m := WHEEL_RE.match(key):
            return "wheel", {"type": "wheel", "mods": gpui_mods(mods, platform), "direction": m.group(1).lower()}
        if mods:
            raise ValueError(f"swipe with modifiers: {raw!r}")
        return "swipe", {"type": "swipe", "direction": SWIPE_RE.match(key).group(1).lower()}

    keys = " ".join("-".join(gpui_mods(mods, platform) + [gpui_key(key, uncertain)]) for mods, key in parsed)
    return ("chord" if len(parsed) == 2 else "key"), {"type": "key", "keys": keys}


def normalize(raw):
    """Port of normalizeBinding() from keymap.ts, used as a round-trip oracle."""
    binding = raw.strip()
    double = DOUBLE_RE.match(binding)
    if double and double.group(1).lower() == double.group(2).lower():
        modifier = MOD_BY_LOWER[double.group(1).lower()]
        key = double.group(3)
        key = key.upper() if key and len(key) == 1 else key
        return f"{modifier} {modifier}" + (f"+{key}" if key else "")
    out = []
    for stroke in binding.split():
        mods, key = split_stroke(stroke)
        out.append("+".join(mods + [key.upper() if len(key) == 1 else key]))
    return " ".join(out)


def back_to_source(entry, platform):
    """Rebuilds the OpenIDEA spelling from a converted entry (round-trip check)."""
    back = {"ctrl": "Ctrl", "alt": "Alt", "shift": "Shift", "cmd": "Meta", "win": "Meta"}
    named = {v: k for k, v in NAMED_KEYS.items()}

    def key_back(key):
        if key in named:
            return named[key]
        if re.fullmatch(r"f\d{1,2}", key):
            return key.upper()
        return key.upper() if len(key) == 1 else next(k for k in UNCERTAIN_KEYS if k.lower() == key)

    kind = entry["type"]
    if kind == "double":
        modifier = back[entry["modifier"]]
        return f"{modifier} {modifier}" + (f"+{key_back(entry['then'])}" if "then" in entry else "")
    if kind == "mouse":
        return "+".join([back[m] for m in entry["mods"]] + [f"Button{entry['button']}"])
    if kind == "wheel":
        return "+".join([back[m] for m in entry["mods"]] + [f"Wheel{entry['direction'].capitalize()}"])
    if kind == "swipe":
        return f"Swipe{entry['direction'].capitalize()}"
    strokes = []
    for stroke in entry["keys"].split(" "):
        # The key itself may be '-': split modifiers off the left only.
        parts, mods = stroke, []
        while True:
            head, sep, tail = parts.partition("-")
            if sep and head in back and tail:
                mods.append(back[head])
                parts = tail
            else:
                break
        strokes.append("+".join(mods + [key_back(parts)]))
    return " ".join(strokes)


def main():
    source_path, platform, out_path = sys.argv[1:4]
    with open(source_path, encoding="utf-8") as f:
        entries = parse_preset(f.read())

    ids = [action for action, _ in entries]
    duplicates = [a for a, c in Counter(ids).items() if c > 1]
    kinds, uncertain, errors, roundtrip_failures = Counter(), Counter(), [], []
    actions, total_bindings, keystroke_owners = [], 0, {}

    for action, raws in entries:
        converted = []
        for raw in raws:
            total_bindings += 1
            try:
                kind, entry = convert_binding(raw, platform, uncertain)
            except ValueError as error:
                errors.append(f"{action}: {error}")
                continue
            kinds[kind] += 1
            if back_to_source(entry, platform) != normalize(raw):
                roundtrip_failures.append(f"{action}: {raw!r} -> {entry} -> {back_to_source(entry, platform)!r}")
            converted.append(entry)
            keystroke_owners.setdefault(json.dumps(entry, sort_keys=True), []).append(action)
        actions.append({"action": action, "bindings": converted})

    shared = {k: v for k, v in keystroke_owners.items() if len(v) > 1}
    document = {
        "schema": 1,
        "platform": platform,
        "source": {
            "repository": "https://github.com/l0ng-ai/openidea",
            "commit": "5006e1934da26a991b6369120aef39681755a997",
            "license": "Apache-2.0",
        },
        "actions": actions,
    }
    with open(out_path, "w", encoding="utf-8") as f:
        f.write('{\n  "schema": 1,\n')
        f.write(f'  "platform": {json.dumps(platform)},\n')
        f.write(f'  "source": {json.dumps(document["source"])},\n')
        f.write('  "actions": [\n')
        f.write(",\n".join("    " + json.dumps(a, ensure_ascii=False) for a in actions))
        f.write("\n  ]\n}\n")
    with open(out_path, encoding="utf-8") as f:
        assert json.load(f) == document, "output is not the JSON that was built"

    stats = {
        "file": source_path.rsplit("/", 1)[-1],
        "platform": platform,
        "actions": len(ids),
        "unique_actions": len(set(ids)),
        "duplicate_action_ids": duplicates,
        "actions_without_bindings": sum(1 for _, raws in entries if not raws),
        "actions_with_bindings": sum(1 for _, raws in entries if raws),
        "bindings_total": total_bindings,
        "bindings_by_kind": dict(sorted(kinds.items())),
        "conversion_errors": errors,
        "roundtrip_failures": roundtrip_failures,
        "keys_without_settled_gpui_name": dict(uncertain),
        "bindings_shared_by_several_actions": len(shared),
        "actions_in_shared_bindings": len({a for owners in shared.values() for a in owners}),
        "namespaces": dict(Counter(a.split(".")[0] for a in ids).most_common()),
        "meta_modifier_bindings": sum(1 for _, raws in entries for r in raws if re.search(r"\bMeta\b", r)),
    }
    print(json.dumps(stats, ensure_ascii=False, indent=1))
    return 1 if errors or roundtrip_failures else 0


if __name__ == "__main__":
    sys.exit(main())
