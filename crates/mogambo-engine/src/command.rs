/// One action on a document.
///
/// Commands are plain data. On the wire each is a JSON object whose `op`
/// field names the operation, for example
/// `{"op": "point.create", "id": "a", "at": [0, 0, 0]}`. Unknown fields are
/// rejected rather than ignored, so a misspelt field is an error and not a
/// silent default.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Creates a point.
    PointCreate {
        /// Identifier for the new point. If omitted, the engine assigns the
        /// next free `point-N`.
        id: Option<String>,
        /// Position as `[x, y, z]`.
        at: [f64; 3],
    },

    /// Moves existing entities by a rigid transform.
    EntityTransform {
        /// Identifiers of the entities to move.
        targets: Vec<String>,
        /// The motion to apply.
        transform: TransformSpec,
    },

    /// Measures the distance between two points. Does not change the document.
    MeasureDistance {
        /// Identifier of the first point.
        from: String,
        /// Identifier of the second point.
        to: String,
    },

    /// Creates an empty sketch on a plane.
    SketchCreate {
        /// Identifier for the new sketch.
        id: String,
        /// The plane the sketch lies on. Defaults to `"xy"`.
        plane: PlaneSpec,
    },

    /// Adds entities and constraints to a sketch, then solves it and
    /// rebuilds every feature made from it. Either all of it happens or
    /// none of it does: a conflict leaves the sketch as it was.
    ///
    /// Points are added before the lines, circles and arcs that use them,
    /// whatever order they are listed in.
    SketchAdd {
        /// The sketch.
        sketch: String,
        /// Entities to add.
        entities: Vec<EntitySpec>,
        /// Constraints and dimensions to add.
        constraints: Vec<ConstraintSpec>,
    },

    /// Changes the value of a dimension, then solves the sketch and
    /// rebuilds every feature made from it.
    SketchDimension {
        /// The sketch.
        sketch: String,
        /// The dimension's identifier.
        constraint: String,
        /// The new value: a length in document units, or degrees for an
        /// angle.
        value: f64,
    },

    /// Removes constraints from a sketch, then solves it and rebuilds every
    /// feature made from it.
    SketchRemove {
        /// The sketch.
        sketch: String,
        /// Identifiers of the constraints to remove.
        constraints: Vec<String>,
    },

    /// Cuts holes into a body at the points of a sketch: plain,
    /// counterbored or countersunk, to a depth or through.
    FeatureHole {
        /// Identifier for the feature; the faces it makes are named after it.
        id: String,
        /// The sketch whose points, those no curve uses, place the holes.
        sketch: String,
        /// The holes' shape.
        spec: HoleSpec,
        /// The body the holes are cut from.
        body: String,
    },

    /// Extrudes the profile of a sketch into a new solid body.
    ///
    /// The body keeps its link to the sketch: changing the sketch rebuilds
    /// it.
    FeatureExtrude {
        /// Identifier for the feature, and for the body it makes when
        /// `operation` is `new`. The faces it makes are named after it.
        id: String,
        /// The sketch whose profile is extruded.
        sketch: String,
        /// How far, along the sketch plane's normal. Negative goes the
        /// other way. Through all and up to a face take only its sign.
        distance: f64,
        /// Where the extrusion ends. Defaults to `distance` away.
        extent: Extent,
        /// Draft of the sides, in degrees: positive narrows the profile
        /// along the extrusion, negative widens it. Zero by default.
        draft: f64,
        /// What to do with the extruded solid. Defaults to `new`.
        operation: Operation,
        /// The body to join to, cut from or intersect with. Required unless
        /// `operation` is `new`; the body keeps its identifier.
        body: Option<String>,
    },

    /// Revolves the profile of a sketch about an axis in its plane into a
    /// solid. Like an extrusion, it can make a new body or join, cut or
    /// intersect an existing one, and it rebuilds when its sketch changes.
    FeatureRevolve {
        /// Identifier for the feature, and for the body it makes when
        /// `operation` is `new`.
        id: String,
        /// The sketch whose profile is revolved.
        sketch: String,
        /// The axis, in sketch coordinates: `"x"`, `"y"`, or a line.
        axis: AxisSpec,
        /// The angle in degrees, anticlockwise looking against the axis
        /// direction. Defaults to a full turn, 360.
        angle: f64,
        /// What to do with the revolved solid. Defaults to `new`.
        operation: Operation,
        /// The body to join to, cut from or intersect with.
        body: Option<String>,
    },

    /// Repeats an earlier feature that joins, cuts or intersects a body:
    /// its tool is made again at each place of a row or a circle and
    /// combined with the same body in the same way. Rebuilds whenever the
    /// feature it repeats does. Copy `k` (from 1) is named as a feature
    /// called `<id>.<k>` would be, so every face of it has its own name.
    FeaturePattern {
        /// Identifier for the pattern.
        id: String,
        /// The feature repeated.
        feature: String,
        /// How many places in all, the original included: 2 to 1000.
        count: u32,
        /// Where the copies go.
        layout: PatternLayout,
    },

    /// Repeats a feature along a path of lines and arcs drawn in a sketch,
    /// each copy moved, not turned, to its place. The original stands at
    /// the path's end `from`; the copies follow the sketch when it changes.
    FeaturePatternAlong {
        /// Identifier for the pattern.
        id: String,
        /// The feature repeated.
        feature: String,
        /// The sketch that holds the path.
        path: String,
        /// The point at the end of the path where the original stands.
        from: String,
        /// How many places in all, the original included: 2 to 1000.
        count: u32,
        /// How far apart along the path; spread over its whole length if
        /// not given.
        spacing: Option<f64>,
    },

    /// Repeats a whole body in a row or around an axis. The copies are
    /// joined to the body, as lumps of it where they stand apart, and
    /// their faces are named as instances: `rack[2]{peg:cap.end}`.
    BodyPattern {
        /// Identifier for the pattern.
        id: String,
        /// The body repeated.
        body: String,
        /// How many places in all, the original included: 2 to 1000.
        count: u32,
        /// Where the copies go.
        layout: PatternLayout,
    },

    /// Repeats a feature at the points of a sketch: the original stands
    /// at one of them, and a copy goes to each of the others that no curve
    /// uses. The copies follow the sketch when it changes.
    FeaturePatternAt {
        /// Identifier for the pattern.
        id: String,
        /// The feature repeated.
        feature: String,
        /// The sketch whose points place the copies.
        sketch: String,
        /// The point of that sketch where the original stands.
        from: String,
    },

    /// Sweeps a sketch's profile along a path of lines and arcs drawn in
    /// another sketch, tangent where they meet. The profile must lie square
    /// to the path where the path starts. Lines and arcs give exact
    /// planes, cylinders, cones, spheres and tori (record 0017).
    FeatureSweep {
        /// Identifier for the feature, and for the body it makes when
        /// `operation` is `new`.
        id: String,
        /// The sketch holding the profile.
        sketch: String,
        /// The sketch holding the path: one chain of lines and arcs.
        path: String,
        /// What to do with the swept solid. Defaults to `new`.
        operation: Operation,
        /// The body to join to, cut from or intersect with.
        body: Option<String>,
    },

    /// Lofts a solid between the profile of one sketch and the profile of
    /// another, in a different plane. Each profile is one loop of lines and
    /// arcs, with as many curves as the other; curve `k` of one is joined
    /// to curve `k` of the other, counting from where each loop starts, by
    /// an exact ruled surface (record 0017).
    FeatureLoft {
        /// Identifier for the feature, and for the body it makes when
        /// `operation` is `new`.
        id: String,
        /// The sketch holding the first profile.
        sketch: String,
        /// The sketch holding the last profile.
        to: String,
        /// Sketches holding profiles in between, in order: with any, the
        /// sides are smooth and pass through every profile.
        through: Vec<String>,
        /// One or two sketches, each one open chain of lines and arcs from a
        /// corner of the first profile through a corner of each of the
        /// others: one moves each section along it, two also turn and
        /// scale it.
        guides: Vec<String>,
        /// What to do with the lofted solid. Defaults to `new`.
        operation: Operation,
        /// The body to join to, cut from or intersect with.
        body: Option<String>,
    },

    /// Repeats an earlier feature that joins, cuts or intersects a body,
    /// reflected in a plane: its profile is mirrored and swept again, so
    /// every surface keeps its kind. Rebuilds with the feature it
    /// reflects; the copy is named as a feature `<id>` would be.
    FeatureMirror {
        /// Identifier for the mirror.
        id: String,
        /// The feature reflected.
        feature: String,
        /// A point on the mirror plane, in model space.
        origin: [f64; 3],
        /// The mirror plane's normal; any non-zero length.
        normal: [f64; 3],
    },

    /// Hollows the body an extrusion made, leaving walls `thickness` thick
    /// and the chosen end open. The profile is offset inward exactly, so
    /// inner walls are the same kinds of surface as the outer ones and
    /// are named after them.
    FeatureShell {
        /// Identifier for the feature.
        id: String,
        /// The extrusion whose body is hollowed.
        feature: String,
        /// The wall thickness, in document units.
        thickness: f64,
        /// Which cap is left open: `"end"`, `"start"` or `"none"`.
        open: String,
    },

    /// Rounds or bevels edges of a body, chosen by queries that are
    /// evaluated afresh at every rebuild (record 0007). A convex edge loses
    /// material, a concave one gains it. Handles straight edges between
    /// flat faces and circles where a flat face meets a cylinder square
    /// to it.
    FeatureBlend {
        /// Identifier for the feature.
        id: String,
        /// The body changed, which keeps its name.
        body: String,
        /// Which edges: every edge any query selects, each once.
        edges: Vec<EdgeQuery>,
        /// A fillet or a chamfer, and its size.
        blend: BlendSpec,
    },

    /// Takes away the round hole or boss that a face is part of, whatever
    /// features made it: a hole is filled, a boss cut off.
    FaceDelete {
        /// Identifier for the new feature.
        id: String,
        /// A face of the hole or boss, by name.
        face: String,
    },

    /// Moves a flat face out of its body by a distance, or in if it is
    /// negative, whatever features made the body: the faces that stand
    /// square to it carry on or are cut back.
    FacePush {
        /// Identifier for the new feature. The face where it now is, is
        /// `<id>:cap.end`.
        id: String,
        /// The face moved, by name.
        face: String,
        /// How far out; negative for in.
        distance: f64,
    },

    /// Hollows a body as it stands, whatever features made it, leaving
    /// walls `thickness` thick behind every face but those opened.
    BodyShell {
        /// Identifier for the new feature.
        id: String,
        /// The body hollowed.
        body: String,
        /// The walls' thickness.
        thickness: f64,
        /// Faces removed, by name; every piece that answers to a name goes.
        open: Vec<String>,
    },

    /// Cuts a body in two at a plane. The part on the side the normal
    /// points to becomes a new body; the rest stays the body it was.
    BodySplit {
        /// Identifier for the new feature, and the new body.
        id: String,
        /// The body cut.
        body: String,
        /// A point on the plane, in model space.
        origin: [f64; 3],
        /// The plane's normal; any non-zero length.
        normal: [f64; 3],
    },

    /// Makes a body that is a copy of another as it is now. Its faces are
    /// named as the copy's instances of the original's:
    /// `copy[1]{box:cap.end}`.
    BodyCopy {
        /// Identifier for the new feature, and the new body.
        id: String,
        /// The body copied.
        body: String,
    },

    /// Moves a body by a rigid motion, as a feature: what was built before
    /// is where it was, and what is built after finds the body moved.
    BodyMove {
        /// Identifier for the new feature.
        id: String,
        /// The body moved.
        body: String,
        /// The motion.
        transform: TransformSpec,
    },

    /// Combines two bodies: joins the other to the body, cuts it from the
    /// body, or leaves the body only what they share.
    BodyCombine {
        /// Identifier for the new feature.
        id: String,
        /// The body changed.
        body: String,
        /// The other body, which goes unless kept.
        with: String,
        /// Join, cut or intersect.
        operation: Operation,
        /// Whether the other body stays as it was.
        keep: bool,
    },

    /// Measures how much two solid bodies overlap: the volume they share,
    /// zero if they are apart or only touch. Does not change the document.
    MeasureInterference {
        /// One body.
        a: String,
        /// The other.
        b: String,
    },

    /// Measures the volume, area, centroid and inertia of a solid body,
    /// taking its density as one. Does not change the document.
    MeasureMass {
        /// The body.
        body: String,
    },

    /// Draws bodies as a PNG picture, shaded, seen from above a corner:
    /// what an assistant is shown of what it built.
    ExportPicture {
        /// The bodies to draw.
        bodies: Vec<String>,
        /// The file name, ending in `.png`.
        file: String,
        /// The picture's width and height in pixels, from 16 to 2048 each.
        /// Defaults to 640 by 480.
        size: Option<[f64; 2]>,
    },

    /// Meshes bodies and writes them as one binary STL file, in
    /// millimetres whatever the document's unit.
    ///
    /// The engine does no I/O: the file is returned with the report, and the
    /// client decides where it goes.
    ExportStl {
        /// The bodies to write.
        bodies: Vec<String>,
        /// The file name, ending in `.stl`. A bare name: 1 to 128 characters
        /// from `A-Z a-z 0-9 _ - .`, not starting with `.`.
        file: String,
        /// The greatest distance between a curved edge and its chords, in
        /// document units. Defaults to 0.01 mm.
        chord: Option<f64>,
    },

    /// Meshes bodies and writes them as one 3MF file, one object per body,
    /// in millimetres. 3MF is the 3D-printing format most slicers prefer:
    /// unlike STL it carries units and object names.
    Export3mf {
        /// The bodies to write.
        bodies: Vec<String>,
        /// The file name, ending in `.3mf`. A bare name, as for STL.
        file: String,
        /// The greatest distance between a curved surface and its triangles,
        /// in document units. Defaults to 0.01 mm.
        chord: Option<f64>,
    },

    /// Writes solid bodies as one STEP file (AP214) with their exact
    /// geometry, in millimetres whatever the document's unit. Each face
    /// carries its persistent name.
    ///
    /// Like every export, the file is returned with the report.
    ExportStep {
        /// The bodies to write.
        bodies: Vec<String>,
        /// The file name, ending in `.step`. A bare name: 1 to 128
        /// characters from `A-Z a-z 0-9 _ - .`, not starting with `.`.
        file: String,
    },

    /// Meshes bodies for showing them, in Mogambo's own view format: a
    /// mesh per face with smooth normals and a polyline per edge, all
    /// carrying persistent names. Meant for viewports such as the
    /// application's, not for exchange.
    ExportView {
        /// The bodies to write.
        bodies: Vec<String>,
        /// The file name, ending in `.mview`. A bare name, as for STL.
        file: String,
        /// The greatest distance between a curved surface and its
        /// triangles, in document units. Defaults to 0.01 mm.
        chord: Option<f64>,
    },

    /// Reads the solids of a STEP file, given as its text, into new
    /// bodies: `id` for one solid, `id.1`, `id.2` and so on for several.
    /// Faces must lie on planes, cylinders, cones, spheres or tori, and
    /// edges be lines, circles, ellipses or curves Mogambo traced. Lengths
    /// convert from the file's unit; names Mogambo wrote are kept.
    ImportStep {
        /// Identifier for the import, and for the body it makes.
        id: String,
        /// The file's contents.
        text: String,
        /// How far a loose vertex or edge may be moved to repair it, in
        /// the document's unit. Without one, as far as the file states
        /// its own accuracy to be.
        within: Option<f64>,
    },

    /// Opens a transaction. Transactions nest.
    TxBegin {},

    /// Keeps every change made since the matching `tx.begin`.
    TxCommit {},

    /// Discards every change made since the matching `tx.begin`.
    TxRollback {},
}

