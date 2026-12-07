# 0012. Verification strategy

Status: Accepted

## Context

Writing kernel code is no longer the slow part. Knowing that it is right, on
millions of awkward inputs and not only on the examples its author thought
of, is. A geometry kernel fails at tangencies, coincidences, slivers, nearly
parallel surfaces and enormous or tiny models, and those cases are rare in
hand-written tests and common in real use.

So verification is treated as a product in its own right, built alongside the
kernel from the first line, with the same care.

## Decision

Every piece of the kernel is verified at five levels.

### 1. Unit tests of contracts

Each function's documented contract is tested directly, including its
failure modes: degenerate input is rejected with the documented error, ties
follow the documented rule. These live next to the code.

### 2. Property tests on random and adversarial input

For every operation, properties that must hold for all inputs are tested on
thousands of generated cases:

- **inverses**: closest-parameter of an evaluated point returns the
  parameter; parsing canonical text returns the same name;
- **invariants**: rigid motion commutes with evaluation; a valid body stays
  valid; volume is unchanged by moving a body;
- **naming contracts** (record 0007): changing a parameter that does not
  change topology preserves every name;
- **algebraic laws** of booleans: `A ∪ B = B ∪ A`, `A − A = ∅`,
  `vol(A ∪ B) = vol(A) + vol(B) − vol(A ∩ B)`;
- **agreement**: two independent ways of computing the same thing (an
  analytic volume and a mesh volume) agree within a stated bound.

Generators deliberately produce the hard cases, not only uniform random ones:
coincident and tangent configurations, features at the resolution limit,
positions at the edge of the model space, nearly parallel directions.

Inputs come from `mogambo-testkit`, whose generator gives the same sequence on
every platform. A failing case is reported with its seed, reproduces
everywhere, and is then added to the regression corpus.

### 3. Fuzzing of every input boundary

Everything that reads outside input — scripts, documents, names, queries,
imported files — is fuzzed with coverage guidance, and must never panic,
hang or exhaust memory, whatever the bytes. Crashes found become regression
tests. Short fuzzing runs are part of continuous integration; long runs are
scheduled.

### 4. The corpus

A versioned collection of models, each with expected results: valid bodies,
volumes, areas, face counts, names. It grows from three sources:

- hand-made models covering each feature and its edge cases;
- every bug ever found, reduced to its smallest form;
- models with reference values from established CAD systems, such as volumes
  and masses of parts exported as STEP. Reference systems are used only as
  separate programs that produce data (record 0005).

The corpus runs in continuous integration on every platform, compared byte
for byte where determinism applies (record 0004).

### 5. Determinism across platforms

The golden-file comparison already in CI (record 0004) extends to every
kernel output: the same input must produce identical bytes on every
supported platform, in debug and release builds.

### Rules

- **No change without a test** that fails without it, whether it is a feature
  or a fix.
- **Tests state tolerances in terms of the model resolution** (record 0006),
  not arbitrary epsilons, wherever they test geometry against the kernel's
  own guarantees.
- **Error bounds are tested, not just results.** Where code claims a bound,
  such as a certified approximation (record 0008) or a predicate's error
  analysis (record 0006), the tests try to break the bound.
- **Slow tests are not skipped; they are scheduled.** Exhaustive and long
  fuzzing runs happen nightly and their failures block releases.
- **Coverage is measured** and reported, and parts of the kernel without
  property tests are listed as debt.

## Consequences

Test code will outweigh kernel code. That is the intended ratio for software
whose bugs silently produce wrong shapes.

The corpus becomes one of the project's most valuable assets, and it is
public, so others can verify their own kernels against it.
