//! Triangle meshes of solids, for display and export.
//!
//! Every edge is sampled once, and both faces that meet at it use the same
//! samples, so the mesh of a valid solid is closed: every triangle side is
//! shared by exactly one other triangle, running the other way.
//!
//! Each face is triangulated in its parameter plane, scaled so that
//! distances there match distances on the surface (a cylinder is unrolled).
//! The boundary polygon, holes included, is cut into triangles by ear
//! clipping and then improved by edge flips until it is the constrained
//! Delaunay triangulation of its points. Faces whose surfaces curve in both
//! directions also need points inside them; they are refused until that is
//! built.

use core::fmt;
use std::collections::{BTreeMap, HashMap};

use mogambo_geometry::{Surface, TAU};
use mogambo_math::{Point3, Tolerance, Vec3, scalar};
use mogambo_topology::{Body, BodyKind, EdgeId, FaceId, Sense, VertexId};

/// How finely to mesh.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeshOptions {
    /// The greatest distance allowed between a curve and the chord that
    /// replaces it, in document units.
    pub chord: f64,
    /// The greatest angle, in degrees, one chord may turn through on a
    /// circle or ellipse.
    pub max_angle_deg: f64,
}

impl MeshOptions {
    /// A chord deviation of 0.01 mm and at most 15 degrees per chord: fine
    /// enough for 3D printing.
    pub fn for_tolerance(tol: &Tolerance) -> Self {
        Self {
            chord: 0.01 / tol.unit().millimetres(),
            max_angle_deg: 15.0,
        }
    }
}

/// A triangle mesh. Triangles run anticlockwise seen from outside.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Mesh {
    /// Vertex positions.
    pub positions: Vec<Point3>,
    /// Triangles, as indices into `positions`.
    pub triangles: Vec<[u32; 3]>,
}

impl Mesh {
    /// True if every triangle side is shared with exactly one other
    /// triangle, which runs along it the other way.
    pub fn is_closed(&self) -> bool {
        let mut sides: BTreeMap<(u32, u32), i32> = BTreeMap::new();
        for t in &self.triangles {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                *sides.entry((a, b)).or_default() += 1;
            }
        }
        sides
            .iter()
            .all(|(&(a, b), &n)| n == 1 && sides.get(&(b, a)) == Some(&1))
    }

    /// The volume enclosed, by summing signed tetrahedra.
    pub fn volume(&self) -> f64 {
        let o = self.positions.first().copied().unwrap_or(Point3::ORIGIN);
        self.triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| self.positions[i as usize] - o);
                a.dot(b.cross(c)) / 6.0
            })
            .sum()
    }

    /// The outward unit normal of a triangle, or zero if it has no area.
    pub fn normal(&self, t: [u32; 3]) -> Vec3 {
        let [a, b, c] = t.map(|i| self.positions[i as usize]);
        (b - a).cross(c - a).normalized().unwrap_or(Vec3::ZERO)
    }
}

/// Why a body could not be meshed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MeshError {
    /// Only solids are meshed.
    NotSolid,
    /// The face's boundary could not be triangulated. Carries the face's
    /// name.
    Triangulation(String),
    /// The face bends so tightly that meshing it to the tolerance asked
    /// for would take more points than are allowed. Carries the face's
    /// name and how many points it would take.
    TooFine(String, u64),
}

/// The most points put inside one face. Four million triangles is more
/// than a screen shows or a printer takes; a face that asks for more is
/// asking for a finer tolerance than it can be given.
const MOST_POINTS: f64 = 2_000_000.0;

impl fmt::Display for MeshError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotSolid => f.write_str("only a solid can be meshed"),
            Self::Triangulation(face) => write!(f, "face {face} could not be triangulated"),
            Self::TooFine(face, points) => write!(
                f,
                "face {face} bends so tightly that meshing it to this tolerance would take {points} points; a coarser tolerance meshes it"
            ),
        }
    }
}

impl std::error::Error for MeshError {}

/// Meshes a solid.
pub fn tessellate(body: &Body, options: &MeshOptions) -> Result<Mesh, MeshError> {
    tessellate_parts(body, options).map(|p| p.mesh)
}

/// A mesh of a solid that keeps track of where each face and edge went,
/// for showing the model: a viewport shades faces and draws edges.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MeshParts {
    /// The mesh of the whole solid.
    pub mesh: Mesh,
    /// Each face and the range of `mesh.triangles` that covers it.
    pub faces: Vec<(FaceId, core::ops::Range<usize>)>,
    /// Each edge as the indices of its samples in `mesh.positions`, from
    /// its start to its end.
    pub edges: Vec<(EdgeId, Vec<u32>)>,
}

/// Meshes a solid, keeping each face's triangles together and each edge's
/// samples. The mesh is the one [`tessellate`] makes.
pub fn tessellate_parts(body: &Body, options: &MeshOptions) -> Result<MeshParts, MeshError> {
    if body.kind() != BodyKind::Solid {
        return Err(MeshError::NotSolid);
    }
    let mut mesh = Mesh::default();
    // Vertices first, then interior samples of each edge.
    let vertex_index: BTreeMap<VertexId, u32> = body
        .vertex_ids()
        .map(|v| {
            mesh.positions.push(body.vertex(v).point());
            (v, (mesh.positions.len() - 1) as u32)
        })
        .collect();
    let mut edge_samples: BTreeMap<EdgeId, Vec<u32>> = BTreeMap::new();
    for e in body.edge_ids() {
        let edge = body.edge(e);
        let curve = body.curve(edge.curve());
        let [t0, t1] = edge.interval();
        let uniform = |n: usize| -> Vec<f64> {
            (1..n)
                .map(|k| t0 + (t1 - t0) * k as f64 / n as f64)
                .collect()
        };
        let inner: Vec<f64> = match curve {
            mogambo_geometry::Curve::Line(_) => Vec::new(),
            mogambo_geometry::Curve::Circle(c) => uniform(segments(t1 - t0, c.radius(), options)),
            mogambo_geometry::Curve::Ellipse(el) => {
                // The tightest bend of an ellipse has radius b²/a.
                let r = el.minor_radius() * el.minor_radius() / el.major_radius();
                uniform(segments(t1 - t0, r, options))
            }
            mogambo_geometry::Curve::Intersection(_) | mogambo_geometry::Curve::Nurbs(_) => {
                intersection_samples(curve, t0, t1, options)
            }
        };
        let mut samples = vec![vertex_index[&edge.start()]];
        for t in inner {
            mesh.positions.push(curve.point(t));
            samples.push((mesh.positions.len() - 1) as u32);
        }
        samples.push(vertex_index[&edge.end()]);
        edge_samples.insert(e, samples);
    }
    let mut faces = Vec::new();
    for f in body.face_ids() {
        let triangles = face_triangles(body, f, &mut mesh.positions, &edge_samples, options)?;
        let start = mesh.triangles.len();
        mesh.triangles.extend(triangles);
        faces.push((f, start..mesh.triangles.len()));
    }
    Ok(MeshParts {
        mesh,
        faces,
        edges: edge_samples.into_iter().collect(),
    })
}

