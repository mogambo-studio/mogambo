# Feature parity map

Mogambo aims to do what SolidWorks, Inventor, Fusion and Onshape do, so
that a company using any of them can switch (record 0014). This map lists
their feature categories, the stage each is planned for, and where it
stands. It keeps gaps visible and the order of work deliberate.

Stages are those in the [README](../README.md): 1 headless kernel,
2 application, 3 assemblies and robotics, 4 printing and datasets,
5 professional. CAM and simulation follow as stages 6 and 7.

Status: **done** (built and tested), **partial** (started, with known
limits), **planned**.

The rest of stage 2 goes in this order, the most used first: extrude end
conditions (mid-plane, through all, up to a face, draft); holes
(counterbore, countersink, tapped, to standard sizes); reference planes and
axes, and sketches on faces; driven dimensions and equations; measurement
and section views; then the modelling that needs the boolean core again:
fillet corners, shells of changed bodies, direct editing.

## Part modelling

| Feature | Stage | Status |
|---|---|---|
| Sketches: lines, arcs, circles, points | 1 | done |
| Interactive sketching in the application | 2 | partial: sketches started on a plane, lines, rectangles, circles and arcs drawn by hand, constraints and dimensions added from the chosen curves, points dragged and solved, curves trimmed between crossings and offset as joined chains, every edit undoable; buttons for extrude, cut, revolve, hole, shell and fillet write their statements with defaults to edit; patterns, lofts and sweeps are still typed |
| Sketch constraints and dimensions, with diagnostics | 1 | done |
| Sketch splines, ellipses, slots, text, offsets, trim and extend | 2 | partial: trim and offset of lines, circles and arcs; straight slots, drawn by two centres and a width and held by tangency; lines extended to the next curve; whole ellipses, as outlines or as holes, extruded, cut, lofted and revolved with exact walls; splines through points, open in an outline with lines and arcs or closed, following their points, extruded, cut, lofted and revolved with exact walls and drawn in the app by clicking their points; an open spline's direction at either end given as an angle; splines ending on a revolve's axis, as domes and spindles; splines swept, offset, trimmed, or held tangent to the curve they join, ellipses among other curves or constrained, text, arc slots and extending arcs planned |
| Driven (reference) dimensions, equations, global variables | 2 | done in documents: parameters with units and expressions throughout, and driven dimensions measured from a solved sketch and usable by name; not yet shown in the application's sketcher |
| Extrude: new, join, cut, intersect | 1 | done |
| Extrude end conditions: through all, up to face, mid-plane, draft | 2 | partial: blind, mid-plane, through all and up to a flat parallel face; draft of profiles without holes, exact; up to curved or slanted faces and drafted holes next |
| Revolve | 1 | done |
| Booleans of planes with any analytic surface, oblique cuts, coaxial and parallel surfaces | 1 | done |
| Booleans of curved surfaces crossing at angles: cross holes, tees, oblique cuts of cones and tori | 2 | done, except surfaces meeting tangentially, and a traced edge that ends more than the resolution from a vertex another curve placed, between bodies a hair apart, which is refused as not valid. Two pieces of one round surface join end to end wherever their seams fall; plain bands of a cylinder or cone become one face under one seam, and of a ball or a ring, or bands with holes in them, they stay two faces of the same solid: equal cylinders whose axes cross have their exact ellipses, and are cut whether their faces only touch at their boundaries, as fillets do, or cross through each other, as equal pipes and a hole as wide as its bar do |
| Booleans of freeform (NURBS) surfaces | 2 | partial: NURBS faces cut, join and intersect with analytic and NURBS faces through projection-based marching; tenths of a second rather than milliseconds |
| Sketch on a face, reference planes, axes and points | 2 | partial: sketches on flat faces by name, in the face's own coordinates, and on planes given by point and normal; named reference planes, offset from any plane or face; reference axes and points, and planes at an angle or through three points, next |
| Hole wizard: drilled, counterbore, countersink, tapped, standards | 2 | partial: plain, counterbored and countersunk holes at sketch points, blind or through, exact; ISO metric coarse clearance and tap drill sizes; thread records, drill points and head size tables next |
| Fillets and chamfers, constant and variable | 2 | partial: constant fillets and chamfers on straight edges between flat faces and on hole and boss rims; exact spherical corners where three filleted edges meet at a convex corner, at any angles, so boxes and prisms round all over; corners of more than three edges, concave and mixed corners, and fillets that meet with no flat between them next |
| Shell, draft, rib, thicken | 2 | partial: shells of extrusions and of revolutions, whole or partial, exact, open at a face or closed all round, leaving a void; solids hold voids and STEP reads and writes them; shells of a body as it stands, whatever features changed it, where its faces are flat, whole round holes and bosses square to them, or rounds along edges with balls at their corners, and its inside corners square steps: boxes with bosses, pockets and holes, through or blind, prisms with slanted walls, rods, and rounded boxes such as an enclosure, hollowed with the inside rounded too, cones and chamfered rims, and flat faces whose outlines mix straight edges and arcs, open at any faces or closed; countersunk and chamfered holes; the inside of each wall named by the face it lies behind; slanted inside corners between flat faces, concave rounds and rounds smaller than the wall next |
| Linear, circular, sketch-driven and curve-driven patterns; mirror | 2 | partial: linear and circular patterns, patterns at the points of a sketch, which follow it, patterns along a path of lines and arcs, each copy moved to its place, patterns of whole bodies, their copies' faces named by place, and mirrors of features; copies turned to follow a path, and patterns of patterns, next |
| Sweep and loft, with guide curves | 2 | partial: sweeps along tangent paths of lines and arcs, ruled lofts between two profiles of lines and arcs, and smooth lofts through any number of profiles, with one or two guide curves controlling position and scale |
| Multi-body parts, combine, split, move and copy bodies | 2 | partial: multi-lump bodies; `combine` joins one body to another, cuts it from it or intersects them, keeping the other or not; `move` slides a body along a direction or turns it about an axis; `copy` makes a second body whose faces are named as the copy's of the original's; `split` cuts a body in two at a plane; splitting by a surface or a sketch, and deleting a body, not yet |
| Configurations and design tables | 5 | planned |
| Direct editing: move, offset and delete faces, for native and imported solids | 2 | partial: a flat face pushed out or in by a distance, on a body however it was made, its neighbours carried on: straight where they stand square to it, flat or round, in their own planes where they lean, and a round wall lying along the face, a groove's or a bar's, as the cylinder it is. A round hole or boss is deleted by any of its faces, a pocket by its floor, a boss by its top, and a round along an edge by its own face, the faces round each closing over. The wall of a round hole or boss is pushed, changing its radius. A flat face pushed out between faces that close in loses edges as it goes, as far as the edge or point where they meet. Cones and part cylinders pushed, a push beside a ball or a cylinder askew, faces pushed in past an edge, and deleting rounds that meet at corners, chamfers, and pockets with islands, next. Imported solids can be pushed like any other, their faces written by number |
| Surfacing: fill, boundary, knit, trim, extend | 5 | planned |
| Sheet metal: base flange, edge flange, bends, flat pattern | 5 | planned |
| Weldments and structural members | 5 | planned |
| Mould tools: parting lines, cores and cavities | 5 | planned |
| Mass properties | 1 | done |
| Measure, section views, interference checks | 2 | partial: distance, mass, driven dimensions, and the interference of two bodies as a command and as an expectation; in the application, a section through the middle of the model across x, y or z, and a Measure tool that snaps to the ends of edges and gives the distance and its x, y and z parts; sections at a chosen place, and measuring angles and between faces, not yet |

