# The Mogambo document format, version 0

A Mogambo document is the source of a model: text, UTF-8 with LF line
endings, in a file ending `.mogprt`: a part (record 0022 has every kind of
file and its ending). Record 0010 explains why it is a small
declarative language; this page specifies it. `examples/` holds complete
documents, each of which builds and meets its expectations in the tests.

Opening a document never runs code: there are no loops, no functions of your
own and no input or output. Building it evaluates the parameters, makes the
sketches and features in order through the engine's commands, and checks the
expectations.

```
mogambo 0
units mm
kernel 1

param width = 60 mm
param bore = 8.5 mm  # clearance for M8

sketch plate on xy {
  point p1 at (0, 0)
  point p2 at (width, 0)
  ...
  width: distance p1 p2 = width
}

extrude body {
  sketch = plate
  distance = 6 mm
}

expect volume(body) = 14_116.8 mm3 within 0.01 %
```

## Lines and comments

Every statement ends at the end of its line. `#` starts a comment, which
runs to the end of the line. A comment on its own line belongs to the
statement after it; a comment after a statement belongs to that statement.
Both survive formatting.

## Header

```
mogambo 0
units <unit>
kernel 1
```

`mogambo` gives the format version, `units` the unit every bare length is
in (`um`, `mm`, `cm`, `m`, `in` or `ft`), and `kernel` the version of the
modelling behaviour (record 0010). Version 0 of the format and kernel 1 are
the only ones so far.

## Names

Names are ASCII letters, digits and `_`, starting with a letter or `_`.
Every parameter, sketch, feature, sketch entity and named constraint has
one, and they are its identity: changing a name is changing the model.

## Parameters

```
param <name> = <expression>
```

A parameter may use parameters defined above it. Defining one twice is an
error.

## Expressions

Numbers are written as in most languages, with `_` allowed between digits
(`29_160.86`, `1e-3`), and are converted to the nearest 64-bit value, so a
number means exactly what is written. A number may carry a unit:

| Kind | Units |
|---|---|
| length | `um`, `mm`, `cm`, `m`, `in`, `ft` |
| area | `mm2`, `cm2`, `m2`, `in2` |
| volume | `mm3`, `cm3`, `m3`, `in3` |
| angle | `deg`, `rad` |

Expressions combine numbers and parameters with `+`, `-`, `*`, `/`,
parentheses and the functions `sqrt`, `abs`, `min`, `max`, `sin` and `cos`
(of angles, in degrees). Every value has a dimension, and an expression that
mixes dimensions wrongly, such as a length plus an angle, is an error before
anything is built. A number written without a unit takes its meaning from
its context: added to a length it is a length in the document's unit; where
a length is expected it is one; where an angle is expected it is degrees.

## Imported solids

```
import <name> from "<file>"
import <name> from "<file>" within <length>
```

brings in the solids of a STEP file as bodies: one solid as the body
`<name>`, several as `<name>.1`, `<name>.2` and so on in the file's order.
Lengths are converted to the document's unit, whatever unit the
file was written in. Features then work on it as on any body.

Files from other systems are often loose: a corner a thousandth off the
edges that meet there, an edge not quite on its faces. A body here has no
loose parts, so such a file is healed as it is read. Its surfaces are
taken as they are; a vertex that is off its faces is moved to where they
meet, and an edge that is off its faces is made again where its two faces
meet. Nothing is moved further than `within`, or without it than the
accuracy the file states for itself; a file that would need more is
refused, saying what is out and by how far. A build's report lists every
import that was healed under `healed`, with how many vertices and edges
moved, the furthest any moved, and each one by its number in the file, and
the application shows the same beside the build: a part read this way is
not quite its file, and that is said. A file that was not loose is read
exactly as written, and nothing is reported.

