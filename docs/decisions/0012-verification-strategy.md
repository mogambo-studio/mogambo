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

## A fuzz is shown to find a fault

A fuzz that passes says nothing until it has been seen to fail on a
fault of the kind it is there for. Each one is run against the code
with a fault put in on purpose, in a scratch copy, and the result is
written here. The first round of this found that most of them proved
less than they seemed to.

| Fuzz | Fault put in | As the fuzz was | As it is now |
|---|---|---|---|
| Damaged STEP files | the reader before its limits: lists nested without end, a curve naming itself | passed, 3,000 files | fails within 3,000; that damage was added to it |
| Shells of plates | the slab behind a flat face a hundredth of the wall too thin | fails at the first plate | the same |
| Direct edits | the plug that fills a deleted hole 0.01 too narrow | fails at the first plate | the same |
| Direct edits | a leaning wall carried on the wrong way | passed, 400 plates: no plate has a wall that leans | a fuzz of bars with leaning flanks was added, and fails at the first bar |
| Generated bodies | faces that lie on one another read as facing the other way | passed, 600 pairs, with 125 refused where 87 were | fails within 150 pairs |
| Generated bodies | a ray that misses every face within 0.3 of its start | passed, with 348 refused where 87 were | fails within 150 pairs |
| Generated bodies | circles of radius under 1.5 left out where faces cross | passed, with 111 refused where 87 were | passes at 150 pairs, fails at the 600 continuous integration runs |
| Generated bodies | a merged face given the first surface and not the one its boundary lies on | passed, every count the same | still passes: nothing in it makes such a face. The golden scripts fail on it, and they alone in the workspace |
| Scripts to the engine | a curve's length worked out without a limit: a real fault, as committed | failed in continuous integration, no report within 60 s, inside 20,000 scripts | the same |

Three things came of it.

The fuzz of bodies asked for answers right or refused, and a kernel
that refuses is always one of the two: every fault put into the
booleans turned right answers into refusals, since a wrong piece
leaves a shell open and that is caught, and the fuzz passed them all.
Each fuzz now gives the number it refuses at the sizes it is run at,
and may not exceed it (`refused_no_more` in the test kit). Fewer is an
improvement and the figure is brought down to it.

A fuzz sees only what its bodies have. The plates of the edit fuzz
have no wall that leans, and those of the shell fuzz nothing round but
holes and bosses; what each leaves out is said where it is written,
and is not held by it.

And a fault put in has to be a fault. A plug a hundredth too wide
fills a hole exactly as well, being inside the plate; it was taken out
of the table for proving nothing either way.

The fuzzes of the parsers, of documents, JSON and names, have not been
run against a fault put in.

## Consequences

Test code will outweigh kernel code. That is the intended ratio for software
whose bugs silently produce wrong shapes.

The corpus becomes one of the project's most valuable assets, and it is
public, so others can verify their own kernels against it.
