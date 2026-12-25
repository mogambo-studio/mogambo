# 0017. Freeform surfaces, offsets, sweeps and lofts

Status: Accepted

## Context

So far every surface is analytic (planes, cylinders, cones, spheres and
tori, record 0008), and the one curve without a closed form is the traced
intersection (record 0013). That covers prismatic and turned parts. Stage 2
also needs:

- **Shell**: hollowing a solid, which offsets its faces.
- **Sweep**: a profile moved along a path, such as a pipe, a spring or a
  handle.
- **Loft**: a solid through several profiles, such as a transition duct or
  a bottle shoulder.
- **Fillets where rounds meet**: the corner patches of a rolling ball.
- **Import of other systems' models**, which are full of B-spline surfaces.

Each of these produces, in general, a surface no analytic type describes.
But many common cases do have exact analytic results:

| Operation | Exact result |
|---|---|
| Offset of a plane, cylinder, cone, sphere or torus | the same kind of surface |
| Line swept along a line, or turned about an axis in its plane | plane, cylinder, cone |
| Circle swept along a line, or along an arc in a plane through its centre | cylinder, torus |
| Loft between coaxial circles in parallel planes | cone |
| Rolling ball at a corner of three planes | sphere |

The forces, from records 0004, 0008, 0013 and 0014:

- Exact geometry must stay exact. An analytic result must never become an
  approximation because a general type was available.
- Everything must stay deterministic, on every platform.
- The kernel's algorithms (intersection, classification, meshing, mass,
  exchange) must work for every surface type, so a new type adds work in
  every one of them.
- Other systems exchange freeform geometry as NURBS. Reading and writing
  STEP without loss needs that type.

## Options considered

**1. NURBS for everything.** Represent analytic surfaces as rational
B-splines too, as some kernels do. One code path, but analytic exactness
and the closed-form intersections already built would be thrown away, and
NURBS circles are rational with awkward parameterisations. Rejected.

**2. Subdivision surfaces or meshes for freeform shapes.** Good for
styling, but not exchangeable with mechanical CAD and not exact. Rejected
for modelling.

**3. Analytic first, NURBS where nothing else is exact.** Keep the analytic
types and add rational B-spline curves and surfaces as the one general
type. Every operation produces the analytic result where one exists and
NURBS only otherwise. Chosen.

## Decision

### The general type

NURBS curves and surfaces of any degree, rational or not, with clamped knot
vectors. Closed surfaces are made of patches meeting at seams, as analytic
closed surfaces already are. Evaluation uses de Boor's algorithm on the
homogeneous control points, which uses only `+ − × ÷`, so it is
deterministic everywhere (record 0004).

### Two questions every surface answers

Every algorithm that asks where a point is relative to a surface goes
through two operations, which each type implements:

- **evaluate** a point and its derivatives at given parameters;
- **project** a point to its closest point on the surface, with that
  point's parameters and normal.

Analytic types answer both in closed form. NURBS project by subdividing
into patches whose control polygons bound them, keeping the patches that
can contain the closest point, and finishing with Newton's method; the
same certification by bounds as the intersection search of record 0013.
The marching intersection of record 0013 then works for any pair of
surfaces, using projection where it now uses signed distance.

### Exact where possible

- Offsets of analytic surfaces are analytic: a plane moves, a cylinder,
  sphere or torus changes a radius, a cone moves along its axis.
- Sweeps along paths of lines and arcs are built from extrusions and
  revolutions of the profile, one per path segment, so lines and arcs
  give planes, cylinders, cones, spheres and tori. Paths must be tangent
  where segments meet, so the pieces join without gaps.
- Shells of extruded and revolved features offset the feature's profile in
  its plane, which is exact for lines and arcs, and remove the result
  from the body.
- Lofts between profiles of lines and arcs with matching segments give
  ruled surfaces, which are exact NURBS of degree one across; between
  coaxial circles in parallel planes, a cone.