The file's name is a path inside the folder the document is kept in,
written with `/`. Nothing else is ever read: a name that is absolute,
starts with `~`, climbs out with `..`, holds a `\` or a `:`, or reaches
outside the folder through a link, is refused, and so is any file that
does not end in `.step` or `.stp`. A document that has not been saved, or
is read from standard input, has no folder and imports nothing. A
connector reads from the directory it was started with. So a document
from someone else, or one an assistant writes, cannot make Mogambo read
anything but the parts placed beside it.

A face of an imported solid is `face(<name>, <number>)`, counted from 1 in
the order the file lists them, unless the file gives the face a name of
its own. The number holds for that file; a file written out again by
another system may list its faces in another order. A face of any body,
imported or made here, is also `at(<body>, <x>, <y>, <z>)`: the face that
point lies on, as the body stands where the name is used. That holds
however the file orders its faces. A point within a hundredth of a
millimetre of a face catches it, so a point on a round face can be
written to two or three places; among the faces caught, the nearest is
the face, measured exactly against its own surface and edges and not
against any drawing of it. A point off the body finds no face, and the
error names the nearest; a point on the edge where two faces meet is as
near to both, and the error names them; a point just inside an edge is on
its face.

A face is also found by what it is: `near(<body>, <x>, <y>, <z>, <kind>)`
is the face of that kind nearest the point, which need not lie on it, and
`near(<body>, <x>, <y>, <z>, <kind>, <radius>)` the nearest of that kind
and radius. The kinds are `flat`, `cylinder`, `cone`, `ball`, `ring` and
`freeform`; a cylinder, a ball and a ring have a radius, a ring's being
that of the ring and not of its section, and it is held to a hundredth of
a millimetre. So "the hole of radius 3 about here" still finds its hole
when the part comes again with its faces in another order, or with the
hole moved a little. How near a face is, is measured exactly, to its
surface where the point drops inside its edges and else to the nearest of
its edges. Two faces as near as each other are an error that names them,
as is a kind or a radius the body has no face of.

## Sketches

```
sketch <name> on <plane> {
  <entity or constraint>
  ...
}
```

The plane is `xy`, `yz`, `zx`,
`plane(origin: (x, y, z), normal: (x, y, z), x: (x, y, z))`, whose sketch
X axis points along `x`, or a flat face: `end(<feature>)`,
`start(<feature>)` or `side(<feature>, <curve>)`. A face's sketch faces out
of the body and keeps the face's own origin and X axis, so a sketch on the
end of an extrusion has the coordinates of the profile beneath it. A
reference plane names any of these for later sketches, or one moved along
its normal:

```
plane <name> = <plane>
plane <name> = offset(<plane>, <length>)
```

A sketch's entities:

```
point <name> at (<x>, <y>)
line <name> from <point> to <point>
circle <name> centre <point> radius <length>
circle <name> centre <point> diameter <length>
arc <name> centre <point> from <point> to <point>     # anticlockwise
ellipse <name> centre <point> radii (<length>, <length>)
ellipse <name> centre <point> radii (<length>, <length>) angle <angle>
spline <name> through <point> <point> ...             # two points or more
spline <name> through <point> <point> ... closed      # three or more
spline <name> through <point> ... start <angle> end <angle>
```

An ellipse's radii are its larger and then its smaller, and its angle
turns the larger from the sketch's X axis, anticlockwise. Its centre is a
point, and moves with it; its radii and angle are as written, and no
constraint or dimension refers to it yet. An ellipse is an outline by
itself, or a hole in another: it is extruded, joined or cut, its wall an
exact surface in two halves, and revolved into a ring; alone in its
sketch it is lofted from or to. Swept, offset or trimmed it is refused
with the reason.

A spline is the smooth curve through its points in order: a cubic from
each point to the next, joined so that neither its direction nor its bend
jumps anywhere along it. An open one stops bending at its two ends, where
it joins the outline like a line or an arc; a closed one runs on from its
last point through its first, and is an outline by itself. Its points are
ordinary points, so they are constrained, dimensioned and moved like any
others and the curve follows; no constraint refers to the spline itself
yet, and a point named `closed`, `start` or `end` cannot be one of its
points. An open spline may be given the direction it leaves its first
point in with `start`, the one it arrives at its last in with `end`, or
both: angles from the sketch's X axis, anticlockwise, the way the curve
is travelling there. An end given none does not bend. Only its end
points may end another curve. An outline with a spline in it is
extruded, joined or cut, with holes or without, the spline's wall one
exact face (two for a closed spline), and as one outline without holes
lofted from or to, to any curve. It is revolved, with holes or without,
about an axis it does not cross:
each spline sweeps an exact surface, in one face for part of a turn and
two for a whole one, and a closed spline or an ellipse sweeps a ring. A
spline may end on the axis, where what it sweeps comes to a point: a dome
or a spindle that is no sphere. Swept along, used as a path or a guide, offset or trimmed, a
spline is refused with the reason. Where
a spline crosses itself or another curve the sketch is refused; that is
found by walking it in short steps, so a bare touch is not.

Constraints are a kind followed by the names they bind, optionally named
with `<name>:` in front; give a name to any dimension that other things
will refer to.

```
fixed <point> at (<x>, <y>)
coincident <a> <b>               horizontal <line>        vertical <line>
parallel <a> <b>                 perpendicular <a> <b>    equal_length <a> <b>
equal_radius <a> <b>             point_on_line <p> <line> point_on_circle <p> <curve>
midpoint <p> <line>              tangent <line> <curve>   symmetric <a> <b> about <line>
distance <a> <b> = <length>      point_line_distance <p> <line> = <length>
radius <curve> = <length>        diameter <curve> = <length>
angle <a> <b> = <angle>
```

A driven dimension measures the sketch as solved instead of setting it, and
its name can be used in every expression after the sketch, as a parameter's
can:

```
driven <name>: distance <a> <b>
driven <name>: radius <curve>            driven <name>: diameter <curve>
driven <name>: angle <line> <line>       driven <name>: point_line_distance <p> <line>
```

## Features

```
extrude <name> {
  sketch = <sketch>
  distance = <length>                          # negative goes the other way
  extent = mid_plane | through_all             # optional: half each side, or
                                               # through every body, the way
                                               # distance points
  up_to = <face>                               # optional: to a flat face
                                               # parallel to the sketch
  draft = <angle>                              # optional: sides drafted in,
                                               # or out if negative
  operation = new | join | cut | intersect     # optional, new by default
  body = <body>                                # for join, cut and intersect
}

