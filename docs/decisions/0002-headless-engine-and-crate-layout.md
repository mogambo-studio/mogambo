# 0002. Headless engine and crate layout

Status: Accepted

## Context

Most CAD systems grew around an interactive application, with an automation
interface added later. The interface is then a second-class view of the
program: it lags behind the user interface, depends on a running window, and is
slow because every call drives machinery built for a person.

Mogambo is meant to be driven by programs as readily as by people: scripts,
batch jobs that run thousands of variations in parallel, and AI agents that
build and check models without a display.

## Decision

**The engine is a library, and everything else is a client.** The engine owns
documents and changes them only through commands (record 0003). The command
line, language bindings, remote protocols and the desktop application all send
the same commands. No capability may exist in a client that is not reachable
through a command.

The engine:

- has no global or thread-local state; any number of engines run side by side
  in one process;
- performs no I/O of its own: no files, network, clock, environment or
  windowing. Callers pass bytes in and get bytes out. This keeps it
  deterministic (record 0004) and lets it compile to WebAssembly unchanged;
- never panics on bad input. Invalid input is an error value.

**The repository is one Cargo workspace** with one crate per layer, under
`crates/`. A crate may depend only on crates below it:

```
mogambo-cli        command line client
      |
mogambo-engine     documents, commands, transactions
      |
mogambo-math       scalars, vectors, transforms
```

Planned layers, to be added as they are designed, sit between `math` and
`engine`: geometry (curves and surfaces), topology (B-rep and naming),
modelling operations, sketch solving, and exchange formats. Clients such as
Python bindings and a remote server sit beside `cli`.

Lower crates do not know about serialisation or the wire format. The engine
translates between wire values and kernel types at its boundary, so the kernel
types can change without changing the protocol and the reverse.

Rules that apply to every crate:

- `unsafe` is forbidden. If a measured need arises, it is confined to one
  small crate and justified in a record.
- Every public item is documented. The documentation is written to be useful
  to a reader with no other context, whether a person or a language model.
- The toolchain version is pinned in `rust-toolchain.toml` and the dependency
  versions in `Cargo.lock`, so that a given commit always builds the same
  program.

## Consequences

The user interface cannot take shortcuts into the engine; anything it needs
must first exist as a command. This is the intended pressure.

Because the engine does no I/O, features that naturally read files, such as
import, take bytes from the caller. Clients carry a little more code.

Splitting layers into crates early costs some ceremony, and the boundaries
will be adjusted as the kernel is designed. The dependency direction will not.
