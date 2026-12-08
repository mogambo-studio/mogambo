# 0007. Persistent naming and selection

Status: Accepted

## Context

A feature history refers to the geometry that earlier features made. A fillet
is applied to *these edges*; a sketch is drawn on *that face*; a hole is
positioned from *this vertex*. When an earlier feature is edited and the model
is rebuilt, every face, edge and vertex is created again. Each reference must
then find the entity that the user, or the program, meant — or say clearly
that it cannot.

This is the *topological naming problem*. It is the most common source of
broken models in parametric CAD. Change the depth of an extrusion, and a
fillet three features later lands on the wrong edge, or vanishes.

Mogambo makes it more pressing, not less. An AI agent cannot see a highlighted
edge. It needs to say "the edges of the hole" or "the top face of the boss",
have that resolved, and have it stay resolved when it changes a dimension a
moment later.

### How it has been approached

- **Indices.** The first systems referred to "face 7". Any change to the
  order of computation renumbers everything. Rejected out of hand.
- **Geometric selection.** Scripted CAD tools select by geometry: "the face
  with the largest Z", "edges parallel to X". Readable, and robust to some
  edits, but it describes where something happens to be, not what it is. A
  part rotated or redesigned breaks the selector, and many real selections
  have no simple geometric description.
- **Generative names.** Research from the 1990s (Capoyleas, Chen and Hoffmann,
  *Generic naming in generative, constraint-based design*, 1996; Kripac,
  *A mechanism for persistently naming topological entities in history-based
  parametric solid models*, 1997) names an entity by how it was made: the
  feature that created it and the input it was swept from. Ambiguities are
  resolved by naming neighbours. This is the basis of most serious work since.
- **Attributes carried through operations.** Commercial kernels let the
  application attach attributes to faces and edges and define what happens to
  them when an entity is split or merged. Applications build naming on top.
- **Queries.** Some modern systems store a reference not as a name but as a
  query evaluated against the rebuilt model, such as "faces created by
  feature `extrude1`" or "the end cap of `extrude1`". This expresses intent
  directly.
- **Retrofitted element maps.** FreeCAD added history-encoding element names
  in version 1.0 after many years of broken models. Its experience is the
  clearest evidence that naming cannot be bolted on later: every operation
  must take part in it, from the start.

## Decision

Two layers. **Names** are the identity of every entity, assigned by the
operation that creates it, according to rules that depend on design intent and
never on the order of computation. **Queries** are what commands and the
feature history store: expressions over names, topology and geometry that are
evaluated afresh on every rebuild.

### Names

Every face, edge and vertex of every body has a name. A name is a structured
value built from these forms:

| Form | Text | Meaning |
|---|---|---|
| Generated | `boss:side(sk1:l3)` | Created by feature `boss` in role `side`, from the input named `sk1:l3` |
| Generated, no input | `boss:cap.end` | Created by feature `boss` in role `cap.end` |
| Fragment | `split(boss:cap.end; cut1:side(sk2:a1))` | The piece of a split entity that is bounded by the listed entities |
| Merger | `merge(boss:cap.end; rib:cap.end)` | One entity that replaced several |
| Edge | `edge(A; B)` | The edge where faces A and B meet |
| Vertex | `vertex(A; B; C)` | The vertex where faces A, B and C meet |
| Instance | `pat1[2,0]{boss:cap.end}` | Instance `[2,0]` of a pattern of what is inside the braces |
| Ordinal | `edge(A; B)#1` | The second of several entities that no rule above could tell apart |

The rules behind them:

1. **Names come from intent, not computation.** A name is built from feature
   identifiers, the roles an operation defines (`side`, `cap.start`,
   `cap.end`) and the names of the inputs. It never contains a position, a
   size, a counter, or an index into a list of results.

2. **Feature and sketch identifiers are stable.** They are assigned when the
   feature or sketch entity is created, stored in the document, and never
   renumbered. Reordering or inserting features does not change them.

3. **Faces are primary; edges and vertices are named by the faces they lie
   between.** Faces correspond to design intent: an extrusion makes one side
   face per profile segment. Edges and vertices are consequences of where
   faces meet, and naming them that way makes them follow their faces through
   edits automatically. An edge that is not between two distinct faces, such
   as the seam of a cylinder or the boundary of an open sheet, is named by
   the operation that made it.

4. **Splits and merges are explicit.** When an operation divides an entity,
   each piece is a *fragment* named by its parent and by the entities that
   bound it which were not there before. When an operation unites several
   entities, the result is a *merger* listing them all. Nothing is renamed
   silently.

