//! Extrusion: sweeping a profile along the normal of its sketch plane.
//!
//! # Naming contract
//!
//! For a feature `f` extruding a profile from sketch `k`:
//!
//! | Entity | Name |
//! |---|---|
//! | Face at the sketch plane | `f:cap.start` |
//! | Face at the far end | `f:cap.end` |
//! | Caps, when the profile has several regions | `f:cap.start(k:c)`, `f:cap.end(k:c)`, where `c` is the first, by identifier, of the curves around the region |
//! | Face swept from sketch curve `c` | `f:side(k:c)` |
//! | Edge where a side meets a cap | `edge(f:cap.start; f:side(k:c))` |
//! | Edge between two sides | `edge(f:side(k:a); f:side(k:b))` |
//! | Seam of a side swept from a full circle `c` | `f:seam(k:c)` |
//! | Vertex at a corner | `vertex(f:cap.start; f:side(k:a); f:side(k:b))` |
//! | Vertex on a full circle | `vertex(f:cap.start; f:side(k:c))` |
//!
//! Each region of the profile becomes a lump of its own. No name depends on
//! any dimension, so changing the distance or any sketch dimension leaves
//! every name unchanged.

use core::fmt;

use mogambo_geometry::{Curve, GeometryError, Surface};
use mogambo_math::{Frame3, Point3, scalar};
use mogambo_sketch::Sketch;
use mogambo_topology::{
    Body, BodyBuilder, BodyKind, EdgeId, FaceId, NameError, NameId, Problem, Sense, VertexId,
};

use crate::profile::{Profile, ProfileError, Segment, profiles};

const TAU: f64 = 2.0 * scalar::PI;

/// Why an extrusion failed.
#[derive(Debug, Clone, PartialEq)]
pub enum ExtrudeError {
    /// The distance is not finite or is no larger than the resolution.
    BadDistance(f64),
    /// A profile of a kind not extruded yet, said in full.
    Unsupported(String),
    /// The sketch does not form a profile.
    Profile(ProfileError),
    /// Geometry could not be made.
    Geometry(GeometryError),
    /// A name could not be made from the identifiers given.
    Name(NameError),
    /// The result failed the validity check. This means the profile is
    /// degenerate in a way not caught earlier, such as a loop that crosses
    /// itself.
    Invalid(Vec<Problem>),
}