/// A rigid motion, as written in a command.
#[derive(Debug, Clone, PartialEq)]
pub enum TransformSpec {
    /// Moves by a displacement.
    Translate {
        /// Displacement as `[x, y, z]`.
        by: [f64; 3],
    },
    /// Rotates about an axis line.
    Rotate {
        /// Direction of the axis. Any non-zero length is accepted.
        axis: [f64; 3],
        /// Angle in degrees, counter-clockwise when looking against the axis.
        angle_deg: f64,
        /// A point on the axis line. Defaults to the origin.
        about: [f64; 3],
    },
}

/// What a feature does with the solid it sweeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Operation {
    /// Makes a new body.
    #[default]
    New,
    /// Adds the solid to an existing body.
    Join,
    /// Removes the solid from an existing body.
    Cut,
    /// Keeps only what an existing body and the solid share.
    Intersect,
}

/// An axis in a sketch's plane, as written in a command.
#[derive(Debug, Clone, PartialEq)]
pub enum AxisSpec {
    /// The sketch's own X or Y axis, through its origin.
    Named(NamedAxis),
    /// The line through `origin` in `direction`, in sketch coordinates.
    Line {
        /// A point on the axis.
        origin: [f64; 2],
        /// Its direction; any non-zero length.
        direction: [f64; 2],
    },
}