revolve <name> {
  sketch = <sketch>
  axis = x | y | line(<x>, <y>, <dx>, <dy>)
  angle = <angle>                              # optional, 360 deg by default
  operation = ...                              # as for extrude
  body = <body>
}

sweep <name> {
  sketch = <sketch>                            # the profile
  path = <sketch>                              # one chain of lines and arcs
  operation = ...                              # as for extrude
  body = <body>
}

loft <name> {
  sketch = <sketch>                            # the first profile
  through = <sketch>                           # optional: profiles between,
                                               # or all(<sketch>, ...) for several
  to = <sketch>                                # the last, in another plane
  guides = <sketch>                            # optional: one guide, or
                                               # all(<sketch>, <sketch>) for two
  operation = ...                              # as for extrude
  body = <body>
}

hole <name> {
  sketch = <sketch>                            # its points no curve uses
                                               # place the holes, which go
                                               # into the body from there
  body = <body>                                # the body cut
  diameter = <length>                          # or size = M6 (ISO metric):
  fit = clearance | tapped                     # with size; clearance by default
  depth = <length>                             # optional: through by default
  counterbore_diameter = <length>              # optional, with its depth
  counterbore_depth = <length>
  countersink_diameter = <length>              # optional, with its angle
  countersink_angle = <angle>
}

delete <name> {
  face = <face>                                # a face of a hole, pocket,
}                                              # boss or round, which is
                                               # taken away

