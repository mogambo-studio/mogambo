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
| Sketch splines, ellipses, slots, text, offsets, trim and extend | 2 | partial: trim and offset of lines, circles and arcs; straight slots, drawn by two centres and a width and held by tangency; lines extended to the next curve; whole ellipses, as profiles by themselves, extruded, cut, lofted and revolved with exact walls; splines through points, open in an outline with lines and arcs or closed, following their points, extruded, cut, lofted and revolved with exact walls and drawn in the app by clicking their points; an open spline's direction at either end given as an angle; splines ending on a revolve's axis, swept, offset, trimmed, extruded with holes, or held tangent to the curve they join, ellipses among other curves or constrained, text, arc slots and extending arcs planned |
| Driven (reference) dimensions, equations, global variables | 2 | done in documents: parameters with units and expressions throughout, and driven dimensions measured from a solved sketch and usable by name; not yet shown in the application's sketcher |
| Extrude: new, join, cut, intersect | 1 | done |
| Extrude end conditions: through all, up to face, mid-plane, draft | 2 | partial: blind, mid-plane, through all and up to a flat parallel face; draft of profiles without holes, exact; up to curved or slanted faces and drafted holes next |
| Revolve | 1 | done |
| Booleans of planes with any analytic surface, oblique cuts, coaxial and parallel surfaces | 1 | done |
| Booleans of curved surfaces crossing at angles: cross holes, tees, oblique cuts of cones and tori | 2 | done, except surfaces meeting tangentially. Two pieces of one round surface join end to end wherever their seams fall; plain bands of a cylinder or cone become one face under one seam, and of a ball or a ring, or bands with holes in them, they stay two faces of the same solid: equal cylinders whose axes cross have their exact ellipses and are cut where faces only touch at their boundaries, as fillets do; equal pipes crossing through each other are refused with a reason |
| Booleans of freeform (NURBS) surfaces | 2 | partial: NURBS faces cut, join and intersect with analytic and NURBS faces through projection-based marching; tenths of a second rather than milliseconds |
| Sketch on a face, reference planes, axes and points | 2 | partial: sketches on flat faces by name, in the face's own coordinates, and on planes given by point and normal; named reference planes, offset from any plane or face; reference axes and points, and planes at an angle or through three points, next |
| Hole wizard: drilled, counterbore, countersink, tapped, standards | 2 | partial: plain, counterbored and countersunk holes at sketch points, blind or through, exact; ISO metric coarse clearance and tap drill sizes; thread records, drill points and head size tables next |
| Fillets and chamfers, constant and variable | 2 | partial: constant fillets and chamfers on straight edges between flat faces and on hole and boss rims; exact spherical corners where three filleted edges meet at a convex corner, at any angles, so boxes and prisms round all over; corners of more than three edges, concave and mixed corners, and fillets that meet with no flat between them next |
| Shell, draft, rib, thicken | 2 | partial: shells of extrusions and of revolutions, whole or partial, exact, open at a face or closed all round, leaving a void; solids hold voids and STEP reads and writes them; shells of a body as it stands, whatever features changed it, where its faces are flat, whole round holes and bosses square to them, or rounds along edges with balls at their corners, and its inside corners square steps: boxes with bosses, pockets and holes, through or blind, prisms with slanted walls, rods, and rounded boxes such as an enclosure, hollowed with the inside rounded too, cones and chamfered rims, and flat faces whose outlines mix straight edges and arcs, open at any faces or closed; countersunk and chamfered holes; the inside of each wall named by the face it lies behind; slanted inside corners between flat faces, concave rounds and rounds smaller than the wall next |
| Linear, circular, sketch-driven and curve-driven patterns; mirror | 2 | partial: linear and circular patterns, patterns at the points of a sketch, which follow it, patterns along a path of lines and arcs, each copy moved to its place, patterns of whole bodies, their copies' faces named by place, and mirrors of features; copies turned to follow a path, and patterns of patterns, next |
| Sweep and loft, with guide curves | 2 | partial: sweeps along tangent paths of lines and arcs, ruled lofts between two profiles of lines and arcs, and smooth lofts through any number of profiles, with one or two guide curves controlling position and scale |
| Multi-body parts, combine, split, move and copy bodies | 2 | partial: multi-lump bodies; `combine` joins one body to another, cuts it from it or intersects them, keeping the other or not; `move` slides a body along a direction or turns it about an axis; `copy` makes a second body whose faces are named as the copy's of the original's; `split` cuts a body in two at a plane; splitting by a surface or a sketch, and deleting a body, not yet |
| Configurations and design tables | 5 | planned |
| Direct editing: move, offset and delete faces, for native and imported solids | 2 | partial: a flat face pushed out or in by a distance, on a body however it was made, its neighbours carried on: straight where they stand square to it, flat or round, and in their own planes where they lean. A round hole or boss is deleted by any of its faces, a pocket by its floor, a boss by its top, and a round along an edge by its own face, the faces round each closing over. The wall of a round hole or boss is pushed, changing its radius. A flat face pushed out between faces that close in loses edges as it goes, as far as the edge or point where they meet. Cones and part cylinders pushed, faces pushed in past an edge, and deleting rounds that meet at corners, chamfers, and pockets with islands, next. Imported solids can be pushed like any other, their faces written by number |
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
| STEP import with healing | 2 | partial: solids on analytic and B-spline surfaces and curves, with voids, and whole spheres given no edges, in any unit, names kept on round trips; no healing yet; documents import a STEP file from their own folder and no other, with several solids as bodies numbered in its order, and name a face by its order in the file or, so that the name survives the file being written out again, by a point that lies on it, or as the face of a kind and radius nearest a point; matching flat faces by their area or outline, next |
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

## Manufacturing and analysis

| Feature | Stage | Status |
|---|---|---|
| 3D printing: printability checks, fit presets, slicer handoff | 4 | planned |
| Robotics export: URDF, MJCF, SDF, USD | 3 | planned |
| Rendering and appearances | 2 | planned |
| CAM: 2.5-axis milling, turning, then 3- and 5-axis | 6 | planned |
| Simulation: linear static FEA, modal, thermal | 7 | planned |
| Simulation: motion studies, nonlinear, CFD | 7 | planned |
| Design for manufacture checks (draft, wall thickness, undercuts) | 5 | planned |
