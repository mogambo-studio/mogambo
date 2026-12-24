# 0020. Simulation foundations: meshes, fields, solvers and their tie to the model

Status: Accepted (design; nothing here is built yet except where it says so)

## Context

Simulation is stage 7 (the parity list), after modelling, assemblies,
drawings, exchange and manufacturing. It is written down now because the
kernel's foundations are being laid now, and a kernel built without
analysis in mind is expensive to fit for it later (record 0014: foundations
are built for the whole suite). Three things in particular are cheap to get
right early and costly to retrofit:

- what a mesh generator asks of the geometry, and how robustly the kernel
  answers;
- how loads, supports and results stay attached to a model that is edited
  and built again;
- how results are checked, since a solver that is wrong by a little looks
  exactly like one that is right.

The forces:

- No avoidable dependencies (record 0015): the solvers are our own, as the
  kernel is. An established solver may be a test oracle, pinned and outside
  the product, as OpenCASCADE is for geometry.
- Determinism (record 0004): the same model, mesh settings and loads give
  the same numbers on every platform, bit for bit.
- Expected figures are worked out first (record 0012 and the practice of
  `tools/check_goldens.py`): a closed form or a published benchmark, never
  the program's own output.
- Persistent names (record 0007) are how anything refers to a face across
  edits. Analysis setup must use them and nothing else.
- Capability costs nothing until it is used (record 0014): a document with
  no study builds exactly as fast as it does today.

## Decision

### The mesh

One mesh type serves every analysis, in its own crate (`mogambo-mesh`),
separate from the display mesh (`Mesh` in the modelling crate), which
stays what it is: triangles to draw and to write STL from.

- **Nodes**: positions in model space, in the document's unit, `f64`.
  A node knows what it lies on: a vertex, an edge with its parameter, a
  face with its two parameters, or the inside of a body. That is kept, not
  recomputed, because it is what makes refinement, higher-order nodes and
  loads exact (below).
- **Elements**: a kind and its nodes, in one flat list of node indices
  with an offset per element, so that kinds mix freely in one mesh and the
  memory is two arrays, not a tree. Kinds, with the node order fixed here
  once and written in the crate's documentation with a picture each:
  - lines of 2 and 3 nodes (beams, edges of shells);
  - triangles of 3 and 6, quadrilaterals of 4 and 8 (shells, plane stress
    and strain, faces of solids);
  - tetrahedra of 4 and 10, hexahedra of 8 and 20, wedges of 6 and 15,
    pyramids of 5 and 13 (solids; wedges and pyramids join hexahedra to
    tetrahedra).
