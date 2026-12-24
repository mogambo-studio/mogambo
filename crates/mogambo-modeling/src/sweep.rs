//! Sweeping a profile along a path of lines and arcs (record 0017).
//!
//! Each segment of the path sweeps the profile exactly: along a line it is
//! an extrusion, around an arc a revolution about the arc's axis. The
//! profile's frame is carried from one segment to the next by the same
//! motion, and the pieces are united. Lines and arcs swept this way give
//! planes, cylinders, cones, spheres and tori, so a pipe or a bent bar
//! stays exact.
//!
//! The path must be tangent where its segments meet, so the pieces join
//! face to face, and the profile must lie square to the path at its start.

use core::fmt;

use mogambo_math::{Frame3, Point3, Transform3, Vec3};
use mogambo_sketch::Sketch;
use std::collections::BTreeMap;

use mogambo_geometry::Surface;
use mogambo_topology::{Body, BodyBuilder, BodyKind, EdgeId, FaceId, NameId, Sense, VertexId};

use crate::{extrude, revolve};

/// One segment of a path, in the direction of travel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathSegment {
    /// A straight run from `start` to `end`.
    Line {
        /// Where it starts.
        start: Point3,
        /// Where it ends.
        end: Point3,
    },
    /// A turn about the axis through `centre` along unit `axis`, by
    /// `angle` degrees (positive, by the right-hand rule about `axis`),
    /// from `start`.
    Arc {
        /// The arc's centre.
        centre: Point3,
        /// The axis it turns about.
        axis: Vec3,
        /// Where it starts.
        start: Point3,
        /// How far it turns, in degrees.
        angle: f64,
    },
}

impl PathSegment {
    fn start(&self) -> Point3 {
        match *self {
            Self::Line { start, .. } | Self::Arc { start, .. } => start,
        }
    }

    /// The motion that carries the profile from this segment's start to
    /// its end.
    fn motion(&self) -> Transform3 {
        match *self {
            Self::Line { start, end } => Transform3::translation(end - start),
            Self::Arc {
                centre,
                axis,
                angle,
                ..
            } => Transform3::rotation(centre, axis, angle),
        }
    }

    /// The unit direction of travel at the start and at the end.
    fn tangents(&self) -> Option<(Vec3, Vec3)> {
        match *self {
            Self::Line { start, end } => {
                let t = (end - start).normalized()?;
                Some((t, t))
            }
            Self::Arc {
                centre,
                axis,
                start,
                ..
            } => {
                let t0 = axis.cross(start - centre).normalized()?;
                Some((t0, self.motion().apply_vector(t0)))
            }
        }
    }
}

/// Why a sweep could not be made.
#[derive(Debug, Clone, PartialEq)]
pub enum SweepError {
    /// The path has no segments.
    EmptyPath,
    /// The path turns sharply where segment `k` meets the next.
    Corner(usize),
    /// The profile does not lie square to the path where it starts.
    NotSquare,
    /// A piece could not be made.
    Piece(String),
}

