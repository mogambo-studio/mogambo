# Decision records

Each record captures one structural decision: the problem, the options that
were weighed, what was chosen and why, and what it costs. Records are numbered
in the order they were written.

A record is not changed once accepted, apart from corrections. To change a
decision, write a new record that supersedes the old one, so the reasoning at
each point in time stays readable.

| No. | Title | Status |
|---|---|---|
| [0001](0001-decision-records.md) | Decision records | Accepted |
| [0002](0002-headless-engine-and-crate-layout.md) | Headless engine and crate layout | Accepted |
| [0003](0003-command-api.md) | The command API | Accepted |
| [0004](0004-determinism-and-numerics.md) | Determinism and numerics | Accepted |
| [0005](0005-dependencies.md) | What is written here and what is used | Accepted |

## Open questions

These need a record before the code that depends on them is written. They are
listed in the order the code will need them.

1. **Units, model size and the tolerance model.** What a length of `1.0`
   means, how large a model may be, and how the kernel decides that two things
   coincide. Needed before any curve, surface or intersection code.
2. **Persistent naming and topology.** How every face, edge and vertex keeps
   its identity through edits, splits, merges and pattern changes. This shapes
   the B-rep data structure, so it comes before it.
3. **Selection by meaning.** How a command refers to "the top face of the
   boss". Closely tied to naming; likely one design.
4. **The document source format.** The text form of a feature history: its
   structure, how it merges, how it stores geometry that has no history (an
   imported STEP file), and how a file written today regenerates to the same
   shape under a future kernel.
5. **The sketch constraint solver.**
6. **The verification strategy.** Test corpus, fuzzing, property tests and
   comparison against reference systems.
7. **The user interface technology.** Not needed before Stage 2.
