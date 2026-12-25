# 0023. What a direct edit takes for granted

Status: Accepted

## The fault

A push, a deletion and a blend work on a body as it stands, whatever
made it. Each looks at the faces round the one it is given, makes a
solid from what it finds, and joins that to the body or cuts it away.
The solid is right only if those faces are what the edit takes them to
be: flat, square, level, whole, clear of everything else.

Eight times in four batches of tests an edit built a body of the wrong
shape and said nothing. Each time the cause was the same: something the
edit took for granted about the body was not so, and it had not looked.

| What was built | What was taken for granted |
|---|---|
| A hole's wall in three pieces, one deleted and two left | that a piece numbered apart from others of its name does not answer to the name |
| A boss with a flat cut off it, filled out to a sharp corner | that a part cylinder between two flats runs smoothly into them, as a round along an edge does |
| A slot's side pushed, the hole beside it carried on as a plane | that a face which leans is flat |
| A round along an edge, stopped short of the hole it ran into | that an edge ends on a face square to it |
| A boss half over a slot deleted, and a hundredth of the plate with it | that an end of a round boss is one kind of corner all the way round |
| A boss touching a slot's end deleted, and a sliver of the plate with it | that nothing else lies within the margin a tool is made larger by |
| A hole widened until it came under a boss, and a sliver of the boss's foot with it | the same, of the ring a pushed wall is moved by |
| A hole's rim rounded where a boss stood within the round's reach | that a blend no wider than its face at three places is no wider anywhere |

None was caught by a test that was there before. All were caught by
tests that held a result to a figure worked out without the edit.

## The rule

An edit states what it takes for granted, and looks. Each thing in the
table below is one of three kinds.

- **Checked.** The edit looks, and where it is not so refuses, naming
  the face or the edge and what it is not.
- **Exact by construction.** The edit takes nothing for granted there:
  what it builds is right whatever the body.
- **Defined.** There is more than one thing the edit could fairly mean,
  and what it does is written down as what it means.

Nothing may be a fourth kind, taken for granted and not looked at. An
edit that cannot check something it relies on refuses.

## The table

A push of a flat face (`push_face`): what the face's outline sweeps as
it moves is joined to the body or cut from it, the faces beside it
carried on.

| Taken for granted | Kind | Where |
|---|---|---|
| The face is flat, or the whole wall of a round hole or boss | checked | refused as neither |
| Its outline is straight edges and arcs of circles | checked | "neither straight nor an arc" |
| A round face beside it is a cylinder or a cone about the face's own normal, or a cylinder lying along the face | checked | "is round and does not stand square to"; found by the tests |
| A face beside it does not lie along it | checked | "lies along" |
| A cylinder lying along the face is carried on as that cylinder | exact | the outline is moved past the wall, and what is swept is kept to the cylinder's side: a half cylinder taken from it, or half a sleeve round one |
| Such a cylinder goes as far as the push does | checked | "is round, and does not go as far as" |
| It ends, each way, on a flat face square to it | checked | "ends on ..., which is not flat and square to it" |
| The cylinder is carried on whether or not the body's own face goes so far | defined | as a flat wall is carried on in its whole plane |
| No edge of the outline shrinks to nothing on the way | checked | closed over when pushed out, refused when pushed in |
| An outline with a hole in it has no face that leans | checked | "a loft profile cannot have holes yet" |
| What it sweeps through is what should be joined or cut | exact | a boolean with the body, whatever is there |

A push of a round wall (`push_round`): the ring between the wall and
where it is to be.

| Taken for granted | Kind | Where |
|---|---|---|
| The wall is one whole cylinder between two circles | checked | "not the whole wall of a round hole or boss" |
| It ends on flat faces square to its axis | checked | `square_ends`; added by the audit |
| Each end is one kind of corner all the way round | exact | the ring ends at the wall's ends, whatever they are |
| Nothing else lies within a margin of it | exact | the ring is the ring and no larger; found by the fuzz |
| It does not close up | checked | "would close up" |

A deletion of a whole round hole or boss (`remove_round`): the hole
filled or the boss cut away, to its own size.

| Taken for granted | Kind | Where |
|---|---|---|
| It is whole cylinders and cones about one axis, end to end | checked | "not a whole cylinder or cone between two circles" |
| It ends on flat faces square to its axis | checked | `square_ends`; added by the audit |
| Each end is one kind of corner all the way round | exact | the tool ends at the end; found by the fuzz |
| Nothing else lies within a margin of it | exact | the tool has no margin now; found by the fuzz |
| Two features that are one hole in the body are one hole | defined | the hole as the body has it goes, whatever features made it |

