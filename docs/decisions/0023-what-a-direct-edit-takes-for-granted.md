# 0023. What a direct edit takes for granted

Status: Accepted

## The fault

A push, a deletion and a blend work on a body as it stands, whatever
made it. Each looks at the faces round the one it is given, makes a
solid from what it finds, and joins that to the body or cuts it away.
The solid is right only if those faces are what the edit takes them to
be: flat, square, level, whole, clear of everything else.

Six times in three batches of tests an edit built a body of the wrong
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
| A face beside it that leans is flat, or a cone about the face's own normal | checked | "is round and does not stand square to"; found by the tests |
| A face beside it does not lie along it | checked | "lies along" |
| A round face beside it that stands square to it is carried on straight | defined | what the outline sweeps: a groove's side rises as a flat wall, which is not the groove's cylinder run on |
| No edge of the outline shrinks to nothing on the way | checked | closed over when pushed out, refused when pushed in |
| An outline with a hole in it has no face that leans | checked | "a loft profile cannot have holes yet" |
| What it sweeps through is what should be joined or cut | exact | a boolean with the body, whatever is there |

A push of a round wall (`push_round`): the ring between the wall and
where it is to be.

| Taken for granted | Kind | Where |
|---|---|---|
| The wall is one whole cylinder between two circles | checked | "not the whole wall of a round hole or boss" |
| It ends on flat faces square to its axis | checked | `square_ends`; added by the audit |
| Each end is one kind of corner all the way round | exact | level at an end that is both; found by the fuzz |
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
| The blend is no wider than either face, anywhere along the edge | checked | "would reach ... across face" |
| It does not overlap another on the face between | checked | "would overlap" |
| The edge ends on a flat face square to it, or at a corner a ball rounds | checked | "ends on face"; found by the tests |

A blend of a round edge: a ring about the axis.

| Taken for granted | Kind | Where |
|---|---|---|
| A flat face meets a cylinder square to it, the circle about the cylinder's axis | checked | "not one blends handle yet" |
| The edge goes all the way round | checked | "only part of a circle"; added by the audit |

Hollowing (`hollow`) was gone through for the parts the edits above
share with it, `chain` and `past`, and not otherwise: it has its own set
of tests, 25 right and 19 impossible cases refused, and an audit of its
own is still to do.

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
fails. Six hundred plates: 4123 edits right, 529 refused, none wrong.
Four hundred run in continuous integration.

The plate built another way is not always what the edit means, and
where it is not the edit is held to nothing: two pockets that overlap
are one pocket to a deletion and two to the document; a hole that opens
in a pocket's floor has a wall only below it, and moving that wall is
not drawing the hole another size. Those were each found as a
difference, looked at, and written into the test as a case the other
build does not decide.

Two parts made by direct edits are among those another kernel reads: a
plate whose hole, cut through by a slot, is deleted, and a plate whose
top, in two pieces either side of a groove, is pushed up.

## What would change this

A fourth kind turning up: an edit found to take something for granted
that this table does not have. It goes into the table, with its check
and its test, before the edit is used again.