- **Higher order**: a quadratic element's mid-side nodes are real nodes,
  placed on the geometry they lie on (the edge's curve at the middle
  parameter, the face's surface), not at the middle of the chord. An
  element whose mid-side node placement would fold it (a negative Jacobian
  at any integration point) has that node pulled back toward the chord
  until it does not, and the mesh says how many were. Nothing is silently
  straightened.
- **Regions**: each element belongs to a body, and through it to a
  material. Each boundary element side knows the face it lies on.
- **Quality** is measured and reported for every mesh, per element kind:
  the scaled Jacobian's least value, aspect ratio, and for tetrahedra the
  least and greatest dihedral angle. A study does not run on a mesh with an
  inverted element.

### Fields

A result is a field: values attached to a mesh at one of three places.

- at **nodes** (displacement, temperature, mode shapes);
- at **elements**, one value each (strain energy, an error estimate);
- at **integration points** (stress, strain, flux), which is where a
  solver computes them and the only place they are exact. Values shown at
  nodes are extrapolated and averaged from these, and the field says so:
  a nodal stress is a derived field with the name of its recovery method,
  never passed off as the computed one.

Every field carries its quantity (a dimension, as the document's
expressions already do: length, force, pressure, temperature), its unit,
its rank (scalar, vector, symmetric tensor), the frame its components are
in, and the step and time or frequency it belongs to. A field without
these cannot be made. Fields are stored as flat `f64` arrays beside the
mesh and written with it.

### Which elements first, and why

1. **Tetrahedra of 10 nodes** for solids. Any body can be meshed with
   tetrahedra automatically, which hexahedra cannot promise; and the
   10-node element is accurate in bending where the 4-node one is uselessly
   stiff. The 4-node element exists only as the first stage of making the
   10-node mesh. Linear static, then modal, then steady thermal, in that
   order, since each reuses the one before.
2. **Triangles of 6 and quadrilaterals of 8 nodes as shells**, on
   mid-surfaces (below), for the thin parts that tetrahedra handle badly:
   sheet metal, enclosures, ribs.
3. **Beams of 3 nodes** for frames.
4. Hexahedra, wedges and pyramids when swept and mapped meshing arrive.

Elements are formulated once each, by one integration rule each stated in
the crate, and every one passes the patch test before anything is built on
it (Verification, below).

### How a mesh stays tied to the model

Loads, supports, contacts, mesh sizes and materials are written in the
document against **persistent names**: a face's name, an edge's, a body's.
Never against node or element numbers, which mean nothing after the next
build.

- The mesher records for every node what it lies on (above). A pressure on
  `plate:side(base:l3)` is applied to the element sides whose face has that
  name; when the model changes and is meshed again, the same line of the
  document finds the new sides.
- A name that no longer resolves fails the study with the name and the
  reason, exactly as an expectation on a missing face fails a build today.
  It does not quietly apply the load to nothing.
- A face split or merged by an edit follows the rules names already follow
  (record 0007): a load on a face that became two applies to both, and the
  report says it did.
- Results are queried the same way: "the greatest stress on this face",
  "the reaction at this support", so an expectation on a result survives
  re-meshing as an expectation on a volume survives a rebuild.
- A study is a block of the document like a feature. It is built only when
  asked for, and its results are cached against the hash of what they
  depend on: the body, the mesh settings, the materials, the loads.

### What meshing asks of the geometry, and whether we answer

| Query | Have it | State |
|---|---|---|
| Point and derivatives on a surface, to second order | yes | `Surface::derivatives`, analytic and NURBS |
| Closest point on a surface, and near a known one | yes | `closest_parameters`, `closest_parameters_near`; NURBS by subdivision then Newton |
| Closest point on a curve | yes | `Curve::closest_parameter` |
| Principal curvatures of a surface | yes, added with this record | `Surface::curvatures`, checked on plane, cylinder, sphere, torus and a NURBS quarter cylinder; `None` at poles and apexes |
| Curvature and length of a curve | yes, added with this record | `Curve::curvature`, `Curve::length`, checked on line, circle, ellipse and a rational B-spline arc |
| Whether a point of a surface is inside a face | yes | `point_on_face`, used by booleans |
| Whether a point is inside a body | inside booleans only | to be made a public query; the code exists |
| An edge's image in a face's parameters | yes, added after this record | `face_outline` draws a face in its surface's own parameters: every edge of every loop as points in `(u, v)` with the edge's own parameter at each, unwrapped across seams so a seam is drawn twice a period apart, with the stretch along a pole's line marked as no edge, and any point between asked for exactly. It is the booleans' own drawing made public, so there is one drawing and not two that could disagree; it is made when asked for, from the edge and the surface, and not kept in the body, where a kept copy could drift from the edge it stands for. Checked on a plate with a hole, a ring, a dome, a cone to its tip and a freeform face |
| Distance between two faces, and the thickness of a wall | no | needed for sizing in thin regions and for mid-surfaces |
| Small features: short edges, thin faces, small faces | no | needed before meshing, and shared with the hard-problems work on slivers |
| Surface parameters that are well behaved | partly | analytic surfaces are; a NURBS face made by a loft or a revolution can have control points bunched, and poles have a direction that shrinks to nothing |

Decisions that follow from the table:

- Surface meshing is done **in space, on the surface, by advancing or
  Delaunay refinement with every new point projected**, not in the
  parameter plane. It needs only the queries we answer robustly, is
  indifferent to badly behaved parameters, seams and poles, and is the
  method that copes with imported surfaces. Parameter-plane meshing is
  faster on well-behaved faces and may be added behind the same interface.
- Edges are meshed first, by length along the curve, sized by curvature
  and by the faces either side; faces are meshed to those edge nodes, so
  that two faces always agree along the edge between them. This is the
  same rule the display mesh already keeps.
- Volume meshing is constrained Delaunay tetrahedralisation of the surface
  mesh with exact predicates (orientation and in-sphere computed without
  rounding error, by adaptive precision), since a mesher that rounds is a
  mesher that fails on a part in a thousand.
- Sizing is a field over the body: a greatest size, a least, a count of
  elements across a curve (from curvature), a growth rate between
  neighbours, and local sizes written against persistent names.

### Solvers

Our own (record 0015), in a crate of linear algebra shared with the sketch
solver's.

- **Storage**: compressed sparse row, symmetric matrices stored as one
  triangle. Assembly is by a fixed element order so that sums are
  reproducible.
- **Direct**: sparse Cholesky (LDLᵀ for the indefinite systems that
  constraints by multipliers give), with a fill-reducing ordering (nested
  dissection, or minimum degree first as the simpler). It is the default
  up to the sizes it fits in memory, because it is predictable and fails
  loudly.
- **Iterative**: conjugate gradients with an incomplete-Cholesky or
  algebraic-multigrid preconditioner for large solids; it reports its
  residual, and a run that stops short of the tolerance is an error, not a
  result.
- **Eigenvalues**: shift-and-invert Lanczos for the lowest modes.
- **Constraints**: by elimination where they are simple (a fixed node), by
  multipliers where they tie nodes together.
- **Determinism**: threads may be used, but every sum is taken in a fixed
  order, so the number of threads does not change the answer. A singular
  system (a part not held) is found and named as such, with the rigid
  motions that are free.

An established solver is a **test oracle only**, pinned to an exact
version, used in continuous integration and never shipped or linked:
CalculiX is the first choice, being open and reading a plain text input we
can write. It plays the part OpenCASCADE plays for STEP.

### Verification

In the order they are built, and none skipped:

1. **Patch tests** for every element: a constant strain field is
   reproduced exactly on a distorted patch. An element that fails is not
   used.
2. **Closed forms worked by hand**, in a `check_studies.py` beside
   `check_goldens.py`, with the working written out: a bar in tension, a
   cantilever (Euler–Bernoulli and Timoshenko), a thick cylinder under
   pressure (Lamé), a plate with a hole (Kirsch), a sphere under pressure,
   a simply supported plate, a bar's and a beam's natural frequencies, a
   rod with a temperature across it.
3. **Convergence**: each of those at three mesh sizes, with the rate of
   convergence asserted, not only the finest answer. The wrong rate is a
   bug even when the number looks right.
4. **The NAFEMS benchmarks**, cited by name and number with their
   published target: the LE series for linear elasticity (LE1 the
   elliptic membrane, LE10 the thick plate, LE11 the solid cylinder under
   thermal load), the FV series for free vibration, the T series for
   thermal.
5. **The oracle**: the same mesh solved by the pinned established solver,
   agreeing to a stated tolerance, on every golden study.
6. **Method of manufactured solutions** for anything with no closed form.

A result carries an **estimate of its own discretisation error** (the
jump in stress between elements, as Zienkiewicz and Zhu recover it), as a
measure now carries what it may be out by, and an expectation on a result
counts that estimate against itself in the same way.

### Preparing a model for analysis

- **Defeaturing** removes what the analysis does not need: small holes,
  rounds, chamfers, logos. It is built on deleting a face and healing the
  gap (`remove_face`) and on pushing a face (`push_face`), which exist. It
  is written in the document as features of a study's own copy of the
  body, so the design is untouched and the simplification is visible,
  reviewable and repeatable. It is chosen by rule ("holes under 2 mm",
  "rounds under 1 mm") resolved to persistent names at build.
- **Mid-surfaces** for thin parts: pairs of faces a constant small
  distance apart are found (the wall-thickness query above), the surface
  midway is made by offsetting one of them by half (the offset surfaces of
  record 0017), the mid-surfaces are extended and trimmed to meet where
  walls join, and each carries its thickness as a field. Where a part is
  thin in places and thick in others, shells and solids are joined by a
  stated coupling, not by hoping the meshes agree.
- **Symmetry** is declared against a plane and checked against the
  geometry before it is used.

## Consequences

- The kernel gained one obligation it did not meet and has one left. A
  face can now give each of its edges in its own parameters, as a checked
  drawing (`face_outline`). The distance between faces, and with it the
  thickness of a wall, is still to be made a query before stage 7.
- Poles, slivers and badly behaved parameters, already on the
  hard-problems list for the kernel's own sake, are also what a mesher
  trips on. Work on them is work on this.
- Meshing in space rather than in parameters costs speed on simple faces.
  It is the choice that does not fail on hard ones, and a faster method
  can be added behind it.
- Writing our own sparse solvers is a large piece of work. It is bounded
  by the oracle and the benchmarks, which say when it is right, and by the
  direct solver being enough for the first releases.
- Nothing in this record slows or changes a document that has no study.

## Not decided here

Nonlinear analysis (large displacement, contact, plasticity), dynamics
beyond modes, fluid flow, and the form studies take in the document's
syntax. Each needs its own record before its code.
