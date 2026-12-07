# 0006. Units, model space and the tolerance model

Status: Accepted

## Context

A geometry kernel computes with 64-bit floating-point numbers, and almost
nothing it computes is exact. The intersection of two cylinders cannot be
written down as a finite set of numbers; a point computed as lying on two
surfaces is, in fact, slightly off both. So the kernel must constantly decide
whether two things that are numerically different are meant to be the same:
does this edge end at that vertex, does this curve lie on that face, are these
two planes the same plane.

How those decisions are made is the single largest factor in whether a kernel
is robust. Most of the failures users see as "the boolean failed" or "the
fillet failed" are, underneath, two decisions that contradicted each other.

### How existing kernels do it

**Parasolid** works in metres inside a fixed *size box* one kilometre on a
side, with a *session precision* of 1e-8 m (10 nm) and an angular precision
of 1e-11 radians. Positions closer than the precision are the same. The fixed
box is what makes a fixed absolute precision meaningful: it bounds how much
rounding error any coordinate can carry. Where data cannot meet the session
precision, typically imported data, Parasolid can attach a larger local
tolerance to individual edges and vertices ("tolerant modelling").

**ACIS** has a global absolute resolution (`SPAresabs`, 1e-6 by default) and
a normal resolution (`SPAresnor`, 1e-10), and also supports tolerant edges and
vertices.

**Open CASCADE** gives every vertex, edge and face its own tolerance, with the
rule that a vertex's tolerance is at least that of its edges, and an edge's at
least that of its faces. The default minimum is 1e-7. Operations that cannot
meet the current tolerances *increase* them so that the result is formally
valid.

### Where they regret it

Local tolerances solve the immediate problem and create a worse one.

- **Tolerance inflation.** Each operation that cannot meet a tolerance raises
  it a little. Tolerances spread to neighbouring entities through the
  vertex-edge-face rule and compound across a feature history. A model that
  has been through a few dozen operations can carry tolerances orders of
  magnitude above the nominal value.