## Assemblies

| Feature | Stage | Status |
|---|---|---|
| Components, instances, sub-assemblies | 3 | planned |
| Mates and joints, with degrees of freedom shown | 3 | planned |
| Motion, collision detection, interference | 3 | planned |
| Exploded views | 3 | planned |
| Top-down design, in-context references | 3 | planned |
| Standard parts library (fasteners, bearings) | 3 | planned |
| Large assembly modes: lightweight loading, simplified representations | 3 | planned |
| Bill of materials | 3 | planned |

## Drawings and documentation

| Feature | Stage | Status |
|---|---|---|
| Views: projected, section, detail, auxiliary, broken | 5 | planned |
| Dimensions and annotations from the model | 5 | planned |
| GD&T to ASME Y14.5 and ISO 1101; model-based definition (PMI) | 5 | planned |
| Title blocks, sheet formats, drawing standards (ISO, ANSI, DIN, JIS) | 5 | planned |
| BOM tables, balloons, revision tables | 5 | planned |
| DWG/DXF and PDF output | 5 | planned |

## Data exchange and switching

| Feature | Stage | Status |
|---|---|---|
| STEP export, exact geometry and face names | 1 | done |
| STL export | 1 | done |
| 3MF export | 1 | done |
| STEP import with healing | 2 | partial: loose vertices and edges healed to where their faces meet, within the accuracy the file states (record 0021); solids on analytic and B-spline surfaces and curves, with voids, and whole spheres given no edges, in any unit, names kept on round trips; no healing yet; documents import a STEP file from their own folder and no other, with several solids as bodies numbered in its order, and name a face by its order in the file or, so that the name survives the file being written out again, by a point that lies on it, or as the face of a kind and radius nearest a point; matching flat faces by their area or outline, next |
| IGES import and export | 2 | planned |
| Parasolid (x_t) and ACIS (sat) import | 5 | planned |
| Native part and assembly files of other CAD systems | 5 | planned |
| Migration of feature history from other CAD systems | 5 | planned |
| Feature recognition: imported solids become editable features, simple features first | 5 | planned |
| Familiar mouse, keyboard and workflow presets | 2 | planned |
| Desktop application: window, native menus, open and save, live rebuild while editing the document | 2 | partial: macOS; Windows and Linux shells next |
| 3D viewport: shaded faces, crisp edges, orbit, pan, zoom, standard views, face picking by persistent name | 2 | done, in the application |
| Migration guides per system | 5 | planned |

