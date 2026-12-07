# 0003. The command API

Status: Accepted for the skeleton. The set of commands is expected to change
completely; the principles are meant to last.

## Context

The command API is the only way to change a document (record 0002). Its
callers include programs that cannot see a screen and must be able to tell,
from the reply alone, what happened and what to do next.

Automation interfaces in existing CAD systems share some weaknesses worth
avoiding: object models that mirror user interface state (an "active
document", a "current selection"), failures reported as a boolean or a dialog,
references to geometry by index that silently mean something else after an
edit, and no way to try an operation and take it back.

## Decision

**Commands are data.** A command is a value with a name and named arguments,
not a method call on live objects. It can be written to a file, sent over a
wire, logged, replayed and compared. On the wire a command is a JSON object
whose `op` field names the operation:

```json
{"op": "point.create", "id": "a", "at": [0, 0, 0]}
```

Operation names are `noun.verb`, lower case.

**There is no ambient state.** A command names everything it acts on. There is
no current selection and no active sketch. The result of a command depends
only on the document and the command.

**Each command is atomic.** It succeeds completely or leaves the document
exactly as it was.

**Transactions are part of the API.** `tx.begin`, `tx.commit` and
`tx.rollback` let a caller make a group of changes, inspect the result and
keep or discard it. Transactions nest. This is what lets a program explore:
try a fillet, measure, roll back, try another.

**Queries are commands too.** Measuring goes through the same channel as
modelling and appears in the same log, so a script can check its own work.

**Input is strict.** Unknown operations and unknown fields are errors. A
misspelt optional field must not silently become a default. Numbers must be
finite.

**Quantities carry their unit in the field name** where the unit is not the
document's length unit: `angle_deg`, not `angle`.

**Errors are structured.** A failure has a stable machine-readable `code`, a
one-sentence `message`, and where the engine can tell, a `hint` saying what
would fix it:

```json
{
  "command": 3,
  "code": "unknown_entity",
  "message": "no entity named \"c\"",
  "hint": "known entities: a, b"
}
```

Codes are part of the protocol. A code keeps its meaning once published.

**Identifiers are chosen by the caller or assigned deterministically.** A
caller may name what it creates. If it does not, the engine assigns the next
free name by a fixed rule, never a random or time-based one.

**Scripts and reports.** A script is `{"mogambo": N, "commands": [...]}`,
where `N` is the protocol version. Running a script against an empty document
gives a report: the outcome of each command, the error if one stopped the
script, and the resulting document. The report is canonical: fixed field
order, sorted keys for maps, shortest round-trip number formatting, LF line
endings. Equal results are equal bytes.

**Versioning.** The protocol version is `0` and carries no compatibility
promise. From version 1, a script that declares a version keeps its meaning
for as long as that version is supported.

## Why JSON

The wire format is a transport, separate from the document source format,
which is an open question. For a transport, JSON is understood by every
language and tool, is what remote-call protocols used by AI agents already
speak, and has an unambiguous shortest round-trip form for 64-bit floats.
A binary encoding of the same commands can be added for bulk data without
changing the model.

## Not yet decided

- How commands refer to geometry inside a body ("the top face of the boss").
  That is the naming and selection design.
- Units of length. Until the units and tolerance record is written, the
  skeleton treats coordinates as plain numbers.
- How large results, such as meshes and images, are returned.
- How a long-running command reports progress and is cancelled.
- How the engine describes its own commands to a caller (a machine-readable
  schema generated from the same definitions as the code).

## Consequences

Having no ambient state makes commands longer than their interactive
equivalents. The user interface keeps its own selection and expands it into
explicit commands.

Strict input means old scripts break when a field is renamed. The version
number exists to manage that.

The skeleton implements transactions by copying the document. That is correct
and simple, and will be replaced by a structure that shares unchanged data
when documents grow. The meaning does not change.
