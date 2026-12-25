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
spline surface, both now mended.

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

That one was found and, for a day, not mended. Beginning as well from
every sample the point is close to finds the place, and was put in;
the fuzz of bodies then said what it cost. In a build without
optimisation, which continuous integration also tests, a spline body
against a rod went from 39 seconds to 132, past the two minutes a pair
is given, and it was taken out again.

It is back, and costs nothing there now, for two reasons. The grid of
samples each patch's search starts from was worked out afresh for
every point searched for, 625 points of the surface for a cubic patch;
it is now worked out once and kept with the surface, as something
derived that is not part of what the surface is. That alone took the
pair from 39 seconds to 20. And the booleans, when they look for where
two faces cross, ask a great many times which side of a spline surface
a point is on, a point that is near it and not on it; those asks take
the first round only, since every place they lead to is put on both
surfaces after. With the second round back the pair takes 39 seconds,
as it did before it was ever added. The test of a point of a folded
cup's own edge runs again and passes.

One thing was gained on the way. Nearly all of that pair's time was
the booleans' tracing of where two faces cross, which searched the
whole of a spline surface twice at every step of every point it
placed. It now searches once, for the first step, and goes on from the
place last found: with optimisation, 82 seconds became 7.

Two goldens moved, `offset` and `turned`, by less than a part in ten
million million.

## What it costs now, and the mesher

Timed on a bellows turned from a spline through sixty points, 240
patches, its wall turning back at every point
(`a_large_spline_body_is_timed`, run on demand, holding to nothing): a
point found on the whole surface in about 20 microseconds; its faces
drawn and every edge held to itself in a quarter of a second; measured
in 3 seconds; meshed in 3 seconds, 489,280 triangles.

It was not meshed in two minutes, and going after why found the
mesher's promise unkept and its work unbounded.

The work. Points inside a spline face were put on a grid, spaced for
the tightest bend found anywhere on the face, both ways, and held to
fifteen degrees a chord besides. A bellows with turns a hundredth of a
millimetre round asked for a billion points, and was set about. Now a
face whose grid, at the tightest bend everywhere, would pass four
times two million points is refused at once with the count; the
spacing is worked out for each way apart; and the grid is only a
start, spaced for eight times the chord, which rounds then cut down to
the chord where the surface asks: at the middle of each triangle and
of each side, the surface is set against the flat triangle, and where
it is further than the chord a point goes in. Twelve rounds at most,
stopped when one puts nothing in, and refused before it would pass
two million points.

The promise. Nothing tested that a meshed spline face keeps to the
chord tolerance. Held to it (`a_meshed_spline_face_keeps_to_the_chord`),
a cup through (3, 3) was 0.0101 off where 0.01 is allowed, and the
edges were the cause: a spline or traced edge was cut into chords by
how far its tangent turned between the ends of each of its pieces, so
a piece that bends harder in its middle than at its ends was given too
few. Each piece is now halved until every chord keeps to the tolerance
at a quarter, half and three quarters along it. The mesher's points on
a ring are also gone on to from the one before, as the drawing places
them, and not found by the search of the whole surface.

Measuring how far a triangle is from the surface needs the same care:
the search of the whole surface, which can be a fold's width out, said
a cup's triangles were 0.058 off where they were within the chord. The
test takes the nearest of that search and of a descent from each of the
four nearest points of a fine grid of the surface; each is a place on
the surface, so the nearest is the surest.

Goldens of spline and traced bodies have other triangle counts, mostly
far fewer (385,436 to 22,312 for one); no measure moves.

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