## Collaboration and data management

| Feature | Stage | Status |
|---|---|---|
| Text document format suited to version control | 1 | partial: parameters, sketches, extrude, revolve, expectations, formatter; writing documents from engine state comes with the application |
| History, branching and merging of designs | 5 | planned |
| Revisions, release states, part numbers | 5 | planned |
| Comments and review | 5 | planned |

## Automation

| Feature | Stage | Status |
|---|---|---|
| Command API with structured errors | 0 | done |
| Scripts | 0 | done |
| Python | 1 | done |
| Agent interface (MCP) | 1 | done; every build answers with a picture of the model |
| Assistant in the application, with the person's own key | 2 | partial: macOS, Windows and Linux; the key in the system's keeper, requests made by the shell, changes as undoable edits. On Windows and Linux every build keeps a test key in the real keeper, sends it over HTTPS to a stand-in for the service and forgets it; the prompts that ask for the key on Windows and Linux have never been run and need a hands-on check on each, and no system has been tried against the live service yet |
| Batch variation of designs | 4 | planned |

## The problems solid modellers struggle with

These are worked through on purpose, not met by accident while building
features. Each has a stress set: cases with a figure worked out by hand,
many of them generated, under one rule. **The answer is right, or the
operation is refused with a reason. A wrong figure fails the build.** The
count answered right may not fall. The sets are in
`crates/mogambo-modeling/tests/hard.rs`; run with `--nocapture` they print
what was refused and why.

