# 0015. No avoidable dependencies

Status: Accepted. Supersedes the dependency rules of record 0005; its rules
on learning from other systems stand.

## Context

Record 0005 allowed permissive, widely used libraries for anything that is
not CAD: JSON, elementary functions, language bindings. That kept early
work fast, but every dependency is a standing risk to a project meant to
last decades:

- it can disappear, be abandoned, or change its licence;
- it can carry bugs we cannot fix on our schedule, or limits that block us;
- it can be compromised, and its own dependencies can be;
- its behaviour can change between versions in ways that reach our output,
  which matters for a system whose output must be identical everywhere
  (record 0004).

Most of what we depended on is small and well understood: a JSON reader
and writer, a handful of elementary functions, a way to call the engine
from Python. Writing them is extra work, but bounded, and it buys full
control.

## Decision

**A dependency is allowed only where writing it ourselves is impossible or
plainly unreasonable.** Today that means:

- the Rust toolchain and its standard library;
- the interfaces of the operating systems we run on.

Everything else is written here: elementary functions, JSON, ZIP, hashing,
encodings, file formats, language bindings.

**Security code is the exception.** Cryptography, signing, TLS and
password handling are never written here, however small the need looks.
Getting them subtly wrong is easy, invisible in testing and costly to
users, and the audited implementations already exist. They come from the
operating system: CryptoKit and the Security framework on macOS, CNG on
Windows, and the system's audited libraries on Linux. If a need arises
that the operating systems do not meet, it is decided in its own record.

**Tools that are not shipped are held to a lighter but real standard.**
Programs used only to build or test, such as continuous-integration actions
and the reference kernels run as test oracles (record 0005), are not part
of the product. They are pinned exactly: third-party CI actions by commit
hash, oracle packages by version. Plain shell is preferred where it does
the job.

**Python drives the engine as a separate program.** The Python package is
pure Python. It starts the `mogambo` executable shipped beside it and talks
to it over standard input and output in the same JSON protocol that
scripts and agents use. The reasons:

- no binding library and no `unsafe` foreign-function code at all;
- one protocol for every client, so Python can never drift from the
  engine;
- a fault in the engine cannot take down the Python process;
- one engine binary serves every Python version, with no ABI to track.

The cost is a process per session and JSON encoding on every call, about
a millisecond for typical batches. If a measured need for in-process
calls appears, our own bindings to CPython's stable ABI, confined to one
crate, are the upgrade path.

**Later layers decide in their own records.** Graphics and windowing reach
the GPU and the screen through operating-system interfaces (Metal, Vulkan,
Direct3D; Cocoa, Win32, Wayland, X11). Whether a portable layer over them is
written here or used is decided when that work starts, in a record of its
own that weighs control against the time to a usable product.

## Migration

Done in steps, each complete and tested, not as one rewrite:

1. JSON: our own reader and writer, with explicit conversions in place of
   derived ones. Floats are written with the standard library's shortest
   round-trip formatting.
2. Python: the pure-Python package and a JSON-lines server mode of the
   `mogambo` executable; the PyO3 crate is removed.
3. Elementary functions: our own `sin`, `cos`, `atan`, `atan2`, `asin` and
   `acos` behind `mogambo_math::scalar`, the ones the kernel uses, checked
   against values computed to hundreds of digits. Others, such as `exp`,
   are written when something needs them. `sqrt` comes from the standard
   library, which rounds it correctly on every platform.
4. CI: third-party actions pinned to commit hashes; `setup-uv` replaced by
   plain shell where it can be.

## How a replacement is accepted

A replacement must be at least as robust as what it replaces. Each is
scoped to what Mogambo needs, then, before the switch:

- it is compared with the library it replaces, used as an oracle outside
  the repository, on millions of random and adversarial inputs;
- it passes the published conformance suite for its format, where one
  exists;
- parsers are fuzzed, and their fuzz corpus is kept for good;
- maths is checked against values computed to hundreds of digits, with
  the error bound documented per function.

After the switch, the old library is gone from tests too.

For the first replacements this found and fixed four faults before they
could matter: the JSON reader read `-0` as the integer 0 and accepted a
signed hex escape such as `\u+008`; `atan` overflowed to NaN for the
largest finite inputs; and `atan2` lost bits on subnormal results. The
JSON reader then agreed with serde_json on three million generated and
three million mutated documents, and passes JSONTestSuite except for
duplicate keys, which it rejects on purpose. The maths functions are within
one unit in the last place of the true value on every reference value and
on thirty million random inputs each.

## Consequences

After migration, the product has no third-party dependencies at all, and
`Cargo.lock` lists only Mogambo's own crates.

We own more code, and its bugs are ours to find. The verification strategy
(record 0012) applies to it like any other part of the kernel: the JSON
reader is fuzzed, the elementary functions are checked against exact
values.
