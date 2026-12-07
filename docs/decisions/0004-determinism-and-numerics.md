# 0004. Determinism and numerics

Status: Accepted

## Context

Mogambo promises that the same input gives the same model, byte for byte, on
every supported platform and on every run.

The promise is worth a great deal. A model stored as its feature history can
be regenerated anywhere and trusted to be the same shape. Tests can compare
output with committed files. A cache can be keyed by its inputs. A dataset
built on one machine can be reproduced on another. A program that builds a
model twice and gets two answers has no ground to stand on.

It is also easy to lose, and almost impossible to retrofit. A geometry kernel
makes millions of comparisons against tolerances, and a difference in the last
bit of one number can flip a comparison and change the topology of the result.
The sources of such differences are known:

1. **Elementary functions.** IEEE 754 requires correctly rounded results for
   `+ - * /`, square root, remainder and fused multiply-add. It does not for
   `sin`, `cos`, `exp`, `log`, `pow` and the rest. The maths libraries of
   Linux, macOS and Windows return different last bits for the same argument.
2. **Floating-point contraction and reordering.** A compiler that fuses
   `a * b + c` into one instruction on one processor and not on another, or
   reorders a sum, changes results.
3. **Iteration order.** Hash maps with a random seed iterate in a different
   order on each run.
4. **Parallelism.** Combining partial results in the order threads finish
   makes floating-point sums depend on scheduling.
5. **The environment.** Clocks, random numbers, locale, addresses in memory,
   the file system's directory order.
6. **Number formatting.** Printing and parsing decimal numbers through
   platform routines.

## Decision

**Scope.** The same engine version, given the same input, produces the same
bytes on every supported platform (x86-64 and ARM64 on Linux, macOS and
Windows, and WebAssembly) in debug and release builds. Determinism across
engine versions is a separate question that belongs with the document format.

**Elementary functions come from one software implementation.** All kernel
code calls `mogambo_math::scalar`. The `f64` methods that reach the platform
library are rejected by a workspace-wide lint (`clippy.toml`). Square root is
used from the hardware because the standard fixes its result.

Today `scalar` wraps the `libm` crate, a pure Rust implementation that
computes the same bits everywhere. It is not correctly rounded: `exp(1.0)`,
for instance, is one unit in the last place high. The exact bits are pinned by
tests, so a dependency update that changes them fails loudly.

The long-term target is correctly rounded functions, whose results are
defined by mathematics and not by any implementation. Then the result of every
scalar operation in the kernel is specified, and a second implementation of
the kernel could match the first. Because all calls go through `scalar`, this
is a change in one module, to be made before any file format is declared
stable.

**Exact where exactness is natural.** Rotations by multiples of 90 degrees
are exact. Angles enter the API in degrees and reach `sin_cos_deg`, which
returns exact values for quarter turns instead of going through an inexact
`PI / 2`. Axis-aligned geometry stays axis-aligned.

**No contraction, no fast-math.** Rust does not fuse or reorder
floating-point operations on its own, and no flag that permits it is ever
enabled. Fused multiply-add is used only where written explicitly, and its
result is fixed by the standard. Explicit SIMD is allowed when it performs the
same operations in the same order as the scalar code.

**Ordered collections.** Anything whose iteration order can reach output or
influence a result uses an ordered map or a vector. Hash maps are permitted
only where order cannot be observed.

**Parallelism does not change results.** Parallel work is split and combined
in an order fixed by the input, not by timing. A parallel run and a serial run
give the same bytes.

**No ambient inputs.** The engine reads no clock, random source, locale or
environment (record 0002). Where randomness is useful, as in testing or
sampling, it is seeded explicitly by the caller.

**Canonical output.** Numbers are written in the shortest decimal form that
reads back to the same 64-bit value, by code that is part of the program and
not the platform. Non-finite numbers never appear in output; an operation that
would produce one fails with an error. Text is UTF-8 with LF line endings.

**Proof, not intent.** Continuous integration runs the test suite on Linux
x86-64, Linux ARM64, macOS ARM64 and Windows x86-64, in debug and release, and
a final job fails unless the reports produced on all four are identical byte
for byte. Golden files are stored with LF endings on every platform
(`.gitattributes`).

## Consequences

Software elementary functions are slower than the fastest platform versions.
Most kernel time goes to arithmetic that is unaffected, and the choice can be
revisited per function with measurements, provided the bits do not change.

Contributors cannot write `x.sin()`. The lint explains what to use.

Optimisations that reorder floating-point arithmetic are unavailable.
Performance has to come from algorithms and data layout.

Determinism does not make results correct or robust, only repeatable.
Robustness is the business of the tolerance model, which is the next record
to write.