| Problem | How it is tested hard | Where it stands |
|---|---|---|
| Coincident and overlapping faces | 120 pairs of boxes with corners on a coarse grid, so they share faces, parts of faces, edges and corners; joined, cut and intersected; volumes by the overlap of the boxes | 351 of 360 right, none wrong. The 9 refused are joins of boxes that touch only along an edge, which is not a solid; refused as that |
| Tangent and nearly tangent booleans | A cylinder dipping into a block's flat side by 1 down to 0.000003, touching, and clear by as little; what is common is a sliver of circle of known area. Two equal cylinders crossing square (Steinmetz, 16r³/3) | 37 of 42 right, none wrong. The set found two faults, both fixed: dipping in by 0.001 the cut and the common part were refused, and clear of the block by 0.0001 or less the join was refused where it is two lumps. Both came from judging a piece of a face by one point of it: a point a hair from the piece's far edge, or one that happened to sit under the cylinder, was taken to lie on the other body's face. A piece now lies on another face only if its whole boundary does, and its test point is taken well inside it. Still refused: joins that touch along a line within the resolution, which is right. Equal cylinders crossing, whose walls touch at two points, were refused and are now cut: the two ellipses they meet in cross each other at those points, and a vertex is made there. They have a set of their own: two radii, the axes at 90, 60, 45 and 30 degrees, the seams turned to fall clear of the touching points, on them, and through the middle of what is common, each pair joined, cut both ways and intersected, and tees where one rod stops at the other's axis; every result held to a hand figure for volume (16r³ / 3 sin t in common) and for area (16r² / sin t), and to its number of pieces, a rod cut through by its equal being two that meet at two points. 168 of 168 right. What counts as touching is a length, 100 nm, the same in millimetres and micrometres, which the set checks; and a face neither on another nor clear of it is refused by name, which it checks too |
| Sliver faces and edges | A slab, a cup's walls and a step, each 1 down to 0.000001 thick, across and below the model's resolution | 27 of 27 right. Needs slivers at an angle and slivers of curved faces added |
| Tolerance mismatch on imported STEP, and healing | A plate with two holes as written, with one thing at a time moved off where it belongs by a ten-millionth up to a tenth: a vertex off its edges, a line off its face, a plane off its edges, a circle off its cylinder. And its shell damaged: a face turned inside out, given twice, left out. What is read must be right to within the looseness over the body's area, or refused saying what is out and by how much (`crates/mogambo-exchange/tests/loose.rs`) | As written, a file is healed within the accuracy it states: 11 of 28 read right, the other 17 refused by name with the distance. Healed within 0.02 (record 0021): all 24 out by a hundredth or less read to their hand figure, with the count of what moved as worked by hand (one vertex; one edge; four vertices and four edges for a plane moved in; one circle), and the 4 out by a tenth refused by name. The three damaged shells are refused. None wrong. A document's `import` gives the distance with `within`, and what was healed is in the build's report and shown in the application, each thing moved by its number in the file. To do: sewing faces that share no edge, on the drawing of each face in its own parameters that now exists (`face_outline`); faces on freeform surfaces. The four loosened files are read by OpenCASCADE beside ours in continuous integration (`tools/loose_oracle.py`) |
| Fillets that consume faces, vertex blends, variable radius | A radius swept up to the width of the face beside it, where the face is used up, and past it; four edges up to half the side between them and past; three edges at a corner up to the block's height; an inside edge, and an inside with an outside; a hole's rim up to the hole's depth and past. Closed forms: a square corner less a quarter circle along each edge, a cube less an eighth of a ball at a corner, Pappus round a hole. A fillet that cannot exist must be refused, and one that can must be right (`crates/mogambo-document/tests/fillets.rs`) | 33 of 33 that can exist right, and all 7 that cannot refused. **Found and fixed:** a round wider than the face beside it, or two that overlapped on the face between them, was built: the tool cut what was there and left a solid that was no fillet. A blend is now refused if it reaches further across a face than the face goes, anywhere along the edge, or overlaps another's on a shared face, saying which edge and face. To do: unequal radii at a corner; edges that are not straight or a hole's rim; variable radius; a round whose face is used up part of the way along |
| Shells and offsets that pass through themselves | Walls thickened until there is no room for an inside, and past: a box open at its end and closed all round, a rod, and an L with two arms, each hollowed by its feature and, the box and the L, as a body as it stands. By hand, the body less its inside: for the L, its outline moved in by t is 675 - 120 t + 4 t^2. A wall with no room for an inside must be refused (`crates/mogambo-document/tests/shells.rs`) | 25 of 25 that have room right, and all 19 that have none refused. **Found and fixed:** a box hollowed by its feature with walls a thousandth more than half its width was built, its inside turned inside out, a body passing through itself. An outline moved in past the side across from it is now refused, naming the side. To do: walls thicker than an inside round's radius on bodies with rounds and freeform faces, using the curvature query; shells of revolutions through their limits; and offsets of whole bodies outward |
| Names through rebuilds | Generated plates with sides of different lengths, so that which face a name means shows in the volume, and a feature that names a face or an edge. The document is then edited and built again: its sketch's statements reordered, a hole cut before, a neighbouring face pushed first, another curve renamed, the named curve renamed or split in two; and the named face cut in two by a notch, an edge named by its two faces after a hole and a push, a sketch on a face that gained a hole, a hole's wall named after other faces moved, an end pushed with a boss on it. The name must mean the same thing, to the hand figure, or the build must fail saying which name is gone (`crates/mogambo-document/tests/names.rs`) | 660 of 660 builds right, none wrong; all 120 where the named curve was renamed or split fail naming it. A push now moves every piece of a face that later features cut in pieces, out or in, two pieces or three, where it was refused as several faces; and a deletion takes every piece, where it took whichever came first and said nothing. The two deletions that were refused here, a boss by a top that a slot cut in two and a hole by a wall that a slot cut in two, are made (below). Through patterns and mirrors: holes repeated in a row, round an axis and across a plane, and one then named by its place, `of(row, 3, side(bore, c))`, or as the mirror's, and taken away or rounded at its rim, alone, after a corner was cut off, before a side was pushed, beside another pattern, and with the row made longer; a pin stands in every hole's place and what it shares with the plate says which holes are left, not only how many. 379 of 379 right, and all 12 where the row was cut short of the place say how many places it has. The set found that a face a pattern's copy or a mirror made could not be named in a document at all, which is mended. Through patterns of whole bodies and of mirrors: a post repeated in a row and the row repeated, and the top or a side of one post named by its place and pushed, drilled into from a sketch on it, or pushed after a notch cut it in two; and a hole reflected, the reflection repeated in a row, and one of those taken away. A body stands where each post's change would be and what it shares says which post changed. 182 of 182 right. A pattern of a mirror brought the program down, on a document anyone could write; it is now made, and what cannot be repeated, a push or a pattern, is refused saying so. The check against places that can panic, which was the modelling kernel's, now covers every crate a document, a script or a file reaches: 112 places, each with why it cannot happen. Deleting a round hole or boss that other features have cut into, by what is left of its wall or of a boss's top: it goes as it would if the faces that cut it ran on, a hole's plug being kept behind each of them and a boss cut away whole. A half-round notch in a side, a quarter-round off a corner, a hole with a slot through it, a boss cut in two or with a flat cut off it: 60 of 60 right to the plate's own volume. It found two faults. A piece that shares its name with others, numbered, did not answer to the name, so a deletion reached one piece of three; it does now. And a boss with a flat cut off it was taken for a round along an edge and filled out to a corner, adding material: such a round must now run smoothly into the flats beside it. A face in pieces that share a name and are numbered apart, for every feature that takes a face by name: a top cut in two by a groove along it, pushed up, rounded along its long edges and drawn on, and a slot's side cut in two by a hole, drawn on, each to a hand figure, 40 of 40. Pinning that found two more answers that were wrong and said nothing. A push beside a round wall that met the face on a slant carried the wall on as the plane touching it at the edge, which is another body; and a blend of an edge that ran into a round or slanting face stopped square at the edge's end and left a sliver. Both are refused now with their reasons, 30 of 30, and no test or golden part had relied on either. A hole cut into part of the way down, by a slot across its mouth, is deleted too: the faces that cut it, the slot's sides and its floor, look at one another and enclose what they took, and the rest of the cylinder is filled, where faces that look away from one another, as a plate's corner does, each took all that lies in front. And the second of a row of holes, cut in two by a slot, by its place in the row. 80 of 80 with those, and a hole that another hole cut into refused, 10 of 10. Six such faults in all had one cause, an edit taking something about the body for granted without looking, and record 0023 now lists what each push, deletion and blend takes for granted, each checked, exact by construction or defined, with a test for each and a fuzz of the edits on generated plates held to the same plate built another way, or to bounds where that is not what the edit means: 4191 right, 253 more within bounds and 553 refused of 600 plates, none wrong, and a sample of them read by another kernel. The bounds found two more: the ring a pushed wall is moved by was made a hundredth larger than the ring, as the deleted boss's tool had been, and a blend was held to its face's width at three places along its edge and nowhere between. To do: carry a round wall on where it leans, and a blend on to a face that is not square to its edge;  a hole or boss cut into by faces that are not flat, and cones and stepped holes cut into; names through shells and booleans of bodies; names through an import that is replaced by a newer file; and a check, on every body built in the tests, that no two things share a name |
| Degenerate surfaces: poles and apexes | A cone to its tip, a ball with its two poles and a dome with one: measured; meshed, closed and holding the volume; cut across nearer and nearer the point, from 1 down to 0.00001 under it, at it and past it; drilled down through the point by a rod of radius 1 down to 0.001; halved lengthwise through the point, and cut a little to one side of it. Every figure a closed form: frusta and caps, the drilled ball's 4 pi / 3 (R^3 - (R^2 - r^2)^(3/2)), a ball's segment | 88 of 96 right, none wrong; all measure to a part in 10^12 and mesh closed. A spline may now end on the axis: a spindle from a spline, 850 pi / 7 with a point at each end, measures to the last digits whole and in part, meshes closed, and is halved lengthwise through its points and across its middle. Getting there found three faults in the kernel, all fixed: the closest point on a freeform surface, asked for beside a pole, came back as the pole itself; a freeform surface had no normal at a pole; and the mesher sized its sampling from a bend that is a rounding over a rounding there, and never finished. A circle of intersection smaller than what counts as touching is taken as a touch at a point. The 8 still refused are cuts exactly one resolution from a point, the edge of what the model tells apart, and two of them give a reason that does not say so. Through STEP: a cone to its tip, a ball, a dome and two bodies from splines that end on the axis are written and read back as the same solids, to a part in a thousand million, and so is each cut in two a little under its point, the cap that keeps the point and the rest that has lost it; cut from a spline's surface the edge is traced and the pieces are held to a part in ten million, the spindle's cap to a figure by hand besides. A cone to its tip and a spline spindle with a point at each end are among the reference parts another kernel reads. To do: those; an ellipse's arc ending on the axis |