- Mirrors reflect a feature's profile, which keeps every type.

### Approximate where not, with a bound

An offset of a NURBS surface, a sweep along a general curve, and a rolling
ball's corner on general surfaces have no exact NURBS form. They are
approximated by NURBS whose distance from the true surface is checked at
many points and held to a hundredth of the resolution, as traced
intersection curves are (record 0013). The bound is recorded with the
surface.

### Order of implementation

1. Features whose results are analytic: mirror, sweeps along line and arc
   paths, shells of extrusions and revolutions.
2. NURBS curves and surfaces: evaluation, projection, meshing, mass
   properties, STEP reading and writing.
3. Lofts, ruled between matching profiles.
4. Booleans with NURBS faces, through projection-based marching.
5. Approximated surfaces: offsets of NURBS, general sweeps, rolling-ball
   corners for fillets.

Each step comes with closed-form checks where an exact answer exists, and
round trips through another kernel (OpenCASCADE, as a test oracle) where it
does not.

## Consequences

Common mechanical shapes (pipes, springs of arcs, shelled housings,
mirrored halves, conical transitions) stay exact and fast, and use the
intersections already proven.

Every algorithm gains a NURBS case, through the two operations above.
Projection onto a NURBS surface is the expensive one; bounding-box
filtering and patch subdivision keep its cost near the size of the region
asked about.

Approximated surfaces are honest about it: they carry their error bound,
and exchange writes them as the B-splines they are.

## Progress

Step 1 is done: mirrors, sweeps along tangent paths of lines and arcs, and
shells of extrusions, all exact. Sweep pieces are glued face to face rather
than united, since their surfaces meet tangentially at every joint.

Step 2 has begun: `NurbsCurve` and `NurbsSurface` exist with validated
construction, evaluation with derivatives, and projection. Projection
refines every local minimum of a sample grid that includes the knots,
within each knot span (and both spans at a knot), with Newton's method
falling back to Gauss–Newton and a line search, and a coordinate held at a
span's edge when the descent pushes it out.

Steps 2, 3 and 4 are done for ruled lofts. NURBS are variants of `Curve`
and `Surface`, and every algorithm handles them: signed distance and ray
casting by projection, roots along curves by sampling each knot span and
refining, marching traces that stop exactly where they leave a patch, mass
properties integrated span by span to a stated bound (below), meshes spaced by the
patch's curvature, and STEP reading and writing of B-spline curves and
surfaces, rational or not. Lofts join two profiles of lines and arcs with
ruled surfaces, quadratic along the profile and linear across, written as
spans of at most a quarter turn; circles are two half arcs, so no face
meets itself at a seam. Sides that lie on a simpler surface are made as
that surface: two lines with their ends in one plane give a plane, arcs
about one axis, started at the same angle, a cylinder or a cone, and two whole circles about one axis give one side
face closed along a seam, as an extruded circle does. Only what remains,
such as a circle to one off its axis, is ruled NURBS. Lofts through more
than two profiles interpolate each control point's homogeneous coordinates
across the profiles with a B-spline of up to the third degree, at stations
spaced by the distances between the profiles' centres, so their sides pass
through every profile and circles stay circles at every height.

A sketch spline is the cubic through its points with no jump in direction
or bend, walked by the distances between them, not bending at an open
end and periodic when closed. It is kept as one Bézier piece between each
two points, so any two profiles' curves can be matched span for span
without a common knot vector. Lines, arcs and ellipses are quadratic
along the profile; where a spline is matched with one of them that curve
is raised a degree, on its weighted control points, which leaves it the
same curve, and the side is cubic along the profile. A spline's wall is
one face however many points it passes through. Extruded, a spline or an
ellipse is first made as a loft from its outline to itself moved along;
it is now made by the extrusion itself, the curve joined straight up to
itself as one NURBS face, so that outlines with holes, and several
outlines in a sketch, extrude as they do with lines and arcs. An ellipse
or a closed spline is swept in two halves either way, and an ellipse's
edges are kept as exact ellipses.

