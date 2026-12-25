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
| [0016](0016-the-application-shell-and-viewport.md) | The application shell and viewport | Accepted |
| [0017](0017-freeform-surfaces.md) | Freeform surfaces, offsets, sweeps and lofts | Accepted |
| [0018](0018-building-with-an-assistant.md) | Building with an assistant: the connector's picture, a chat with the person's own key | Accepted |
| [0019](0019-files-a-document-may-read.md) | Files a document may read: one folder, plain names, links resolved first | Accepted |
| [0020](0020-simulation-foundations.md) | Simulation foundations: meshes, fields, solvers and their tie to the model | Accepted (design) |
| [0021](0021-healing-imported-geometry.md) | Healing imported geometry: the surfaces are the truth | Accepted |
| [0022](0022-file-kinds-and-extensions.md) | File kinds and their extensions: `mog` and three letters | Accepted |
| [0023](0023-what-a-direct-edit-takes-for-granted.md) | What a push, a deletion and a blend take for granted about a body, each checked, exact or defined | Accepted |
| [0024](0024-work-is-bounded.md) | Every operation ends: each loop and each function that calls itself has a bound, listed and checked | Accepted |
| [0025](0025-an-edge-on-its-face.md) | Where an edge runs in a face's own parameters is worked out in one place, the drawing of the face, and not stored | Accepted |

## Open questions

None at present. A question that needs a record before its code is
written is listed here when it comes up.