push <name> {
  face = <face>                                # a flat face, or the wall of
  distance = <length>                          # a round hole or boss, moved
}                                              # out of its body, or in if
                                               # negative; a flat face where
                                               # it now is: end(<name>)

split <name> {
  body = <body>                                # cut in two at a plane
  at = xy | yz | zx | plane(<x>, <y>, <z>, <nx>, <ny>, <nz>)
}                                              # the part the normal points
                                               # to becomes body <name>

copy <name> {
  body = <body>                                # a new body <name>, the same
}                                              # as this one is now

move <name> {
  body = <body>                                # the body moved, from here on
  along = x | y | z | vector(<dx>, <dy>, <dz>) # with a distance, or
  distance = <length>
  around = x | y | z | axis(<x>, <y>, <z>, <dx>, <dy>, <dz>)
  angle = <angle>                              # with `around`
}

combine <name> {
  body = <body>                                # the body changed
  with = <body>                                # the other, which goes
  operation = join | cut | intersect
  keep = yes                                   # optional: the other stays
}

shell <name> {
  feature = <extrusion>                        # one that made a body, or
                                               # a revolution
  thickness = <length>
  open = end | start | none                    # optional, end by default;
                                               # for a revolution, a profile
                                               # curve's name, or none, and
                                               # start or end if it turns
                                               # less than a whole turn
}

shell <name> {
  body = <body>                                # the body as it stands,
                                               # whatever features made it
  thickness = <length>
  open = <face> | all(<face>, ...) | none      # optional, none by default
}

mirror <name> {
  feature = <feature>                          # one that joins, cuts or intersects
  across = xy | yz | zx | plane(<x>, <y>, <z>, <nx>, <ny>, <nz>)
}

fillet <name> {
  body = <body>
  edges = <edges>
  radius = <length>
}

chamfer <name> {
  body = <body>
  edges = <edges>
  distance = <length>
}

pattern <name> {
  feature = <feature>                          # one that joins, cuts or intersects,
                                               # or a mirror of one;
                                               # or body = <body>: the whole body,
                                               # its copies joined to it
  count = <number>                             # places in all, the original included
  along = x | y | z | vector(<dx>, <dy>, <dz>) # in a row...
  spacing = <length>
  around = x | y | z | axis(<x>, <y>, <z>, <dx>, <dy>, <dz>)  # ...or around an axis
  angle = <angle>                              # optional, 360 deg by default
}

pattern <name> {
  feature = <feature>
  count = <number>
  along = <sketch>                             # along the path of lines and
                                               # arcs drawn in it,
  from = <point>                               # from this end of it, where
                                               # the original stands;
  spacing = <length>                           # optional: spread over the
}                                              # whole path if not given