Revolved, a spline or an ellipse sweeps a NURBS surface that is exact:
each control point of the profile curve goes round its own circle, in
rational quadratic arcs of a quarter turn at most, so the surface is the
curve's degree along the profile and quadratic round the axis. A freeform
face cannot close on itself, its parameters having no period, so a whole
turn is made as two half turns: the circles that the curve's ends sweep
are then in two halves too, for every face that shares them, analytic
ones included. An ellipse or a closed spline has no corners; it is swept
as two halves, and an ellipse's halves keep exact ellipses for edges,
which the flat ends of a part turn are then summed along exactly.

Guide curves control position and scale, as in the systems people move
from: one guide moves every section so its corner stays on the guide, and
two also turn and scale it so both corners do. Sections in between are
blended from the profiles, placed on the guides, and interpolated, with
stations added until the sides are within a hundredth of the resolution of
the sections placed exactly; past 256 stations a span the loft is refused
as bending too sharply. The edges along guided corners follow the guides
within the same bound.

Booleans with NURBS faces take tenths of a second, since every distance
asks for a projection. Projection searches the patches of knot spans
nearest first and skips any whose control points' box is farther than the
closest point found, and it samples each patch with basis values shared
along its rows. Edges skip projections wherever they are farther from a
surface's control box than the step between samples, and points known to
be on a surface are looked for near the previous one first. Marching skips
seeds on a patch's edge: where another surface meets a patch along its
edge, as a flange meets the end of a loft, each of hundreds of seeds there
would otherwise be traced and end at once.

Fillet corners begin with the exact case in the table above: where three
filleted edges of one radius meet square to one another at a convex
corner, each edge's tool stops a radius short and a corner tool, a cube
less the ball that touches the three faces, takes the rest, leaving a
sphere. The corner is built from the existing booleans; what they lacked
was the meeting of two equal cylinders whose axes cross, which is two
ellipses crossing where the cylinders touch. That intersection is now a
closed form, so nothing is traced through the touching points. Faces
that cross through such a point are cut too (record 0013): a vertex is
made where the two ellipses cross. Booleans through tangent contact in
general are still to come: fillets that meet with no flat between them
are refused with a reason.

Corners at other angles follow from the same picture. The ball's centre
is the point a radius from all three faces; each edge's fillet stops at
the plane through that centre square to the edge, which is where its
cylinder meets the ball in a great circle. Those three planes make a
pyramid with its point at the centre, and the corner tool is that pyramid
less the ball. Its tip is inside the ball, so the pyramid is made without
it, as a loft between two triangles: no new kind of solid was needed. A
prism on a triangle and one on a hexagon round at their corners to the
volumes worked out by hand.

Shells of a body as it stands begin the same way, from what the booleans
already do. Behind each face that is kept, a slab as thick as the wall is
taken from a copy of the body; what is left of the copy is the hollow, and
the hollow is cut from the body. A slab is its face's outline swept back,
carried on under a neighbouring wall where two meet wider than a right
angle, and by the wall's thickness past a square step, so that walls meet
in mitres as offset faces would. This asks nothing new of the kernel for
flat faces. A whole round hole or boss gets a tube for its slab, outside a
hole's wall and inside a boss's, and a flat face's slab has circles where
the face does. A round along an edge gets the part of such a tube that
lies behind it, and a ball's corner the part of a ball's shell between the
planes of its edges, made as the corner tool is, from a loft and a ball.
Where faces run on smoothly a slab goes a little way under its neighbour,
so that no slab ends along an edge of the body, and the slabs are taken in
an order that keeps each one's ends where others have already cut. A cone
between two circles gets the band between it and a cone like it a wall's
thickness inside, its section drawn in a plane through the axis and
turned; a flat face's slab follows an outline of straight edges and arcs,
each moved out by what its own edge asks. A hole or boss of several
pieces about one axis, cylinders and cones joined at circles, gets one
slab for the run of them rather than one each: the run is a line of
straight pieces in a plane through the axis, and its slab is the band
between that line and the line moved in by the wall with its corners
mitred, turned about the axis. That is exact at any angle between the
pieces, a countersink's included, and leaves no two slabs sharing a cone.
Slanted inside corners between flat faces need slabs with slanted ends,
and are next; an offset of freeform faces is a later, larger piece.

