# 0011. The sketch constraint solver

Status: Accepted

## Context

Most features start from a sketch: 2D points, lines, arcs and circles, tied
together by constraints (coincident, tangent, parallel, perpendicular) and
dimensions (this length is 40, this angle is 30 degrees). The solver moves the
geometry until every constraint holds. Later, the same machinery positions
parts in an assembly, in 3D.

What a good solver must do:

- **Solve correctly and quickly**: a few hundred entities at interactive
  rates while a person drags a point.
- **Choose the expected solution.** A sketch usually has several solutions:
  a triangle given three side lengths can be flipped. The solver must keep
  the one the user meant, which almost always means the one closest to the
  current shape, and must not jump to another when a dimension changes.
- **Explain itself.** Which parts are still free to move, and how; which
  constraints conflict or are redundant, named exactly. For a person this is
  the "fully defined" indicator and the conflict dialog. For an AI agent it
  is the difference between guessing and knowing what to add next.
- **Be deterministic** (record 0004).

### How it has been done

- **Graph-constructive solvers** decompose the constraint graph into rigid
  pieces that can be solved in closed form, such as triangles, and assemble
  them. This is how the commercial component used by most mechanical CAD
  works, following research from the late 1980s and 1990s (Owen, *Algebraic
  solution for geometry from dimensional constraints*, 1991; Hoffmann and
  colleagues on decomposition). Fast, predictable, with good diagnostics, but
  needs a numerical fallback for configurations that do not decompose.
- **Whole-system numerical solvers** write every constraint as an equation
  and solve them all at once with Newton's method or a least-squares method
  (SolveSpace, FreeCAD's sketch solver). Simple and general, but on large
  systems they can converge to an unexpected solution, and their diagnostics
  come from numerical rank, which is fragile near degeneracy.

## Decision

A hybrid: **structural decomposition, then numerical solution of small
blocks, with closed-form solutions where they exist.**

### Formulation

Each sketch entity has parameters: a point has `x, y`; a circle has a centre
and a radius; a line is defined by its two end points. Each constraint is one
or more equations over those parameters. Variables and equations are ordered
by entity and constraint identifiers, so the system is the same however it
was built.

Derivatives come from forward-mode automatic differentiation with dual
numbers, implemented in the project. Every constraint's Jacobian is then
exact by construction, and adding a constraint type means writing its
equation once, not its derivatives by hand.

### Decomposition

The equations and variables form a bipartite graph. A maximum matching and
the Dulmage–Mendelsohn decomposition split it into three parts:

- **over-determined**: more equations than unknowns, so some constraints are
  redundant or conflicting. These are reported by name before any solving;
- **well-determined**: further split into strongly connected blocks, each
  solved in sequence, each one small;
- **under-determined**: degrees of freedom remain. These are allowed, as in
  all CAD, and are reported.

Structural analysis sees the shape of the system, not its numbers. Some
redundancy is numerical (three lines constrained parallel in a cycle, a
triangle with collinear points), so each block's Jacobian rank is also
checked, by QR factorisation with column pivoting, with the rank threshold
tied to the model resolution. Conflicts found this way are reduced to a
minimal set of constraints before being reported.

### Solving a block

Small blocks that match a known pattern, such as a point at given distances
from two known points (two circles meeting), are solved in closed form, and of
the possible roots the one nearest the current geometry is taken.

Other blocks are solved with a damped Newton method (Levenberg–Marquardt) that
starts from the current geometry. When a dimension changes by a large amount,
the change is applied in steps and each step starts from the previous result
(continuation), so the solution follows the same branch rather than jumping
to a mirror image. Free parameters in under-determined parts are changed as
little as possible (the minimum-norm step), so geometry the user did not
constrain stays where it was.

A block has converged when every residual is far below the resolution of
record 0006, so solved geometry meets the kernel's tolerance with room to
spare.

### Root choice is a rule, not an accident

The solution kept is the one continuously connected to the current geometry
as the inputs change from their old to their new values. That rule is the
same for the closed-form solvers (nearest root) and the numerical ones
(continuation from the current state), and it is what "the solver kept my
sketch the way I drew it" means. When no such solution exists, as when a
dimension makes a triangle impossible, the solver fails, names the
constraints that cannot be met together and leaves the sketch unchanged.

### What the solver reports

For every solve, in addition to the new geometry:

- the status of each entity: fully defined, or free, with its remaining
  degrees of freedom described (for example "line l3 can rotate about p2");
- every redundant or conflicting constraint, as a minimal named set;
- for a failure, which block failed and why.

These go into the command API's structured results, so an agent can add the
missing dimension to the right entity, or remove the right redundant one.

### Constraints

The first set: fixed, coincident, point on curve, horizontal, vertical,
parallel, perpendicular, tangent, equal length or radius, midpoint,
symmetric, distance, angle, radius and diameter. Each dimension can be
driving (it constrains) or driven (it only reports, and updates as the sketch
changes).

### Beyond sketches

Assembly mates are constraints between rigid bodies, each with six degrees of
freedom. The same decomposition, block solver and diagnostics apply, with 3D
transforms as the unknowns. The solver is written so that the entity and
constraint types are pluggable and the machinery is shared.

## Consequences

The decomposition, rank checks and diagnostics are more work than a single
global Newton solve. They are the parts that make the solver predictable and
able to explain itself, which is most of its value. Diagnostics are found
separately for each group of unknowns joined by equations, with the
threshold the whole sketch would use, so a sketch of many separate
profiles costs about as much as its profiles do apart: 800 dimensioned
holes take milliseconds. One profile of hundreds of connected entities is
still diagnosed as a single block, but its factorisation keeps to the rows
and columns each step changes, with every sum taken over the same terms
in the same order, so the decisions are those of the dense factorisation:
and of the columns within a tenth of the largest remaining norm it takes
the one with the fewest values, so the factorisation stays sparse. The
rank is still decided against the largest norm, as before. A closed
outline of 800 points diagnoses in under a second, fourteen times faster
than the dense factorisation, with the same report. Where several
constraints are redundant together, which of them is named may differ
from the dense choice; any of them is a correct answer.

Continuation makes large dimension changes slower than a single jump. It is
the price of never flipping a sketch unexpectedly.

The automatic differentiation and the dense linear algebra for small blocks
are written in the project, deterministic and without dependencies, in line
with record 0005.
