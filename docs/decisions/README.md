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
| [0006](0006-units-model-space-and-tolerance.md) | Units, model space and the tolerance model | Accepted |
| [0007](0007-persistent-naming-and-selection.md) | Persistent naming and selection | Accepted |

## Open questions

These need a record before the code that depends on them is written. They are
listed in the order the code will need them.

1. **Geometry representation.** Curve and surface types, parameterisation
   conventions, and how computed curves carry their exact definition and a
   certified approximation (record 0006).
2. **The boundary representation.** The topology data structure: bodies,
   shells, faces, loops, edges, vertices, how names attach (record 0007),
   and how operations report splits and merges.
3. **The document source format.** The text form of a feature history: its
   structure, how it merges, how it stores geometry that has no history (an
   imported STEP file), and how a file written today regenerates to the same
   shape under a future kernel.
4. **The sketch constraint solver.**
5. **The verification strategy.** Test corpus, fuzzing, property tests and
   comparison against reference systems.
6. **The user interface technology.** Not needed before Stage 2.