A deletion of what flat faces have left of a round hole or boss
(`remove_cut_round`).

| Taken for granted | Kind | Where |
|---|---|---|
| The piece is of a cylinder, cut by flat faces along its axis or square to it | checked | "not a piece of a round hole or boss cut by flat faces" |
| The faces that cut a hole all look at one another, or all look away | checked | refused otherwise: what they took cannot be told |
| A cut that looks across the hole goes right across it | checked | "a cut ends inside"; found by the fuzz |
| What cut a boss took nothing that is not in the boss's cylinder | exact | the whole cylinder is cut away |

A deletion of a pocket by its floor or a boss by its top
(`remove_flat`), which is a push of that face to where its walls end.

| Taken for granted | Kind | Where |
|---|---|---|
| The face has one outline | checked | "a flat face with one outline" |
| Its walls all rise from it or all fall from it | checked | the same |
| They all end at one level | checked | the same |
| They end on a flat face level with it | checked | added by the audit |
| Two pockets that are one in the body are one pocket | defined | as for a hole |

A deletion of a round along an edge (`remove_edge_round`): the corner
put back sharp.

| Taken for granted | Kind | Where |
|---|---|---|
| It is part of a cylinder with one outline, two straight edges and two arcs | checked | "not a round along one edge" |
| It runs smoothly into the flat beside each straight edge | checked | found by the tests |
| It ends on flat faces square to its axis | checked | the same message |
| The body is inside it | checked | the same message |

A blend of a straight edge (`blend`): a prism along the edge.

| Taken for granted | Kind | Where |
|---|---|---|
| The faces beside it are flat and meet at an angle | checked | "not one blends handle yet", "are tangent" |
| The blend is no wider than either face, anywhere along the edge | checked | "would reach ... across face": at three places along the edge, and against every other edge of the two faces, by the least distance between the two edges; the second found by the fuzz |
| It does not overlap another on the face between | checked | "would overlap" |
| The edge ends on a flat face square to it, or at a corner a ball rounds | checked | "ends on face"; found by the tests |

A blend of a round edge: a ring about the axis.

| Taken for granted | Kind | Where |
|---|---|---|
| A flat face meets a cylinder square to it, the circle about the cylinder's axis | checked | "not one blends handle yet" |
| The edge goes all the way round, between the same two faces | checked | "only part of a circle"; added by the audit, and the fuzz found it counting an arc under a boss |
| Nothing else of either face is within the round's reach | checked | as for a straight edge |

A round wall along the face was at first refused, and at one place it
was not: a groove exactly half a circle deep, whose wall stands square
to the top at the edge. Nothing leans there, so the push took the wall
for one that stands square, and the groove's sides rose as two flat
walls. That was written down above as what a push does. It was the
plane that touches the cylinder, as much as on any slant, and the two
answers either side of it, a hair deeper or shallower, were refusals.
A neighbour is now judged by what it is and not by how it leans at the
edge: a groove of radius 3 half round across a plate 40 by 20, one side
of its top pushed up 1.5, was 8227.26 and is 8231.16, which is the
plate's 20 less half the circle's band, by the antiderivative of
sqrt(r^2 - t^2). A ball whose middle is level with the face is refused
by the same rule, where it too was carried on straight.

Hollowing (`hollow`): a slab behind every face, as thick as the wall,
taken from a copy of the body to leave its inside, and the inside taken
from the body.

| Taken for granted | Kind | Where |
|---|---|---|
| Every face is flat, a whole or part cylinder, a cone, or a ball's corner | checked | "is not flat, a cylinder, a cone or a ball's corner" |
| An inside corner is square | checked | "the inside corner between ... is not square" |
| A round is larger than the wall is thick | checked | "the round at ... is no larger than the wall is thick" |
| A cone is whole between two circles about its axis | checked | "is not a whole cone" |
| There is room for an inside | checked | refused as too thick; 19 such cases in the shells set |
| Walls behind faces that are near one another make one wall where they meet | exact | each slab is taken away in turn, whatever it overlaps: two holes whose walls run together are right to the lens they share |
| What is left hangs together | checked | by the boolean: an inside that pinches to a line or a point is refused as touching itself |

