# Mogambo command reference

A document is changed only by commands. Each command is a JSON object whose
`op` field names it. Unknown fields are errors. Lengths are in the
document's unit (millimetres unless declared); angles are in degrees.
Identifiers are 1 to 128 characters from `A-Z a-z 0-9 _ - .`.

Every failure says which command failed, a stable `code`, a `message`, often
a `hint`, and sometimes `involved`: the identifiers concerned.

## Points

- `{"op": "point.create", "id": "a", "at": [x, y, z]}`; `id` may be omitted.
- `{"op": "entity.transform", "targets": ["a"], "transform": T}` where `T` is
  `{"kind": "translate", "by": [x, y, z]}` or
  `{"kind": "rotate", "axis": [x, y, z], "angle_deg": 90, "about": [x, y, z]}`.
- `{"op": "measure.distance", "from": "a", "to": "b"}`

## Sketches

`{"op": "sketch.create", "id": "s", "plane": P}` where `P` is `"xy"` (the
default; normal +Z), `"yz"` (normal +X, sketch x along +Y), `"zx"` (normal
+Y, sketch x along +Z, sketch y along +X), or
`{"origin": [x, y, z], "normal": [x, y, z], "x_axis": [x, y, z]}`, or a
flat face's name such as `"plate:cap.end"`. A custom plane's sketch y axis
is `normal × x_axis`; a face's plane faces out of the body and keeps the
face's surface's origin and x axis. `{"offset": P, "distance": d}` is plane
`P` moved `d` along its normal.

`{"op": "sketch.add", "sketch": "s", "entities": [...], "constraints": [...]}`
adds geometry and constraints, then solves. Entities:

- `{"kind": "point", "id": "p1", "at": [x, y]}`
- `{"kind": "line", "id": "l1", "from": "p1", "to": "p2"}`
- `{"kind": "circle", "id": "c1", "center": "p1", "radius": 5}`
- `{"kind": "ellipse", "id": "e1", "center": "p1", "major": 20, "minor": 10, "angle": 30}`:
  a whole ellipse, its larger radius turned `angle` degrees from the
  sketch's X axis (0 if left out). An outline by itself or a hole in
  another: extruded or revolved, and alone in its sketch lofted.
- `{"kind": "arc", "id": "a1", "center": "o", "from": "p1", "to": "p2"}`,
  anticlockwise from `from` to `to`.
- `{"kind": "spline", "id": "s1", "through": ["p1", "p2", "p3"], "closed": false}`:
  the smooth curve through those points in order, a cubic from each to the
  next with no jump in direction or bend. Open (two points or more) it
  stops bending at its ends and joins an outline as a line does, unless
  `"start": 90` or `"end": -45` gives the direction it is travelling in
  there, in degrees anticlockwise from the sketch's X axis; `closed`
  (three or more) it runs on through its first point and is an outline by
  itself. It follows its points, and no constraint refers to it yet. So
  far extruded or revolved, with holes or without, or as one outline
  without holes lofted. A sketch's
  snapshot gives each one under `splines` as points along it, close
  enough together to draw it by.

Constraints (each may have an `id`; give one to any dimension you will
change):

- `fixed` (`point`, `at`), `coincident` (`a`, `b`), `horizontal` (`line`),
  `vertical` (`line`), `parallel` (`a`, `b`), `perpendicular` (`a`, `b`),
  `equal_length` (`a`, `b`), `equal_radius` (`a`, `b`), `point_on_line`
  (`point`, `line`), `point_on_circle` (`point`, `curve`), `midpoint`
  (`point`, `line`), `symmetric` (`a`, `b`, `about`), `tangent` (`line`,
  `curve`)
- dimensions: `distance` (`a`, `b`, `value`), `point_line_distance`
  (`point`, `line`, `value`), `radius` (`curve`, `value`), `diameter`
  (`curve`, `value`), `angle` (`a`, `b`, `degrees`)

The result reports the degrees of freedom left, entities still free, and
redundant constraints. A conflict changes nothing and names the
constraints involved.

- `{"op": "sketch.dimension", "sketch": "s", "constraint": "w", "value": 50}`
- `{"op": "sketch.remove", "sketch": "s", "constraints": ["c-1"]}`

Changing a sketch rebuilds every feature from the first one that uses it.

