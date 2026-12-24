//! Revolution: sweeping a profile around an axis in its sketch plane.
//!
//! # Naming contract
//!
//! For a feature `f` revolving a profile from sketch `k`:
//!
//! | Entity | Name |
//! |---|---|
//! | Face swept from sketch curve `c` | `f:side(k:c)` |
//! | Second half of a spline's or an ellipse's face, on a full turn | `f:side.far(k:c)` |
//! | Faces swept from an ellipse or a closed spline `c` | as above, from its halves `c.1` and `c.2` |
//! | Face at the sketch plane, for less than a full turn | `f:cap.start` |
//! | Face at the end of the turn | `f:cap.end` |
//! | Caps, when the profile has several regions | `f:cap.start(k:c)`, `f:cap.end(k:c)`, `c` the first curve around the region |
//! | Seam of a full turn on the face from `c` | `f:seam(k:c)` |
//! | Where the halves of a spline's or an ellipse's face meet again, half a turn round | `f:seam.far(k:c)` |
//! | Seam around the axis of a full turn of a full circle `c` | `f:seam.around(k:c)` |
//! | Vertex on a full turn of a full circle `c` | `f:seam.vertex(k:c)` |
//! | Other edges and vertices | named by the faces they lie between |
//!
//! No name depends on a dimension or the angle, except that a full turn has
//! no caps, and that on a full turn a spline's or an ellipse's face is in
//! two halves: such a face has no period, so it cannot close on itself.
//! The circles its ends sweep are then in two halves too, which share a
//! name where the faces either side are the same and are told apart by
//! ordinals.
//!
//! # Deliberately not handled yet
//!
//! A slanted line or an arc ending on the axis makes the tip of a cone or the
//! pole of a sphere. A point on the axis where only one swept face meets it
//! is named `f:pole(k:p)` after its sketch point `p`. Mass properties handle these points; meshing and
//! booleans do not yet, and say so. A spline ending on the axis is refused.

use core::fmt;

use mogambo_geometry::{Curve, GeometryError, NurbsCurve, NurbsSurface, Surface, arc_weight};
use mogambo_math::{Frame3, Point3, Transform3, Vec3, scalar};
use mogambo_sketch::Sketch;
use mogambo_topology::{
    Body, BodyBuilder, BodyKind, CurveId, EdgeId, FaceId, NameError, NameId, Problem, Sense,
    VertexId,
};

use crate::loft::{profile_knots, rotate};
use crate::profile::{Profile, ProfileError, Segment, profiles};

const TAU: f64 = 2.0 * scalar::PI;

/// Why a revolution failed.
#[derive(Debug, Clone, PartialEq)]
pub enum RevolveError {
    /// The angle is not finite, or is zero or more than a full turn.
    BadAngle(f64),
    /// The axis has no direction.
    BadAxis,
    /// A profile of a kind not revolved yet, said in full.
    Unsupported(String),
    /// The sketch does not form a profile.
    Profile(ProfileError),
    /// The profile lies on both sides of the axis. Carries a curve that
    /// crosses it.
    CrossesAxis(String),
    /// The curve ends on the axis in a point, making a cone's tip or a
    /// sphere's pole, which is not handled yet.
    Pole(String),
    /// Revolving the arc would make a torus that passes through itself.
    SelfIntersecting(String),
    /// Geometry could not be made.
    Geometry(GeometryError),
    /// A name could not be made.
    Name(NameError),
    /// The result failed the validity check.
    Invalid(Vec<Problem>),
}