/// A selection of edges, by meaning rather than by number. Faces are named
/// by the features that made them, such as `plate:cap.end` or
/// `plate:side(outline:front)`; a reference also matches the pieces a
/// face was later split into.
#[derive(Debug, Clone, PartialEq)]
pub enum EdgeQuery {
    /// The edges where two faces meet.
    Between(String, String),
    /// Every edge of a face.
    Of(String),
    /// The edge with this name, or the pieces it was split into.
    Named(String),
}

/// The holes of a hole feature, at each point of its sketch that no curve
/// uses, going into the material against the sketch's normal.
#[derive(Debug, Clone, PartialEq)]
pub struct HoleSpec {
    /// The hole's diameter, in document units.
    pub diameter: f64,
    /// How deep, or `None` for through every body.
    pub depth: Option<f64>,
    /// A counterbore's diameter and depth.
    pub counterbore: Option<(f64, f64)>,
    /// A countersink's diameter at the face and included angle in degrees.
    pub countersink: Option<(f64, f64)>,
}

/// ISO metric coarse threads: the tap drill and the medium clearance hole
/// (ISO 273) for each size, in millimetres.
pub const METRIC_HOLES: &[(&str, f64, f64)] = &[
    ("M2", 1.6, 2.4),
    ("M2.5", 2.05, 2.9),
    ("M3", 2.5, 3.4),
    ("M4", 3.3, 4.5),
    ("M5", 4.2, 5.5),
    ("M6", 5.0, 6.6),
    ("M8", 6.8, 9.0),
    ("M10", 8.5, 11.0),
    ("M12", 10.2, 13.5),
    ("M16", 14.0, 17.5),
    ("M20", 17.5, 22.0),
    ("M24", 21.0, 26.0),
];