Beside the eight sets, three checks hold for everything a model reaches. It may not work without end: every loop and every function that calls itself, 109 of them, is listed with what bounds it (`tools/work-bounded.txt`), a new one fails continuous integration, and every test that generates what it tries gives each case a time to come back in (record 0024). The audit found a STEP file able to end the program by nesting brackets, and another by naming curves in a ring, and six places able to go on without end on a number that is not finite. The other two checks:
It may not panic: every place in it that would is either turned into a
refusal with a reason or listed with why it cannot happen
(`tools/panics-allowed.txt`, 63 places), and a new one fails continuous
integration (`tools/check_panics.py`). And generated bodies, boxes on a
grid moved by nothing, a hair or a half, rods along each axis, cones,
balls, domes and spindles, are joined, cut and intersected in pairs
(`crates/mogambo-modeling/tests/fuzz_bodies.rs`): a panic fails the run,
every body answered must measure and mesh, and the answers must keep the
laws of sets, the volume joined and the volume in common being the two
volumes together. One pair in eight is two rods of one radius whose
axes cross, or miss by a hair. Two thousand pairs, six thousand
operations: 5659 answered, 341 refused, none panicked. The laws are held
in three parts. Where every edge the two can meet in has a closed form,
boxes with boxes and rods and equal rods crossing, to a part in a
thousand million of the two volumes: 979 of the pairs. Where one may be
traced, to a part in ten million, which is what tracing leaves a volume
good to. And pairs placed a hair apart are allowed the resolution over
their area besides, since which side of a hair a face is read on is not
theirs to say. Found by it and mended: faces within the
resolution of one another, made one face, took whichever surface came
first, which could be a plane a hair off the edges the face kept. The
face now keeps the surface its whole boundary lies on, and the largest
face's where that does not decide it.