impl fmt::Display for RevolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadAngle(a) => write!(
                f,
                "angle {a} must be finite, not zero, and at most a full turn"
            ),
            Self::BadAxis => f.write_str("the axis has no direction"),
            Self::Unsupported(why) => f.write_str(why),
            Self::Profile(e) => write!(f, "{e}"),
            Self::CrossesAxis(c) => write!(
                f,
                "{c} lies on the far side of the axis; a revolved profile must lie on one side"
            ),
            Self::Pole(c) => write!(
                f,
                "{c} meets the axis at a slant, which would make a cone's tip or a sphere's pole; these are not supported yet"
            ),
            Self::SelfIntersecting(c) => write!(
                f,
                "revolving {c} would make a surface that passes through itself"
            ),
            Self::Geometry(e) => write!(f, "{e}"),
            Self::Name(e) => write!(f, "{e}"),
            Self::Invalid(problems) => {
                f.write_str("the revolved body is not valid:")?;
                for p in problems {
                    write!(f, " {p};")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for RevolveError {}

impl From<GeometryError> for RevolveError {
    fn from(e: GeometryError) -> Self {
        Self::Geometry(e)
    }
}

impl From<NameError> for RevolveError {
    fn from(e: NameError) -> Self {
        Self::Name(e)
    }
}

/// Revolves the profile of `sketch`, which lies in the XY plane of `plane`,
/// by `angle_deg` degrees about the line through `axis_origin` in direction
/// `axis_direction`, both in sketch coordinates. Positive angles turn
/// anticlockwise looking against the axis direction. 360 or -360 is a full
/// turn.
pub fn revolve(
    feature: &str,
    sketch_id: &str,
    sketch: &Sketch,
    plane: Frame3,
    axis_origin: [f64; 2],
    axis_direction: [f64; 2],
    angle_deg: f64,
) -> Result<Body, RevolveError> {
    let tol = *sketch.tolerance();
    if !angle_deg.is_finite() || angle_deg == 0.0 || angle_deg.abs() > 360.0 {
        return Err(RevolveError::BadAngle(angle_deg));
    }
    let len =
        scalar::sqrt(axis_direction[0] * axis_direction[0] + axis_direction[1] * axis_direction[1]);
    if !len.is_finite() || len <= 0.0 {
        return Err(RevolveError::BadAxis);
    }
    let d = [axis_direction[0] / len, axis_direction[1] / len];
    let regions = profiles(sketch).map_err(RevolveError::Profile)?;
    // The profile's side of the axis decides which way is "outward" from it.
    let side = |p: [f64; 2]| (p[0] - axis_origin[0]) * d[1] - (p[1] - axis_origin[1]) * d[0];
    let res = tol.resolution();
    let mut sign = 0.0;
    for region in &regions {
        for seg in region.loops().flat_map(|l| &l.segments) {
            for p in samples(seg) {
                let s = side(p);
                if s.abs() <= res {
                    continue;
                }
                if sign == 0.0 {
                    sign = s.signum();
                } else if s.signum() != sign {
                    return Err(RevolveError::CrossesAxis(seg.id().to_owned()));
                }
            }
        }
    }
    if sign == 0.0 {
        return Err(RevolveError::CrossesAxis(String::from("the whole profile")));
    }
    // Radial direction in the sketch, towards the profile.
    let n2 = [d[1] * sign, -d[0] * sign];
    let at = |p: [f64; 2]| plane.to_world(p[0], p[1], 0.0);
    let axis = Frame3::new(
        at(axis_origin),
        plane.vector_to_world(d[0], d[1], 0.0),
        plane.vector_to_world(n2[0], n2[1], 0.0),
    )
    .ok_or(RevolveError::BadAxis)?;
    let full = angle_deg.abs() == 360.0;
    let mut b = Builder {
        b: BodyBuilder::new(BodyKind::Solid, tol),
        tol,
        sketch_plane: plane,
        axis,
        // Turning the other way is turning the same way about the reversed
        // axis; the frame is flipped so angles are always positive.
        turn: Transform3::rotation(axis.origin(), axis.z(), angle_deg),
        theta: scalar::deg_to_rad(angle_deg.abs()),
        direction: angle_deg.signum(),
        full,
        feature,
        sketch: sketch_id,
        cap_start: None,
        cap_end: None,
        joints: Vec::new(),
        points: Vec::new(),
        halves: std::collections::BTreeMap::new(),
    };
    let (start, end) = (
        b.b.names().generated(feature, "cap.start", &[])?,
        b.b.names().generated(feature, "cap.end", &[])?,
    );
    b.cap_start = Some(start);
    b.cap_end = Some(end);
    for region in &regions {
        if regions.len() > 1 {
            let key = region
                .outer
                .segments
                .iter()
                .map(Segment::id)
                .min()
                .expect("a loop has segments");
            let source = b.b.names().generated(sketch_id, key, &[])?;
            b.cap_start = Some(b.b.names().generated(feature, "cap.start", &[source])?);
            b.cap_end = Some(b.b.names().generated(feature, "cap.end", &[source])?);
        }
        b.region(region)?;
    }
    let (joints, points) = (
        core::mem::take(&mut b.joints),
        core::mem::take(&mut b.points),
    );
    b.b.give_ordinals(&joints, &points)?;
    b.b.finish().map_err(RevolveError::Invalid)
}

/// Points along a segment, for checking which side of the axis it lies on.
fn samples(seg: &Segment) -> Vec<[f64; 2]> {
    let arc = |c: [f64; 2], r: f64, a0: f64, sweep: f64| {
        (0..=16)
            .map(|k| {
                let (s, co) = scalar::sin_cos(a0 + sweep * k as f64 / 16.0);
                [c[0] + r * co, c[1] + r * s]
            })
            .collect::<Vec<_>>()
    };
    match seg {
        Segment::Ellipse { .. } | Segment::Spline { .. } => seg.polyline(),
        Segment::Line { from, to, .. } => vec![*from, *to],
        Segment::Arc {
            center,
            radius,
            from,
            to,
            ccw,
            ..
        } => {
            let (lo, hi) = if *ccw { (*from, *to) } else { (*to, *from) };
            let a0 = scalar::atan2(lo[1] - center[1], lo[0] - center[0]);
            arc(*center, *radius, a0, Segment::arc_sweep(*center, lo, hi))
        }
        Segment::Circle { center, radius, .. } => arc(*center, *radius, 0.0, TAU),
    }
}

struct Builder<'a> {
    b: BodyBuilder,
    tol: mogambo_math::Tolerance,
    sketch_plane: Frame3,
    /// Origin on the axis, Z along it, X towards the profile.
    axis: Frame3,
    turn: Transform3,
    theta: f64,
    /// +1 if the turn is anticlockwise about the axis, -1 if clockwise.
    direction: f64,
    full: bool,
    feature: &'a str,
    sketch: &'a str,
    cap_start: Option<NameId>,
    cap_end: Option<NameId>,
    /// Circles swept by profile points, and the vertices on them, with the
    /// sketch point each comes from: the key that tells apart joints whose
    /// faces are the same, as where a line and an arc meet twice.
    joints: Vec<(EdgeId, String)>,
    points: Vec<(VertexId, String)>,
    /// The halves of the ellipses and closed splines, by the names of the
    /// chords that stand for them in their loops: see `sweep_loop`.
    halves: std::collections::BTreeMap<String, Free>,
}

/// A profile vertex and what revolving it makes.
struct Corner {
    /// The vertex at the start of the turn.
    start: VertexId,
    /// The vertex at the end of the turn; the same as `start` on the axis
    /// or for a full turn.
    end: VertexId,
    /// The circle it sweeps, oriented in the direction of turning; `None`
    /// on the axis. Next to a freeform face on a full turn it is the
    /// first half only, as far as the vertex in `far`.
    circle: Option<EdgeId>,
    /// On such a circle, the vertex half a turn round and the second half
    /// of the circle, back to `start`.
    far: Option<(VertexId, EdgeId)>,
    /// Distance from the axis.
    r: f64,
}

impl Corner {
    /// The circle's edges in the direction of turning, or `back` against
    /// it.
    fn around(&self, back: bool) -> Vec<(EdgeId, Sense)> {
        let mut edges: Vec<(EdgeId, Sense)> = self
            .circle
            .into_iter()
            .chain(self.far.map(|f| f.1))
            .map(|e| (e, Sense::Same))
            .collect();
        if back {
            edges.reverse();
            for e in &mut edges {
                e.1 = Sense::Reversed;
            }
        }
        edges
    }
}

/// A freeform profile curve in the sketch, in loop direction: Bézier spans
/// of one degree end to end, as control points and their weights.
#[derive(Debug, Clone)]
struct Free {
    degree: usize,
    spans: usize,
    points: Vec<[f64; 2]>,
    weights: Vec<f64>,
    /// When the curve is half an ellipse, the ellipse, so that its edge is
    /// kept as one.
    ellipse: Option<HalfEllipse>,
}

/// Half an ellipse in the sketch.
#[derive(Debug, Clone, Copy)]
struct HalfEllipse {
    centre: [f64; 2],
    major: f64,
    minor: f64,
    /// The angle of the larger radius from the X axis, in degrees.
    angle: f64,
    /// The angle round the ellipse the half starts at, in radians.
    from: f64,
    /// True if it runs anticlockwise.
    ccw: bool,
}

impl Free {
    /// The curve of a segment that sweeps no analytic surface.
    fn of(seg: &Segment) -> Option<Self> {
        match seg {
            Segment::Spline { pieces, .. } => {
                let mut points = vec![pieces[0][0]];
                for b in pieces {
                    points.extend([b[1], b[2], b[3]]);
                }
                Some(Self {
                    degree: 3,
                    spans: pieces.len(),
                    weights: vec![1.0; points.len()],
                    points,
                    ellipse: None,
                })
            }
            _ => None,
        }
    }

    /// The two halves of a curve that is a loop by itself, an ellipse or
    /// a closed spline, in loop direction from where it starts.
    fn halves(seg: &Segment) -> Option<[Self; 2]> {
        match seg {
            Segment::Spline {
                pieces,
                closed: true,
                ..
            } => {
                let half = pieces.len() / 2;
                let part = |pieces: &[mogambo_sketch::Bezier]| {
                    let mut points = vec![pieces[0][0]];
                    for b in pieces {
                        points.extend([b[1], b[2], b[3]]);
                    }
                    Self {
                        degree: 3,
                        spans: pieces.len(),
                        weights: vec![1.0; points.len()],
                        points,
                        ellipse: None,
                    }
                };
                Some([part(&pieces[..half]), part(&pieces[half..])])
            }
            Segment::Ellipse {
                center,
                major,
                minor,
                angle,
                ccw,
                ..
            } => {
                // A circle stretched, so with a circle's weights: two
                // quarter turns to a half.
                let (sin, cos) = scalar::sin_cos(scalar::deg_to_rad(*angle));
                let way = if *ccw { 1.0 } else { -1.0 };
                let on = |t: f64, scale: f64| {
                    let (s, c) = scalar::sin_cos(t);
                    let (x, y) = (major * c * scale, minor * s * way * scale);
                    [center[0] + x * cos - y * sin, center[1] + x * sin + y * cos]
                };
                let w = arc_weight(TAU / 4.0);
                let part = |from: f64| Self {
                    degree: 2,
                    spans: 2,
                    points: (0..5)
                        .map(|k| {
                            let t = from + TAU / 8.0 * k as f64;
                            on(t, if k % 2 == 1 { 1.0 / w } else { 1.0 })
                        })
                        .collect(),
                    weights: vec![1.0, w, 1.0, w, 1.0],
                    ellipse: Some(HalfEllipse {
                        centre: *center,
                        major: *major,
                        minor: *minor,
                        angle: *angle,
                        from,
                        ccw: *ccw,
                    }),
                };
                Some([part(0.0), part(TAU / 2.0)])
            }
            _ => None,
        }
    }
}

/// The names of a loop's side faces: each segment's, the name of its
/// second half where a freeform one is in two on a full turn (elsewhere
/// the same name again), and whether it is freeform.
struct Sides<'a> {
    near: &'a [NameId],
    far: &'a [NameId],
    free: &'a [bool],
}