/// Where an extrusion ends.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Extent {
    /// `distance` along the normal.
    #[default]
    Blind,
    /// `distance` in all, half each side of the sketch plane.
    MidPlane,
    /// Through every body there is, the way `distance` points.
    ThroughAll,
    /// To the flat face of this name, which must be parallel to the sketch.
    UpTo(String),
}

/// A fillet or a chamfer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BlendSpec {
    /// A round of this radius, in document units.
    Fillet(f64),
    /// A bevel setting back this distance along both faces.
    Chamfer(f64),
}

/// Where a pattern's copies go.
#[derive(Debug, Clone, PartialEq)]
pub enum PatternLayout {
    /// In a row: copy `k` moves `k · spacing` along `direction`.
    Linear {
        /// The direction in model space; any non-zero length.
        direction: [f64; 3],
        /// The distance between neighbours, in document units.
        spacing: f64,
    },
    /// Around an axis: copy `k` turns by `k · angle / count` about the
    /// axis for a full turn, or `k · angle / (count − 1)` otherwise, so the
    /// last copy lands at `angle`.
    Circular {
        /// A point on the axis, in model space.
        origin: [f64; 3],
        /// The axis direction; any non-zero length.
        axis: [f64; 3],
        /// The angle the copies span, in degrees. 360 by default.
        angle: f64,
    },
}

