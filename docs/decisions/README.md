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
| [0005](0005-dependencies.md) | What is written here and what is used | Partly superseded by 0015 |
| [0006](0006-units-model-space-and-tolerance.md) | Units, model space and the tolerance model | Accepted |
| [0007](0007-persistent-naming-and-selection.md) | Persistent naming and selection | Accepted |
| [0008](0008-geometry-representation.md) | Geometry representation | Accepted |
| [0009](0009-boundary-representation.md) | The boundary representation | Accepted |
| [0010](0010-document-source-format.md) | The document source format | Accepted |
| [0011](0011-sketch-constraint-solver.md) | The sketch constraint solver | Accepted |
| [0012](0012-verification-strategy.md) | Verification strategy | Accepted |
| [0013](0013-boolean-operations.md) | Boolean operations | Accepted |
| [0014](0014-principles-for-growth.md) | Principles for growth | Accepted |
| [0015](0015-no-avoidable-dependencies.md) | No avoidable dependencies | Accepted |

## Open questions

These need a record before the code that depends on them is written. They are
listed in the order the code will need them.

1. **The user interface technology.** Not needed before Stage 2.
