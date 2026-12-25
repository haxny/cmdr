#!/usr/bin/env python3
"""Resolves conflicted message catalogs key by key, during a merge of an upstream tag.

Both sides add keys to the same JSON files, so git's line merge conflicts although the keys
rarely do. A resolved file is staged. A file is left conflicted when both sides changed the
same English key differently: that is a real clash (two features taking one name), and
picking a side would silently drop one of them.

In other languages upstream wins, except Czech (the fork addresses the user informally):
it keeps the fork's text while the English it translates is unchanged upstream.
"""
import collections
import json
import subprocess
import sys

MESSAGES = "apps/desktop/src/lib/intl/messages/"


def git(*args):
    return subprocess.run(["git", *args], capture_output=True, text=True)


def load(ref, path):
    shown = git("show", f"{ref}:{path}")
    if shown.returncode != 0:
        return collections.OrderedDict()
    return json.loads(shown.stdout, object_pairs_hook=collections.OrderedDict)


def merge(base, ours, theirs, clash):
    """The three-way merge of one catalog. `clash(key)` picks when both sides differ."""
    order = list(theirs)
    placed = set(order)
    previous = None
    for key in ours:
        if key not in placed:
            order.insert(order.index(previous) + 1 if previous else 0, key)
            placed.add(key)
        previous = key
    merged = collections.OrderedDict()
    for key in order:
        b, o, t = base.get(key), ours.get(key), theirs.get(key)
        if o == t or o == b:
            value = t
        elif t == b:
            value = o
        else:
            value = clash(key)
        if value is not None:
            merged[key] = value
    return merged


def main():
    base_ref = git("merge-base", "HEAD", "MERGE_HEAD").stdout.strip()
    conflicted = git("diff", "--name-only", "--diff-filter=U").stdout.split()
    left = 0
    for path in conflicted:
        if not (path.startswith(MESSAGES) and path.endswith(".json")):
            continue
        locale, name = path[len(MESSAGES):].split("/", 1)
        base, ours, theirs = (load(ref, path) for ref in (base_ref, "HEAD", "MERGE_HEAD"))
        clashes = []

        if locale == "en":
            def clash(key):
                # A `@key` note may differ on both sides without any harm.
                if not key.startswith("@"):
                    clashes.append(key)
                return theirs.get(key)
        else:
            english = MESSAGES + "en/" + name
            en_base, en_theirs = load(base_ref, english), load("MERGE_HEAD", english)

            def clash(key, locale=locale):
                plain = key[1:] if key.startswith("@") else key
                if locale == "cs" and en_base.get(plain) == en_theirs.get(plain):
                    return ours.get(key)
                return theirs.get(key)

        merged = merge(base, ours, theirs, clash)
        if clashes:
            left += 1
            print(f"{path}: both sides changed {', '.join(clashes)}; resolve by hand.", file=sys.stderr)
            continue
        with open(path, "w", encoding="utf-8") as file:
            file.write(json.dumps(merged, ensure_ascii=False, indent=2) + "\n")
        git("add", "--", path)
    return 1 if left else 0


if __name__ == "__main__":
    sys.exit(main())