impl fmt::Display for ExtrudeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadDistance(d) => write!(
                f,
                "extrusion distance {d} must be finite and larger than the resolution"
            ),
            Self::Unsupported(why) => f.write_str(why),
            Self::Profile(e) => write!(f, "{e}"),
            Self::Geometry(e) => write!(f, "{e}"),
            Self::Name(e) => write!(f, "{e}"),
            Self::Invalid(problems) => {
                write!(f, "the extruded body is not valid:")?;
                for p in problems {
                    write!(f, " {p};")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for ExtrudeError {}

impl From<GeometryError> for ExtrudeError {
    fn from(e: GeometryError) -> Self {
        Self::Geometry(e)
    }
}

impl From<NameError> for ExtrudeError {
    fn from(e: NameError) -> Self {
        Self::Name(e)
    }
}

/// Extrudes the profile of `sketch`, which lies in the XY plane of `plane`,
/// by `distance` along the plane's Z axis (negative goes the other way).
///
/// `feature` and `sketch_id` are the identifiers the result is named from.
pub fn extrude(
    feature: &str,
    sketch_id: &str,
    sketch: &Sketch,
    plane: Frame3,
    distance: f64,
) -> Result<Body, ExtrudeError> {
    let tol = *sketch.tolerance();
    if !distance.is_finite() || tol.is_zero_length(distance) {
        return Err(ExtrudeError::BadDistance(distance));
    }
    let found = profiles(sketch).map_err(ExtrudeError::Profile)?;
    // An ellipse's wall is no cylinder, nor a spline's: they are made as
    // a loft makes them, from the outline to itself moved along.
    let has = |p: &Profile, spline: bool| {
        core::iter::once(&p.outer)
            .chain(&p.holes)
            .flat_map(|l| &l.segments)
            .any(|s| match s {
                Segment::Spline { .. } => spline,
                Segment::Ellipse { .. } => !spline,
                _ => false,
            })
    };
    let splined = found.iter().any(|p| has(p, true));
    if splined || found.iter().any(|p| has(p, false)) {
        let [only] = &found[..] else {
            return Err(ExtrudeError::Unsupported(String::from(if splined {
                "a spline is extruded so far only in a sketch with one outline"
            } else {
                "an ellipse is extruded so far only as a profile by itself"
            })));
        };
        if !only.holes.is_empty() {
            return Err(ExtrudeError::Unsupported(String::from(if splined {
                "a spline is extruded so far only in an outline with no hole in it"
            } else {
                "an ellipse is extruded so far only as a profile by itself, with no hole in it and in no other curve"
            })));
        }
        let moved = Frame3::new(plane.origin() + plane.z() * distance, plane.z(), plane.x())
            .expect("a frame's axes are perpendicular");
        return crate::loft(
            feature,
            (sketch_id, sketch, plane),
            (sketch_id, sketch, moved),
        )
        .map_err(|e| ExtrudeError::Unsupported(e.to_string()));
    }
    // Sweeping towards negative Z is sweeping towards positive Z in the frame
    // turned over about its X axis, with the profile reflected to match.
    let (frame, regions) = if distance > 0.0 {
        (plane, found)
    } else {
        let flipped = Frame3::new(plane.origin(), -plane.z(), plane.x())
            .expect("a frame's axes are perpendicular");
        (flipped, found.iter().map(Profile::mirrored).collect())
    };
    Builder::new(feature, sketch_id, frame, distance.abs(), tol)?.build(&regions)
}

struct Builder<'a> {
    b: BodyBuilder,
    tol: mogambo_math::Tolerance,
    frame: Frame3,
    height: f64,
    feature: &'a str,
    sketch: &'a str,
    cap_start: NameId,
    cap_end: NameId,
    /// Each corner's vertical edge and vertices, with the sketch point it
    /// rises from: the key that tells apart corners whose faces are the
    /// same, as where a line and an arc meet twice.
    joints: Vec<(EdgeId, VertexId, VertexId, String)>,
}

/// The edges along one segment, and the sense the loop runs along them.
struct Rim {
    bottom: EdgeId,
    top: EdgeId,
    sense: Sense,
}

/// The pieces made for one corner of a loop.
struct Corner {
    bottom: VertexId,
    top: VertexId,
    vertical: EdgeId,
}

impl<'a> Builder<'a> {
    fn new(
        feature: &'a str,
        sketch: &'a str,
        frame: Frame3,
        height: f64,
        tol: mogambo_math::Tolerance,
    ) -> Result<Self, ExtrudeError> {
        let mut b = BodyBuilder::new(BodyKind::Solid, tol);
        let cap_start = b.names().generated(feature, "cap.start", &[])?;
        let cap_end = b.names().generated(feature, "cap.end", &[])?;
        Ok(Self {
            b,
            tol,
            frame,
            height,
            feature,
            sketch,
            cap_start,
            cap_end,
            joints: Vec::new(),
        })
    }

    fn at(&self, p: [f64; 2], level: f64) -> Point3 {
        self.frame.to_world(p[0], p[1], level)
    }

    fn side_name(&mut self, segment: &Segment) -> Result<NameId, ExtrudeError> {
        let source = self.b.names().generated(self.sketch, segment.id(), &[])?;
        Ok(self.b.names().generated(self.feature, "side", &[source])?)
    }

    fn build(mut self, regions: &[Profile]) -> Result<Body, ExtrudeError> {
        for region in regions {
            if regions.len() > 1 {
                // Each region has caps of its own, told apart by the first
                // sketch curve of its outer boundary.
                let key = region
                    .outer
                    .segments
                    .iter()
                    .map(Segment::id)
                    .min()
                    .expect("a loop has segments");
                let source = self.b.names().generated(self.sketch, key, &[])?;
                self.cap_start = self
                    .b
                    .names()
                    .generated(self.feature, "cap.start", &[source])?;
                self.cap_end = self
                    .b
                    .names()
                    .generated(self.feature, "cap.end", &[source])?;
            }
            self.region(region)?;
        }
        let edges: Vec<(EdgeId, String)> = self.joints.iter().map(|j| (j.0, j.3.clone())).collect();
        let vertices: Vec<(VertexId, String)> = self
            .joints
            .iter()
            .flat_map(|j| [(j.1, j.3.clone()), (j.2, j.3.clone())])
            .collect();
        self.b.give_ordinals(&edges, &vertices)?;
        self.b.finish().map_err(ExtrudeError::Invalid)
    }

    fn region(&mut self, profile: &Profile) -> Result<(), ExtrudeError> {
        let mut faces = Vec::new();
        let mut rim_loops = Vec::new();
        for lp in profile.loops() {
            let (sides, rims) = self.sweep_loop(&lp.segments)?;
            faces.extend(sides);
            rim_loops.push(rims);
        }

        let up = Frame3::new(
            self.at([0.0, 0.0], self.height),
            self.frame.z(),
            self.frame.x(),
        )
        .expect("frame axes are perpendicular");
        let down = Frame3::new(self.frame.origin(), -self.frame.z(), self.frame.x())
            .expect("frame axes are perpendicular");
        let top_surface = self.b.add_surface(Surface::plane(&self.tol, up)?);
        let bottom_surface = self.b.add_surface(Surface::plane(&self.tol, down)?);
        let top = self.b.add_face(top_surface, Sense::Same, self.cap_end);
        let bottom = self.b.add_face(bottom_surface, Sense::Same, self.cap_start);
        for rims in &rim_loops {
            // The end cap follows the loop; the start cap, seen from the
            // other side, runs the other way.
            let top_uses: Vec<_> = rims.iter().map(|r| (r.top, r.sense)).collect();
            let bottom_uses: Vec<_> = rims
                .iter()
                .rev()
                .map(|r| (r.bottom, r.sense.flipped()))
                .collect();
            self.b.add_loop(top, &top_uses);
            self.b.add_loop(bottom, &bottom_uses);
        }
        faces.push(top);
        faces.push(bottom);
        let shell = self.b.add_shell(&faces);
        self.b.add_lump(&[shell]);
        Ok(())
    }

    /// Makes the side faces of one loop. Returns them and the rims, in loop
    /// order, for the caps.
    fn sweep_loop(
        &mut self,
        segments: &[Segment],
    ) -> Result<(Vec<FaceId>, Vec<Rim>), ExtrudeError> {
        let n = segments.len();
        let sides: Vec<NameId> = segments
            .iter()
            .map(|s| self.side_name(s))
            .collect::<Result<_, _>>()?;

        // Corners: where segment i-1 ends and segment i begins.
        let mut corners = Vec::with_capacity(n);
        for i in 0..n {
            corners.push(self.corner(&segments[i], sides[(i + n - 1) % n], sides[i])?);
        }

        let mut faces = Vec::with_capacity(n);
        let mut rims = Vec::with_capacity(n);
        for (i, segment) in segments.iter().enumerate() {
            let next = &corners[(i + 1) % n];
            let this = &corners[i];
            let (bottom_edge, top_edge, sense) = self.rims(
                segment,
                sides[i],
                (this.bottom, this.top),
                (next.bottom, next.top),
            )?;
            let surface = self.side_surface(segment)?;
            let face_sense = match segment {
                Segment::Ellipse { .. } | Segment::Spline { .. } => {
                    unreachable!("ellipses and splines are extruded as a loft")
                }
                Segment::Line { .. } => Sense::Same,
                Segment::Arc { ccw, .. } | Segment::Circle { ccw, .. } => {
                    if *ccw {
                        Sense::Same
                    } else {
                        Sense::Reversed
                    }
                }
            };
            let face = self.b.add_face(surface, face_sense, sides[i]);
            self.b.add_loop(
                face,
                &[
                    (bottom_edge, sense),
                    (next.vertical, Sense::Same),
                    (top_edge, sense.flipped()),
                    (this.vertical, Sense::Reversed),
                ],
            );
            faces.push(face);
            rims.push(Rim {
                bottom: bottom_edge,
                top: top_edge,
                sense,
            });
        }
        Ok((faces, rims))
    }

    /// The bottom and top vertices at the start of `segment`, and the
    /// vertical edge joining them.
    fn corner(
        &mut self,
        segment: &Segment,
        before: NameId,
        after: NameId,
    ) -> Result<Corner, ExtrudeError> {
        let (point, vertical_name, faces_at): (Point3, NameId, Vec<NameId>) = match segment {
            Segment::Ellipse { .. } | Segment::Spline { .. } => {
                unreachable!("ellipses and splines are extruded as a loft")
            }
            Segment::Line { from, .. } | Segment::Arc { from, .. } => {
                let name = self.b.names().edge(before, after)?;
                (self.at(*from, 0.0), name, vec![before, after])
            }
            Segment::Circle {
                id, center, radius, ..
            } => {
                let source = self.b.names().generated(self.sketch, id, &[])?;
                let name = self.b.names().generated(self.feature, "seam", &[source])?;
                (
                    self.at([center[0] + radius, center[1]], 0.0),
                    name,
                    vec![after],
                )
            }
        };
        let mut bottom_faces = faces_at.clone();
        bottom_faces.push(self.cap_start);
        let mut top_faces = faces_at;
        top_faces.push(self.cap_end);
        let bottom_name = self.b.names().vertex(&bottom_faces)?;
        let top_name = self.b.names().vertex(&top_faces)?;
        let top_point = point + self.frame.z() * self.height;
        let bottom = self.b.add_vertex(point, bottom_name);
        let top = self.b.add_vertex(top_point, top_name);
        let line = self
            .b
            .add_curve(Curve::line(&self.tol, point, self.frame.z())?);
        let vertical = self
            .b
            .add_edge(line, [0.0, self.height], bottom, top, vertical_name);
        if let Segment::Line { from_point, .. } | Segment::Arc { from_point, .. } = segment {
            self.joints
                .push((vertical, bottom, top, from_point.clone()));
        }
        Ok(Corner {
            bottom,
            top,
            vertical,
        })
    }

    /// The bottom and top edges along `segment`, and the sense in which the
    /// loop runs along them.
    fn rims(
        &mut self,
        segment: &Segment,
        side: NameId,
        start: (VertexId, VertexId),
        end: (VertexId, VertexId),
    ) -> Result<(EdgeId, EdgeId, Sense), ExtrudeError> {
        let bottom_name = self.b.names().edge(self.cap_start, side)?;
        let top_name = self.b.names().edge(self.cap_end, side)?;
        let mut made = Vec::with_capacity(2);
        let mut sense = Sense::Same;
        for (level, name, (v0, v1)) in [
            (0.0, bottom_name, (start.0, end.0)),
            (self.height, top_name, (start.1, end.1)),
        ] {
            let edge = match segment {
                Segment::Ellipse { .. } | Segment::Spline { .. } => {
                    unreachable!("ellipses and splines are extruded as a loft")
                }
                Segment::Line { from, to, .. } => {
                    let (p, q) = (self.at(*from, level), self.at(*to, level));
                    let c = self.b.add_curve(Curve::line(&self.tol, p, q - p)?);
                    self.b.add_edge(c, [0.0, p.distance(q)], v0, v1, name)
                }
                Segment::Arc {
                    center,
                    radius,
                    from,
                    to,
                    ccw,
                    ..
                } => {
                    let circle = self.circle(*center, *radius, level)?;
                    // The edge runs anticlockwise, the circle's own direction.
                    let (lo, hi, a, b) = if *ccw {
                        (*from, *to, v0, v1)
                    } else {
                        (*to, *from, v1, v0)
                    };
                    let start_angle = angle(*center, lo);
                    let sweep = Segment::arc_sweep(*center, lo, hi);
                    sense = if *ccw { Sense::Same } else { Sense::Reversed };
                    self.b
                        .add_edge(circle, [start_angle, start_angle + sweep], a, b, name)
                }
                Segment::Circle {
                    center,
                    radius,
                    ccw,
                    ..
                } => {
                    let circle = self.circle(*center, *radius, level)?;
                    sense = if *ccw { Sense::Same } else { Sense::Reversed };
                    self.b.add_edge(circle, [0.0, TAU], v0, v0, name)
                }
            };
            made.push(edge);
        }
        Ok((made[0], made[1], sense))
    }

    fn circle(
        &mut self,
        center: [f64; 2],
        radius: f64,
        level: f64,
    ) -> Result<mogambo_topology::CurveId, ExtrudeError> {
        let frame = Frame3::new(self.at(center, level), self.frame.z(), self.frame.x())
            .expect("frame axes are perpendicular");
        Ok(self.b.add_curve(Curve::circle(&self.tol, frame, radius)?))
    }

    fn side_surface(
        &mut self,
        segment: &Segment,
    ) -> Result<mogambo_topology::SurfaceId, ExtrudeError> {
        let surface = match segment {
            Segment::Ellipse { .. } | Segment::Spline { .. } => {
                unreachable!("ellipses and splines are extruded as a loft")
            }
            Segment::Line { from, to, .. } => {
                let (p, q) = (self.at(*from, 0.0), self.at(*to, 0.0));
                let along = q - p;
                // Outward is to the right of the direction of travel, since
                // the region lies to the left.
                let outward = along.cross(self.frame.z());
                let frame =
                    Frame3::new(p, outward, along).ok_or(GeometryError::ZeroDirection("side"))?;
                Surface::plane(&self.tol, frame)?
            }
            Segment::Arc { center, radius, .. } | Segment::Circle { center, radius, .. } => {
                let frame = Frame3::new(self.at(*center, 0.0), self.frame.z(), self.frame.x())
                    .expect("frame axes are perpendicular");
                Surface::cylinder(&self.tol, frame, *radius)?
            }
        };
        Ok(self.b.add_surface(surface))
    }
}

fn angle(center: [f64; 2], p: [f64; 2]) -> f64 {
    let a = scalar::atan2(p[1] - center[1], p[0] - center[0]);
    if a < 0.0 { a + TAU } else { a + 0.0 }
}
