#!/usr/bin/env python3
"""Fails if Mogambo can work without end, on a model, somewhere not accounted for.

Usage: python check_work.py [--write]

A solid modeller must come back. Whatever model a person or a file gives
it, each operation ends, with an answer or a refusal: one that never
returns is as much a fault as one that panics, and harder to see. This
looks through the source of every crate a document, a script, a file, an
argument or a message from the page reaches, outside its tests, for the
two things that can go on without end:

- a `loop` or a `while`, which ends only when something in it says so;
- a function that calls itself, which ends only when its own calls do.

A `for` over a range or a collection ends when that does, and is not
looked at: how long a collection is, is its maker's business.

Each such place must be in `tools/work-bounded.txt`, by its file and its
first line, the four parts of an entry set apart by tabs, since a line of
code may have any other mark in it, with how many times that line appears
there and what bounds
it: what it counts down, what shrinks each time round, or what it is
given to spend. A new one fails this check until it is listed with its
bound; one that has gone must be taken off. `--write` prints the list as
it would have to be, bounds left to fill in.

It finds a function that calls itself by name, not two that call one
another, and it cannot tell whether the bound written down is true:
that is what reading each one, and the fuzzes' time limits, are for.
"""

import re
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CRATES = [
    "mogambo-app",
    "mogambo-cli",
    "mogambo-document",
    "mogambo-engine",
    "mogambo-exchange",
    "mogambo-geometry",
    "mogambo-json",
    "mogambo-math",
    "mogambo-modeling",
    "mogambo-sketch",
    "mogambo-topology",
]
LISTED = ROOT / "tools" / "work-bounded.txt"

OPEN = re.compile(r"^\s*(?:'\w+:\s*)?(loop\s*\{|while\b.*\{)\s*$|^\s*(?:let .*= )?(?:'\w+:\s*)?(loop\s*\{)")
FN = re.compile(r"^(\s*)(?:pub(?:\([a-z]+\))? )?(?:const )?fn (\w+)")


def sites():
    found = Counter()
    for crate in CRATES:
        source = ROOT / "crates" / crate / "src"
        for path in sorted(source.rglob("*.rs")):
            text = path.read_text()
            cut = text.find("#[cfg(test)]")
            lines = (text if cut < 0 else text[:cut]).split("\n")
            name = f"{crate}/{path.relative_to(source).as_posix()}"
            # The functions, each from its `fn` line to the next line
            # that is indented no deeper and closes it.
            for i, line in enumerate(lines):
                if line.lstrip().startswith("//"):
                    continue
                if re.match(r"^\s*(?:'\w+:\s*)?(loop\b|while\b)", line) or re.search(r"= (?:'\w+:\s*)?loop \{", line):
                    found[(name, line.strip())] += 1
                m = FN.match(line)
                if not m:
                    continue
                indent, fn = m.group(1), m.group(2)
                # A declaration with no body, as in a trait or of a
                # function of the system's, calls nothing.
                depth, bodied = 0, None
                for ch in "".join(lines[i : i + 24]):
                    if ch in "([":
                        depth += 1
                    elif ch in ")]":
                        depth -= 1
                    elif depth == 0 and ch in "{;":
                        bodied = ch == "{"
                        break
                if not bodied:
                    continue
                end = i + 1
                while end < len(lines) and not (lines[end].startswith(indent + "}") and len(lines[end]) - len(lines[end].lstrip()) == len(indent)):
                    end += 1
                body = "\n".join(l for l in lines[i + 1 : end] if not l.lstrip().startswith("//"))
                if re.search(rf"(?<![\w.:])(?:self\.|Self::)?{fn}\(", body) and re.search(rf"(?:self\.|Self::|(?<![\w.:])){fn}\(", body):
                    # Called by its own name inside itself, and not as
                    # another thing's method.
                    if re.search(rf"(?:\bself\.|\bSelf::|(?<![\w.:>])){fn}\(", body):
                        found[(name, f"fn {fn} calls itself")] += 1
    return found


def listed():
    out, bounds = Counter(), {}
    if not LISTED.exists():
        return out, bounds
    for line in LISTED.read_text().split("\n"):
        if not line.strip() or line.startswith("#"):
            continue
        name, first, count, bound = (part.strip() for part in line.split("\t", 3))
        out[(name, first)] = int(count)
        bounds[(name, first)] = bound
    return out, bounds


def main():
    found = sites()
    if "--write" in sys.argv:
        for (name, first), count in sorted(found.items()):
            print(f"{name}\t{first}\t{count}\tBOUND")
        return
    allowed, bounds = listed()
    failed = False
    for key, count in sorted(found.items()):
        if allowed.get(key, 0) != count:
            print(f"{key[0]}: `{key[1]}` appears {count} time(s), {allowed.get(key, 0)} listed: say what bounds it in tools/work-bounded.txt")
            failed = True
    for key in sorted(allowed):
        if key not in found:
            print(f"{key[0]}: `{key[1]}` is listed and no longer there: take it off the list")
            failed = True
        elif not bounds[key] or bounds[key] == "BOUND":
            print(f"{key[0]}: `{key[1]}` is listed with no bound")
            failed = True
    total = sum(found.values())
    print(f"{total} places that could go on without end, {sum(min(allowed.get(k, 0), c) for k, c in found.items())} accounted for")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
