# 0013. Boolean operations

Status: Accepted

## Context

Union, subtraction and intersection of solids are how most real parts are
made: a hole is a cylinder subtracted, a boss is a block added, a pocket is
a profile extruded and subtracted. Every later feature that adds or removes
material (cut extrusions, holes, ribs, shells, fillets in part) reduces to a
boolean, so its correctness bounds the kernel's.

Booleans are also where kernels fail. The failures come from three places:

- **Intersections** of surfaces that touch, are tangent, nearly coincide or
  coincide exactly.
- **Classification**: deciding whether a piece of one solid lies inside the
  other, which goes wrong when a test ray grazes an edge or a face.
- **Assembly** of the kept pieces into a closed, consistently oriented
  shell, which goes wrong when the earlier steps disagree by a rounding
  error.

The forces:

- Results must be valid bodies (record 0009) or a precise refusal. A wrong
  answer that looks right is the worst outcome.
- Results must be deterministic (record 0004).
- Names must record what happened (record 0007): faces that were split are
  fragments, faces that were joined are mergers.
- Exact analytic geometry must stay exact (record 0008): a plane cut by a
  cylinder must leave a circle, not a polyline.

## Options considered

**1. Mesh booleans.** Convert both solids to triangles, combine, convert
back. Robust with exact arithmetic, but destroys analytic geometry and
names. Rejected for modelling; meshes stay an output format.

**2. Constructive solid geometry kept as a tree.** Never evaluate the
boundary; evaluate points on demand. Cheap to build, but every later
operation (fillets, measurements, export) needs the boundary anyway.
Rejected as the primary representation.

**3. Boundary evaluation by splitting, classifying and selecting.** Intersect
every face of one solid with every face of the other, split both solids'
faces along the intersection edges, classify each piece as inside, outside
or on the other solid, keep the pieces the operation calls for, and sew them
into a new body. This is what every production B-rep kernel does, in one
form or another. Chosen.

## Decision

### The algorithm

A boolean of solids `A` and `B` runs in six steps.

1. **Candidates.** Pairs of faces whose bounding boxes, enlarged by the
   resolution, overlap. Boxes are conservative, so no intersection is
   missed.

2. **Surface intersection.** For each candidate pair, the intersection of
   the two surfaces. Analytic pairs have closed forms and are handled by a
   table of cases, each returning exact curves: plane and plane give a line;
   plane and cylinder give one or two lines, a circle or an ellipse; plane
   and sphere a circle; coaxial surfaces of revolution circles; and so on.
   Coincident surfaces are detected and reported as such, not intersected.
   Pairs with no closed form produce an *intersection curve* (record 0008)
   once that type exists; until then they are refused with an error naming
   the two faces. Nothing is approximated silently.

3. **Trimming and imprinting.** Each intersection curve is cut where it
   crosses the boundaries of both faces, and only the parts inside both
   faces are kept. These become new edges. Existing edges are split where
   new edges end on them.

4. **Splitting faces.** Each face, with the new edges that lie on it, is cut
   into fragments: at every vertex, the edges are ordered by the direction
   in which they leave it, measured in the surface's tangent plane, and
   loops are traced by always taking the next edge in turn. Loops are then
   grouped into faces by orientation and containment.

5. **Classification.** Each fragment is classified against the other solid
   as inside, outside, or on its boundary with the same or the opposite
   orientation. A fragment touching the intersection is classified by its
   neighbours across the new edges when possible, which needs no geometry.
   Otherwise one point well inside the fragment is tested by casting a ray:
   the ray's direction comes from a fixed sequence, and a ray that passes
   within the resolution of an edge or meets a face tangentially is
   discarded and the next direction is used. All fragments connected
   without crossing a new edge share a classification, so only one point per
   connected region is tested.

6. **Selection and assembly.**

   | Operation | Keeps from `A` | Keeps from `B` | Coincident faces kept |
   |---|---|---|---|
   | Union `A ∪ B` | outside `B` | outside `A` | same orientation, once |
   | Subtraction `A − B` | outside `B` | inside `A`, reversed | opposite orientation, from `A` |
   | Intersection `A ∩ B` | inside `B` | inside `A` | same orientation, once |

   The kept fragments are sewn along their shared edges into shells, and
   shells into lumps. The result is built through `BodyBuilder` and checked
   in full; a result that fails the check is an error, never returned.