## Features

`{"op": "feature.extrude", "id": "f", "sketch": "s", "distance": 10}` sweeps
the sketch's closed loops along the plane normal (negative goes the other
way) into a new body called `f`. Loops inside loops are holes; separate
regions become separate lumps.

`"extent": "mid_plane"` centres the extrusion on the sketch plane;
`"extent": "through_all"` takes it through every body there is, the way
`distance` points (which may then be left out); `"up_to": "<face>"` ends it
at a flat face parallel to the sketch. `"draft": <degrees>` drafts the
sides, inward for positive angles: lines give planes and arcs cones, named
as an undrafted extrusion's faces are. Profiles with holes cannot be
drafted yet.

Add `"operation": "join" | "cut" | "intersect"` and `"body": "b"` to combine
the swept solid with an existing body `b`, which keeps its identifier. Cuts
that go right through should start before and end after the material.
Booleans handle every pair of surfaces the kernel makes (planes,
cylinders, cones, spheres, tori) in any placement. Where two surfaces meet
along a curve with no closed form, such as a cross hole through a shaft,
the curve is traced numerically and held to a hundredth of the
resolution; STEP export writes it as a B-spline. Two equal cylinders
whose axes cross meet in two exact ellipses and are cut like any other
pair; other surfaces that meet tangentially along a curve are refused
with code `unsupported`.

`{"op": "feature.revolve", "id": "f", "sketch": "s", "axis": "y", "angle": 360}`
turns the profile about an axis in the sketch plane: `"x"`, `"y"`, or
`{"origin": [x, y], "direction": [x, y]}` in sketch coordinates. `angle` is
in degrees, defaults to 360, and may be negative. The profile must lie on
one side of the axis, and may touch it, making cone tips and sphere poles.
A spline or an ellipse in the profile sweeps an exact freeform surface:
one face for part of a turn, and for a whole turn two, the second named
`f:side.far(...)`, since such a face cannot close on itself. A closed
spline or an ellipse is swept as two halves, `c.1` and `c.2`. A spline may
end on the axis, where its face comes to a point as a sphere's does.
`operation` and `body` work as for extrusions.

`{"op": "feature.pattern", "id": "p", "feature": "hole", "count": 6, "circular": {"origin": [0, 0, 0], "axis": [0, 0, 1], "angle": 360}}`
repeats an earlier feature that joins, cuts or intersects a body, in
`count` places counting the original: `"linear": {"direction": [x, y, z],
"spacing": 20}` puts them in a row, `"circular"` around an axis (`angle`
defaults to 360; a full turn spaces them evenly, a smaller angle puts the
last copy at it). The pattern rebuilds with the feature it repeats. Copy
`k` is named as a feature `p.k` would be: `p.2:side(spot:h)`.

`{"op": "feature.sweep", "id": "pipe", "sketch": "profile", "path": "route"}`
moves the profile along a chain of lines and arcs in another sketch,
tangent where they meet, with the profile square to the path at its start.
`operation` and `body` work as for extrusions.

`{"op": "feature.loft", "id": "duct", "sketch": "inlet", "to": "outlet"}`
makes a solid between the profile of one sketch and the profile of another
in a different plane. Each profile is one loop of lines and arcs with as
many curves as the other; the `k`-th curve of each, counted from where its
loop starts, are joined by an exact ruled surface. A circle counts as two
half circles, an ellipse or a closed spline as two halves, and an open
spline as one curve whatever it is matched with. `operation` and `body` work as for extrusions. With
`"through": ["waist", ...]`, the solid passes through the profiles of those
sketches in order, each with as many curves again: its sides are smooth
NURBS surfaces through every profile, of up to the third degree along the
loft. `"guides": ["path", ...]` names one or two sketches, each one open
chain of lines and arcs from a corner of the first profile through a
corner of each of the others: with one, every section moves to keep its
corner on the guide; with two, it also turns and scales to keep both. The
sides follow the guides to within a hundredth of the resolution.