## Manufacturing and analysis

| Feature | Stage | Status |
|---|---|---|
| 3D printing: printability checks, fit presets, slicer handoff | 4 | planned |
| Robotics export: URDF, MJCF, SDF, USD | 3 | planned |
| Rendering and appearances | 2 | planned |
| CAM: 2.5-axis milling, turning, then 3- and 5-axis | 6 | planned |
| Simulation: linear static FEA, modal, thermal | 7 | planned; designed in record 0020: the mesh, fields, the first elements, how loads hold to persistent names, our own sparse solvers with an established one as oracle, and verification by patch tests, closed forms, convergence rates and the NAFEMS benchmarks. Curvature and curve length, which meshing needs, are in. A measure follows an edge along a freeform face from point to point now, where it took the nearest point of the whole face and so lost a band of any face that folds back beside itself; seven such cups are right to a part in a thousand million and say so. Where a loop starts, at a vertex, the nearest point is still what is asked for. To do with the edges-in-parameters work that meshing needs too: carry a traced edge on each of its faces in that face's own parameters, so that a face is summed, and meshed, out to an edge that is on it. A measure then has nothing to allow for an edge off its face, where it now says how far out that may put it (record 0017) |
| Simulation: motion studies, nonlinear, CFD | 7 | planned |
| Design for manufacture checks (draft, wall thickness, undercuts) | 5 | planned |