5. **Pattern instances carry their position in the pattern.** The index is in
   the pattern's own terms, such as `[i]` along a line or `[i,j]` in a grid,
   so changing a count from 4 to 6 keeps the names of the first four.

6. **Ordinals are a last resort and are marked as such.** When entities share
   a name that no rule distinguishes (for instance two halves of a perfectly
   symmetric split), they are ordered by a deterministic geometric key in the
   creating feature's own coordinate frame and given an ordinal suffix. A
   reference to an ordinal name is *weak*, and the engine says so whenever
   one is created or resolved, so that a person or a program can replace it
   with something more meaningful.

7. **Every operation has a written naming contract**, tested like any other
   behaviour: which roles it creates, what each output is named from, and
   what it does to the names of the entities it modifies.

Names have a canonical text form, shown in the table, which appears in
documents, reports and error messages. It is meant to be read by people and
by language models: `edge(boss:cap.end; boss:side(sk1:l3))` says which edge it
is without any picture. Inside the engine, names are interned in a table so
that comparing two names is cheap; the table's internal numbers are never
written out. When the engine has to order entities, for output or for any
decision, it orders them by canonical text, so order never depends on how a
model was computed.

### Resolving a name after a rebuild

A stored name *matches* an entity in the rebuilt model if:

- the entity has exactly that name; or
- the entity is a fragment of something that matches (the referenced entity
  was split); or
- the entity is a merger and one of its parts matches (the referenced entity
  was merged into something larger); or
- the two names have the same form and their parts match one by one (an edge
  whose faces were split or merged is still the same edge between them).

A match records how it was made: *exact*, *fragment* or *merger*. The consumer
of the reference decides what is acceptable:

- A **set reference**, such as the edges a fillet applies to, takes every
  match. If the edge was split in two, the fillet applies to both pieces,
  which is what was meant.
- A **single reference**, such as the face a sketch lies on, needs exactly
  one match, or several fragments that lie on the same surface. Otherwise
  it fails.

A reference that matches nothing fails with a structured error naming what
was lost, the feature that last produced it, and the closest surviving names.
A reference never silently moves to a different entity.

### Queries: selection by meaning

Commands and the feature history do not store raw names. They store queries,
which are evaluated against the model each time it is built. A query combines:

- **Provenance**: entities created by a feature, in a role, from an input.
  "The top face of the boss" is `created_by: boss, role: cap.end`.
- **Topology**: the edges of a face, the faces around a vertex, faces adjacent
  to a face, the boundary of a selection.
- **Geometry**: surface type, normal direction, radius, area, position
  relative to a plane, largest or smallest by a measure.
- **Set operations**: union, intersection, difference.
- **A name**, when nothing more meaningful is available.

A query can carry an **expected count** ("exactly 4 edges"). If the rebuilt
model gives a different number, the query fails and says so, rather than
silently filleting three edges or five.

The engine also works in the other direction. Given an entity, it can
**describe** it in this vocabulary ("the end cap of `boss`") and **propose the
most robust query** that selects a given set of entities, preferring
provenance, then topology, then geometry, then names, and avoiding ordinals.
The graphical client uses this when a person clicks an edge; an agent uses it
to turn something it found by geometry into a reference that will survive
edits. The exact syntax of queries belongs to the command API and the source
format, and is settled with them.

## Consequences

Every modelling operation must name its outputs according to its contract.
This is a real cost in every operation that is written, and it is paid from
the first one. It is the cost FreeCAD paid later, at far greater expense.

Names are longer than numbers, and interning is needed to keep them cheap.

The topology data structure must hold a name on every face, edge and vertex,
and operations must report splits and merges. That is a requirement on the
B-rep design, which comes next.

Because edges are named by their faces, the rare case of two faces meeting in
several separate edges needs care: these edges are told apart by the faces at
their ends, and only then by ordinal.

Names make output order stable across edits, which makes diffs of exported
models small and meaningful.

Tests for naming are part of the verification strategy. For every operation:
changing a parameter that does not change topology must preserve every name;
changing one that does must change only the names the contract says it
changes.

## Note: faces meeting more than once

Extrusions and revolutions name each edge between two side faces after
those faces, and each corner vertex after the faces around it. Where a
profile's curves meet twice, as a line and an arc do in a D, two edges
would share a name. Such edges, and their vertices, take ordinals ordered
by the identifiers of the sketch points they come from, which do not
change when dimensions do: `edge(boss:side(d:flat); boss:side(d:round))#0`
comes from the point whose identifier sorts first. Names that are already
unique are unchanged.
