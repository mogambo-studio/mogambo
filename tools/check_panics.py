"""Fails if the modelling kernel can panic somewhere not accounted for.

Usage: python check_panics.py [--write]

A solid modeller must refuse what it cannot do, with a reason, and never
panic on a model a person or a file can give it. This looks through
`crates/mogambo-modeling/src`, outside its tests, for every place that
would panic: `.unwrap()`, `.expect(...)`, `unreachable!`, `panic!`,
`todo!` and `unimplemented!`.

`.unwrap()`, `panic!`, `todo!`, `unimplemented!` and a bare `unreachable!()`
are never allowed. An `.expect("...")` or `unreachable!("...")` is allowed
only if `tools/panics-allowed.txt` lists its file and its message, with how
many times it may appear there and the reason it cannot happen. A new one
fails this check until it is turned into a refusal or listed with its
reason; one that has gone must be taken off the list. `--write` prints the
list as it would have to be, reasons left to fill in.

It does not find a slice indexed out of range or an arithmetic overflow;
those are what the fuzz of generated bodies is for.
"""

import re
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "crates" / "mogambo-modeling" / "src"
ALLOWED = ROOT / "tools" / "panics-allowed.txt"

NEVER = re.compile(r"\.unwrap\(\)|\bpanic!\(|\btodo!\(|\bunimplemented!\(|\bunreachable!\(\s*\)")
SAID = re.compile(r'(?:\.expect|\bunreachable!)\(\s*"((?:[^"\\]|\\.)*)"')


def sites():
    found, never = Counter(), []
    for path in sorted(SOURCE.rglob("*.rs")):
        text = path.read_text()
        cut = text.find("#[cfg(test)]")
        body = text if cut < 0 else text[:cut]
        name = path.relative_to(SOURCE).as_posix()
        for number, line in enumerate(body.split("\n"), 1):
            if line.lstrip().startswith("//"):
                continue
            if NEVER.search(line):
                never.append(f"{name}:{number}: {line.strip()}")
        for message in SAID.findall(body):
            found[(name, message)] += 1
    return found, never


def allowed():
    out, reasons = Counter(), {}
    for line in ALLOWED.read_text().split("\n"):
        if not line.strip() or line.startswith("#"):
            continue
        name, message, count, reason = (part.strip() for part in line.split(" | ", 3))
        out[(name, message)] = int(count)
        reasons[(name, message)] = reason
    return out, reasons


def main():
    found, never = sites()
    if "--write" in sys.argv:
        _, reasons = allowed() if ALLOWED.exists() else (None, {})
        for (name, message), count in sorted(found.items()):
            print(f"{name} | {message} | {count} | {reasons.get((name, message), 'REASON')}")
        return
    listed, reasons = allowed()
    problems = [f"never allowed: {where}" for where in never]
    for key, count in sorted(found.items()):
        if count > listed.get(key, 0):
            problems.append(
                f"{key[0]}: \"{key[1]}\" appears {count} time(s), {listed.get(key, 0)} allowed: "
                "refuse with a reason instead, or list it in tools/panics-allowed.txt with why it cannot happen"
            )
    for key, count in sorted(listed.items()):
        if found.get(key, 0) < count:
            problems.append(
                f"{key[0]}: \"{key[1]}\" is listed {count} time(s) but appears {found.get(key, 0)}: "
                "take it off tools/panics-allowed.txt"
            )
        if not reasons[key] or reasons[key] == "REASON":
            problems.append(f"{key[0]}: \"{key[1]}\" is listed without a reason")
    for problem in problems:
        print(problem)
    print(f"{sum(found.values())} places that would panic, {sum(listed.values())} accounted for")
    sys.exit(1 if problems else 0)


if __name__ == "__main__":
    main()