/// Parameters strictly inside `(t0, t1)` at which to sample a traced
/// or spline curve. Each of its own pieces is halved until every chord
/// keeps within the chord tolerance of the curve, at a quarter, half and
/// three quarters along it, and turns through no more than the greatest
/// angle allowed. Worked out from each piece's ends alone, as it once
/// was, a piece that turns one way and back again was given one chord,
/// and one that bends harder at its middle than at its ends too few: a
/// spline cup's seam was meshed four times the tolerance off.
fn intersection_samples(
    curve: &mogambo_geometry::Curve,
    t0: f64,
    t1: f64,
    o: &MeshOptions,
) -> Vec<f64> {
    let mut cuts = vec![t0];
    cuts.extend(curve.breaks(t0, t1));
    cuts.push(t1);
    let most_turn = scalar::deg_to_rad(o.max_angle_deg.clamp(0.1, 90.0));
    let fits = |a: f64, b: f64| {
        let (pa, pb) = (curve.point(a), curve.point(b));
        let chord = pb - pa;
        let length2 = chord.dot(chord);
        let off = |t: f64| {
            let q = curve.point(t) - pa;
            let along = if length2 > 0.0 {
                (q.dot(chord) / length2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (q - chord * along).norm()
        };
        let sag = [0.25, 0.5, 0.75]
            .into_iter()
            .map(|f| off(a + (b - a) * f))
            .fold(0.0, f64::max);
        let turn = match (
            curve.derivatives(a).first.normalized(),
            curve.derivatives(b).first.normalized(),
        ) {
            (Some(x), Some(y)) => scalar::acos(x.dot(y).clamp(-1.0, 1.0)),
            _ => 0.0,
        };
        sag <= o.chord && turn <= most_turn
    };
    let mut out = Vec::new();
    for (i, w) in cuts.windows(2).enumerate() {
        if i > 0 {
            out.push(w[0]);
        }
        // Halved at most twenty times: a million chords to a piece.
        let mut stack = vec![(w[0], w[1], 0u32)];
        let mut piece = Vec::new();
        while let Some((a, b, depth)) = stack.pop() {
            if depth >= 20 || fits(a, b) {
                piece.push(b);
                continue;
            }
            let m = 0.5 * (a + b);
            stack.push((m, b, depth + 1));
            stack.push((a, m, depth + 1));
        }
        // The end of each chord but the piece's own end.
        piece.pop();
        out.extend(piece);
    }
    out
}

/// The number of chords for a sweep of `sweep` radians at radius `r`.
fn segments(sweep: f64, r: f64, o: &MeshOptions) -> usize {
    let by_angle = scalar::deg_to_rad(o.max_angle_deg.clamp(0.1, 90.0));
    let by_chord = if o.chord > 0.0 && o.chord < r {
        2.0 * scalar::acos(1.0 - o.chord / r)
    } else {
        by_angle
    };
    let step = by_angle.min(by_chord);
    ((sweep.abs() / step).ceil() as usize).clamp(1, 100_000)
}

fn face_triangles(
    body: &Body,
    f: FaceId,
    positions: &mut Vec<Point3>,
    edge_samples: &BTreeMap<EdgeId, Vec<u32>>,
    options: &MeshOptions,
) -> Result<Vec<[u32; 3]>, MeshError> {
    let face = body.face(f);
    let surface = body.surface(face.surface());
    let name = || body.names().text(face.name()).to_owned();
    let fail = || MeshError::Triangulation(name());

    // Loops as sequences of mesh indices, each point once.
    let loops: Vec<Vec<u32>> = face
        .loops()
        .iter()
        .map(|&l| {
            let mut ring = Vec::new();
            for &c in body.loop_(l).coedges() {
                let coedge = body.coedge(c);
                let s = &edge_samples[&coedge.edge()];
                match coedge.sense() {
                    Sense::Same => ring.extend(&s[..s.len() - 1]),
                    Sense::Reversed => ring.extend(s[1..].iter().rev()),
                }
            }
            ring
        })
        .collect();

    // Scale of the parameters, so that the plane they span is roughly the
    // surface unrolled, and the radii that set how finely to sample it.
    let (su, sv, radii) = match surface {
        Surface::Plane(_) => (1.0, 1.0, None),
        Surface::Cylinder(c) => (c.radius(), 1.0, None),
        Surface::Cone(c) => {
            // Unroll at the mean distance from the axis of the boundary.
            let mut sum = 0.0;
            let mut count = 0.0;
            for p in loops.iter().flatten() {
                let [a, b, _] = c.frame().to_local(positions[*p as usize]);
                sum += scalar::sqrt(a * a + b * b);
                count += 1.0;
            }
            ((sum / count).max(c.radius().abs()).max(1e-9), 1.0, None)
        }
        Surface::Sphere(sp) => (sp.radius(), sp.radius(), Some((sp.radius(), sp.radius()))),
        Surface::Torus(t) => {
            let outer = t.major_radius() + t.minor_radius();
            (outer, t.minor_radius(), Some((outer, t.minor_radius())))
        }
        Surface::Nurbs(n) => {
            // The fastest the surface moves, so that drawn distances are
            // never shorter than true ones, and the tightest bend, which
            // sets how finely to sample: both over a grid of points.
            let ((u0, u1), (v0, v1)) = n.domain();
            // The bend each way apart: a surface turned from a tightly
            // curving profile bends tightly along the profile and gently
            // round the axis, and a grid as fine round the axis as along
            // the profile is all the points of the one times those of the
            // other for nothing.
            let (mut su, mut sv, mut bend_u, mut bend_v): (f64, f64, f64, f64) =
                (0.0, 0.0, 0.0, 0.0);
            for i in 0..=8 {
                for j in 0..=8 {
                    let d = n.derivatives(
                        u0 + (u1 - u0) * f64::from(i) / 8.0,
                        v0 + (v1 - v0) * f64::from(j) / 8.0,
                    );
                    let normal =
                        d.du.cross(d.dv)
                            .normalized()
                            .unwrap_or(mogambo_math::Vec3::ZERO);
                    let (lu, lv) = (d.du.norm(), d.dv.norm());
                    su = su.max(lu);
                    sv = sv.max(lv);
                    // Not where one direction has shrunk to nothing beside
                    // the other, as at the point of a dome: there these
                    // are a rounding over a rounding, and would ask for a
                    // sampling without end.
                    if lu > 1e-6 * lv && lv > 1e-6 * lu {
                        // A twist bends a cell's diagonal, and so counts
                        // both ways.
                        let twist = normal.dot(d.duv).abs() / (lu * lv);
                        bend_u = bend_u.max(normal.dot(d.duu).abs() / (lu * lu)).max(twist);
                        bend_v = bend_v.max(normal.dot(d.dvv).abs() / (lv * lv)).max(twist);
                    }
                }
            }
            let size = su.max(sv) * (u1 - u0).max(v1 - v0);
            let radius = |bend: f64| {
                if bend > 0.0 {
                    (1.0 / bend).min(size)
                } else {
                    size
                }
                .max(1e-9)
            };
            (
                su.max(1e-9),
                sv.max(1e-9),
                Some((-radius(bend_u), -radius(bend_v))),
            )
        }
    };
    // Cylinders and cones curve only around their axis. A face bounded by
    // generators and circles across the axis is meshed well from its
    // boundary alone; one bounded by anything else, such as the ellipse of
    // an oblique cut, needs points inside too, or its triangles would
    // span the curve and cut through the solid.
    let slanted = |curve: &mogambo_geometry::Curve, axis: &mogambo_math::Frame3| match curve {
        mogambo_geometry::Curve::Line(_) => false,
        mogambo_geometry::Curve::Circle(k) => {
            let [x, y, _] = axis.to_local(k.frame().origin());
            k.frame().z().cross(axis.z()).norm() > 1e-9
                || scalar::sqrt(x * x + y * y) > res_of(body)
        }
        mogambo_geometry::Curve::Ellipse(_)
        | mogambo_geometry::Curve::Intersection(_)
        | mogambo_geometry::Curve::Nurbs(_) => true,
    };
    let curves = || {
        face.loops()
            .iter()
            .flat_map(|&l| body.loop_(l).coedges().iter())
            .map(|&c| body.curve(body.edge(body.coedge(c).edge()).curve()))
    };
    let radii = match surface {
        Surface::Cylinder(c) if curves().any(|k| slanted(k, c.frame())) => Some((c.radius(), 0.0)),
        Surface::Cone(c) if curves().any(|k| slanted(k, c.frame())) => {
            let mut most: f64 = 0.0;
            for p in loops.iter().flatten() {
                let [a, b, _] = c.frame().to_local(positions[*p as usize]);
                most = most.max(scalar::sqrt(a * a + b * b));
            }
            Some((most.max(su), 0.0))
        }
        _ => radii,
    };
    // Mirror faces that point against their surface, so that every loop
    // runs anticlockwise round the region in the plane.
    let flip = match face.sense() {
        Sense::Same => 1.0,
        Sense::Reversed => -1.0,
    };
    let (up, vp) = (surface.u_period(), surface.v_period());
    let res = body.tolerance().resolution();
    let is_pole = |p: Point3| {
        let (u, v) = surface.closest_parameters(p);
        surface.derivatives(u, v).du.norm() <= res
    };
    let mut points: Vec<[f64; 2]> = Vec::new();
    let mut ids: Vec<u32> = Vec::new();
    let mut rings: Vec<Vec<usize>> = Vec::new();
    let mut reference: Option<(f64, f64)> = None;
    let push = |points: &mut Vec<[f64; 2]>,
                ids: &mut Vec<u32>,
                local: &mut Vec<usize>,
                uv: (f64, f64),
                id: u32| {
        let q = [uv.0 * su, uv.1 * sv * flip];
        // A pole met with no jump adds the same point twice.
        if local
            .last()
            .is_some_and(|&k| points[k] == q && ids[k] == id)
        {
            return;
        }
        points.push(q);
        ids.push(id);
        local.push(points.len() - 1);
    };
    for ring in &loops {
        let mut local = Vec::new();
        let poles: Vec<usize> = (0..ring.len())
            .filter(|&k| is_pole(positions[ring[k] as usize]))
            .collect();
        // Each point of a ring is gone on to from the one before it, as
        // the drawing of a face places them (record 0025): the nearest
        // place on the whole surface may be across a fold from the ring,
        // and a ring with one point there does not close round its face.
        let uv_of = |p: u32, near: (f64, f64)| {
            let (u, v) = surface.closest_parameters_near(positions[p as usize], near, res);
            (unwrap(u, near.0, up), unwrap(v, near.1, vp))
        };
        if poles.is_empty() {
            let first = surface.closest_parameters(positions[ring[0] as usize]);
            let start = uv_of(ring[0], reference.unwrap_or(first));
            reference.get_or_insert(start);
            let mut here = start;
            for &p in ring {
                here = uv_of(p, here);
                push(&mut points, &mut ids, &mut local, here, p);
            }
            // The loop must close in the parameter plane.
            let back = uv_of(ring[0], here);
            let closes = |a: f64, b: f64| (a - b).abs() <= 1e-9 * (1.0 + a.abs());
            if !(closes(back.0, start.0) && closes(back.1, start.1)) {
                return Err(fail());
            }
        } else {
            // At a pole `u` is undefined: the loop jumps along the pole's
            // line, and each stretch between poles is placed as in mass
            // properties: with two, the stretch running up `v` lies within a
            // turn beyond the one running down, on the side the face's
            // orientation puts its region.
            // Two stretches are placed a turn apart only on a surface that
            // closes on itself. On one that does not, as half a turn of a
            // freeform surface of revolution, each lies where it is.
            if poles.len() > 2 {
                return Err(fail());
            }
            let n = ring.len();
            let sections: Vec<Vec<u32>> = (0..poles.len())
                .map(|i| {
                    let next = poles.get(i + 1).copied().unwrap_or(poles[0] + n);
                    (poles[i] + 1..next).map(|k| ring[k % n]).collect()
                })
                .collect();
            if sections.iter().any(Vec::is_empty) {
                return Err(fail());
            }
            let mut placed: Vec<Vec<(f64, f64)>> = Vec::new();
            for (i, sec) in sections.iter().enumerate() {
                let raw = surface.closest_parameters(positions[sec[0] as usize]);
                let mut start = match (i, reference) {
                    (0, Some(r)) => (unwrap(raw.0, r.0, up), raw.1),
                    (0, None) => raw,
                    _ => (unwrap(raw.0, placed[0][0].0, up), raw.1),
                };
                if let (1, Some(tau)) = (i, up) {
                    let rise = |s: &[(f64, f64)]| s.last().map_or(0.0, |l| l.1 - s[0].1);
                    let first_rise = rise(&placed[0]);
                    let want = flip * if first_rise > 0.0 { -1.0 } else { 1.0 };
                    let base = placed[0][0].0;
                    // Past the first by more than nothing and at most a
                    // turn, the way wanted.
                    let gap = (start.0 - base) * want;
                    start.0 = base + want * (tau - scalar::raised_to(-gap, 0.0, tau));
                }
                reference.get_or_insert(start);
                let mut here = start;
                let mut row = Vec::with_capacity(sec.len());
                for &p in sec {
                    here = uv_of(p, here);
                    row.push(here);
                }
                placed.push(row);
            }
            if let (2, Some(tau)) = (placed.len(), up) {
                // The rule above can be fooled when a stretch runs along the
                // seam; the placement that matters is the one enclosing a
                // region the right way round, the smallest such.
                let pole_v = |i: usize| {
                    surface
                        .closest_parameters(positions[ring[poles[i]] as usize])
                        .1
                };
                let (pv0, pv1) = (pole_v(0), pole_v(1));
                let area_with = |shift: f64| {
                    let mut poly: Vec<(f64, f64)> = vec![(placed[0][0].0, pv0)];
                    poly.extend(placed[0].iter().copied());
                    poly.push((placed[0][placed[0].len() - 1].0, pv1));
                    poly.push((placed[1][0].0 + shift, pv1));
                    poly.extend(placed[1].iter().map(|&(u, v)| (u + shift, v)));
                    poly.push((placed[1][placed[1].len() - 1].0 + shift, pv0));
                    let n = poly.len();
                    (0..n)
                        .map(|i| {
                            let (a, b) = (poly[i], poly[(i + 1) % n]);
                            a.0 * b.1 - a.1 * b.0
                        })
                        .sum::<f64>()
                        * flip
                };
                let best = (-2..=2)
                    .map(|m| f64::from(m) * tau)
                    .filter(|&s| area_with(s) > 1e-12 * tau)
                    .min_by(|&a, &b| area_with(a).total_cmp(&area_with(b)));
                if let Some(shift) = best {
                    for p in &mut placed[1] {
                        p.0 += shift;
                    }
                }
            }
            for (i, sec) in sections.iter().enumerate() {
                let pole = ring[poles[i]];
                let (_, pv) = surface.closest_parameters(positions[pole as usize]);
                let row = &placed[i];
                push(&mut points, &mut ids, &mut local, (row[0].0, pv), pole);
                for (k, &p) in sec.iter().enumerate() {
                    push(&mut points, &mut ids, &mut local, row[k], p);
                }
                let next = ring[poles[(i + 1) % poles.len()]];
                let (_, nv) = surface.closest_parameters(positions[next as usize]);
                push(
                    &mut points,
                    &mut ids,
                    &mut local,
                    (row[row.len() - 1].0, nv),
                    next,
                );
            }
            // The ring closes on itself: drop a repeated last point.
            if local.len() > 1 && points[local[0]] == points[local[local.len() - 1]] {
                local.pop();
            }
        }
        rings.push(local);
    }

    let area = |points: &[[f64; 2]], r: &[usize]| -> f64 {
        (0..r.len())
            .map(|i| {
                let (a, b) = (points[r[i]], points[r[(i + 1) % r.len()]]);
                a[0] * b[1] - a[1] * b[0]
            })
            .sum::<f64>()
            / 2.0
    };
    // On a closed surface a hole may have been drawn a period away from the
    // loop around it: move it within that loop's span.
    if let Some(tau) = up {
        let period = tau * su;
        let outer_span = rings
            .iter()
            .filter(|r| area(&points, r) > 0.0)
            .flat_map(|r| r.iter().map(|&k| points[k][0]))
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| {
                (lo.min(x), hi.max(x))
            });
        for r in &rings {
            if area(&points, r) > 0.0 || r.is_empty() || !(outer_span.1 - outer_span.0).is_finite()
            {
                continue;
            }
            let mean = r.iter().map(|&k| points[k][0]).sum::<f64>() / r.len() as f64;
            // Up into the outer loop's span if below it; down into it
            // if above, as far as stays in it.
            let up = scalar::raised_to(mean, outer_span.0, period);
            let down = outer_span.1 - scalar::raised_to(outer_span.1 - mean, 0.0, period);
            let placed = if mean < outer_span.0 {
                up
            } else if mean > outer_span.1 && down >= outer_span.0 {
                down
            } else if mean > outer_span.1 {
                up
            } else {
                mean
            };
            let shift = placed - mean;
            for &k in r {
                points[k][0] += shift;
            }
        }
    }
    let constrained = constrained_sides(rings.iter());
    let all_sides: Vec<([f64; 2], [f64; 2])> = rings
        .iter()
        .flat_map(|r| (0..r.len()).map(|i| (points[r[i]], points[r[(i + 1) % r.len()]])))
        .collect();
    let (outer, holes): (Vec<Vec<usize>>, Vec<Vec<usize>>) =
        rings.into_iter().partition(|r| area(&points, r) > 0.0);
    let [outer] = <[Vec<usize>; 1]>::try_from(outer).map_err(|_| fail())?;
    let ring = bridge(&points, outer, holes).ok_or_else(fail)?;
    let mut triangles = clip_ears(&points, ring).ok_or_else(fail)?;

    // Surfaces curved in both directions need points inside the face, on a
    // grid fine enough that every triangle stays within the chord
    // tolerance of the surface.
    if let Some((ru, rv)) = radii {
        // A grid cell's diagonal sags twice as far as its sides, so the
        // grid is spaced for half the chord tolerance.
        let fine = MeshOptions {
            chord: options.chord / 2.0,
            ..*options
        };
        // A negative radius marks a freeform surface: its cells are spaced
        // in true length for the radius of bend each way.
        let (gx, gy) = if ru < 0.0 {
            // By the chord alone. The angle a chord may turn through
            // keeps a circle's facets from showing; held to it, a bend
            // tighter than a millimetre, as at the turn of a bellows,
            // would set the spacing over the whole face at a fraction of
            // its radius, many millions of points for what the chord
            // tolerance meets with thousands.
            // And for eight times the chord: a start that has a point in
            // every bend, coarse enough to be cheap, which the rounds
            // below cut down to the chord where the surface asks for it
            // and nowhere else.
            let by_chord = MeshOptions {
                chord: 8.0 * options.chord,
                max_angle_deg: 90.0,
            };
            let h = |r: f64| TAU / segments(TAU, r, &by_chord) as f64 * r;
            // A grid fine enough everywhere for the tightest bend
            // anywhere is more than the rounds below can come to, since
            // they cut only where the surface asks. A face for which even
            // a quarter of that is past the most allowed is refused here,
            // before any point is placed, and not after millions.
            let full = MeshOptions {
                chord: 0.5 * options.chord,
                max_angle_deg: 90.0,
            };
            let at_most = |r: f64| TAU / segments(TAU, r, &full) as f64 * r;
            let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
            for p in &points {
                for k in 0..2 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            let everywhere = (hi[0] - lo[0]) / at_most(-ru) * (hi[1] - lo[1]) / at_most(-rv);
            if everywhere > 4.0 * MOST_POINTS {
                return Err(MeshError::TooFine(name(), everywhere as u64));
            }
            (h(-ru), h(-rv))
        } else {
            let step_u = TAU / segments(TAU, ru, &fine) as f64;
            let gx = step_u * su;
            // A radius of zero across means the surface is straight that
            // way: square cells are enough.
            let gy = if rv > 0.0 {
                TAU / segments(TAU, rv, &fine) as f64 * sv
            } else {
                gx
            };
            (gx, gy)
        };
        let margin = 0.3 * gx.min(gy);
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in &points {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        // Grid points are tested a row at a time: the boundary's crossings
        // of the row are found once, and only sides near the row are
        // measured against.
        let crossings = |y: f64| {
            let mut xs: Vec<f64> = all_sides
                .iter()
                .filter(|(a, b)| (a[1] > y) != (b[1] > y))
                .map(|&(a, b)| a[0] + (y - a[1]) * (b[0] - a[0]) / (b[1] - a[1]))
                .collect();
            xs.sort_by(f64::total_cmp);
            xs
        };
        // Inside if an odd number of crossings lie to the right.
        let inside =
            |xs: &[f64], q: [f64; 2]| (xs.len() - xs.partition_point(|&x| x <= q[0])) % 2 == 1;
        let sides_near = |y: f64| -> Vec<([f64; 2], [f64; 2])> {
            all_sides
                .iter()
                .filter(|(a, b)| a[1].min(b[1]) - margin <= y && y <= a[1].max(b[1]) + margin)
                .copied()
                .collect()
        };
        let near_boundary = |near: &[([f64; 2], [f64; 2])], q: [f64; 2]| {
            near.iter().any(|&(a, b)| {
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let len2 = dx * dx + dy * dy;
                let t = if len2 == 0.0 {
                    0.0
                } else {
                    (((q[0] - a[0]) * dx + (q[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
                };
                let (ex, ey) = (a[0] + t * dx - q[0], a[1] + t * dy - q[1]);
                ex * ex + ey * ey < margin * margin
            })
        };
        let (cols, rows) = ((hi[0] - lo[0]) / gx, (hi[1] - lo[1]) / gy);
        if cols * rows > MOST_POINTS {
            return Err(MeshError::TooFine(name(), (cols * rows) as u64));
        }
        let (cols, rows) = (cols.ceil() as usize, rows.ceil() as usize);
        // Each triangle by its sides, so that a point can be found by
        // walking from the last one placed rather than by searching all.
        // Only ever looked up, never walked in order, so a hash map keeps
        // the result independent of its order.
        let mut sides: HashMap<(usize, usize), usize> = HashMap::with_capacity(6 * points.len());
        let register = |sides: &mut HashMap<(usize, usize), usize>, t: usize, tri: [usize; 3]| {
            for k in 0..3 {
                sides.insert((tri[k], tri[(k + 1) % 3]), t);
            }
        };
        for (t, &tri) in triangles.iter().enumerate() {
            register(&mut sides, t, tri);
        }
        // A triangle near each cell of a coarse grid, to start walks from
        // when the walk from the last point is blocked by the boundary.
        let hints_n = ((triangles.len() as f64).sqrt().ceil() as usize).clamp(1, 256);
        let hint_cell = |q: [f64; 2]| {
            let at = |k: usize| {
                let x = ((q[k] - lo[k]) / (hi[k] - lo[k]) * hints_n as f64).floor();
                if x.is_nan() || x < 0.0 {
                    0
                } else {
                    (x as usize).min(hints_n - 1)
                }
            };
            at(1) * hints_n + at(0)
        };
        let mut hints = vec![usize::MAX; hints_n * hints_n];
        let centroid = |points: &[[f64; 2]], tri: [usize; 3]| {
            [
                (points[tri[0]][0] + points[tri[1]][0] + points[tri[2]][0]) / 3.0,
                (points[tri[0]][1] + points[tri[1]][1] + points[tri[2]][1]) / 3.0,
            ]
        };
        for (t, &tri) in triangles.iter().enumerate() {
            let c = hint_cell(centroid(&points, tri));
            if hints[c] == usize::MAX {
                hints[c] = t;
            }
        }
        // The grid's points inside the face, clear of its boundary.
        let mut wanted = Vec::new();
        for j in 1..rows {
            let y = lo[1] + (hi[1] - lo[1]) * j as f64 / rows as f64;
            let xs = crossings(y);
            let near = sides_near(y);
            for i in 1..cols {
                let q = [lo[0] + (hi[0] - lo[0]) * i as f64 / cols as f64, y];
                if inside(&xs, q) && !near_boundary(&near, q) {
                    wanted.push((q, usize::MAX));
                }
            }
        }
        // Then, a round at a time, the middle of each triangle that is
        // further from the surface there than the chord tolerance. The
        // grid's spacing is worked out from how tightly the surface bends
        // at a few places, and where it bends harder between them, as at
        // the lip of a cup that folds back, the grid is too coarse; those
        // triangles are cut until they keep to the surface. Twelve rounds
        // at most, each at most doubling the points where it cuts, and
        // none once a round puts nothing in.
        let mut last = 0;
        let mut round = 0;
        // Triangles found to keep to the chord, by their corners: one a
        // round left alone is not looked at again.
        let mut kept: std::collections::HashSet<[usize; 3]> = std::collections::HashSet::new();
        while !wanted.is_empty() {
            let before = points.len();
            for &(q, from) in &wanted {
                // From the triangle the point was asked for by, which is
                // where it is or beside it; a grid point from the last
                // point placed.
                let start = if from == usize::MAX { last } else { from };
                let Some((t, on)) =
                    locate(&points, &triangles, &sides, [start, hints[hint_cell(q)]], q)
                else {
                    continue;
                };
                let (u, v) = (q[0] / su, q[1] / (sv * flip));
                let k = points.len();
                match on[..] {
                    [] => {
                        let [a, b, c] = triangles[t];
                        let n = triangles.len();
                        triangles[t] = [a, b, k];
                        triangles.push([b, c, k]);
                        triangles.push([c, a, k]);
                        for x in [t, n, n + 1] {
                            register(&mut sides, x, triangles[x]);
                        }
                        points.push(q);
                        legalize(
                            &points,
                            &mut triangles,
                            &mut sides,
                            &constrained,
                            vec![(a, b), (b, c), (c, a)],
                        );
                    }
                    [side] => {
                        // On a side shared with another triangle: split both.
                        let tri = triangles[t];
                        let (a, b, c) = (tri[side], tri[(side + 1) % 3], tri[(side + 2) % 3]);
                        let Some(&other) = sides.get(&(b, a)) else {
                            continue;
                        };
                        let ot = triangles[other];
                        let m = (0..3)
                            .find(|&m| ot[m] == b)
                            .expect("a side of the triangle");
                        let d = ot[(m + 2) % 3];
                        let n = triangles.len();
                        triangles[t] = [a, k, c];
                        triangles.push([k, b, c]);
                        triangles[other] = [b, k, d];
                        triangles.push([k, a, d]);
                        sides.remove(&(a, b));
                        sides.remove(&(b, a));
                        for x in [t, n, other, n + 1] {
                            register(&mut sides, x, triangles[x]);
                        }
                        points.push(q);
                        legalize(
                            &points,
                            &mut triangles,
                            &mut sides,
                            &constrained,
                            vec![(c, a), (b, c), (d, b), (a, d)],
                        );
                    }
                    // On a corner: already a point there.
                    _ => continue,
                }
                last = t;
                hints[hint_cell(q)] = t;
                positions.push(surface.point(u, v));
                ids.push((positions.len() - 1) as u32);
            }
            round += 1;
            // Nothing put in: what is left asked for points on the face's
            // own boundary, which its edges' sampling has already kept to
            // the chord.
            if round > 12 || points.len() == before {
                break;
            }
            // At the middle of each side and of the triangle, the surface
            // against the flat triangle; where the worst is past the
            // chord, a point there. A side's middle is the same point
            // from both triangles that share it, and is put in once.
            let off = |q: [f64; 2], flat: Point3| {
                surface.point(q[0] / su, q[1] / (sv * flip)).distance(flat)
            };
            let half = |p: Point3, q: Point3| {
                Point3::new(0.5 * (p.x + q.x), 0.5 * (p.y + q.y), 0.5 * (p.z + q.z))
            };
            let middle = |p: [f64; 2], q: [f64; 2]| [0.5 * (p[0] + q[0]), 0.5 * (p[1] + q[1])];
            let mut fit = Vec::new();
            wanted = triangles
                .iter()
                .enumerate()
                .filter_map(|(t, &[a, b, c])| {
                    let mut corners = [a, b, c];
                    corners.sort_unstable();
                    if kept.contains(&corners) {
                        return None;
                    }
                    let [pa, pb, pc] = [a, b, c].map(|k| positions[ids[k] as usize]);
                    let centre = [
                        (points[a][0] + points[b][0] + points[c][0]) / 3.0,
                        (points[a][1] + points[b][1] + points[c][1]) / 3.0,
                    ];
                    let flat_centre = Point3::new(
                        (pa.x + pb.x + pc.x) / 3.0,
                        (pa.y + pb.y + pc.y) / 3.0,
                        (pa.z + pb.z + pc.z) / 3.0,
                    );
                    [
                        (centre, flat_centre),
                        (middle(points[a], points[b]), half(pa, pb)),
                        (middle(points[b], points[c]), half(pb, pc)),
                        (middle(points[c], points[a]), half(pc, pa)),
                    ]
                    .into_iter()
                    .map(|(q, flat)| (off(q, flat), q))
                    .max_by(|x, y| x.0.total_cmp(&y.0))
                    .filter(|&(d, _)| d > options.chord)
                    .map(|(_, q)| (q, t))
                    .or_else(|| {
                        fit.push(corners);
                        None
                    })
                })
                .collect();
            kept.extend(fit);
            wanted.sort_by(|x, y| x.0[0].total_cmp(&y.0[0]).then(x.0[1].total_cmp(&y.0[1])));
            wanted.dedup_by(|x, y| x.0 == y.0);
            if (points.len() + wanted.len()) as f64 > MOST_POINTS {
                return Err(MeshError::TooFine(
                    name(),
                    (points.len() + wanted.len()) as u64,
                ));
            }
        }
    }
    make_delaunay(&points, &mut triangles, &constrained);
    // Triangles along a pole's line have two corners at the pole; their two
    // real sides run along the same edge in opposite directions, so
    // dropping them leaves the mesh closed.
    Ok(triangles
        .into_iter()
        .map(|t| t.map(|i| ids[i]))
        .filter(|t| t[0] != t[1] && t[1] != t[2] && t[2] != t[0])
        .collect())
}

/// The triangle containing `q`, and the sides `q` lies on: found by
/// walking towards `q` from each triangle in `starts` in turn, across the
/// side `q` lies beyond, or by searching every triangle if every walk
/// meets the boundary or goes on too long. A point on a side shared by
/// two triangles is given to the first of them, whichever way it is found.
fn locate(
    points: &[[f64; 2]],
    triangles: &[[usize; 3]],
    sides: &HashMap<(usize, usize), usize>,
    starts: [usize; 2],
    q: [f64; 2],
) -> Option<(usize, Vec<usize>)> {
    let test = |tri: &[usize; 3]| {
        let (a, b, c) = (points[tri[0]], points[tri[1]], points[tri[2]]);
        let eps = scale(a, b, c);
        let o = [orient(a, b, q), orient(b, c, q), orient(c, a, q)];
        (o, eps)
    };
    let found = |t: usize, o: [f64; 3], eps: f64| {
        let on: Vec<usize> = (0..3).filter(|&k| o[k] <= eps).collect();
        if let [k] = on[..] {
            let tri = triangles[t];
            if let Some(&n) = sides.get(&(tri[(k + 1) % 3], tri[k]))
                && n < t
            {
                let (o2, eps2) = test(&triangles[n]);
                if o2.iter().all(|&x| x >= -eps2) {
                    return (n, (0..3).filter(|&k| o2[k] <= eps2).collect());
                }
            }
        }
        (t, on)
    };
    for start in starts {
        if start >= triangles.len() {
            continue;
        }
        let mut t = start;
        for _ in 0..4 * triangles.len().min(4096) + 16 {
            let tri = &triangles[t];
            let (o, eps) = test(tri);
            if o.iter().all(|&x| x >= -eps) {
                return Some(found(t, o, eps));
            }
            // Cross a side `q` lies beyond, preferring one inside the face.
            let next = (0..3)
                .filter(|&k| o[k] < -eps)
                .find_map(|k| sides.get(&(tri[(k + 1) % 3], tri[k])).copied());
            match next {
                Some(n) => t = n,
                None => break,
            }
        }
    }
    triangles.iter().enumerate().find_map(|(t, tri)| {
        let (o, eps) = test(tri);
        if o.iter().any(|&x| x < -eps) {
            return None;
        }
        Some((t, (0..3).filter(|&k| o[k] <= eps).collect()))
    })
}

fn res_of(body: &Body) -> f64 {
    body.tolerance().resolution()
}

fn unwrap(raw: f64, previous: f64, period: Option<f64>) -> f64 {
    match period {
        Some(p) => raw + p * ((previous - raw) / p).round(),
        None => raw,
    }
}

fn orient(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn scale(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    let d = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).abs() + (p[1] - q[1]).abs();
    let s = d(a, b).max(d(b, c)).max(d(c, a));
    s * s * 1e-12
}

/// True if `p` lies inside or on the triangle `abc` (anticlockwise).
fn in_triangle(p: [f64; 2], a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> bool {
    let eps = -scale(a, b, c);
    orient(a, b, p) >= eps && orient(b, c, p) >= eps && orient(c, a, p) >= eps
}

fn constrained_sides<'a>(rings: impl Iterator<Item = &'a Vec<usize>>) -> Vec<(usize, usize)> {
    let mut sides = Vec::new();
    for r in rings {
        for i in 0..r.len() {
            let (a, b) = (r[i], r[(i + 1) % r.len()]);
            sides.push((a.min(b), a.max(b)));
        }
    }
    sides.sort_unstable();
    sides
}

/// Joins each hole to the outer ring by a pair of coincident cuts, giving
/// one ring that ear clipping can handle (Eberly's method).
fn bridge(
    points: &[[f64; 2]],
    outer: Vec<usize>,
    mut holes: Vec<Vec<usize>>,
) -> Option<Vec<usize>> {
    let max_x = |r: &Vec<usize>| {
        r.iter()
            .enumerate()
            .fold((0, f64::NEG_INFINITY), |best, (k, &i)| {
                if points[i][0] > best.1 {
                    (k, points[i][0])
                } else {
                    best
                }
            })
    };
    // Rightmost holes first, so each cut meets the ring as it stands.
    holes.sort_by(|a, b| max_x(b).1.total_cmp(&max_x(a).1));
    let mut ring = outer;
    for hole in holes {
        let (mk, _) = max_x(&hole);
        let m = points[hole[mk]];
        // Cast a ray towards +x and find the nearest side it hits.
        let mut best: Option<(f64, usize)> = None;
        for k in 0..ring.len() {
            let (a, b) = (points[ring[k]], points[ring[(k + 1) % ring.len()]]);
            if (a[1] - m[1]) * (b[1] - m[1]) > 0.0 || a[1] == b[1] {
                continue;
            }
            let x = a[0] + (m[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
            if x < m[0] {
                continue;
            }
            // Of the side's ends, the one further right is visible unless
            // something is in the way.
            let end = if a[0] > b[0] { k } else { (k + 1) % ring.len() };
            if best.is_none_or(|(bx, _)| x < bx) {
                best = Some((x, end));
            }
        }
        let (ix, mut pk) = best?;
        let i = [ix, m[1]];
        let p = points[ring[pk]];
        if p != i {
            // A reflex vertex inside the triangle M, I, P would block the
            // cut; take the one at the smallest angle to the ray.
            let mut best_angle = f64::INFINITY;
            let (t0, t1, t2) = if orient(m, i, p) > 0.0 {
                (m, i, p)
            } else {
                (m, p, i)
            };
            for k in 0..ring.len() {
                let q = points[ring[k]];
                if k == pk || q == p {
                    continue;
                }
                let prev = points[ring[(k + ring.len() - 1) % ring.len()]];
                let next = points[ring[(k + 1) % ring.len()]];
                let reflex = orient(prev, q, next) <= 0.0;
                if reflex && in_triangle(q, t0, t1, t2) {
                    let angle = scalar::atan2((q[1] - m[1]).abs(), q[0] - m[0]);
                    if angle < best_angle {
                        best_angle = angle;
                        pk = k;
                    }
                }
            }
        }
        // P may already be in the ring more than once, where earlier cuts
        // start; join at the copy whose interior angle faces M.
        let target = ring[pk];
        let n = ring.len();
        if let Some(k) = (0..n).find(|&k| {
            ring[k] == target
                && in_wedge(
                    points[ring[(k + n - 1) % n]],
                    points[target],
                    points[ring[(k + 1) % n]],
                    m,
                )
        }) {
            pk = k;
        }
        let mut merged = Vec::with_capacity(ring.len() + hole.len() + 2);
        merged.extend_from_slice(&ring[..=pk]);
        merged.extend(hole[mk..].iter().chain(&hole[..mk]));
        merged.push(hole[mk]);
        merged.extend_from_slice(&ring[pk..]);
        ring = merged;
    }
    Some(ring)
}

/// True if `q` lies strictly inside the interior angle at `p` of an
/// anticlockwise ring running `prev`, `p`, `next`.
fn in_wedge(prev: [f64; 2], p: [f64; 2], next: [f64; 2], q: [f64; 2]) -> bool {
    let cross = |a: [f64; 2], b: [f64; 2]| a[0] * b[1] - a[1] * b[0];
    let (a, b, d) = (
        [next[0] - p[0], next[1] - p[1]],
        [prev[0] - p[0], prev[1] - p[1]],
        [q[0] - p[0], q[1] - p[1]],
    );
    if cross(a, b) > 0.0 {
        cross(a, d) > 0.0 && cross(d, b) > 0.0
    } else {
        !(cross(b, d) >= 0.0 && cross(d, a) >= 0.0)
    }
}

/// The points of a ring in a grid of buckets, so that the points near a
/// triangle are found without visiting all of them. A point can appear in
/// the ring more than once, where holes are bridged in, so each keeps a
/// count of its uses still in the ring.
struct Buckets {
    lo: [f64; 2],
    size: [f64; 2],
    n: usize,
    cells: Vec<Vec<usize>>,
    uses: Vec<u32>,
}

impl Buckets {
    fn new(points: &[[f64; 2]], ring: &[usize]) -> Self {
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for &i in ring {
            for k in 0..2 {
                lo[k] = lo[k].min(points[i][k]);
                hi[k] = hi[k].max(points[i][k]);
            }
        }
        let n = ((ring.len() as f64).sqrt().ceil() as usize).clamp(1, 1024);
        let size = [
            ((hi[0] - lo[0]) / n as f64).max(f64::MIN_POSITIVE),
            ((hi[1] - lo[1]) / n as f64).max(f64::MIN_POSITIVE),
        ];
        let mut b = Self {
            lo,
            size,
            n,
            cells: vec![Vec::new(); n * n],
            uses: vec![0; points.len()],
        };
        for &i in ring {
            if b.uses[i] == 0 {
                let c = b.cell(points[i]);
                b.cells[c[1] * n + c[0]].push(i);
            }
            b.uses[i] += 1;
        }
        b
    }

    fn cell(&self, p: [f64; 2]) -> [usize; 2] {
        let at = |k: usize| {
            let x = ((p[k] - self.lo[k]) / self.size[k]).floor();
            if x.is_nan() || x < 0.0 {
                0
            } else {
                (x as usize).min(self.n - 1)
            }
        };
        [at(0), at(1)]
    }

    /// Whether any point still in the ring satisfies `test`, among those
    /// in the box from `lo` to `hi`.
    fn any(&self, lo: [f64; 2], hi: [f64; 2], mut test: impl FnMut(usize) -> bool) -> bool {
        let (a, b) = (self.cell(lo), self.cell(hi));
        for y in a[1]..=b[1] {
            for x in a[0]..=b[0] {
                if self.cells[y * self.n + x]
                    .iter()
                    .any(|&j| self.uses[j] > 0 && test(j))
                {
                    return true;
                }
            }
        }
        false
    }
}

/// Cuts an anticlockwise ring into triangles.
fn clip_ears(points: &[[f64; 2]], mut ring: Vec<usize>) -> Option<Vec<[usize; 3]>> {
    let mut triangles = Vec::with_capacity(ring.len());
    let mut buckets = Buckets::new(points, &ring);
    let mut start = 0;
    while ring.len() > 3 {
        let n = ring.len();
        let mut found = None;
        for step in 0..n {
            let k = (start + step) % n;
            let (ia, ib, ic) = (ring[(k + n - 1) % n], ring[k], ring[(k + 1) % n]);
            let (a, b, c) = (points[ia], points[ib], points[ic]);
            if orient(a, b, c) <= scale(a, b, c) {
                continue;
            }
            let lo = [a[0].min(b[0]).min(c[0]), a[1].min(b[1]).min(c[1])];
            let hi = [a[0].max(b[0]).max(c[0]), a[1].max(b[1]).max(c[1])];
            let blocked = buckets.any(lo, hi, |j| {
                j != ia
                    && j != ib
                    && j != ic
                    && points[j] != a
                    && points[j] != b
                    && points[j] != c
                    && in_triangle(points[j], a, b, c)
            });
            if !blocked {
                found = Some(k);
                break;
            }
        }
        let k = found?;
        triangles.push([ring[(k + n - 1) % n], ring[k], ring[(k + 1) % n]]);
        buckets.uses[ring[k]] -= 1;
        ring.remove(k);
        start = if k == 0 { 0 } else { k - 1 };
    }
    if ring.len() == 3 {
        let (a, b, c) = (points[ring[0]], points[ring[1]], points[ring[2]]);
        if orient(a, b, c) > 0.0 {
            triangles.push([ring[0], ring[1], ring[2]]);
        } else {
            return None;
        }
    }
    Some(triangles)
}

/// Restores the Delaunay property around a point just inserted, by
/// flipping each side opposite it whose far corner lies inside the
/// circle through the side and the point (Lawson). `stack` holds those
/// sides, each directed as its triangle with the new point runs.
fn legalize(
    points: &[[f64; 2]],
    triangles: &mut [[usize; 3]],
    sides: &mut HashMap<(usize, usize), usize>,
    constrained: &[(usize, usize)],
    mut stack: Vec<(usize, usize)>,
) {
    let mut budget = 64 * stack.len() + 4096;
    while let Some((a, b)) = stack.pop() {
        if budget == 0 {
            return;
        }
        budget -= 1;
        if constrained.binary_search(&(a.min(b), a.max(b))).is_ok() {
            continue;
        }
        let (Some(&t), Some(&u)) = (sides.get(&(a, b)), sides.get(&(b, a))) else {
            continue;
        };
        let c = triangles[t]
            .into_iter()
            .find(|&v| v != a && v != b)
            .expect("a triangle has three corners");
        let d = triangles[u]
            .into_iter()
            .find(|&v| v != a && v != b)
            .expect("a triangle has three corners");
        let (pa, pb, pc, pd) = (points[a], points[b], points[c], points[d]);
        if !in_circle(pa, pb, pc, pd) {
            continue;
        }
        if orient(pa, pd, pc) <= scale(pa, pd, pc) || orient(pd, pb, pc) <= scale(pd, pb, pc) {
            continue;
        }
        triangles[t] = [a, d, c];
        triangles[u] = [d, b, c];
        sides.remove(&(a, b));
        sides.remove(&(b, a));
        for x in [t, u] {
            let tri = triangles[x];
            for k in 0..3 {
                sides.insert((tri[k], tri[(k + 1) % 3]), x);
            }
        }
        stack.push((a, d));
        stack.push((d, b));
    }
}

/// True if `d` lies strictly inside the circle through `a`, `b`, `c`
/// (anticlockwise).
fn in_circle(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let [ax, ay] = [a[0] - d[0], a[1] - d[1]];
    let [bx, by] = [b[0] - d[0], b[1] - d[1]];
    let [cx, cy] = [c[0] - d[0], c[1] - d[1]];
    let det = (ax * ax + ay * ay) * (bx * cy - cx * by) - (bx * bx + by * by) * (ax * cy - cx * ay)
        + (cx * cx + cy * cy) * (ax * by - bx * ay);
    // A relative margin, so that points on one circle, as on an arc, are
    // never flipped back and forth.
    let l = (ax * ax + ay * ay)
        .max(bx * bx + by * by)
        .max(cx * cx + cy * cy);
    det > l * l * 1e-10
}

/// Flips sides that are not on the boundary until every triangle's
/// circumcircle is empty of the points across its sides (Lawson).
fn make_delaunay(
    points: &[[f64; 2]],
    triangles: &mut [[usize; 3]],
    constrained: &[(usize, usize)],
) {
    let key = |a: usize, b: usize| (a.min(b), a.max(b));
    let mut sides: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
    for (t, tri) in triangles.iter().enumerate() {
        for k in 0..3 {
            sides
                .entry(key(tri[k], tri[(k + 1) % 3]))
                .or_default()
                .push(t);
        }
    }
    let mut stack: Vec<(usize, usize)> = sides.keys().rev().copied().collect();
    // Each flip makes the triangulation strictly more Delaunay, so this
    // terminates; the cap only guards against rounding.
    let mut budget = 64 * triangles.len() * triangles.len() + 64;
    while let Some(side) = stack.pop() {
        if budget == 0 {
            return;
        }
        budget -= 1;
        if constrained.binary_search(&side).is_ok() {
            continue;
        }
        let Some(uses) = sides.get(&side) else {
            continue;
        };
        let [t, u] = uses[..] else {
            continue;
        };
        // Orient so that t = (a, b, c) and u = (b, a, d).
        let k = (0..3)
            .find(|&k| key(triangles[t][k], triangles[t][(k + 1) % 3]) == side)
            .expect("the side is in the triangle");
        let (a, b, c) = (
            triangles[t][k],
            triangles[t][(k + 1) % 3],
            triangles[t][(k + 2) % 3],
        );
        let d = triangles[u]
            .into_iter()
            .find(|&v| v != a && v != b)
            .expect("a triangle has three corners");
        let (pa, pb, pc, pd) = (points[a], points[b], points[c], points[d]);
        if !in_circle(pa, pb, pc, pd) {
            continue;
        }
        // The flip must leave two triangles of positive area.
        if orient(pa, pd, pc) <= scale(pa, pd, pc) || orient(pd, pb, pc) <= scale(pd, pb, pc) {
            continue;
        }
        triangles[t] = [a, d, c];
        triangles[u] = [d, b, c];
        sides.remove(&side);
        sides.insert(key(c, d), vec![t, u]);
        for (edge, from, to) in [(key(a, d), u, t), (key(b, c), t, u)] {
            if let Some(list) = sides.get_mut(&edge) {
                for x in list.iter_mut() {
                    if *x == from {
                        *x = to;
                    }
                }
            }
        }
        stack.extend([key(a, d), key(d, b), key(b, c), key(c, a)]);
    }
}