/// One profile segment's edges at the start and end of the turn, oriented
/// along the loop.
struct Rim {
    start: (EdgeId, Sense),
    end: (EdgeId, Sense),
}

impl Builder<'_> {
    fn start_cap(&self) -> NameId {
        self.cap_start.expect("set before any region is built")
    }

    fn end_cap(&self) -> NameId {
        self.cap_end.expect("set before any region is built")
    }

    fn at(&self, p: [f64; 2]) -> Point3 {
        self.sketch_plane.to_world(p[0], p[1], 0.0)
    }

    /// Distance from the axis and height along it.
    fn rh(&self, p: Point3) -> (f64, f64) {
        let [x, y, z] = self.axis.to_local(p);
        (scalar::sqrt(x * x + y * y), z)
    }

    fn on_axis(&self, p: Point3) -> bool {
        self.rh(p).0 <= self.tol.resolution()
    }

    /// The direction a point moves as it turns.
    fn turning(&self, p: Point3) -> Vec3 {
        let radial =
            p - (self.axis.origin() + self.axis.z() * (p - self.axis.origin()).dot(self.axis.z()));
        self.axis.z().cross(radial) * self.direction
    }

    fn side_name(&mut self, seg: &Segment) -> Result<NameId, RevolveError> {
        let source = self.b.names().generated(self.sketch, seg.id(), &[])?;
        Ok(self.b.names().generated(self.feature, "side", &[source])?)
    }

    fn region(&mut self, profile: &Profile) -> Result<(), RevolveError> {
        let mut faces = Vec::new();
        let mut cap_loops: Vec<Vec<Rim>> = Vec::new();
        for lp in profile.loops() {
            let (sides, rims) = self.sweep_loop(&lp.segments)?;
            faces.extend(sides);
            cap_loops.push(rims);
        }
        if !self.full {
            for (end, name) in [(false, self.start_cap()), (true, self.end_cap())] {
                let frame = if end {
                    self.sketch_plane.transformed(&self.turn)
                } else {
                    self.sketch_plane
                };
                // A cap faces against the turn at the start and with it at
                // the end.
                let turning = self.turning_of_plane(end);
                let outward = if end { turning } else { -turning };
                let surface = self.b.add_surface(Surface::plane(&self.tol, frame)?);
                let same = frame.z().dot(outward) > 0.0;
                let face = self.b.add_face(
                    surface,
                    if same { Sense::Same } else { Sense::Reversed },
                    name,
                );
                for rims in &cap_loops {
                    let uses: Vec<(EdgeId, Sense)> = rims
                        .iter()
                        .map(|r| if end { r.end } else { r.start })
                        .collect();
                    let uses: Vec<(EdgeId, Sense)> = if same {
                        uses
                    } else {
                        uses.iter().rev().map(|&(e, s)| (e, s.flipped())).collect()
                    };
                    self.b.add_loop(face, &uses);
                }
                faces.push(face);
            }
        }
        let shell = self.b.add_shell(&faces);
        self.b.add_lump(&[shell]);
        Ok(())
    }

    /// The direction the sketch plane moves as it turns, at the start or
    /// end of the turn.
    fn turning_of_plane(&self, end: bool) -> Vec3 {
        let x = self.axis.x();
        let x = if end { self.turn.apply_vector(x) } else { x };
        self.axis.z().cross(x) * self.direction
    }

    fn sweep_loop(
        &mut self,
        segments: &[Segment],
    ) -> Result<(Vec<FaceId>, Vec<Rim>), RevolveError> {
        // An ellipse or a closed spline has no corners of its own. It is
        // swept as two halves, each standing in the loop as the chord
        // between its ends, with the half itself kept by the chord's name.
        let stand_ins: Vec<Segment>;
        let segments = match segments {
            [whole] if Free::halves(whole).is_some() => {
                let halves = Free::halves(whole).expect("just found");
                let id = whole.id();
                let ends = [halves[0].points[0], halves[1].points[0]];
                let chord = |k: usize| Segment::Line {
                    id: format!("{id}.{}", k + 1),
                    from: ends[k],
                    to: ends[1 - k],
                    from_point: format!("{id}.{}", ["a", "b"][k]),
                    to_point: format!("{id}.{}", ["b", "a"][k]),
                };
                stand_ins = vec![chord(0), chord(1)];
                for (chord, half) in stand_ins.iter().zip(halves) {
                    self.halves.insert(chord.id().to_owned(), half);
                }
                &stand_ins[..]
            }
            _ => segments,
        };
        let n = segments.len();
        let sides: Vec<NameId> = segments
            .iter()
            .map(|s| self.side_name(s))
            .collect::<Result<_, _>>()?;
        let free: Vec<Option<Free>> = segments.iter().map(|s| self.free(s)).collect();
        let on_axis: Vec<bool> = segments
            .iter()
            .zip(&free)
            .map(|(s, f)| f.is_none() && self.segment_on_axis(s))
            .collect();
        // A freeform face cannot close on itself, so on a full turn it is
        // made in two halves; the second has a name of its own.
        let mut fars = sides.clone();
        if self.full {
            for (i, seg) in segments.iter().enumerate() {
                if free[i].is_some() {
                    let source = self.b.names().generated(self.sketch, seg.id(), &[])?;
                    fars[i] = self
                        .b
                        .names()
                        .generated(self.feature, "side.far", &[source])?;
                }
            }
        }
        let names = Sides {
            near: &sides,
            far: &fars,
            free: &free.iter().map(Option::is_some).collect::<Vec<_>>(),
        };

        // Corners: where segment i-1 ends and segment i begins.
        let mut corners = Vec::with_capacity(n);
        for i in 0..n {
            let before = (i + n - 1) % n;
            corners.push(self.corner(segments, i, &names, before, &on_axis)?);
        }

        let mut faces = Vec::new();
        let mut rims = Vec::with_capacity(n);
        for (i, seg) in segments.iter().enumerate() {
            if let Segment::Circle { .. } = seg {
                let (face, rim) = self.ring(seg, sides[i])?;
                faces.push(face);
                rims.push(rim);
                continue;
            }
            let (a, z) = (corners[i].as_ref(), corners[(i + 1) % n].as_ref());
            // A full turn of a segment on the axis makes nothing, and of one
            // square to it makes a flat face bounded by circles alone.
            let flat = free[i].is_none() && (on_axis[i] || square_to_axis(self, seg));
            if self.full && flat {
                if !on_axis[i] {
                    faces.push(self.flat_ring(seg, sides[i], a, z)?);
                }
                continue;
            }
            let (Some(a), Some(z)) = (a, z) else {
                return Err(RevolveError::Pole(seg.id().to_owned()));
            };
            let rim = self.rim(seg, sides[i], a, z, on_axis[i])?;
            if let (Some(curve), true) = (&free[i], self.full) {
                faces.extend(self.free_halves(seg, curve, (sides[i], fars[i]), (a, z), &rim)?);
            } else if !on_axis[i] {
                faces.push(self.side(seg, sides[i], a, z, &rim)?);
            }
            rims.push(rim);
        }
        Ok((faces, rims))
    }

    fn segment_on_axis(&self, seg: &Segment) -> bool {
        match seg {
            Segment::Line { from, to, .. } => {
                self.on_axis(self.at(*from)) && self.on_axis(self.at(*to))
            }
            _ => false,
        }
    }

    fn corner(
        &mut self,
        segments: &[Segment],
        i: usize,
        names: &Sides<'_>,
        before: usize,
        on_axis: &[bool],
    ) -> Result<Option<Corner>, RevolveError> {
        let sides = names.near;
        let seg = &segments[i];
        let Some(p2) = start_of(seg) else {
            // Full circles have their own vertex; see `ring`.
            return Ok(None);
        };
        let p = self.at(p2);
        let (r, h) = self.rh(p);
        let mut faces_here = Vec::new();
        for k in [before, i] {
            if !on_axis[k] {
                faces_here.push(sides[k]);
            }
        }
        if r <= self.tol.resolution() {
            if let Some(&k) = [before, i].iter().find(|&&k| names.free[k]) {
                return Err(RevolveError::Pole(segments[k].id().to_owned()));
            }
            // On the axis. On a full turn a vertex is needed only where a
            // curved face ends in a point: a cone's tip or a sphere's pole.
            let pointed = [before, i]
                .iter()
                .any(|&k| !on_axis[k] && !square_to_axis(self, &segments[k]));
            if self.full && !pointed {
                return Ok(None);
            }
            let mut names = faces_here.clone();
            if !self.full {
                names.push(self.start_cap());
                names.push(self.end_cap());
            }
            // Where only one swept face meets the axis, its two ends there
            // would share a name; the sketch point tells them apart.
            let name = if faces_here.len() >= 2 {
                self.b.names().vertex(&names)?
            } else {
                let point = seg.from_point().expect("an open segment starts at a point");
                let source = self.b.names().generated(self.sketch, point, &[])?;
                self.b.names().generated(self.feature, "pole", &[source])?
            };
            let v = self.b.add_vertex(p, name);
            if let Some(point) = seg.from_point() {
                self.points.push((v, point.to_owned()));
            }
            return Ok(Some(Corner {
                start: v,
                end: v,
                circle: None,
                far: None,
                r: 0.0,
            }));
        }
        let vertex_name =
            |b: &mut BodyBuilder, cap: Option<NameId>| -> Result<NameId, RevolveError> {
                let mut names = faces_here.clone();
                names.extend(cap);
                Ok(b.names().vertex(&names)?)
            };
        let start_cap = (!self.full).then(|| self.start_cap());
        let start_name = vertex_name(&mut self.b, start_cap)?;
        let start = self.b.add_vertex(p, start_name);
        let end = if self.full {
            start
        } else {
            let cap = self.end_cap();
            let name = vertex_name(&mut self.b, Some(cap))?;
            self.b.add_vertex(self.turn.apply_point(p), name)
        };
        let circle = self.circle_through(p, r, h)?;
        let name = if faces_here.len() == 2 {
            self.b.names().edge(faces_here[0], faces_here[1])?
        } else {
            return Err(RevolveError::Invalid(Vec::new()));
        };
        // Next to a freeform face on a full turn, the circle is in two
        // halves, as that face is.
        let far = if self.full && (names.free[before] || names.free[i]) {
            let (f0, f1) = (names.far[before], names.far[i]);
            let vertex = self.b.names().vertex(&[f0, f1])?;
            let mid = self.b.add_vertex(self.half_turn().apply_point(p), vertex);
            let far_name = self.b.names().edge(f0, f1)?;
            Some((mid, far_name))
        } else {
            None
        };
        let span = if self.full { TAU } else { self.theta };
        let (edge, far) = match far {
            Some((mid, far_name)) => (
                self.b.add_edge(circle, [0.0, TAU / 2.0], start, mid, name),
                Some((
                    mid,
                    self.b
                        .add_edge(circle, [TAU / 2.0, TAU], mid, start, far_name),
                )),
            ),
            None => (self.b.add_edge(circle, [0.0, span], start, end, name), None),
        };
        if let Some(point) = seg.from_point() {
            self.joints.push((edge, point.to_owned()));
            self.points.push((start, point.to_owned()));
            if end != start {
                self.points.push((end, point.to_owned()));
            }
            if let Some((mid, half)) = far {
                self.joints.push((half, point.to_owned()));
                self.points.push((mid, point.to_owned()));
            }
        }
        Ok(Some(Corner {
            start,
            end,
            circle: Some(edge),
            far,
            r,
        }))
    }

    /// The circle that `p` sweeps, starting at `p` and running in the
    /// direction of turning.
    fn circle_through(&mut self, p: Point3, r: f64, h: f64) -> Result<CurveId, RevolveError> {
        let centre = self.axis.origin() + self.axis.z() * h;
        let z = self.axis.z() * self.direction;
        let frame =
            Frame3::new(centre, z, (p - centre) * (1.0 / r)).ok_or(RevolveError::BadAxis)?;
        Ok(self.b.add_curve(Curve::circle(&self.tol, frame, r)?))
    }

    /// The segment's edges in the sketch plane and at the end of the turn.
    fn rim(
        &mut self,
        seg: &Segment,
        side: NameId,
        a: &Corner,
        z: &Corner,
        on_axis: bool,
    ) -> Result<Rim, RevolveError> {
        let seam_name = {
            let source = self.b.names().generated(self.sketch, seg.id(), &[])?;
            self.b.names().generated(self.feature, "seam", &[source])?
        };
        let start_name = if self.full {
            seam_name
        } else if on_axis {
            {
                let (a, b) = (self.start_cap(), self.end_cap());
                self.b.names().edge(a, b)?
            }
        } else {
            {
                let cap = self.start_cap();
                self.b.names().edge(cap, side)?
            }
        };
        let start = self.profile_edge(seg, None, (a.start, z.start), start_name)?;
        let end = if self.full || on_axis {
            start
        } else {
            let name = {
                let cap = self.end_cap();
                self.b.names().edge(cap, side)?
            };
            self.profile_edge(seg, Some(self.turn), (a.end, z.end), name)?
        };
        Ok(Rim { start, end })
    }

    /// An edge along a profile segment, turned by `turn` if given, oriented
    /// along the loop.
    fn profile_edge(
        &mut self,
        seg: &Segment,
        turn: Option<Transform3>,
        (v0, v1): (VertexId, VertexId),
        name: NameId,
    ) -> Result<(EdgeId, Sense), RevolveError> {
        let moved = |c: Curve| match turn {
            Some(t) => c.transformed(&t),
            None => c,
        };
        let f = self.sketch_plane;
        if let Some(Free {
            ellipse:
                Some(HalfEllipse {
                    centre,
                    major,
                    minor,
                    angle,
                    from,
                    ccw,
                }),
            ..
        }) = self.free(seg)
        {
            // Half an ellipse keeps its exact curve, which runs
            // anticlockwise; a half that runs the other way is the stretch
            // from where it ends, backwards.
            let (sin, cos) = scalar::sin_cos(scalar::deg_to_rad(angle));
            let frame = Frame3::new(self.at(centre), f.z(), f.vector_to_world(cos, sin, 0.0))
                .expect("a frame's axes");
            let c = self
                .b
                .add_curve(moved(Curve::ellipse(&self.tol, frame, major, minor)?));
            let half = TAU / 2.0;
            return Ok(if ccw {
                (
                    self.b.add_edge(c, [from, from + half], v0, v1, name),
                    Sense::Same,
                )
            } else {
                let lo = half - from;
                (
                    self.b.add_edge(c, [lo, lo + half], v1, v0, name),
                    Sense::Reversed,
                )
            });
        }
        if let Some(free) = self.free(seg) {
            let curve = Curve::Nurbs(std::sync::Arc::new(self.free_curve(&free)?));
            let c = self.b.add_curve(moved(curve));
            return Ok((self.b.add_edge(c, [0.0, 1.0], v0, v1, name), Sense::Same));
        }
        match seg {
            Segment::Ellipse { .. } | Segment::Spline { .. } => {
                unreachable!("made above, or not revolved yet")
            }
            Segment::Line { from, to, .. } => {
                let (p, q) = (self.at(*from), self.at(*to));
                let c = self.b.add_curve(moved(Curve::line(&self.tol, p, q - p)?));
                Ok((
                    self.b.add_edge(c, [0.0, p.distance(q)], v0, v1, name),
                    Sense::Same,
                ))
            }
            Segment::Arc {
                center,
                radius,
                from,
                to,
                ccw,
                ..
            } => {
                let frame = Frame3::new(self.at(*center), f.z(), f.x()).expect("a frame's axes");
                let c = self
                    .b
                    .add_curve(moved(Curve::circle(&self.tol, frame, *radius)?));
                let (lo, hi, s, e) = if *ccw {
                    (*from, *to, v0, v1)
                } else {
                    (*to, *from, v1, v0)
                };
                let a0 = {
                    let a = scalar::atan2(lo[1] - center[1], lo[0] - center[0]);
                    if a < 0.0 { a + TAU } else { a }
                };
                let sweep = Segment::arc_sweep(*center, lo, hi);
                let sense = if *ccw { Sense::Same } else { Sense::Reversed };
                Ok((self.b.add_edge(c, [a0, a0 + sweep], s, e, name), sense))
            }
            Segment::Circle { .. } => unreachable!("full circles are handled by `ring`"),
        }
    }

    /// The face a segment sweeps.
    fn side(
        &mut self,
        seg: &Segment,
        name: NameId,
        a: &Corner,
        z: &Corner,
        rim: &Rim,
    ) -> Result<FaceId, RevolveError> {
        let (surface, mid, tangent, outward) = self.side_surface(seg)?;
        let sid = self.b.add_surface(surface.clone());
        let (u, v) = surface.closest_parameters(mid);
        let same = surface.normal(u, v).dot(outward) > 0.0;
        let face = self
            .b
            .add_face(sid, if same { Sense::Same } else { Sense::Reversed }, name);

        // The loop runs: along the start circle, along the profile edge at
        // the end of the turn, back along the end circle, back along the
        // profile edge at the start. That runs anticlockwise about the
        // direction (turning × tangent); reverse it if outward is opposite.
        let mut uses = a.around(false);
        uses.push(rim.end);
        uses.extend(z.around(true));
        uses.push((rim.start.0, rim.start.1.flipped()));
        let around = self.turning(mid).cross(tangent);
        if around.dot(outward) < 0.0 {
            uses = uses.iter().rev().map(|&(e, s)| (e, s.flipped())).collect();
        }
        self.b.add_loop(face, &uses);
        Ok(face)
    }

    /// The freeform curve a segment stands for or is, if it is one.
    fn free(&self, seg: &Segment) -> Option<Free> {
        self.halves.get(seg.id()).cloned().or_else(|| Free::of(seg))
    }

    /// Half a turn in the direction of turning.
    fn half_turn(&self) -> Transform3 {
        Transform3::rotation(self.axis.origin(), self.axis.z(), 180.0 * self.direction)
    }

    /// A freeform profile curve in model space, at the start of the turn,
    /// from 0 at its start to 1 at its end.
    fn free_curve(&self, free: &Free) -> Result<NurbsCurve, RevolveError> {
        Ok(NurbsCurve::new(
            &self.tol,
            free.degree,
            profile_knots(free.spans, free.degree),
            free.points.iter().map(|p| self.at(*p)).collect(),
            free.weights.clone(),
        )?)
    }

    /// A point on a freeform profile curve, its direction there and the
    /// outward normal there: to the right of the direction of travel, the
    /// region lying to the left.
    fn free_middle(&self, free: &Free) -> Result<(Point3, Vec3, Vec3), RevolveError> {
        // The middle of the first span, clear of any joint.
        let at = self.free_curve(free)?.derivatives(0.5 / free.spans as f64);
        let outward = at
            .first
            .cross(self.sketch_plane.z())
            .normalized()
            .ok_or(RevolveError::BadAxis)?;
        Ok((at.point, at.first, outward))
    }

    /// The surface a freeform profile curve sweeps from `from` radians of
    /// the turn on by `sweep`: along the profile in u as the curve runs,
    /// and round the axis in v, in arcs of a quarter turn at most. Each
    /// control point of the curve goes round its own circle, so the
    /// surface is exact.
    fn patch(&self, free: &Free, from: f64, sweep: f64) -> Result<NurbsSurface, RevolveError> {
        let arcs = (sweep / (TAU / 4.0) - 1e-9).ceil().max(1.0) as usize;
        let phi = sweep / arcs as f64;
        let w = arc_weight(phi);
        let (o, az) = (self.axis.origin(), self.axis.z());
        let across = 2 * arcs + 1;
        let mut points = Vec::with_capacity(free.points.len() * across);
        let mut weights = Vec::with_capacity(free.points.len() * across);
        for (p, &pw) in free.points.iter().zip(&free.weights) {
            let p = self.at(*p);
            let centre = o + az * (p - o).dot(az);
            for k in 0..across {
                let angle = (from + phi * k as f64 / 2.0) * self.direction;
                let turned = rotate(p - centre, az, angle);
                if k % 2 == 1 {
                    points.push(centre + turned * (1.0 / w));
                    weights.push(pw * w);
                } else {
                    points.push(centre + turned);
                    weights.push(pw);
                }
            }
        }
        Ok(NurbsSurface::new(
            &self.tol,
            free.degree,
            2,
            profile_knots(free.spans, free.degree),
            profile_knots(arcs, 2),
            free.points.len(),
            across,
            points,
            weights,
        )?)
    }

    /// The two faces a freeform segment sweeps in a full turn: one for
    /// each half, meeting along the segment's edge at the start and along
    /// the same edge half a turn round.
    fn free_halves(
        &mut self,
        seg: &Segment,
        free: &Free,
        (near, far): (NameId, NameId),
        (a, z): (&Corner, &Corner),
        rim: &Rim,
    ) -> Result<[FaceId; 2], RevolveError> {
        let (Some(a_far), Some(z_far)) = (a.far, z.far) else {
            return Err(RevolveError::Pole(seg.id().to_owned()));
        };
        let opposite = {
            let source = self.b.names().generated(self.sketch, seg.id(), &[])?;
            let name = self
                .b
                .names()
                .generated(self.feature, "seam.far", &[source])?;
            self.profile_edge(seg, Some(self.half_turn()), (a_far.0, z_far.0), name)?
        };
        let (mid, tangent, outward) = self.free_middle(free)?;
        // As in `side`: along the first circle, along the later profile
        // edge, back along the second circle, back along the earlier one.
        let flip = self.turning(mid).cross(tangent).dot(outward) < 0.0;
        let mut faces = Vec::with_capacity(2);
        for (k, name) in [near, far].into_iter().enumerate() {
            let from = TAU / 2.0 * k as f64;
            let surface = self.patch(free, from, TAU / 2.0)?;
            // A quarter turn into this half, where the profile's middle
            // has got to and which way is outward there.
            let (u, v) = (0.5 / free.spans as f64, 0.5);
            let there = rotate(outward, self.axis.z(), (from + TAU / 4.0) * self.direction);
            let same = surface.normal(u, v).dot(there) > 0.0;
            let sid = self.b.add_surface(Surface::nurbs(surface));
            let face = self
                .b
                .add_face(sid, if same { Sense::Same } else { Sense::Reversed }, name);
            let (first, second, earlier, later) = if k == 0 {
                (a.circle, z.circle, rim.start, opposite)
            } else {
                (Some(a_far.1), Some(z_far.1), opposite, rim.start)
            };
            let (Some(first), Some(second)) = (first, second) else {
                return Err(RevolveError::Pole(seg.id().to_owned()));
            };
            let mut uses = vec![
                (first, Sense::Same),
                later,
                (second, Sense::Reversed),
                (earlier.0, earlier.1.flipped()),
            ];
            if flip {
                uses = uses.iter().rev().map(|&(e, s)| (e, s.flipped())).collect();
            }
            self.b.add_loop(face, &uses);
            faces.push(face);
        }
        Ok([faces[0], faces[1]])
    }

    /// A full turn of a segment square to the axis: a disc or an annulus,
    /// bounded by the circles its ends sweep.
    fn flat_ring(
        &mut self,
        seg: &Segment,
        name: NameId,
        a: Option<&Corner>,
        z: Option<&Corner>,
    ) -> Result<FaceId, RevolveError> {
        let (surface, mid, _, outward) = self.side_surface(seg)?;
        let sid = self.b.add_surface(surface.clone());
        let (u, v) = surface.closest_parameters(mid);
        let same = surface.normal(u, v).dot(outward) > 0.0;
        let face = self
            .b
            .add_face(sid, if same { Sense::Same } else { Sense::Reversed }, name);
        let largest = [a, z].iter().flatten().map(|c| c.r).fold(0.0, f64::max);
        // The circles run in the direction of turning; the outer one must
        // run anticlockwise about the outward normal, a hole the other way.
        let ccw = (self.axis.z() * self.direction).dot(outward) > 0.0;
        for c in [a, z].into_iter().flatten() {
            let outer = c.r >= largest;
            let edges = c.around(ccw != outer);
            if !edges.is_empty() {
                self.b.add_loop(face, &edges);
            }
        }
        Ok(face)
    }

    /// The surface a segment sweeps, a point on the segment, the segment's
    /// direction there and the outward normal there.
    fn side_surface(&self, seg: &Segment) -> Result<(Surface, Point3, Vec3, Vec3), RevolveError> {
        let f = self.sketch_plane;
        let az = self.axis.z();
        if let Some(free) = self.free(seg) {
            let (mid, tangent, outward) = self.free_middle(&free)?;
            let surface = Surface::nurbs(self.patch(&free, 0.0, self.theta)?);
            return Ok((surface, mid, tangent, outward));
        }
        let (mid, tangent) = match seg {
            Segment::Ellipse { .. } | Segment::Spline { .. } => {
                unreachable!("made above, or not revolved yet")
            }
            Segment::Line { from, to, .. } => {
                let m = [(from[0] + to[0]) / 2.0, (from[1] + to[1]) / 2.0];
                (self.at(m), self.at(*to) - self.at(*from))
            }
            Segment::Arc {
                center,
                radius,
                from,
                to,
                ccw,
                ..
            } => {
                let (lo, hi) = if *ccw { (*from, *to) } else { (*to, *from) };
                let a0 = scalar::atan2(lo[1] - center[1], lo[0] - center[0]);
                let am = a0 + Segment::arc_sweep(*center, lo, hi) / 2.0;
                let (s, c) = scalar::sin_cos(am);
                let t = if *ccw { [-s, c] } else { [s, -c] };
                (
                    self.at([center[0] + radius * c, center[1] + radius * s]),
                    f.vector_to_world(t[0], t[1], 0.0),
                )
            }
            Segment::Circle { .. } => unreachable!("full circles are handled by `ring`"),
        };
        // The region lies to the left of the loop in the sketch, so outward
        // is to the right of the direction of travel.
        let outward = tangent
            .cross(f.z())
            .normalized()
            .ok_or(RevolveError::BadAxis)?;
        let surface = match seg {
            Segment::Ellipse { .. } | Segment::Spline { .. } => {
                unreachable!("made above, or not revolved yet")
            }
            Segment::Line { from, to, .. } => {
                let (p, q) = (self.at(*from), self.at(*to));
                let ((r0, h0), (r1, h1)) = (self.rh(p), self.rh(q));
                let res = self.tol.resolution();
                if (h1 - h0).abs() <= res {
                    let frame = Frame3::new(self.axis.origin() + az * h0, az, self.axis.x())
                        .expect("a frame's axes");
                    Surface::plane(&self.tol, frame)?
                } else if (r1 - r0).abs() <= res {
                    Surface::cylinder(&self.tol, self.axis, r0)?
                } else {
                    // The cone opens towards the end with the larger radius,
                    // and is placed at the narrower end, so that a tip on the
                    // axis has radius zero exactly.
                    let up = if (r1 - r0) * (h1 - h0) > 0.0 {
                        1.0
                    } else {
                        -1.0
                    };
                    let (r_base, h_base) = if r0 <= r1 { (r0, h0) } else { (r1, h1) };
                    let r_base = if r_base <= res { 0.0 } else { r_base };
                    let frame =
                        Frame3::new(self.axis.origin() + az * h_base, az * up, self.axis.x())
                            .expect("a frame's axes");
                    let half = scalar::atan2((r1 - r0).abs(), (h1 - h0).abs());
                    Surface::cone(&self.tol, frame, r_base, half)?
                }
            }
            Segment::Arc {
                center, radius, id, ..
            } => {
                let c = self.at(*center);
                let (rc, hc) = self.rh(c);
                let frame = Frame3::new(self.axis.origin() + az * hc, az, self.axis.x())
                    .expect("a frame's axes");
                if rc <= self.tol.resolution() {
                    Surface::sphere(&self.tol, frame, *radius)?
                } else if rc > *radius {
                    Surface::torus(&self.tol, frame, rc, *radius)?
                } else {
                    return Err(RevolveError::SelfIntersecting(id.clone()));
                }
            }
            Segment::Circle { .. } => unreachable!(),
        };
        Ok((surface, mid, tangent, outward))
    }

    /// The face a full circle in the profile sweeps: a torus, or a piece of
    /// one, with the circle's own vertex.
    fn ring(&mut self, seg: &Segment, name: NameId) -> Result<(FaceId, Rim), RevolveError> {
        let Segment::Circle {
            id,
            center,
            radius,
            ccw,
        } = seg
        else {
            unreachable!()
        };
        let c = self.at(*center);
        let (rc, hc) = self.rh(c);
        if rc <= *radius + self.tol.resolution() {
            return Err(RevolveError::SelfIntersecting(id.clone()));
        }
        let source = self.b.names().generated(self.sketch, id, &[])?;
        let p = self.at([center[0] + radius, center[1]]);
        let (r, h) = self.rh(p);
        let vertex_name = self
            .b
            .names()
            .generated(self.feature, "seam.vertex", &[source])?;
        let start = self.b.add_vertex(p, vertex_name);
        let (end, around_name) = if self.full {
            (
                start,
                self.b
                    .names()
                    .generated(self.feature, "seam.around", &[source])?,
            )
        } else {
            let end_name = self
                .b
                .names()
                .generated(self.feature, "seam.vertex.end", &[source])?;
            (
                self.b.add_vertex(self.turn.apply_point(p), end_name),
                self.b
                    .names()
                    .generated(self.feature, "seam.around", &[source])?,
            )
        };
        let circle = self.circle_through(p, r, h)?;
        let span = if self.full { TAU } else { self.theta };
        let around = self
            .b
            .add_edge(circle, [0.0, span], start, end, around_name);

        let f = self.sketch_plane;
        let frame = Frame3::new(c, f.z(), f.x()).expect("a frame's axes");
        let sense = if *ccw { Sense::Same } else { Sense::Reversed };
        let start_name = if self.full {
            self.b.names().generated(self.feature, "seam", &[source])?
        } else {
            {
                let cap = self.start_cap();
                self.b.names().edge(cap, name)?
            }
        };
        let k0 = self.b.add_curve(Curve::circle(&self.tol, frame, *radius)?);
        let meridian0 = self.b.add_edge(k0, [0.0, TAU], start, start, start_name);
        let meridian1 = if self.full {
            meridian0
        } else {
            let k1 = self
                .b
                .add_curve(Curve::circle(&self.tol, frame, *radius)?.transformed(&self.turn));
            let n = {
                let cap = self.end_cap();
                self.b.names().edge(cap, name)?
            };
            self.b.add_edge(k1, [0.0, TAU], end, end, n)
        };

        let axis_frame = Frame3::new(
            self.axis.origin() + self.axis.z() * hc,
            self.axis.z(),
            self.axis.x(),
        )
        .expect("a frame's axes");
        let surface = Surface::torus(&self.tol, axis_frame, rc, *radius)?;
        let sid = self.b.add_surface(surface.clone());
        // Outward on a solid ring is away from the circle's centre.
        let outward = (p - c).normalized().ok_or(RevolveError::BadAxis)?;
        let outward = if *ccw { outward } else { -outward };
        let (u, v) = surface.closest_parameters(p);
        let same = surface.normal(u, v).dot(outward) > 0.0;
        let face = self
            .b
            .add_face(sid, if same { Sense::Same } else { Sense::Reversed }, name);
        let tangent = f.vector_to_world(0.0, 1.0, 0.0) * if *ccw { 1.0 } else { -1.0 };
        let mut uses = vec![
            (around, Sense::Same),
            (meridian1, sense),
            (around, Sense::Reversed),
            (meridian0, sense.flipped()),
        ];
        if self.turning(p).cross(tangent).dot(outward) < 0.0 {
            uses = uses.iter().rev().map(|&(e, s)| (e, s.flipped())).collect();
        }
        self.b.add_loop(face, &uses);
        Ok((
            face,
            Rim {
                start: (meridian0, sense),
                end: (meridian1, sense),
            },
        ))
    }
}

fn start_of(seg: &Segment) -> Option<[f64; 2]> {
    match seg {
        Segment::Spline { pieces, .. } => Some(pieces[0][0]),
        Segment::Ellipse { .. } => unreachable!("an ellipse is swept as two halves"),
        Segment::Line { from, .. } | Segment::Arc { from, .. } => Some(*from),
        Segment::Circle { .. } => None,
    }
}

fn square_to_axis(b: &Builder<'_>, seg: &Segment) -> bool {
    match seg {
        Segment::Line { from, to, .. } => {
            let (p, q) = (b.at(*from), b.at(*to));
            (b.rh(p).1 - b.rh(q).1).abs() <= b.tol.resolution()
        }
        _ => false,
    }
}