### Results that are not one solid

- An empty result (`A − A`, or the intersection of disjoint solids) is
  reported as empty, not as an error and not as an invalid body.
- A result in several pieces is one body with several lumps.
- A result that would be non-manifold (two solids touching along an edge or
  at a point) is refused with an error naming the touching entities, until
  non-manifold bodies are defined (record 0009, not yet decided).

### Tolerance

Every comparison uses the document's resolution and angular tolerance
(record 0006). Decisions such as "these two planes coincide" or "this point
lies on that edge" are made once, in step 2 or 3, and every later step uses
the recorded decision rather than recomputing it, so the steps cannot
disagree.

**What counts as touching.** A point is on a surface, and a piece of one
face lies on another face, within ten times the resolution: 100 nm. Two
bodies that pass through each other by less than that are touching, and
have nothing in common; two that are apart by less are touching too. The
resolution is a length, the same in every document (record 0006), so this
does not change with the unit: a part written in micrometres is cut at
the same real depths as the same part written in millimetres, though
every number in it is a thousand times larger. There is no finer setting,
by that record's decision; a feature smaller than 100 nm is below what a
boolean tells apart. The stress set has the same cylinder dipping into
the same block in both units: 0.0002 mm in is answered in both, 0.00005
mm in is touching in both.

**A piece is judged by all of it.** A fragment of a face is inside the
other body, outside it, or lying on one of its faces. It lies on a face
only if a point of it does, the two face the same or opposite ways there,
and the fragment's whole boundary lies on that face's surface; one point
is not enough, since a point may happen to be close to a face the
fragment only passes near. The point used is clear of the fragment's own
boundary by a quarter of the step taken in from its edge, and if it is
within touching distance of a face the fragment does not lie on, another
is taken. A fragment with no point clear of every such face is refused,
saying so; the boolean does not guess which side it is on.

### Naming

Following record 0007:

- A face that comes through whole keeps its name.
- A face split into several kept pieces gives each piece a fragment name,
  `split(parent; bounding faces)`, listing the faces from the other solid
  that bound it. Pieces that would still share a name get ordinals.
- Coincident faces kept as one face are named as a merger of both.
- New edges are named by the two faces they lie between, as every edge is.

The feature that performs the boolean names nothing itself, except through
the tool body it creates, such as a cut extrusion's side faces.

### Order of implementation

The algorithm is general, but the intersection table is filled in
gradually. Each step comes with property tests (record 0012): the algebraic
laws, `vol(A ∪ B) = vol(A) + vol(B) − vol(A ∩ B)`, results moved by rigid
motions, and agreement with meshes.

1. Planes with planes: every polyhedral solid.
2. Planes with cylinders whose axis is perpendicular or parallel to the
   plane: holes, slots and bosses in prismatic parts.
3. Oblique planes with cylinders (ellipses), cones and spheres with planes.
4. Surfaces of revolution with each other where the axes coincide or are
   parallel.
5. The general case, through intersection curves.

### Progress

Steps 1 to 4 are done. Two parts of the implementation are general rather
than a table of cases, so later surfaces need little new code:

- **Curves meeting surfaces.** Each surface's equation, written along the
  curve, is a polynomial in one parameter (conics use the half-angle
  substitution, in two charts so the parameter stays bounded). Its real
  roots are isolated exactly by the roots of its derivatives and found by
  bisection, then refined by Newton's method on the true distance. Where
  the curve touches without crossing, the derivative's roots find it.
- **Faces as regions.** A face's loops are drawn in its surface's
  parameters. Lines and arcs on planes are drawn exactly; every other curve
  is drawn by its parameter and refined where a question needs it, and
  distances to it are measured in space. On closed surfaces a point's
  winding number is summed over its copies a period apart, and a loop
  through a sphere's or cone's pole runs along the pole's line.