The first four were read in `hollow` and in `past`, which it shares with
the edits. How each slab is made, `tube`, `chain_slab` and `ball_slab`,
was not read line by line: those are held by what follows, and are the
part of this table that is least sure.

Shells are run on generated plates as the edits are
(`crates/mogambo-document/tests/fuzz_shells.rs`): holes, slots, pockets
and bosses, a wall of 1 or 1.5, closed or open at the bottom. Where the
features stand clear of one another the shell has a figure from the
plate's own numbers: the plate's inside, a wall in from every side, less
a wall's width round each hole and slot, less each pocket grown by a
wall under its floor, and the inside of each boss. Where they overlap it
is held to what any shell keeps: it is something, less than the plate,
and more for a thicker wall. Six hundred plates: 1200 shells right to
their figure, every one that was tried; 1106 more within bounds; 62
refused; none wrong. Reading and the fuzz found no shell of the wrong
shape. They found one refusal that gave no reason, two round walls that
just touch leaving an edge with one face on both sides and no name,
which now says so; and the fuzz fails on any refusal that says nothing.

## Worked out, not looked for

A check that goes along an edge and looks at so many places finds how
things are at those places. Twice that was taken for how they are: a
blend's width tried at three places, and then another edge's nearness
tried at 33. A hole of radius 100 whose rim comes within 0.3 of an edge
is never seen nearer than 0.78 at 33 places round it.

So where it can be worked out it is. The least distance between two
edges that are each straight or an arc of a circle is found from their
ends, where they cross, and the few places in the middle of both that
their shapes fix (`crates/mogambo-modeling/src/nearest.rs`): for two
straight edges anywhere; for a straight edge and an arc where the edge
lies across the circle's axis or along it; for two arcs in one plane or
in planes side by side. Those are the edges of flat faces and of round
walls square to them. It agrees with going along both edges at 601
places each on 800 pairs made at random, 24 of them crossing, and is
never over it.

Going along an edge is left for edges that are traced or splines, and
for pairs askew to one another, and there it is an allowance and not a
proof, as record 0017 says of the same thing in a measure.

## How it is kept

Each row marked checked that the audit or the tests added has a case in
`crates/mogambo-modeling/tests/preconditions.rs` or in
`crates/mogambo-document/tests/names.rs`: a body that breaks the
assumption, refused with its reason, beside one that keeps it, right to
a figure by hand.

And the edits are run on generated plates
(`crates/mogambo-document/tests/fuzz_edits.rs`): a plate with holes,
slots, pockets and bosses on a grid, often overlapping, and one edit.
What the edit should leave is the same plate built another way, with
sketches, extrusions and booleans alone: without the feature deleted,
drawn wider or thicker for a face pushed, the hole drawn another size
for its wall pushed, or less a formula for a round. An edit is right to
a part in a thousand million, or refused; a body of another volume
fails.

The plate built another way is not always what the edit means. Each
such case was found as a difference, looked at, and settled one of two
ways. Where the edit's meaning can still be built another way, it is:
pockets that overlap are one pocket to a deletion, bosses one boss, and
a hole with another inside it one hole, so a deletion is held to the
document without every feature that is one with the one named. Where it
cannot, the result is held to bounds it may not be outside: a hole that
opens in a pocket's floor has a wall only below it, and moving that
wall is not drawing the hole another size, but it adds or takes no more
than the ring between the two sizes, and never the other way; a rim
rounded beside another feature takes no more than a whole rim does; a
top pushed up under a boss that overhangs adds something, and no more
than a layer over the plate. The bounds are how the last two faults in
the table were found.

Six hundred plates: 4191 edits right to a figure, 253 more within
bounds, 553 refused, none wrong. No answer is held to nothing. Four
hundred run in continuous integration.

A sample of the edited plates, seven of each kind of edit, is built
again in continuous integration, written to STEP and read by another
kernel, which must find each a valid solid of the same volume and area.
That says the body is sound and that two kernels measure it alike; it
does not say the edit meant that body, which is what the other build
and the bounds are for.

Two parts made by direct edits are among those another kernel reads: a
plate whose hole, cut through by a slot, is deleted, and a plate whose
top, in two pieces either side of a groove, is pushed up.

## What would change this

A fourth kind turning up: an edit found to take something for granted
that this table does not have. It goes into the table, with its check
and its test, before the edit is used again.