pattern <name> {
  feature = <feature>
  at = <sketch>                                # a copy at each of its points
                                               # that no curve uses,
  from = <point>                               # but this one, where the
}                                              # original stands
```

A new body takes the feature's name; `join`, `cut` and `intersect` change
the body named, which keeps its name. Arguments may come in any order; the
canonical form keeps the order written.

Fillets and chamfers change the body named. Edges are chosen by the faces
they join, never by number, so they stay chosen when dimensions change:

```
edge(<face>, <face>)        the edge where two faces meet
edges(<face>)               every edge of a face
all(<edges>, <edges>, ...)  any of these
```

A face is named by the feature that made it: `end(<feature>)` and
`start(<feature>)` are an extrusion's or revolution's caps, `side(<feature>,
<curve>)` the face it swept from a sketch curve. A face later split by other
features still answers to its name, and every piece is chosen. Faces that
features joined into one, lying flush, are `merged(<face>, <face>, ...)`,
by the faces they were. Where a split cut, the body it made has the face
`start(<split>)` and the body that stayed has `rest(<split>)`. The inside
of a wall that a shell of a body left is `of(<shell>, <face>)`, by the
face it lies behind. A face of one place of a pattern, of a body or of a
feature, is `of(<pattern>, <place>, <face>)`, by the face of the original
it repeats, the places counted from 1, the original's: the wall of the
third hole of a row of holes is `of(row, 3, side(bore, c))`. A place the
pattern does not have is an error that says how many it has. The face a
mirror made is `of(<mirror>, <face>)`, by the face of the feature it
reflects, and a copied body's face is `of(<copy>, <face>)`, by the
original's face it is a copy of. A selection
that finds nothing is an error. A convex edge loses material and a concave
one gains it. Edges handled so far are straight edges between flat faces, each ending on a flat face square to it or at a corner a ball rounds (an edge that runs into a slanting or a round face is refused, since a blend stopped square there would leave a sliver or cut into what lies beyond),
and circles where a flat face meets a cylinder square to it, such as the
rim of a hole. Where three filleted edges meet at a convex corner, at any
angles, as on a box or a prism, the corner is the exact sphere a rolling
ball leaves; at other corners each edge is cut on its own.

A shell of a `feature` hollows the body by that feature's own profile, so
what later features added stays solid; a shell of a `body` works from the
body's faces as they are, bosses, pockets and all, and its walls meet in
mitres, and a round larger than the wall leaves a smaller round inside.
The second is so far for bodies whose faces are flat, whole round holes
and bosses, cones between two circles, or rounds along edges with the
balls at their corners. A hole or boss may be several such pieces about
one axis, as a countersunk hole is. Inside corners between flat faces, or
between a flat face and a round one, must be square steps; others are
refused with the reason.

A delete takes away a hole, pocket, boss or round of the body as it
stands, whatever features made it or whether it came in a file, and the
faces it stood in close over as if it had never been. A round hole or
boss, made of cylinders and cones about one axis, a countersunk hole
among them, is named by any of its round faces, and must end on flat
faces square to that axis. A pocket is named by its flat floor and a boss
by its flat top: a face with one outline, whose walls all rise from it or
all fall from it to one level. A round along an edge is named by its own
face, and the corner is put back sharp; it must run between two flat
faces, smoothly into each, and end on flat faces square to it. A round
hole or boss that other features have cut into is deleted too, by what
is left of its wall, or a boss by what is left of its top: a notch half
round in a side, a hole with a slot through it, a boss with a flat cut
off it or cut in two. It goes as it would if the faces that cut it ran
on, so a slot across a hole is whole again and nothing of it is filled,
whether it went the hole's whole depth or part of the way down; and
every piece that answers to the name goes. What cut it must be flat
faces, along the hole or square to it. Others are refused with the
reason.

A push moves a face of the body as it stands, whatever features made it:
the faces round it carry on, or are cut back: walls square to it, flat or
round, run straight on, and flat faces that lean are carried on in their
own planes, so the face grows or shrinks as it goes. A round wall that
lies along the face, as a groove across it does, or the side of a bar
with a flat on it, is carried on as the cylinder it is: the face widens
or narrows as the circle does, and cannot be pushed past where the
circle ends. The wall has to end, each way, on a flat face square to
it. Any other round wall that does not stand square to the face has
nothing to be carried on in, and a push beside one is refused. The wall of a round
hole or boss is pushed too, which changes its radius: a boss grows as its
wall moves out, and a hole, whose wall faces its own axis, narrows. The
wall must be a whole cylinder ending on flat faces square to it. A flat
face pushed out between faces that close in may lose an edge on the way,
and goes on with those it has left; it may be pushed as far as where the
faces round it meet, in an edge or a point, which puts back a corner that
a chamfer took away. That is so far for a face with one outline of
straight edges, bulging nowhere inwards, between flat faces. A push
further than the faces round it allow, or one that would close a hole, is
refused with the reason.

A sweep moves its profile along the path, which must be tangent where its
lines and arcs meet; the profile lies square to the path at its start.
Lines and arcs keep the result exact: planes, cylinders, cones, spheres and
tori.

A loft makes a solid between two profiles in different planes. Each is one
loop of lines and arcs with as many curves as the other (a circle counts as
two half circles), and matching curves are joined by exact ruled surfaces,
starting from the corners that lie nearest each other. Flat sides are
planes, and two circles about one axis make one cylinder or cone, like an
extruded circle. Through profiles between, given by `through`, the sides
are smooth surfaces that pass through every profile in order. A guide is a
sketch's one open chain of lines and arcs from a corner of the first
profile through a corner of each of the others; with one, every section
between moves to keep its corner on the guide, and with two it also turns
and scales to keep both. Its caps are
`start(<loft>)` and `end(<loft>)`, and `side(<loft>, <curve>)` is the face
from a curve of the first profile.

A shell hollows the body an extrusion made, leaving walls of the given
thickness and one cap open, or none. Its profile is offset inward exactly,
so each inner wall is the same kind of surface as the outer one and is
named after it. A whole revolution is hollowed the same way: its profile
moves inward, except where it lies on the axis, and the face of the curve
named by `open` is removed, as the top of a cup is. A revolution of less
than a whole turn keeps walls of the same thickness at its two caps too,
unless `open` is `start` or `end`. With `open = none` the
hollow is closed all round: a void inside the solid.

A hole cuts into the body at each point of its sketch that no curve uses,
against the sketch's normal: plain, counterbored or countersunk, to a depth
or through every body. `size` takes the ISO metric coarse sizes from M2 to
M24, with the medium clearance hole (ISO 273) or the tap drill. Every wall
is an exact cylinder, cone or plane, named after the hole's point.

A mirror repeats a feature reflected in a plane, its profile mirrored so
every surface keeps its kind; it follows the feature when that changes.

A pattern repeats a feature's tool and combines each copy with the same
body in the same way; it follows the feature when that changes. Around a
full turn the copies are spaced evenly; a smaller `angle` puts the last copy
at it. Its faces are named by their place, `of(<pattern>, <place>,
<face>)`, as above.

## Expectations

```
expect [<name>:] volume(<body>) = <volume> [within <tolerance>]
expect [<name>:] area(<body>) = <area> [within <tolerance>]
expect [<name>:] faces(<body>) = <count>
expect [<name>:] interference(<body>, <body>) = <volume> [within <tolerance>]
```

`interference` is the volume two bodies share: `= 0` says they are clear of
each other, and bodies that only touch share none.

A tolerance is an amount of the same kind (`within 0.5 mm3`) or a
percentage of the expected value (`within 0.1 %`). Without one, volume and
area must match to a part in a billion and face counts exactly. Every
expectation is checked on every build, and the build reports each one with
the value measured.

A measure says how far out it may itself be. On a body of flat and round
faces with exact edges that is nothing. On a freeform face the sums are
refined until they settle, within an allowance of work; where one does
not, what it last changed by is counted as `uncertain`. So is an edge
that does not lie quite on its faces, as one traced where two surfaces
cross lies only within the tracing's reach of them: about a part in a
hundred million of a part with a cross hole. It is reported with the
expectation, and counts against it: an expectation is met only if the difference and what
the measure may be out by are together within the tolerance.

## Canonical form

`mogambo fmt` writes the one canonical layout:

- the header first, then one blank line before every sketch, feature and
  group of parameters or expectations;
- one statement or argument per line, two spaces of indentation inside a
  block, one space around `=` and between words, no alignment;
- comments where they were written, one space after `#`, two spaces
  before a comment at the end of a line;
- numbers exactly as typed.

Formatting a formatted document changes nothing, and the tests check that
it never changes a document's meaning.

## Errors

Every error names its line and column, says what is wrong and, where it
can, what would fix it. A failure inside the engine, such as a sketch
whose constraints conflict, carries the engine's error code and is placed
at the statement that caused it.
