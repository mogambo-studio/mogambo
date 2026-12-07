# 0014. Principles for growth

Status: Accepted

## Context

Mogambo is meant to become a complete mechanical design system: full
parametric CAD with the breadth of SolidWorks, Inventor, Fusion and Onshape,
so that a company using any of them can switch, and later CAM and
simulation on the same kernel. That is decades of scope for a mature
product. Two opposite failures threaten it:

- **Painting into a corner.** A shortcut in a data model, a name, a file
  format or an interface that cannot carry the full suite. These are the
  expensive mistakes, because everything built later rests on them.
- **Carrying weight too early.** Optimising, generalising or building for a
  case that is years away. The cost is paid every day in complexity, and the
  guess about what will be needed is usually wrong in detail.

Mogambo also runs in very different places: a headless agent making one
part in milliseconds, a browser, a desktop session with a large assembly, a
batch job making thousands of variants. No single configuration of the
software is right for all of them.

## Decision

Three rules decide where effort goes.

### 1. Foundations are built for the whole suite

The things later work cannot change without rewriting what rests on them
are designed now for the full scope:

- the command API and its error model (record 0003);
- persistent naming (record 0007), which assemblies, drawings, CAM paths and
  simulation loads and boundary conditions all reference;
- geometry and topology types (records 0008, 0009), which are closed sets
  that grow by adding variants, and where simulation will need
  non-manifold and mixed-dimensional bodies (left open in 0009 on purpose);
- the document format (record 0010), versioned from the first file;
- units, tolerance and determinism (records 0004, 0006).

A change to one of these needs a record. A design for them is checked
against the hardest later consumer we know of, for example "can a
simulation load stay attached to this face after the model is edited?"

### 2. Implementations are simple and replaceable

Behind those interfaces, each piece is the simplest thing that is correct
and tested, not the fastest or most general imaginable:

- an algorithm is upgraded when a measured case needs it, not before;
- a record states what it deliberately leaves simple and what would trigger
  the upgrade, so the simplification is a decision and not an accident;
- tests pin behaviour at the interface (record 0012), so an
  implementation can be replaced without fear.

Examples already in the code: the boolean intersection table grows case by
case and refuses the rest (record 0013); the sketch solver diagnoses
free and redundant geometry with one dense matrix over the whole sketch,
to be made block-wise when sketches grow large enough to need it; vertex lookup in booleans is a linear search, to become a
spatial index when bodies are large enough for it to show.

### 3. Capability costs nothing until it is used

Later and heavier capabilities, such as drawings, sheet metal, CAM,
simulation, rendering, format importers and the user interface, live in
their own crates and depend on the kernel, never the reverse. Each
deployment includes only what it uses:

- the kernel crates stay small, dependency-light and buildable for
  WebAssembly;
- optional capabilities are separate crates, or features of a crate, that
  clients choose; a headless agent server does not link a renderer;
- expensive derived data (meshes, analysis results, caches) is computed on
  demand and dropped when not needed, never stored as truth beside the model;
- the engine chooses a strategy by situation where it matters, for example
  a fast coarse mesh for display and a fine one for export, rather than one
  setting for all.

### Parity is a goal, and switching is a feature

Full feature parity with the established systems is an explicit goal.
`docs/parity.md` lists their feature categories and the stage each arrives
in, so that gaps stay visible and the order of work is deliberate.

Switching needs more than features. It needs faithful import with healing,
recognition of features in imported solids so they become editable,
drawings to the standards companies use, configurations, and workflows
that feel familiar. These are planned work, listed in the parity map, not
afterthoughts.

None of this enlarges the current stage. It shapes the foundations and the
order of work.

## Consequences

Some work now looks slower than a prototype would be, because foundations
are designed for consumers that do not exist yet. In return, those
consumers will not force a rewrite.

The one exception to the ban on `unsafe` (record 0002) is the Python
binding crate, where PyO3's macros generate the code that meets Python's C
interface. It is confined to that crate, outside the main workspace, and
none is written by hand.

Some code is knowingly simple. That is recorded where it is, with what will
replace it and when, so it is not mistaken for a final answer.