- **Contradictory decisions.** With large, varying tolerances, the kernel can
  conclude that a point is on an edge (using the edge's tolerance) and not on
  the adjacent face (using the face's). Subsequent operations act on both
  conclusions and fail, or worse, produce an invalid body.
- **Non-transitive coincidence.** A within tolerance of B and B within
  tolerance of C does not make A within tolerance of C. Kernels that merge
  greedily produce results that depend on the order in which entities were
  visited, which also defeats determinism (record 0004).
- **Scale confusion.** Kernels that use a fixed absolute tolerance without a
  fixed model size, or let users change the tolerance, see models that work
  at one scale and break at another.

## Options considered

1. **Exact arithmetic throughout.** Rational or algebraic numbers, so that
   every decision is exactly right. Works for polyhedra; does not work for
   NURBS and offset surfaces, whose intersections have no finite exact
   representation, and is orders of magnitude slower. Rejected as the general
   model, though exactness is used where it is natural (below).
2. **Per-entity tolerances, growing as needed** (the Open CASCADE approach).
   Never fails formally, but yields inflation and contradictions. Rejected.
3. **One fixed resolution in a fixed model space, with local tolerances as an
   escape hatch** (the Parasolid approach). Proven in production for decades.
   The escape hatch is where the trouble enters.
4. **One fixed resolution in a fixed model space, with no escape hatch inside
   modelling.** Operations meet the resolution or fail with a precise error.
   Computed geometry is defined exactly and approximated with certified error,
   so approximation never forces a tolerance up. Imported data that cannot be
   repaired to the resolution is kept outside the modelling world.

## Decision

Option 4.

### The model space

The model space is a cube one kilometre on a side, centred on the origin.
Every coordinate of every position satisfies |c| <= 500 m. Positions outside
it are rejected with the error `outside_model_space`.

The **linear resolution** is 10 nm (1e-5 mm). Two positions closer than the
resolution are the same position. No meaningful feature is smaller than it.

The **angular resolution** is 1e-11 radians, which is the linear resolution
divided by the edge of the model cube. Two directions closer than this are the
same direction, and two lines through a common point that are judged parallel
stay within the linear resolution of each other everywhere in the model.

Why these numbers. A 64-bit float carries 53 significant bits. At the edge of
the model, 5e5 mm, one unit in the last place is about 5.8e-11 mm, so the
resolution is about 170,000 units in the last place: roughly 17 bits of
headroom for rounding error to accumulate through a construction before it can
reach the size of a decision. The range covers everything from watch parts
(features of tens of micrometres, a thousand times the resolution) to
buildings and ships, and comfortably covers machining (around 1 um) and
3D printing (around 10 um). It is the same space Parasolid has used for
decades, which is evidence that it suits real mechanical work.

Work outside this range, such as micro-fabrication below the micrometre or
structures larger than a kilometre, would need a different model space. Since
tolerances are values passed through the kernel, never globals, a document
could later declare another space without any change to kernel numerics. That
is not built now.

### Units are notation, not geometry

A document declares the unit its lengths are written in: `um`, `mm` (the
default), `cm`, `m`, `in` or `ft`. The inch and foot are the international
definitions, exactly 25.4 mm and 304.8 mm.

**Coordinates are stored exactly as written, in the document's unit, and are
never converted.** Instead the kernel expresses its tolerances in that unit:
the resolution of an inch document is 1e-5 / 25.4 in. This is numerically
equivalent, because floating-point precision is relative, and it means a
dimension typed as `0.5` in an inch document stays exactly `0.5` and is never
seen as `0.49999999999999994`. Conversion happens only where documents of
different units meet, as when an assembly places an inch part in a millimetre
model, or when an exchange format fixes its unit (URDF and MJCF use metres).

Angles are written in degrees at the API, in fields whose names end in `_deg`
(record 0003), and are exact for multiples of 90 degrees (record 0004).

### One resolution; no tolerance growth

There is one resolution, and every valid body meets it. A valid body satisfies
these invariants:

1. **Incidence.** Every vertex lies within the resolution of each edge and
   face it bounds; every edge lies within the resolution of each face it
   bounds, along its whole length.
2. **Separation.** Entities that are not incident are separated by more than
   the resolution. A body has no hidden coincidences.
3. **Size.** No edge is shorter, and no face narrower, than the resolution.
   The exact sliver limits are fixed when the validity checker is written.

**Modelling operations never create local tolerances.** An operation that
cannot produce a valid body at the resolution fails, with a structured error
that says where and why: the two faces that meet too obliquely, the sliver
that would be created, the vertices that are ambiguously close. A failure
with a precise reason is worth more than a formally valid body that will break
three features later, and it is far more useful to a program trying to fix
its own input.

### Computed geometry is exact in definition

The usual reason a kernel must loosen a tolerance is that it approximated
something: the intersection of two freeform surfaces stored as a spline that
lies only roughly on both. Mogambo separates what a curve *is* from how it is
*evaluated*.

- Analytic geometry is kept analytic: lines, circles, ellipses, planes,
  cylinders, cones, spheres and tori are stored exactly, and intersections
  between them that have analytic forms (a plane and a cylinder meet in a line
  or an ellipse) are recognised and kept exact.
- A curve or surface that has no closed form, such as a surface-surface
  intersection or an offset, is stored as its **definition** (the surfaces it
  comes from and which branch is meant) together with an **approximation and
  a certified bound** on how far the approximation can be from the true curve.
  Where the bound is not good enough for a decision, the kernel refines the
  answer against the definition rather than loosening the decision.

So approximation is an evaluation strategy, never a reason to widen a
tolerance. This shapes the geometry layer and is recorded here because it is
what makes "no tolerance growth" achievable rather than aspirational.

### Decisions are made once and recorded in topology

Every geometric decision — are these coincident, does this point lie on that
curve, do these surfaces intersect here — is made **once**, by one predicate,
and the result is recorded in the topology. Later code reads the topology; it
never re-derives the same fact from the geometry, where a second computation
might disagree with the first. When topology and geometry seem to disagree,
topology is right and the geometry is evaluated near it.

This is the property that keeps a kernel consistent: it is impossible for two
parts of an operation to hold contradictory beliefs about the same incidence,
because there is only one belief, stored in one place.

### Coincidence is never chained

Because coincidence is not transitive, an operation that finds a cluster of
nearly coincident entities whose overall extent is larger than the resolution
does not merge them one by one. The situation is ambiguous, and the operation
fails with the error naming the cluster. Merging is order-independent by
construction: either every member of a cluster is within the resolution of
every other, or nothing is merged.

### One predicate module

All tolerance decisions go through `mogambo_math::Tolerance`: whether points
coincide, whether a length is zero, whether directions are parallel, whether a
position lies in the model space, and the predicates to come. Kernel code
never compares against a literal epsilon. Adding a predicate means adding it
there, with:

- a written error analysis showing that the floating-point error of computing
  it, for inputs anywhere in the model space, is far below the resolution;
- tests that compare it with an extended-precision reference on random and
  adversarial inputs.

The error analysis is what lets the kernel use ordinary floating-point
arithmetic safely. Once a predicate has decided that two things are *not* the
same, they are more than the resolution apart, and the rounding error is
orders of magnitude smaller than that, so questions such as "which side?"
are answered reliably without exact arithmetic. Exact or extended-precision
arithmetic is reserved for the rare predicate whose error analysis shows it is
needed.

### Imported geometry

Data from other systems routinely has gaps of 1e-6 mm to 1e-3 mm between
faces that should meet. Import repairs it to the resolution: it merges
vertices within the source's stated tolerance, re-intersects neighbouring
surfaces to rebuild edges exactly, and closes gaps. A body that is fully
repaired is an ordinary body.

A body that cannot be repaired is still imported, as a **reference body**. It
can be displayed, measured, meshed, exported and used as a target for
positioning, but it cannot be an input to a modelling operation. The import
report lists every defect and where it is. The kernel's invariants hold
everywhere in the modelling world because nothing enters it without meeting
them; improving the repair widens what enters, without changing the rules.

## Consequences

Some operations that other kernels "succeed" at, by quietly loosening a
tolerance, will fail in Mogambo with an explanation. The explanation has to be
good enough that a person or a program can act on it.

Certified approximation, exact analytic intersections and a serious repair
step on import are substantial work in the geometry and exchange layers. They
are the price of a kernel whose results can be trusted after a hundred
operations as much as after one.

Some imported files will arrive as reference bodies until the repair step is
good enough for them.

Documents in different units can be combined only through an explicit
conversion at the boundary between them.

The engine now enforces the model space on every position and reports
documents with their unit. The predicates in `Tolerance` are the first of the
set; each new one comes with its error analysis.
