# 0009. The boundary representation

Status: Accepted

## Context

A solid is represented by its boundary: the faces that enclose it, the edges
where faces meet and the vertices where edges meet, each attached to the
geometry it lies on (record 0008). This record fixes the data structure: which
entities exist, how they refer to one another, how a body comes into
existence, and what makes a body valid.

Earlier records constrain it:

- Every face, edge and vertex carries a name (0007).
- Topology is authoritative: decisions are recorded in it, not re-derived
  from geometry (0006).
- There is one resolution and no local tolerances (0006).
- The engine is deterministic, has no global state and must support cheap
  transactions and many engines in parallel (0002, 0003, 0004).

## Options considered

**Entity hierarchy.** The established kernels converge on the same shape:
body, lump or region, shell, face, loop, coedge (a *fin* or *half-edge*: one
side of an edge as used by one face), edge, vertex. The coedge is what lets an
edge be shared by two faces with opposite orientations, and is essential.
Simpler structures (faces as vertex lists) cannot represent curved edges,
seams or holes properly. The established hierarchy is adopted.

**Mutable graph with pointers or in-place edits.** The usual design in
older kernels. It makes undo, transactions and parallel use hard, and it ties
identity to memory addresses.

**Bodies as values.** Each body owns arrays of its entities, which refer to
one another by index into those arrays. A modelling operation reads its input
bodies and builds new ones; it never edits a body in place. Bodies can be
shared between threads, kept for undo, and compared, with no locking.
Copying costs time proportional to body size per operation, which is small
next to the geometric work of the operation itself, and can be reduced later
by sharing unchanged parts without changing the model.

**Validity by construction versus validity by checking.** Euler operators
build topology through small steps that each preserve validity. They
guarantee topological consistency but not geometric consistency, and they
make many operations awkward to write. The alternative is to let operations
assemble topology freely and to check the result completely before it may
exist as a body.

## Decision

### Entities

A **body** is one of:

- a **solid**: one or more *lumps*, each a connected volume bounded by one
  outer shell and any number of void shells, all closed;
- a **sheet**: one or more open or closed shells with no volume;
- a **wire**: edges and vertices with no faces (the result of a sketch).

Below the body:

| Entity | Holds |
|---|---|
| Lump | Its shells, the first being the outer boundary |
| Shell | A connected set of faces |
| Face | A surface, a sense (whether its normal agrees with the surface's natural normal), its loops, a name |
| Loop | A cyclic sequence of coedges |
| Coedge | An edge, a sense (whether it runs with the edge), the loop it belongs to |
| Edge | A curve, a parameter interval, a start and an end vertex, its coedges, a name |
| Vertex | A point, a name |

A face has no distinguished "outer" loop. Loops are oriented so that, looking
at the face from the side its normal points to, the face lies to the left of
every loop. That rule works on every surface, including a cylindrical band
with two boundary circles, where "outer" means nothing.

An edge runs from its start vertex at the start of its interval to its end
vertex at the end. A closed edge, such as a full circle, has the same vertex
at both ends. On a periodic surface, a face may use one edge twice, once in
each direction, as the seam of a cylinder; such an edge is named by the
operation that made it (record 0007).

Indices into a body's arrays are internal. They are never written out and
never used as identity; names are the identity.

### Bodies are values

A body owns its entities, its geometry and the table of its names. It does
not refer to anything outside itself, so it can be moved between engines and
threads, stored, and compared on its own. Operations take bodies and produce
new ones. Combining bodies re-interns names into the result's table.

### A body exists only if it is valid

Bodies are assembled with a builder. Finishing the builder runs the complete
validity check and returns either a body or the full list of problems found,
each naming the entities involved by their names. There is no way to hold an
invalid body, so no operation ever has to defend against one.

The check covers **topology**:

1. Every reference is in range and every back-reference agrees.
2. Every loop is closed: each coedge ends where the next begins.
3. In a solid, every edge has exactly two coedges, running in opposite
   directions; in a sheet, one or two. This makes the orientation of the
   whole shell consistent.
4. Every shell is connected, every face has a loop, every loop a coedge,
   every edge a coedge and every vertex an edge.
5. Each closed shell satisfies the Euler–Poincaré formula,
   `V − E + 2F − L = 2(1 − g)`, for a whole number `g ≥ 0`, its genus.
6. No two faces, edges or vertices share a name.

and **geometry**, against the single resolution (record 0006):

7. The ends of every edge's curve coincide with its vertices.
8. Every vertex lies on the surface of every face around it.
9. Every edge lies on the surface of every face it bounds.
10. Edges are longer than the resolution, and distinct vertices are farther
    apart than it.
11. Loops on planar faces have the orientation the rule above requires.

Check 9 currently samples the edge. When certified approximations arrive
(record 0008), it becomes a certified check, and analytic pairs (a line on a
plane, a circle on a cylinder) are checked exactly. Check 11 extends to curved
faces with the same work.

The checks are linear in the size of the body except vertex separation, which
sorts. They run on every body that is built. If profiling later shows the
geometric checks to matter, they may be run only on the entities an operation
changed, but they are never switched off.

### What operations report

An operation's outputs carry names that already record what happened (record
0007): new entities, kept entities, fragments and mergers. No separate
history map is kept beside the body; the names are the history.

### Not yet decided

- Non-manifold bodies (edges shared by more than two faces, faces inside
  solids), needed for multi-body work and some simulation meshing. The
  structure admits them, since an edge holds a list of coedges, but the
  checker rejects them until a record defines their rules.
- Parameter-space curves on faces. They are derived data, computed when
  needed and cached; they are not part of what defines a body.

## Consequences

Every operation pays for a full validity check of its result. In return, an
invalid body can never reach a later operation, a file or a user, and
problems are reported where they were caused.

Value semantics cost a copy per operation. Transactions, undo, parallel
variation of a design and thread safety come free.

A face has no outer loop, so code that wants one, such as some meshing
methods on planes, computes it from orientation.