/// A sketch's coordinate axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamedAxis {
    /// The sketch's X axis.
    X,
    /// The sketch's Y axis.
    Y,
}

/// A plane, as written in a command: a name, or a frame.
#[derive(Debug, Clone, PartialEq)]
pub enum PlaneSpec {
    /// One of the three coordinate planes.
    Named(NamedPlane),
    /// A plane moved `distance` along its own normal.
    Offset {
        /// The plane moved.
        base: Box<PlaneSpec>,
        /// How far, in document units; negative goes against the normal.
        distance: f64,
    },
    /// The plane of the flat face of this name, facing out of the body:
    /// its origin and X axis are the face's surface's.
    Face(String),
    /// A plane through `origin` with the given `normal`. The sketch's X
    /// axis points along `x_axis`, made perpendicular to the normal.
    Frame {
        /// A point on the plane, the sketch's origin.
        origin: [f64; 3],
        /// The plane's normal, the sketch's Z axis. Any non-zero length.
        normal: [f64; 3],
        /// The sketch's X direction.
        x_axis: [f64; 3],
    },
}

impl Default for PlaneSpec {
    fn default() -> Self {
        Self::Named(NamedPlane::Xy)
    }
}

/// The coordinate planes. Each is right-handed: `xy` has normal +Z, `yz`
/// has normal +X with sketch X along +Y, and `zx` has normal +Y with sketch
/// X along +Z.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamedPlane {
    /// The XY plane.
    Xy,
    /// The YZ plane.
    Yz,
    /// The ZX plane.
    Zx,
}