`{"op": "feature.hole", "id": "h", "sketch": "spots", "body": "plate", "size": "M6"}`
cuts a hole at every point of the sketch that no curve uses, going in
against the sketch's normal. Give `"diameter"`, or `"size"` (ISO metric
coarse, M2 to M24, in millimetres) with `"fit": "clearance"` (the default,
ISO 273 medium) or `"tapped"` (the tap drill). `"depth"` makes it blind;
without it the hole goes through every body. `"counterbore": [diameter,
depth]` or `"countersink": [diameter, angle in degrees]` shape its mouth.

`{"op": "measure.interference", "a": "lid", "b": "box"}` answers with the
`volume` the two bodies share: zero if they are apart or only touch.

`{"op": "export.picture", "bodies": ["b"], "file": "b.png"}` draws the
bodies as a shaded PNG seen from above the corner at +x, −y, +z, fitted to
the picture; `"size": [width, height]` sets its pixels, 640 by 480 unless
given. It is for looking at what was built, not for measuring.

`{"op": "body.pattern", "id": "rack", "body": "peg", "count": 4, "linear": {"direction": [1, 0, 0], "spacing": 12}}`
repeats a whole body, in a row or `circular` as a feature's pattern is.
The copies are joined to the body, as lumps of it where they stand apart,
and their faces are named as instances, `rack[2]{peg:cap.end}` for the
second place.

`{"op": "feature.pattern_along", "id": "p", "feature": "peg", "path": "track", "from": "start", "count": 5}`
repeats a feature along the path of lines and arcs in a sketch, the
original at the path's end `from`. The places are `spacing` apart along
the path, or spread over its whole length if no spacing is given; each
copy is moved to its place, not turned.

`{"op": "feature.pattern_at", "id": "p", "feature": "peg", "sketch": "spots", "from": "first"}`
repeats a feature at the points of a sketch: the original stands at the
point `from`, and a copy goes to each other point no curve uses. The
copies follow the sketch when it changes.

`{"op": "face.delete", "id": "plain", "face": "bore:side(spot:c)"}` takes
away what the face belongs to, whatever features made it, and the faces
it stood in are as they would be without it: a round hole or boss, by any
of its round faces; a pocket, by its flat floor, or a boss, by its flat
top; a round along an edge, by its own face; or what flat faces along
its length have left of a round hole or boss, by a piece of its wall, a
boss also by a piece of its top. A name that several pieces answer to
takes them all.

`{"op": "face.push", "id": "taller", "face": "block:cap.end", "distance": 5}`
moves a flat face out of its body by a distance, or in if it is negative,
whatever features made the body. The faces round it carry on or are cut
back, straight where they stand square to it and in their own planes where
they lean; a round wall lying along the face, as a groove across it, is
carried on as its cylinder, as far as the cylinder goes. The face where
it now is, is `taller:cap.end`. The wall of a
round hole or boss, a whole cylinder ending on flat faces square to it, is
pushed too: its radius changes, a boss growing and a hole narrowing as the
wall moves out.

`{"op": "body.shell", "id": "h", "body": "block", "thickness": 2, "open": ["block:cap.end"]}`
hollows a body as it stands, whatever features made it, leaving walls
`thickness` thick behind every face but those named in `open`, which are
removed. The inside of the wall behind a face is named as the shell's
instance of it, `h[1]{block:cap.start}`. So far for bodies whose faces are
flat, whole round holes and bosses, cones between two circles, or rounds
along edges with the balls at their corners, and whose inside corners are
square steps.

`{"op": "body.split", "id": "top", "body": "block", "origin": [0, 0, 4], "normal": [0, 0, 1]}`
cuts a body in two at a plane: the part on the side the normal points to
becomes the body `top`, and the rest stays `block`. The cut face is
`top:cap.start` on the new body and `top.rest:cap.start` on the old; in
documents, `start(top)` and `rest(top)`.

`{"op": "body.copy", "id": "second", "body": "first"}` makes a body
`second` that is `first` as it stands. Its faces are named as the copy's
instances of the original's, `second[1]{block:cap.end}`, so features can
tell the two apart.

`{"op": "body.move", "id": "m", "body": "lid", "transform": {"kind": "translate", "by": [0, 0, 30]}}`
moves a body by a rigid motion, written as for `entity.transform`. It is a
feature: what was built before stays where it was, and what is built after
finds the body moved.

`{"op": "body.combine", "id": "c", "body": "base", "with": "boss", "operation": "join"}`
joins the body `with` to `body`, cuts it from it (`cut`) or leaves `body`
only what the two share (`intersect`). The other body goes, unless `keep`
is true.

