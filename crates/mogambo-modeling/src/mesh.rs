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
use std::collections::BTreeMap;

use mogambo_geometry::Surface;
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
    /// The face lies on a surface that needs interior points, which are not
    /// built yet. Carries the face's name.
    UnsupportedSurface(String),
    /// The face's boundary could not be triangulated. Carries the face's
    /// name.
    Triangulation(String),
    /// The face ends in a point, such as a cone's tip, which cannot be
    /// meshed yet. Carries the face's name.
    Pole(String),
}

impl fmt::Display for MeshError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotSolid => f.write_str("only a solid can be meshed"),
            Self::UnsupportedSurface(face) => write!(
                f,
                "face {face} lies on a sphere or torus, which cannot be meshed yet"
            ),
            Self::Triangulation(face) => write!(f, "face {face} could not be triangulated"),
            Self::Pole(face) => write!(
                f,
                "face {face} ends in a point, such as a cone's tip, which cannot be meshed yet"
            ),
        }
    }
}

impl std::error::Error for MeshError {}

/// Meshes a solid.
pub fn tessellate(body: &Body, options: &MeshOptions) -> Result<Mesh, MeshError> {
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
        let n = match curve {
            mogambo_geometry::Curve::Line(_) => 1,
            mogambo_geometry::Curve::Circle(c) => segments(t1 - t0, c.radius(), options),
            mogambo_geometry::Curve::Ellipse(el) => {
                // The tightest bend of an ellipse has radius b²/a.
                let r = el.minor_radius() * el.minor_radius() / el.major_radius();
                segments(t1 - t0, r, options)
            }
        };
        let mut samples = vec![vertex_index[&edge.start()]];
        for k in 1..n {
            let t = t0 + (t1 - t0) * k as f64 / n as f64;
            mesh.positions.push(curve.point(t));
            samples.push((mesh.positions.len() - 1) as u32);
        }
        samples.push(vertex_index[&edge.end()]);
        edge_samples.insert(e, samples);
    }
    for f in body.face_ids() {
        let triangles = face_triangles(body, f, &mesh.positions, &edge_samples)?;
        mesh.triangles.extend(triangles);
    }
    Ok(mesh)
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
    positions: &[Point3],
    edge_samples: &BTreeMap<EdgeId, Vec<u32>>,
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

    // A point where the surface's `u` is undefined cannot be unrolled.
    let res = body.tolerance().resolution();
    for p in loops.iter().flatten() {
        let (u, v) = surface.closest_parameters(positions[*p as usize]);
        if surface.derivatives(u, v).du.norm() <= res {
            return Err(MeshError::Pole(name()));
        }
    }

    // Scale of the parameters, so that the plane they span is the surface
    // unrolled.
    let (su, sv) = match surface {
        Surface::Plane(_) => (1.0, 1.0),
        Surface::Cylinder(c) => (c.radius(), 1.0),
        Surface::Cone(c) => {
            // Unroll at the mean distance from the axis of the boundary.
            let mut sum = 0.0;
            let mut count = 0.0;
            for p in loops.iter().flatten() {
                let [a, b, _] = c.frame().to_local(positions[*p as usize]);
                sum += scalar::sqrt(a * a + b * b);
                count += 1.0;
            }
            ((sum / count).max(c.radius().abs()).max(1e-9), 1.0)
        }
        Surface::Sphere(_) | Surface::Torus(_) => {
            return Err(MeshError::UnsupportedSurface(name()));
        }
    };
    // Mirror faces that point against their surface, so that every loop
    // runs anticlockwise round the region in the plane.
    let flip = match face.sense() {
        Sense::Same => 1.0,
        Sense::Reversed => -1.0,
    };
    let period = surface.u_period();
    let mut points: Vec<[f64; 2]> = Vec::new();
    let mut ids: Vec<u32> = Vec::new();
    let mut rings: Vec<Vec<usize>> = Vec::new();
    let mut u_ref: Option<f64> = None;
    for ring in &loops {
        let mut local = Vec::new();
        let mut prev_u: Option<f64> = None;
        let mut first_u = 0.0;
        for &p in ring {
            let (raw_u, v) = surface.closest_parameters(positions[p as usize]);
            let reference = prev_u.or(u_ref).unwrap_or(raw_u);
            let u = unwrap(raw_u, reference, period);
            if prev_u.is_none() {
                first_u = u;
            }
            prev_u = Some(u);
            u_ref.get_or_insert(u);
            points.push([u * su, v * sv * flip]);
            ids.push(p);
            local.push(points.len() - 1);
        }
        // The loop must close in the parameter plane.
        if let (Some(last), Some(&p0)) = (prev_u, ring.first()) {
            let (raw_u, _) = surface.closest_parameters(positions[p0 as usize]);
            if (unwrap(raw_u, last, period) - first_u).abs() > 1e-9 * (1.0 + first_u.abs()) {
                return Err(fail());
            }
        }
        rings.push(local);
    }

    let area = |r: &[usize]| -> f64 {
        (0..r.len())
            .map(|i| {
                let (a, b) = (points[r[i]], points[r[(i + 1) % r.len()]]);
                a[0] * b[1] - a[1] * b[0]
            })
            .sum::<f64>()
            / 2.0
    };
    let (outer, holes): (Vec<Vec<usize>>, Vec<Vec<usize>>) =
        rings.into_iter().partition(|r| area(r) > 0.0);
    let [outer] = <[Vec<usize>; 1]>::try_from(outer).map_err(|_| fail())?;
    let constrained = constrained_sides(core::iter::once(&outer).chain(&holes));
    let ring = bridge(&points, outer, holes).ok_or_else(fail)?;
    let mut triangles = clip_ears(&points, ring).ok_or_else(fail)?;
    make_delaunay(&points, &mut triangles, &constrained);
    Ok(triangles.into_iter().map(|t| t.map(|i| ids[i])).collect())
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

/// Cuts an anticlockwise ring into triangles.
fn clip_ears(points: &[[f64; 2]], mut ring: Vec<usize>) -> Option<Vec<[usize; 3]>> {
    let mut triangles = Vec::with_capacity(ring.len());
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
            let blocked = ring.iter().any(|&j| {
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
