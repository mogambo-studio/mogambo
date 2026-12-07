# 0010. The document source format

Status: Accepted. The principles and structure are settled here; the exact
grammar is specified with the first implementation, under `docs/format/`.

## Context

A Mogambo document is a feature history: parameters, sketches and the
features built from them. The text form of that history is the source of
truth; computed geometry is a disposable cache. This record decides what that
text is.

The requirements, roughly in order of weight:

1. **Opening a file is safe.** It never runs code.
2. **It regenerates identically**, today and in twenty years.
3. **It diffs and merges** in ordinary version control, and two people
   editing different features rarely conflict.
4. **It is readable and writable** by people and by language models, without
   a manual.
5. **Programs can analyse it** without executing it: which features use this
   parameter, what does this fillet refer to.
6. **The application can round-trip it.** A change made in the graphical
   interface rewrites only what changed and keeps comments.
7. **It holds what has no history**, such as an imported STEP file.

## Options considered

**A general-purpose language as the document (Python).** CadQuery and
build123d use Python scripts as models; OpenSCAD has its own small
programming language. Expressive, and familiar. But opening a model runs
arbitrary code, which fails requirement 1. A program's meaning cannot be
known without running it, which fails 5. A graphical edit cannot be written
back into arbitrary code, which fails 6. And a script's result depends on the
interpreter and libraries it runs under, which weakens 2.

**A data format: JSON, YAML, TOML, KDL.** Safe and analysable. JSON has no
comments and merges poorly, since one-line edits turn into bracket and comma
churn. YAML is ambiguous in ways that bite (the "Norway problem", implicit
types). TOML handles deeply nested, ordered structures awkwardly. KDL is
pleasant but would force expressions, units and references into strings that
the format knows nothing about.

**A purpose-built declarative language.** A small language designed for
exactly this: parameters with units, expressions, features with named
arguments, references as queries, comments. It has no loops, no functions and
no I/O, so it cannot compute anything but a model. It costs a grammar, a
parser and a formatter, and these are small next to the rest of the system.

**Binary formats with embedded history** (as most commercial CAD uses) fail
requirements 3 to 5 outright.

## Decision

**A purpose-built declarative language is the source of truth.** Python is a
client: scripts drive the engine through the command API, and can generate or
edit documents, but the document is data and never a program.

### Structure

A document is a sequence of top-level statements:

- a **header** giving the format version, the length unit (record 0006) and
  the kernel behaviour version (below);
- **parameters**: named values with units, defined by literals or by
  expressions over other parameters;
- **sketches**: 2D entities with stable identifiers, and the constraints
  between them;
- **features**: an operation, a stable identifier, and named arguments, whose
  values are literals, expressions or queries;
- **expectations**: assertions about the result, such as a volume, a mass, a
  clearance or a face count, that are checked on every rebuild.

An illustration of the intended feel (not the final grammar):

```
mogambo 0
units mm
kernel 1

# Overall size of the bracket.
param width  = 40 mm
param height = width / 2
param hole   = 6.5 mm   # clearance for M6

sketch base on plane(xy) {
  rectangle r1 corner (0, 0) size (width, height)
  circle    c1 centre (width / 2, height / 2) diameter hole
}

extrude boss {
  profile  = region(base, inside: r1, outside: c1)
  distance = 10 mm
}

fillet soften {
  edges  = edges(face(boss, cap.end)) count 4
  radius = 2 mm
}

expect volume(boss) = 7_565 mm3 within 0.5 %
```

### Rules

**Identity is by identifier, never by position.** Every parameter, sketch
entity, feature and expectation has a stable identifier, assigned when it is
created and never renumbered (record 0007). The order of features is their
order of evaluation and nothing else.

**References are queries** (record 0007), written in the same small
vocabulary the command API uses, with an expected count where it matters.

**Expressions are pure and typed.** They support arithmetic, comparison,
a fixed set of functions (trigonometry in degrees, roots, minimum and maximum,
rounding) and conditional choice, over parameters. Every value has a
dimension (length, angle, area, volume, mass, or none) and an expression that
mixes dimensions wrongly is an error before anything is built. Evaluation uses
the deterministic functions of record 0004.

**Numbers mean exactly what is written.** A literal is kept as its text and
converted to a 64-bit value by correctly rounded parsing, so `0.1` is always
the same bits. Unit suffixes are part of the literal: `10 mm`, `0.5 in`,
`30 deg`. A number without a unit is in the document's unit if a length is
expected, and is an error if the meaning would be ambiguous.

**One canonical form.** The engine writes documents in a single canonical
layout: one statement or argument per line, fixed indentation and spacing,
stable argument order. A formatter (`mogambo fmt`) produces the same form, and
formatting is idempotent. Canonical form is what keeps diffs small and lets
concurrent edits to different features merge cleanly in line-based version
control. Comments are part of the syntax tree, are attached to the statement
they precede or follow, and survive every edit made through the engine.

**Text is UTF-8 with LF line endings.** Identifiers are ASCII, so that they
are unambiguous everywhere. Comments and string values may use any language.

### Geometry without history

An imported file is kept as it was received, in an `assets/` folder beside the
document, named by the hash of its contents. The document holds an import
feature that names the asset by hash and records the import options.
Rebuilding re-imports it, deterministically. Bodies that must be stored as
geometry rather than regenerated (a repaired import, a scan) are written in a
Mogambo B-rep text format, also as content-addressed assets. A project is a
folder; for sending to someone, it can be packed into one archive file.

### Regeneration over decades

The header's `kernel` number fixes the behaviour of every operation the
document uses. When an operation's algorithm changes in a way that can change
results, the new behaviour gets a new kernel version, and the old behaviour
stays available for documents that declare the old one. Upgrading a document
to a newer kernel version is an explicit step that rebuilds under both, reports
every difference (by name, record 0007) and only then rewrites the header.

Expectations are the other half of this. A document that states its volume,
its mass or the distance between two holes checks those facts on every
rebuild, under any kernel, so drift cannot pass silently. Expectations are also
how a program, or a language model, states what it meant to build and learns
immediately whether it built it.

The cache of computed geometry is never the source of truth and may be
deleted at any time. It records a fingerprint of each feature's result so a
rebuild can confirm it reproduced the cached model.

### Relation to the command API

The document is the engine's state; commands change it (record 0003). Adding
a feature, editing an argument or setting a parameter are commands, and the
engine can write the resulting document at any time. The JSON form of a
document is a lossless equivalent for programs that prefer JSON. Command
scripts (sequences of commands) and documents (the resulting state) are
different things and both exist.

## Consequences

The project carries its own grammar, parser and formatter, and must document
them well enough that people and language models write the format correctly
from examples. A precise specification under `docs/format/` and good error
messages are part of the deliverable.

No loops and no user-defined functions means some models are longer than they
would be as scripts. Patterns, configurations and generator scripts that emit
documents cover the need without giving up safety.

Keeping old kernel behaviours available costs maintenance. It is the only
honest way to promise that a file regenerates as it did when it was saved.

A semantic merge tool that merges documents by identifier, rather than by
line, can be built on this structure later and installed as a version control
merge driver.