`{"op": "feature.shell", "id": "s", "feature": "block", "thickness": 2, "open": "end"}`
hollows the body an extrusion made, leaving walls `thickness` thick and the
`open` cap (`end`, `start` or `none`) removed; the profile is offset inward
exactly, and inner walls are named after the outer ones. The body of a
whole revolution is hollowed the same way, its profile moved inward except
where it lies on the axis; `open` then names the profile curve whose face
is removed, or is `none`; a revolution of less than a whole turn keeps
walls at its caps as well, measured square to them, unless `open` is
`start` or `end`. A shell closed all round leaves a void inside
the solid, which STEP writes as `BREP_WITH_VOIDS`.

`{"op": "feature.mirror", "id": "m", "feature": "boss", "origin": [0, 0, 0], "normal": [1, 0, 0]}`
repeats an earlier join, cut or intersect feature reflected in a plane,
its profile mirrored so every surface keeps its kind.

`{"op": "feature.fillet", "id": "f", "body": "b", "edges": [{"between": ["b:cap.end", "b:side(s:l1)"]}], "radius": 2}`
rounds edges, and `feature.chamfer` with `"distance"` bevels them. `edges`
is a list of queries, each `{"between": [face, face]}`, `{"of": face}` or
`{"name": edge}`, naming faces as below; a name also matches the pieces it
was split into, and a query that matches nothing is an error. Straight
edges between flat faces and circles where a flat face meets a cylinder
square to it are handled; a convex edge loses material, a concave one gains
it. Where three filleted edges meet at a convex corner, at any angles, as
on a box or a prism, the corner is the exact sphere a rolling ball leaves.

Faces are named after the features and sketch curves that made them, for
example `boss:side(base:hole)`, `boss:cap.start`, `boss:cap.end`.

## Measuring and exporting

- `{"op": "measure.mass", "body": "b"}`: volume, area, centroid, inertia,
  and `volume_error` and `area_error`: how far out the volume and the area
  may be. They are 0 on a body of flat and round faces with exact edges,
  which is measured to rounding, and on a freeform one whose sums all
  settled; where a sum over a freeform face did not settle within the
  work allowed it, they are the last changes seen on refining it, added
  up. An edge with no closed form, traced where two surfaces cross or
  read from a file as a spline, adds how far it lies off each of its
  faces, times its length, and in volume times how far it is from the
  point the sums are taken about: about a part in a hundred million for a
  part with a cross hole.
- `{"op": "export.stl", "bodies": ["b"], "file": "b.stl", "chord": 0.01}`
  (`chord` optional): a closed binary STL in millimetres.
- `{"op": "export.3mf", "bodies": ["b"], "file": "b.3mf", "chord": 0.01}`:
  the same meshes as 3MF, with units and one named object per body.
- `{"op": "export.step", "bodies": ["b"], "file": "b.step"}`: AP214 with
  exact geometry, in millimetres.
- `{"op": "import.step", "id": "part", "text": "<the file's contents>"}`:
  reads every solid in a STEP file into bodies, `part` for one solid and
  `part.1`, `part.2` … for several. Faces on planes, cylinders, cones,
  spheres and tori, edges that are lines, circles, ellipses or curves
  Mogambo traced; lengths convert from the file's unit, and names Mogambo
  wrote are kept. Reports `{"imported": [{"body": …, "faces": …}]}`.
  A loose file, whose vertices and edges are off its faces, is healed:
  moved to where the faces meet, by no more than `"within": 0.01` (in the
  document's unit) or, without it, than the accuracy the file states. The
  result then also has `"healed": {"vertices": n, "edges": n, "furthest":
  d, "moved": [{"what": "vertex #3", "by": d}, …]}`. A file that would
  need more is refused with what is out and by how far.
- `{"op": "export.view", "bodies": ["b"], "file": "b.mview", "chord": 0.01}`
  (`chord` optional): what a viewport needs, in Mogambo's own format: a
  mesh per face with normals from the exact surface, a polyline per edge,
  and their persistent names. For showing models, not for exchange.

## Transactions

`tx.begin`, `tx.commit`, `tx.rollback` group commands. Transactions nest.