A seam is where a closed surface's parameters wrap round: an accident of
how the surface was written down, not a feature of the solid. A boolean
must give the same solid wherever seams fall. Joining two bands of one
cylinder end to end used to fail unless their seams lined up, because the
bands were made one face and their two seams, at different places, became
slits that ended nowhere. Now, before faces are joined, a plain band of a
cylinder or cone, a strip between two circles, whose seam falls elsewhere
than its neighbour's has its seam drawn again as the neighbour's carried
on across it, and is put on the neighbour's surface; the two are then one
face, and a rod built in pieces has one wall however the pieces were
drawn. Bands of a ball or a ring, and bands with holes in them, are left
as they are and stay two faces meeting at the circle between them, which
is the same solid.

## How closely freeform faces are measured

Mass properties are sums round a face's edges of sums across the face.
On the analytic surfaces the things summed are polynomials and sines, and
a fixed Gauss rule over a small enough stretch has them to rounding. On a
freeform face they are not: a rational span, as a stretched circle's is,
is no polynomial, and one eight-point rule to a knot span, which is how
these faces were first measured, put the area of an elliptical wall out by
a part in five million. A hand figure caught it.

Both sums on a freeform face are now settled by halving. A stretch is
summed by one eight-point rule and again by one on each half, and is
halved on until the two differ, in every moment, by less than 1e-13 of
that moment's natural size on the face: the face's area, times its reach
from the reference point to the power the moment has. The change on
halving an eight-point rule overstates what error is left in the halves
many times over, so the bound is a generous one. It is a thousand times
the rounding of the numbers themselves, and far inside the resolution for
any part that fits the modelling space. Elliptical walls now agree with
their hand figures to a part in a million million, and a leaning cone's
volume to the last digit.

The size is the face's, and not the stretch's or the sum's own, for a
reason found the hard way. A moment that is nothing by symmetry sums to
its own rounding. So does every stretch along the edge that the sums
across the face start from, where nothing has yet been swept. Held to
their own size these never settle: a duct lofted along a guide was
measured for ten minutes that way, and what looked like a kink in every
span of it was that edge, summing to a part in a million million million
and being halved to settle that. Against the face's size they settle at
once.

The work is bounded as well as the error, and what is not settled is
said. A stretch across a face may spend 96 rules and one along an edge
24; a kink takes four to a halving, a jump the same, and a stretch rough
all along would take twice as many at each, without end. A stretch not
settled when its rules are spent is summed as finely as they reached, and
the last change seen on halving it is added to what the measure may be
out by: `volume_error` and `area_error` beside the volume and the area. A
sum across the face that did not settle puts every point along the edge
in doubt by as much, and the worst of them over the whole edge is added
too. On plain functions with known sums, a root and a jump given too
little work, what is said covers what they are out by. An expectation in
a document counts it against itself: it is met only if the difference and
what the measure may be out by are together within its tolerance. No part
in the tests or the golden reports has anything unsettled.

Where an edge lies on a freeform face is found, for each point of the
edge, from where the point before it lay: the surface's own parameters
are followed along the edge, into the next patch where the edge crosses
a knot line. It was once the nearest point of the whole face, which is
not always the edge's. A cup whose wall folds back at its rim, the
spline through (0, 0), (3, 360) and (0, 6) turned about the line through
its ends, has the two sides of its wall beside one another all the way
up and meeting at the rim; near the rim the nearest point of the face
to a point of one side is on the other, a band of the wall either side
of the rim was never summed, and the cup measured 79.25 for 82.41, with
0.13 said for what it might be out by. Followed along, it measures
82.408614 to its last figure.