/// A sketch entity, as written in a command. Coordinates and lengths are in
/// document units, in the sketch plane.
#[derive(Debug, Clone, PartialEq)]
pub enum EntitySpec {
    /// A point.
    Point {
        /// Identifier, unique within the sketch.
        id: String,
        /// Position as `[x, y]`.
        at: [f64; 2],
    },
    /// A line segment between two points.
    Line {
        /// Identifier, unique within the sketch.
        id: String,
        /// The start point.
        from: String,
        /// The end point.
        to: String,
    },
    /// A full circle.
    Circle {
        /// Identifier, unique within the sketch.
        id: String,
        /// The centre point.
        center: String,
        /// The radius.
        radius: f64,
    },
    /// A whole ellipse.
    Ellipse {
        /// Identifier, unique within the sketch.
        id: String,
        /// The centre point.
        center: String,
        /// The larger radius.
        major: f64,
        /// The smaller radius.
        minor: f64,
        /// The angle of the larger radius from the sketch's X axis,
        /// anticlockwise, in degrees.
        angle: f64,
    },
    /// A smooth curve through points, in order.
    Spline {
        /// Identifier, unique within the sketch.
        id: String,
        /// The points it passes through: two or more, or three or more
        /// when closed.
        through: Vec<String>,
        /// True if it runs on from its last point to its first.
        closed: bool,
        /// The direction an open one leaves its first point in, as an
        /// angle from the sketch's X axis, anticlockwise, in degrees.
        /// Without one that end does not bend.
        start: Option<f64>,
        /// The direction it arrives at its last point in, likewise.
        end: Option<f64>,
    },
    /// An arc running anticlockwise from `from` to `to` about `center`.
    Arc {
        /// Identifier, unique within the sketch.
        id: String,
        /// The centre point.
        center: String,
        /// The start point.
        from: String,
        /// The end point.
        to: String,
    },
}

/// A constraint or dimension, as written in a command.
#[derive(Debug, Clone, PartialEq)]
pub struct ConstraintSpec {
    /// Identifier, unique within the sketch. If omitted, the engine assigns
    /// the next free `c-N`. Give one to any dimension you mean to change.
    pub id: Option<String>,
    /// The constraint.
    pub kind: ConstraintKind,
}

/// The kinds of constraint. Dimensions carry their value.
#[derive(Debug, Clone, PartialEq)]
pub enum ConstraintKind {
    /// The point stays at `at`.
    Fixed {
        /// The point.
        point: String,
        /// Where it stays, as `[x, y]`.
        at: [f64; 2],
    },
    /// Two points are the same point.
    Coincident {
        /// One point.
        a: String,
        /// The other point.
        b: String,
    },
    /// The line is parallel to the sketch's X axis.
    Horizontal {
        /// The line.
        line: String,
    },
    /// The line is parallel to the sketch's Y axis.
    Vertical {
        /// The line.
        line: String,
    },
    /// Two lines are parallel.
    Parallel {
        /// One line.
        a: String,
        /// The other line.
        b: String,
    },
    /// Two lines are perpendicular.
    Perpendicular {
        /// One line.
        a: String,
        /// The other line.
        b: String,
    },
    /// Two lines have the same length.
    EqualLength {
        /// One line.
        a: String,
        /// The other line.
        b: String,
    },
    /// Two circles or arcs have the same radius.
    EqualRadius {
        /// One circle or arc.
        a: String,
        /// The other circle or arc.
        b: String,
    },
    /// The point lies on the line, extended if necessary.
    PointOnLine {
        /// The point.
        point: String,
        /// The line.
        line: String,
    },
    /// The point lies on the circle or arc, extended to a full circle.
    PointOnCircle {
        /// The point.
        point: String,
        /// The circle or arc.
        curve: String,
    },
    /// The point is the midpoint of the line.
    Midpoint {
        /// The point.
        point: String,
        /// The line.
        line: String,
    },
    /// Two points are mirror images in a line.
    Symmetric {
        /// One point.
        a: String,
        /// The other point.
        b: String,
        /// The mirror line.
        about: String,
    },
    /// The line touches the circle or arc.
    Tangent {
        /// The line.
        line: String,
        /// The circle or arc.
        curve: String,
    },
    /// The distance between two points.
    Distance {
        /// One point.
        a: String,
        /// The other point.
        b: String,
        /// The distance.
        value: f64,
    },
    /// The distance from a point to a line.
    PointLineDistance {
        /// The point.
        point: String,
        /// The line.
        line: String,
        /// The distance.
        value: f64,
    },
    /// The radius of a circle or arc.
    Radius {
        /// The circle or arc.
        curve: String,
        /// The radius.
        value: f64,
    },
    /// The diameter of a circle or arc.
    Diameter {
        /// The circle or arc.
        curve: String,
        /// The diameter.
        value: f64,
    },
    /// The angle from line `a` to line `b`, anticlockwise, in degrees.
    Angle {
        /// The first line.
        a: String,
        /// The second line.
        b: String,
        /// The angle in degrees.
        degrees: f64,
    },
}