Step 5 is done for every pair of analytic surfaces. Where a pair has no
closed form, the intersection is traced (the `Intersection` curve of
record 0008):

- **Every branch is found.** One surface's parameters are subdivided. The
  other surface's signed distance changes no faster than the point moves,
  so a cell whose centre is further from it than the cell's own reach
  holds no intersection and is dropped. What remains is subdivided to a
  small size and bisected to points on both surfaces. Only a closed loop
  smaller than the smallest cell can be missed, which means the surfaces
  almost touch.
- **Each branch is traced** from such a point, stepping along the cross
  product of the normals and returning to both surfaces by Newton's
  method, inside a box around the two faces. Between points the curve is
  a Hermite cubic; a step is kept only if the cubic's middle is within a
  hundredth of the resolution of the true intersection.
- **Surfaces meeting tangentially are refused**, naming both faces: there
  the direction of the curve is undefined and tracing would guess.

The fit is checked at the middle of each piece, where a cubic's error
peaks; it is not yet a proven bound over the whole piece. Volumes of
results agree with closed forms to about one part in 10⁹.

Two faults surfaced with this work, both in how fragments of a closed
surface are joined again: joining fragments across a seam removed the
seam, leaving a loop round a torus that could not close in the surface's
parameters; and joining two pieces of a seam that a face uses both ways
dropped one of the uses. Seams are now kept, and each use is joined on its
own.

## Consequences

The kernel can make real parts as soon as steps 1 and 2 exist, and every
later case fits into the same structure.

Booleans are the most expensive operation, and the full validity check makes
them more so. Bounding-box filtering and the neighbour-first classification
keep the cost close to the size of the intersection rather than of the
solids.

Refusing unsupported configurations means some valid designs are rejected
until the table grows. The error names the faces involved, so the user, or
an agent, can change the design or report the case.

## The surface a merged face keeps

Faces that lie on one surface to within the resolution, and meet along
an edge, become one face. Their surfaces are the same only to the
resolution, so the face must choose one, and it keeps the surface its
whole boundary lies on: the edges that are left are exact curves, and a
face whose surface passes through them is exact, where a face on the
other surface would be off its own edges by the difference. Where the
boundary lies on none of them or on several, the surface of the face
that brought the most edge is kept. This is the rule for imported
geometry (record 0021) applied to our own: the edges and surfaces of a
body agree to the last digit, not only to the resolution.

## Equal cylinders that cross, and touching at a point

Two cylinders of one radius whose axes cross meet in two ellipses, in
the planes that mirror one axis onto the other. The ellipses cross each
other at two points, where the cylinders' walls touch and share a
tangent plane. No tracing passes such a point, and none is needed: the
ellipses are exact, and where both faces reach a crossing point a vertex
is made there, so that each ellipse is cut in two and four edges leave
the vertex, square to one another. From there the boolean is the usual
one. Equal pipes in a tee or a cross, a hole as wide as its bar, and
fillets of one radius at a corner are all this case.

It brings a result that touches itself at a point. The faces round a
vertex make a ring, each joined to the next along an edge; where they
make two rings, two pieces of surface meet at that point and nowhere
near it. Two separate pieces may: a rod cut through by a hole of its own
width is two rods that meet at two points, and that is what is returned,
two lumps that share those two vertices. A place has one vertex however
many pieces reach it, which is also what two boxes joined corner to
corner have always been. One piece that touches itself at a point is
refused, as one that touches itself along an edge is: it is not a solid
a part can be.

## A vertex its edges miss

Points within the resolution of one another are one vertex, and a new
edge is let end at a vertex as far as ten resolutions from its curve,
since a traced edge and the point it is meant to reach are found
apart. A body has to have every edge end within one resolution of its
vertex. So before a body is made, a vertex that an edge of it misses
by more is moved to the middle of the box round its edges' ends, if
every end and every face round it is then within the resolution; if
not, it stays where it is and the body is refused as not valid, with
the edge and the distance named. Moving it can only make a body valid
that would otherwise be refused: a vertex every edge already reaches
is left alone. Between bodies a hair apart this answered two pairs of
the fuzz of bodies that were refused, one with straight edges only.
