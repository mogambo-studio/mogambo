# 0025. An edge on its face is drawn once

Status: Accepted

## Context

An edge is a curve in space, and each face it bounds has a surface with
parameters of its own. To measure a face, to mesh it, or to tell which
side of an edge a point is on, the edge has to be known in the face's
parameters: where it runs in `(u, v)`.

The booleans work that out in one place, the drawing of a face
(`face_outline`, record 0013). Measuring and meshing each work it out
again for themselves, by dropping points of the edge onto the surface
and taking the nearest place. On most surfaces the nearest place is the
edge's own. On a surface that folds back beside itself it need not be:
a cup that folds at its lip was measured at 79.25 where it is 82.41,
with a doubt of 0.13 stated, because points of its rim were placed
across the fold. That was mended in the measure, by going along each
edge from where it starts. The mesher was not touched, and has the same
fault waiting in it.

Other modellers keep, with each use of an edge, a second curve drawn in
the face's parameters. That makes the answer something stored: every
operation that makes or moves an edge has to make or move the second
curve too, the two can disagree, and a file read from elsewhere brings
its own, to be trusted or thrown away.

## Decision

An edge's place on its face is worked out, not stored, and in one
place: the drawing of the face. Measuring, meshing and whatever comes
after, sewing and healing among them, take it from there and place no
point of an edge for themselves.

Nothing is kept that can go stale. What a body holds stays what it is
now: surfaces, curves, and which edge bounds which face.

The drawing has to deserve it, and is held to two things
(`crates/mogambo-modeling/tests/drawing.rs`): every point of every edge
it draws, put back through the surface, is the edge's own point, to a
part in a thousand million of a millimetre for an edge with a closed
form and to the tenth of a millionth an edge is traced to otherwise
(record 0017); and along an edge the drawing moves a little for a
little, with no leap to another part of the surface.

## In steps

1. The drawing held to the above. Done with this record.
2. Measuring takes its edges from the drawing, and its own going-along
   is removed.
3. Meshing takes its edges from the drawing, with its own handling of
   seams and poles removed.
4. Reading a STEP file and healing place points by it.

Each step moves figures in their last places, and is let through only
when every figure by hand still holds and the change to each golden
figure has been measured.

## What the first step found

Held to its edges, the drawing failed on a folded cup with a hole
drilled across it: an edge was drawn 0.0000077 from itself, where the
edge is 0.00000003 from the surface. Two faults in finding a point on a
spline surface, one now mended.

Going on from a place nearby stopped at the edge of the patch it began
in. The descent is held within one patch, between knot lines, and where
the point lay just over a knot line it stopped on the line, and that
was taken as found for being within the resolution. It is now taken up
in the next patch from where it stopped.

And the search of the whole surface, used where there is nothing to go
on from, misses a point that is on the surface by a fiftieth of a
millimetre. It begins its descent from each sample of a grid that is
nearer than the samples beside it. Where the surface folds there is a
place on each side of the fold that nothing nearby is nearer than, and
the one such sample may be on the wrong side.

That one is found and not mended. Beginning as well from every sample
the point is close to finds the place, and was put in; the fuzz of
bodies then said what it cost. In a build without optimisation, which
continuous integration also tests, a spline body against a rod went
from 39 seconds to 132, past the two minutes a pair is given: the
booleans ask for the distance from a spline surface of a great many
points that are near it and not on it, and each paid for the second
round. Limiting the round to points close to the surface saved
nothing, since those are the points. It was taken out again. The test
that shows the fault is kept and not run
(`the_nearest_point_of_a_surface_to_a_point_of_its_edge_is_that_point`).
The mend is to keep the grid of each patch between searches, which
makes every search cheaper and the second round affordable; that is
the cache this record allows for, and it comes first when the mesher
is brought to the drawing, since the mesher is what still searches the
whole surface for each point.

One thing was gained on the way. Nearly all of that pair's time was
the booleans' tracing of where two faces cross, which searched the
whole of a spline surface twice at every step of every point it
placed. It now searches once, for the first step, and goes on from the
place last found: with optimisation, 82 seconds became 7.

Two goldens moved, `offset` and `turned`, by less than a part in ten
million million.

## What it costs now

Timed on a bellows turned from a spline through sixty points, 240
patches, its wall turning back at every point
(`a_large_spline_body_is_timed`, which prints and holds to nothing):
a point found on the whole surface in 24 microseconds; its faces drawn
and every edge held to itself in a quarter of a second; measured in
1.2 seconds. It is not meshed in two minutes, and the time is not in
placing points: it is in turning triangles to make them Delaunay,
which is the mesher's own and was so before this record.

## Consequences

One place to make right, and one test that says whether it is.

Working an edge's place out each time it is asked for costs time that
a stored curve would not. A face is drawn once for each operation that
needs it, and the drawing is kept for as long as that operation runs.
If that is ever what makes a model slow, the drawing can be kept with
the body between operations, as something derived that is thrown away
whenever the body changes; that is a cache, and changes nothing here.

A file from another modeller may carry curves in parameters of its own.
They are not read: the edge and the surface say where the edge is.