/// What a successful command produced.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// A point was created.
    PointCreated {
        /// Identifier of the new point.
        id: String,
    },
    /// Entities were moved.
    Transformed {
        /// Identifiers of the entities that moved, in the order given.
        transformed: Vec<String>,
    },
    /// A distance was measured.
    Distance {
        /// The distance.
        distance: f64,
    },
    /// A sketch was created.
    SketchCreated {
        /// Identifier of the new sketch.
        sketch: String,
    },
    /// A sketch was changed and solved.
    SketchSolved {
        /// The sketch.
        sketch: String,
        /// Degrees of freedom left. Zero means fully defined.
        degrees_of_freedom: usize,
        /// Entities that can still move, with how many ways each can.
        under_defined: Vec<FreeEntity>,
        /// Constraints that hold but add nothing; removing one of them would
        /// change nothing.
        redundant: Vec<String>,
        /// Features rebuilt because the sketch changed, in build order.
        rebuilt: Vec<String>,
    },
    /// A feature made a body.
    BodyCreated {
        /// Identifier of the body (and the feature).
        body: String,
        /// Number of faces.
        faces: usize,
        /// Number of edges.
        edges: usize,
        /// Number of vertices.
        vertices: usize,
    },
    /// Mass properties were measured.
    Mass {
        /// Volume, in cubic document units.
        volume: f64,
        /// Surface area, in square document units.
        area: f64,
        /// How far out the volume may be for sums over freeform faces
        /// that did not settle: nothing if all did.
        volume_error: f64,
        /// The same for the area.
        area_error: f64,
        /// Centre of volume, as `[x, y, z]`.
        centroid: [f64; 3],
        /// Inertia tensor about the centroid along the world axes, for unit
        /// density, as three rows.
        inertia: [[f64; 3]; 3],
    },
    /// The overlap of two bodies was measured.
    Interference {
        /// The volume both bodies occupy, in cubic document units.
        volume: f64,
    },
    /// A file was written.
    Exported {
        /// The file name.
        file: String,
        /// Number of triangles, for a mesh format.
        triangles: Option<usize>,
        /// Size of the file in bytes.
        bytes: usize,
        /// A checksum of the file's contents (64-bit FNV-1a, hexadecimal),
        /// to compare outputs across runs and platforms.
        checksum: String,
    },
    /// Bodies were read from a file.
    Imported {
        /// The bodies made, with their face counts.
        bodies: Vec<(String, usize)>,
        /// What had to be repaired to read it, if anything.
        healed: Option<Healed>,
    },
    /// The command succeeded and has nothing to report.
    Done {},
}

/// What reading a loose file repaired: its vertices and edges moved to
/// where its faces meet.
#[derive(Debug, Clone, PartialEq)]
pub struct Healed {
    /// Vertices moved.
    pub vertices: usize,
    /// Edges made again.
    pub edges: usize,
    /// The furthest anything moved, in the document's unit.
    pub furthest: f64,
    /// Each thing moved, as the file numbers it, and how far.
    pub moved: Vec<(String, f64)>,
}

/// An entity that is not fully defined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FreeEntity {
    /// The entity.
    pub id: String,
    /// Independent ways it can still move.
    pub free: usize,
}