Going on from the point before is not enough where the points are far
apart, as the places a sum is taken at are: from far along the edge the
search may reach nothing, and the nearest point of the whole face,
which it then fell back to, is itself not to be trusted where two parts
of a face lie closer than the grid it is looked for on. So the edge is
gone along: where a step reaches nothing the half way point is found
first, and so on down, with 64 halvings to spend on a step. The
allowance for an edge off its face follows the edge the same way; it
had measured how far each edge was from the other side of the fold, and
cups right to their last figure said they might be out by several times
their volume. Seven such cups, 3 to 360 high, one ten times as wide and
one turned downward, are each right to a part in a thousand million and
say they may be out by less than that.

What still asks for the nearest point of the whole face is where a
loop starts and where it leaves a pole: a vertex has no point before
it. A face that folds back onto one of its own vertices could still be
misplaced there. That waits for edges carried on their faces in the
faces' own parameters, which is the end of all of this and is the next
large piece of work: the measure, healing and meshing all rest on
it.

The length of an edge, which the allowance below uses, is summed by
halving until it settles. On an edge that would not settle it halved
forty deep on every side and never came back: the measure of the cup
above did not end, which a fuzz of scripts found. It has so many
halvings to spend on the whole curve now, and takes each stretch as it
stands when they are spent.

An edge can put a measure out too, and that was not counted. A face is
summed out to its edges; an edge with no closed form, traced where two
surfaces cross or read from a file as a spline, lies on its faces only
to the tracing's reach, and the face is summed over a strip that wide
too much or too little. The cap cut from a spline spindle a level under
its point showed it: 2 parts in a hundred million under its volume by
hand, its cut edge 1.45e-8 off the spline's surface and exactly on the
plane, and the measure saying it was out by nothing. Now each such edge
is gone along, at 65 points, and how far it lies off each of its faces
is found; that times the edge's length is allowed in area, and times
how far the edge is from the point the sums are taken about in volume,
each twice over for what lies between the points. That is an allowance
and not a proof: 65 points find the greatest distance among themselves,
not the greatest there is, and the doubling is for the rest; an edge
that strayed far between two of them and nowhere else would be
understated. Traced edges do not do that, their error rising and falling
evenly between the points they were traced at, and on the cap the
allowance is ten times what it is out by. The end of this is not a
better allowance but none: an edge carried on its face in the face's
own parameters is on it, and the sum is exact. Rounding is not
counted. The cap says 2 parts in ten million, which covers what it is
out by, as built and as read back from STEP, and a test holds it to
that; the tee and the offset nozzle among the golden parts, which have
traced edges, say about a part in a hundred million where they said
nothing.

A flat or round face is summed exactly across itself, but along an edge
that is a B-spline the sum is a polynomial's only when the edge has no
weights and the face is flat. So along such an edge it is settled in the
same way, against the area a circle as long round as the face's edges
would hold and the face's reach. Before this a cylinder whose round edges
were written as rational B-splines, as another system may write them,
measured three parts in a million million from pi r^2 h and said nothing
was in doubt; it now measures to the last digit.

What this does not reach is an edge that is itself not exact. Where two
surfaces meet in a curve with no closed form, the edge is traced, to
within a fraction of the resolution, and a face measured out to that edge
is out by as much. A plate whose top cuts a leaning cone's freeform side
measures a part in a thousand million from its hand figure for that
reason, and joined below the cone instead, where the edges are the cone's
own circle, to the last digit. That is the tracing's stated accuracy and
not the measuring's; knowing such a curve exactly where it is a conic is
work still to do.
