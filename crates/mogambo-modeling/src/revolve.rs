//! Revolution: sweeping a profile around an axis in its sketch plane.
//!
//! # Naming contract
//!
//! For a feature `f` revolving a profile from sketch `k`:
//!
//! | Entity | Name |
//! |---|---|
//! | Face swept from sketch curve `c` | `f:side(k:c)` |
//! | Face at the sketch plane, for less than a full turn | `f:cap.start` |
//! | Face at the end of the turn | `f:cap.end` |
//! | Caps, when the profile has several regions | `f:cap.start(k:c)`, `f:cap.end(k:c)`, `c` the first curve around the region |
//! | Seam of a full turn on the face from `c` | `f:seam(k:c)` |
//! | Seam around the axis of a full turn of a full circle `c` | `f:seam.around(k:c)` |
//! | Vertex on a full turn of a full circle `c` | `f:seam.vertex(k:c)` |
//! | Other edges and vertices | named by the faces they lie between |
//!
//! No name depends on a dimension or the angle, except that a full turn has
//! no caps.
//!
//! # Deliberately not handled yet
//!
//! A slanted line or an arc ending on the axis makes the tip of a cone or the
//! pole of a sphere. A point on the axis where only one swept face meets it
//! is named `f:pole(k:p)` after its sketch point `p`. Mass properties handle these points; meshing and
//! booleans do not yet, and say so.

use core::fmt;

use mogambo_geometry::{Curve, GeometryError, Surface};
use mogambo_math::{Frame3, Point3, Transform3, Vec3, scalar};
use mogambo_sketch::Sketch;
use mogambo_topology::{
    Body, BodyBuilder, BodyKind, CurveId, EdgeId, FaceId, NameError, NameId, Problem, Sense,
    VertexId,
};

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
    if let Some(ellipse) = regions
        .iter()
        .flat_map(|r| core::iter::once(&r.outer).chain(&r.holes))
        .flat_map(|l| &l.segments)
        .find(|s| matches!(s, Segment::Ellipse { .. } | Segment::Spline { .. }))
    {
        let what = if matches!(ellipse, Segment::Spline { .. }) {
            "a spline"
        } else {
            "an ellipse"
        };
        return Err(RevolveError::Unsupported(format!(
            "{} is {what}, and {what} is not revolved yet",
            ellipse.id()
        )));
    }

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
        Segment::Ellipse { .. } | Segment::Spline { .. } => {
            unreachable!("neither is revolved yet")
        }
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
}

/// A profile vertex and what revolving it makes.
struct Corner {
    /// The vertex at the start of the turn.
    start: VertexId,
    /// The vertex at the end of the turn; the same as `start` on the axis
    /// or for a full turn.
    end: VertexId,
    /// The circle it sweeps, oriented in the direction of turning; `None`
    /// on the axis.
    circle: Option<EdgeId>,
    /// Distance from the axis.
    r: f64,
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
        let n = segments.len();
        let sides: Vec<NameId> = segments
            .iter()
            .map(|s| self.side_name(s))
            .collect::<Result<_, _>>()?;
        let on_axis: Vec<bool> = segments.iter().map(|s| self.segment_on_axis(s)).collect();

        // Corners: where segment i-1 ends and segment i begins.
        let mut corners = Vec::with_capacity(n);
        for i in 0..n {
            let before = (i + n - 1) % n;
            corners.push(self.corner(segments, i, &sides, before, &on_axis)?);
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
            let flat = on_axis[i] || square_to_axis(self, seg);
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
            if !on_axis[i] {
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
        sides: &[NameId],
        before: usize,
        on_axis: &[bool],
    ) -> Result<Option<Corner>, RevolveError> {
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
        let span = if self.full { TAU } else { self.theta };
        let edge = self.b.add_edge(circle, [0.0, span], start, end, name);
        if let Some(point) = seg.from_point() {
            self.joints.push((edge, point.to_owned()));
            self.points.push((start, point.to_owned()));
            if end != start {
                self.points.push((end, point.to_owned()));
            }
        }
        Ok(Some(Corner {
            start,
            end,
            circle: Some(edge),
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
        match seg {
            Segment::Ellipse { .. } | Segment::Spline { .. } => {
                unreachable!("neither is revolved yet")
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
        let mut uses: Vec<(EdgeId, Sense)> = Vec::new();
        if let Some(e) = a.circle {
            uses.push((e, Sense::Same));
        }
        uses.push(rim.end);
        if let Some(e) = z.circle {
            uses.push((e, Sense::Reversed));
        }
        uses.push((rim.start.0, rim.start.1.flipped()));
        let around = self.turning(mid).cross(tangent);
        if around.dot(outward) < 0.0 {
            uses = uses.iter().rev().map(|&(e, s)| (e, s.flipped())).collect();
        }
        self.b.add_loop(face, &uses);
        Ok(face)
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
            let Some(e) = c.circle else { continue };
            let outer = c.r >= largest;
            let sense = if ccw == outer {
                Sense::Same
            } else {
                Sense::Reversed
            };
            self.b.add_loop(face, &[(e, sense)]);
        }
        Ok(face)
    }

    /// The surface a segment sweeps, a point on the segment, the segment's
    /// direction there and the outward normal there.
    fn side_surface(&self, seg: &Segment) -> Result<(Surface, Point3, Vec3, Vec3), RevolveError> {
        let f = self.sketch_plane;
        let az = self.axis.z();
        let (mid, tangent) = match seg {
            Segment::Ellipse { .. } | Segment::Spline { .. } => {
                unreachable!("neither is revolved yet")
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
                unreachable!("neither is revolved yet")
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
        Segment::Ellipse { .. } | Segment::Spline { .. } => {
            unreachable!("neither is revolved yet")
        }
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