impl fmt::Display for SweepError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyPath => f.write_str("the path has no lines or arcs"),
            Self::Corner(k) => write!(
                f,
                "the path turns sharply after its segment {}; join straight runs with arcs so it is tangent throughout",
                k + 1
            ),
            Self::NotSquare => f.write_str(
                "the profile must lie square to the path where the path starts, with the path's start on its plane",
            ),
            Self::Piece(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for SweepError {}

/// Sweeps the profile in `sketch`, drawn on `plane`, along `path`. Piece
/// `k` is named as a feature `<feature>.<k>`.
pub fn sweep(
    feature: &str,
    sketch_id: &str,
    sketch: &Sketch,
    plane: Frame3,
    path: &[PathSegment],
) -> Result<Body, SweepError> {
    let tol = *sketch.tolerance();
    let first = path.first().ok_or(SweepError::EmptyPath)?;
    let (t0, _) = first.tangents().ok_or(SweepError::EmptyPath)?;
    if plane.z().cross(t0).norm() > 1e-9
        || (first.start() - plane.origin()).dot(plane.z()).abs() > tol.resolution()
    {
        return Err(SweepError::NotSquare);
    }
    // The profile faces along the path.
    let mut frame = if plane.z().dot(t0) > 0.0 {
        plane
    } else {
        Frame3::new(plane.origin(), -plane.z(), plane.x()).ok_or(SweepError::NotSquare)?
    };
    let flipped = plane.z().dot(t0) < 0.0;
    let mut result: Option<Body> = None;
    for (k, segment) in path.iter().enumerate() {
        if k > 0 {
            let (_, before) = path[k - 1].tangents().ok_or(SweepError::EmptyPath)?;
            let (after, _) = segment.tangents().ok_or(SweepError::EmptyPath)?;
            if before.cross(after).norm() > 1e-6 || before.dot(after) < 0.0 {
                return Err(SweepError::Corner(k - 1));
            }
        }
        let id = format!("{feature}.{}", k + 1);
        // A frame flipped to face along the path mirrors the sketch's X,
        // so its points are read through the original frame instead.
        let piece_plane = if flipped {
            Frame3::new(frame.origin(), frame.z(), -frame.x()).ok_or(SweepError::NotSquare)?
        } else {
            frame
        };
        let sk = if flipped {
            mirrored(sketch).map_err(SweepError::Piece)?
        } else {
            sketch.clone()
        };
        let piece = match *segment {
            PathSegment::Line { start, end } => {
                extrude(&id, sketch_id, &sk, piece_plane, start.distance(end))
                    .map_err(|e| SweepError::Piece(e.to_string()))?
            }
            PathSegment::Arc {
                centre,
                axis,
                angle,
                ..
            } => {
                let [cx, cy, _] = piece_plane.to_local(centre);
                let [ax, ay, _] = piece_plane.vector_to_local(axis);
                revolve(&id, sketch_id, &sk, piece_plane, [cx, cy], [ax, ay], angle)
                    .map_err(|e| SweepError::Piece(e.to_string()))?
            }
        };
        result = Some(match result {
            None => piece,
            Some(so_far) => glue(&so_far, &piece).map_err(SweepError::Piece)?,
        });
        frame = frame.transformed(&segment.motion());
    }
    result.ok_or(SweepError::EmptyPath)
}

/// The sketch with X reversed and arcs running the other way, which is how
/// it reads on a frame turned to face the other way about its Y axis.
fn mirrored(sketch: &Sketch) -> Result<Sketch, String> {
    let mut out = Sketch::new(*sketch.tolerance());
    let fail = |e: mogambo_sketch::SketchError| e.to_string();
    for (name, e) in sketch.entities() {
        if let mogambo_sketch::Entity::Point { x, y } = e {
            out.add_point(name, -x, *y).map_err(fail)?;
        }
    }
    for (name, e) in sketch.entities() {
        match e {
            mogambo_sketch::Entity::Point { .. } => {}
            mogambo_sketch::Entity::Line { start, end } => {
                out.add_line(name, start, end).map_err(fail)?
            }
            mogambo_sketch::Entity::Circle { center, radius } => {
                out.add_circle(name, center, *radius).map_err(fail)?
            }
            mogambo_sketch::Entity::Arc { center, start, end } => {
                out.add_arc(name, center, end, start).map_err(fail)?
            }
            mogambo_sketch::Entity::Ellipse {
                center,
                major,
                minor,
                angle,
            } => out
                .add_ellipse(name, center, *major, *minor, 180.0 - angle)
                .map_err(fail)?,
            mogambo_sketch::Entity::Spline {
                through,
                closed,
                ends,
            } => {
                let through: Vec<&str> = through.iter().map(String::as_str).collect();
                // A direction turned over with the points.
                let ends = ends.map(|a| a.map(|a| 180.0 - a));
                out.add_spline_with_ends(name, &through, *closed, ends)
                    .map_err(fail)?
            }
        }
    }
    Ok(out)
}

/// Joins two solids that meet face to face: each flat face of `a` lying on
/// a flat face of `b` with the opposite orientation and the same corners
/// is dropped with its partner, and the edges and vertices around them are
/// shared. Exact, and unlike a union it never intersects the surfaces, so
/// pieces that meet tangentially along the joint, as a sweep's do, join
/// cleanly. The result is checked in full.
fn glue(a: &Body, b: &Body) -> Result<Body, String> {
    let tol = *a.tolerance();
    let res = tol.resolution();
    let corners = |body: &Body, f: FaceId| -> Vec<mogambo_math::Point3> {
        let mut v: Vec<_> = body
            .face(f)
            .loops()
            .iter()
            .flat_map(|&l| body.loop_(l).coedges().iter())
            .map(|&c| body.vertex(body.coedge_start(c)).point())
            .collect();
        v.sort_by(|p, q| {
            p.x.total_cmp(&q.x)
                .then(p.y.total_cmp(&q.y))
                .then(p.z.total_cmp(&q.z))
        });
        v
    };
    let outward = |body: &Body, f: FaceId| -> Option<(mogambo_math::Point3, mogambo_math::Vec3)> {
        let face = body.face(f);
        let Surface::Plane(p) = body.surface(face.surface()) else {
            return None;
        };
        let n = if face.sense() == Sense::Same {
            p.frame().z()
        } else {
            -p.frame().z()
        };
        Some((p.frame().origin(), n))
    };
    let mut drop_a = Vec::new();
    let mut drop_b = Vec::new();
    for fa in a.face_ids() {
        let Some((oa, na)) = outward(a, fa) else {
            continue;
        };
        for fb in b.face_ids() {
            let Some((ob, nb)) = outward(b, fb) else {
                continue;
            };
            if na.dot(nb) > -1.0 + 1e-9 || (ob - oa).dot(na).abs() > res {
                continue;
            }
            let (ca, cb) = (corners(a, fa), corners(b, fb));
            if ca.len() == cb.len() && ca.iter().zip(&cb).all(|(p, q)| p.distance(*q) <= res) {
                drop_a.push(fa);
                drop_b.push(fb);
            }
        }
    }
    if drop_a.is_empty() {
        return Err(String::from(
            "the pieces of the sweep do not meet face to face",
        ));
    }

    let mut out = BodyBuilder::new(BodyKind::Solid, tol);
    let rename = |out: &mut BodyBuilder, body: &Body, id: NameId| -> Result<NameId, String> {
        out.names()
            .parse(body.names().text(id))
            .map_err(|e| e.to_string())
    };
    // Vertices: b's join a's where they coincide.
    let mut va: BTreeMap<VertexId, VertexId> = BTreeMap::new();
    for v in a.vertex_ids() {
        let name = rename(&mut out, a, a.vertex(v).name())?;
        va.insert(v, out.add_vertex(a.vertex(v).point(), name));
    }
    let mut vb: BTreeMap<VertexId, VertexId> = BTreeMap::new();
    let mut shared_vertices = Vec::new();
    for v in b.vertex_ids() {
        let p = b.vertex(v).point();
        if let Some(x) = a
            .vertex_ids()
            .find(|&x| a.vertex(x).point().distance(p) <= res)
        {
            vb.insert(v, va[&x]);
            shared_vertices.push(va[&x]);
        } else {
            let name = rename(&mut out, b, b.vertex(v).name())?;
            vb.insert(v, out.add_vertex(p, name));
        }
    }
    // Edges: b's join a's with the same ends and middle.
    let middle = |body: &Body, e: EdgeId| {
        let ed = body.edge(e);
        let [t0, t1] = ed.interval();
        body.curve(ed.curve()).point(0.5 * (t0 + t1))
    };
    let mut ea: BTreeMap<EdgeId, mogambo_topology::EdgeId> = BTreeMap::new();
    for e in a.edge_ids() {
        let ed = a.edge(e);
        let c = out.add_curve(a.curve(ed.curve()).clone());
        let name = rename(&mut out, a, ed.name())?;
        ea.insert(
            e,
            out.add_edge(c, ed.interval(), va[&ed.start()], va[&ed.end()], name),
        );
    }
    // b's edge, the edge it became, and whether it runs the other way.
    let mut eb: BTreeMap<EdgeId, (mogambo_topology::EdgeId, bool)> = BTreeMap::new();
    let mut shared_edges = Vec::new();
    for e in b.edge_ids() {
        let ed = b.edge(e);
        let (s, t) = (vb[&ed.start()], vb[&ed.end()]);
        let m = middle(b, e);
        let same = a.edge_ids().find(|&x| {
            let xd = a.edge(x);
            let (xs, xt) = (va[&xd.start()], va[&xd.end()]);
            ((xs, xt) == (s, t) || (xs, xt) == (t, s)) && middle(a, x).distance(m) <= res
        });
        if let Some(x) = same {
            let reversed = va[&a.edge(x).start()] != s
                || (s == t && {
                    let ta = a
                        .curve(a.edge(x).curve())
                        .derivatives(a.edge(x).interval()[0])
                        .first;
                    let tb = b.curve(ed.curve()).derivatives(ed.interval()[0]).first;
                    ta.dot(tb) < 0.0
                });
            eb.insert(e, (ea[&x], reversed));
            shared_edges.push(ea[&x]);
        } else {
            let c = out.add_curve(b.curve(ed.curve()).clone());
            let name = rename(&mut out, b, ed.name())?;
            eb.insert(e, (out.add_edge(c, ed.interval(), s, t, name), false));
        }
    }
    // Faces, but for the pairs dropped.
    let mut faces = Vec::new();
    let mut edge_faces: BTreeMap<mogambo_topology::EdgeId, Vec<NameId>> = BTreeMap::new();
    for (body, dropped, is_a) in [(a, &drop_a, true), (b, &drop_b, false)] {
        for f in body.face_ids() {
            if dropped.contains(&f) {
                continue;
            }
            let face = body.face(f);
            let sid = out.add_surface(body.surface(face.surface()).clone());
            let name = rename(&mut out, body, face.name())?;
            let fid = out.add_face(sid, face.sense(), name);
            for &l in face.loops() {
                let uses: Vec<(mogambo_topology::EdgeId, Sense)> = body
                    .loop_(l)
                    .coedges()
                    .iter()
                    .map(|&c| {
                        let co = body.coedge(c);
                        if is_a {
                            (ea[&co.edge()], co.sense())
                        } else {
                            let (e, rev) = eb[&co.edge()];
                            (
                                e,
                                if rev {
                                    co.sense().flipped()
                                } else {
                                    co.sense()
                                },
                            )
                        }
                    })
                    .collect();
                for &(e, _) in &uses {
                    edge_faces.entry(e).or_default().push(name);
                }
                out.add_loop(fid, &uses);
            }
            faces.push(fid);
        }
    }
    // The joint's edges now lie between faces of the two pieces, and its
    // vertices among them: name them so.
    for e in shared_edges {
        if let Some(fs) = edge_faces.get(&e).filter(|fs| fs.len() == 2) {
            let name = out.names().edge(fs[0], fs[1]).map_err(|e| e.to_string())?;
            out.rename_edge(e, name);
        }
    }
    for v in shared_vertices {
        let mut around: Vec<NameId> = Vec::new();
        for (e, fs) in &edge_faces {
            if out.edge_ends(*e).contains(&v) {
                around.extend(fs.iter().copied());
            }
        }
        around.sort();
        around.dedup();
        if around.len() >= 2 {
            let name = out.names().vertex(&around).map_err(|e| e.to_string())?;
            out.rename_vertex(v, name);
        }
    }
    let shell = out.add_shell(&faces);
    out.add_lump(&[shell]);
    out.finish().map_err(|problems| {
        let first: Vec<String> = problems.iter().take(3).map(|p| p.to_string()).collect();
        format!("the swept solid does not check: {}", first.join("; "))
    })
}
