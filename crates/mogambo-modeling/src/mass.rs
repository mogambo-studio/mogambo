//! Mass properties of solids, by the divergence theorem.
//!
//! Every volume integral is turned into a flux through the faces, and every
//! face integral into a line integral round the face's loops in its
//! parameter plane (Green's theorem). Only the boundary is ever sampled, so
//! the result is exact up to quadrature error, which for the analytic
//! surfaces is far below the document resolution: there is no mesh.
//!
//! On a face with parameters `(u, v)` and `N = ∂S/∂u × ∂S/∂v`, the flux of a
//! field `F` through the face is
//!
//! ```text
//! ∬ F·N du dv = ∮ M(u, v) dv,   where M(u, v) = ∫ from u₀ to u of F·N du
//! ```
//!
//! taken round the loops in the order the face lists them. Because the loops
//! run anticlockwise when seen from the side the face points to, the sign of
//! the face's sense is already in the direction of travel. Periodic
//! parameters are unwrapped along each loop, so a cylinder's face, bounded
//! by two circles and the seam used once in each direction, becomes a
//! rectangle.

use core::fmt;

use mogambo_geometry::Surface;
use mogambo_math::{Point3, Vec3, scalar};
use mogambo_topology::{Body, BodyKind, CoedgeId, FaceId, Sense};

/// The volume, area and moments of a solid of unit density.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MassProperties {
    /// Enclosed volume, in cubic document units.
    pub volume: f64,
    /// Total area of the faces, in square document units.
    pub area: f64,
    /// Centre of volume.
    pub centroid: Point3,
    /// Inertia tensor about the centroid, along the world axes, for unit
    /// density: `inertia[i][j]`, symmetric, with products of inertia
    /// carrying the conventional minus sign.
    pub inertia: [[f64; 3]; 3],
}

/// Why mass properties could not be computed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MassError {
    /// The body encloses no volume: it is a sheet or a wire.
    NotSolid,
    /// A face's boundary does not close in its parameter plane, for example a
    /// cylinder face bounded by two circles with no seam edge. Carries the
    /// face's name.
    OpenParameterLoop(String),
}

impl fmt::Display for MassError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotSolid => f.write_str("only a solid has mass properties"),
            Self::OpenParameterLoop(face) => write!(
                f,
                "the boundary of face {face} does not close in its parameter plane"
            ),
        }
    }
}

impl std::error::Error for MassError {}

/// Computes the mass properties of a solid of unit density.
pub fn mass_properties(body: &Body) -> Result<MassProperties, MassError> {
    if body.kind() != BodyKind::Solid {
        return Err(MassError::NotSolid);
    }
    // Integrate about a point on the body, not the world origin, so that a
    // small part far from the origin loses no precision to cancellation.
    let origin = body
        .vertex_ids()
        .next()
        .map_or(Point3::ORIGIN, |v| body.vertex(v).point());
    let mut total = Moments::default();
    for face in body.face_ids() {
        total.add(&face_moments(body, face, origin)?);
    }
    let [volume, area, mx, my, mz, xx, yy, zz, xy, yz, zx] = total.0;
    let c = if volume == 0.0 {
        Vec3::ZERO
    } else {
        Vec3::new(mx / volume, my / volume, mz / volume)
    };
    // Second moments about the centroid, by the parallel axis theorem.
    let (sxx, syy, szz) = (
        xx - volume * c.x * c.x,
        yy - volume * c.y * c.y,
        zz - volume * c.z * c.z,
    );
    let (sxy, syz, szx) = (
        xy - volume * c.x * c.y,
        yz - volume * c.y * c.z,
        zx - volume * c.z * c.x,
    );
    Ok(MassProperties {
        volume,
        area,
        centroid: origin + c,
        inertia: [
            [syy + szz, -sxy, -szx],
            [-sxy, sxx + szz, -syz],
            [-szx, -syz, sxx + syy],
        ],
    })
}

/// The contribution of one face to the volume its shell encloses. Summed
/// over a closed shell, it is the shell's signed volume. Zero if the face
/// cannot be integrated.
pub(crate) fn face_volume(body: &Body, face: FaceId) -> f64 {
    face_moments(body, face, Point3::ORIGIN).map_or(0.0, |m| m.0[0])
}

/// Volume, area, first moments (x, y, z) and second moments (xx, yy, zz,
/// xy, yz, zx), in that order.
#[derive(Debug, Clone, Copy, Default)]
struct Moments([f64; 11]);

impl Moments {
    fn add(&mut self, other: &Self) {
        for (a, b) in self.0.iter_mut().zip(other.0) {
            *a += b;
        }
    }

    fn add_scaled(&mut self, other: &Self, k: f64) {
        for (a, b) in self.0.iter_mut().zip(other.0) {
            *a += b * k;
        }
    }

    /// The integrands at a point `p` (relative to the reference point) with
    /// area vector `n`. The area integrand is `|n|`, signed by the sense.
    fn at(p: Vec3, n: Vec3, sense: f64) -> Self {
        let (x, y, z) = (p.x, p.y, p.z);
        Self([
            p.dot(n) / 3.0,
            n.norm() * sense,
            x * x * n.x / 2.0,
            y * y * n.y / 2.0,
            z * z * n.z / 2.0,
            x * x * x * n.x / 3.0,
            y * y * y * n.y / 3.0,
            z * z * z * n.z / 3.0,
            x * x * y * n.x / 2.0,
            y * y * z * n.y / 2.0,
            z * z * x * n.z / 2.0,
        ])
    }
}

/// Eight-point Gauss–Legendre nodes on `[-1, 1]` and their weights.
const GAUSS: [(f64, f64); 8] = [
    (-0.960_289_856_497_536_3, 0.101_228_536_290_376_26),
    (-0.796_666_477_413_626_7, 0.222_381_034_453_374_47),
    (-0.525_532_409_916_329, 0.313_706_645_877_887_3),
    (-0.183_434_642_495_649_8, 0.362_683_783_378_362),
    (0.183_434_642_495_649_8, 0.362_683_783_378_362),
    (0.525_532_409_916_329, 0.313_706_645_877_887_3),
    (0.796_666_477_413_626_7, 0.222_381_034_453_374_47),
    (0.960_289_856_497_536_3, 0.101_228_536_290_376_26),
];

/// The longest parameter span one Gauss rule covers on a periodic parameter.
const MAX_ANGLE: f64 = scalar::PI / 8.0;

/// Splits `[a, b]` into equal pieces no longer than `max` (one piece if
/// `max` is `None`) and returns the Gauss nodes over it in order from `a`
/// to `b`, with weights that are negative when `b < a`.
fn nodes(a: f64, b: f64, max: Option<f64>) -> impl Iterator<Item = (f64, f64)> {
    let span = b - a;
    let pieces = match max {
        Some(max) => ((span.abs() / max).ceil() as usize).max(1),
        None => 1,
    };
    let h = span / pieces as f64;
    (0..pieces).flat_map(move |k| {
        let mid = a + h * (k as f64 + 0.5);
        GAUSS
            .iter()
            .map(move |&(x, w)| (mid + x * h / 2.0, w * h / 2.0))
    })
}

/// How closely a sum over a freeform face is settled: a stretch is halved
/// until halving it again changes its sum, in each of the moments, by
/// less than this part of that moment's natural size over the stretch:
/// the area swept, times the reach from the reference point to the power
/// the moment has. A moment that is nothing by symmetry is then held to
/// the size it could have had, and not to its own rounding. The change on
/// halving an eight-point Gauss rule overstates the error left in the
/// halves many times over, so what is left is smaller still. The bound is
/// relative, a thousand times the rounding of the numbers themselves,
/// and far inside the document resolution for any part that fits the
/// modelling space.
const SETTLED: f64 = 1e-13;

/// The most times a stretch is halved to settle it. Where what is summed
/// has a kink, as the size of a surface's normal has where the normal
/// all but vanishes, each halving closes in on the kink and costs two
/// rules, and this many bring the piece left about it down to the
/// rounding of its place.
const HALVINGS: u32 = 48;

/// The most rules spent settling one stretch across a face, and one
/// along an edge of it. A kink takes four to a halving, so these close
/// in on one two dozen times across a face and half a dozen along an
/// edge. A stretch that is rough all along would take twice as many at
/// each halving, without end, and is given up when these are spent,
/// summed as finely as they reached. Each sum along an edge holds a sum
/// across the face at every point, so the two multiply, and are kept
/// small enough that a face rough everywhere is still measured in a
/// moment.
const ACROSS: u32 = 96;
const ALONG: u32 = 24;

/// An integrand's moments at a point, with the area it sweeps there and
/// its reach from the reference point; and a sum of them, with the area
/// summed and the furthest reach.
type Sized = (Moments, f64, f64);

/// The natural size of each moment over an area at a reach.
fn natural(area: f64, reach: f64) -> [f64; 11] {
    let (first, second) = (area * reach * reach, area * reach * reach * reach);
    [
        area * reach,
        area,
        first,
        first,
        first,
        second,
        second,
        second,
        second,
        second,
        second,
    ]
}

/// One eight-point rule over `[a, b]`.
fn rule(f: &mut dyn FnMut(f64) -> Sized, a: f64, b: f64) -> Sized {
    let mut sum = (Moments::default(), 0.0, 0.0_f64);
    for (t, w) in nodes(a, b, None) {
        let (m, area, reach) = f(t);
        sum.0.add_scaled(&m, w);
        sum.1 += (area * w).abs();
        sum.2 = sum.2.max(reach);
    }
    sum
}

/// The integral of `f` over `[a, b]`, settled as [`SETTLED`] says.
fn settled(f: &mut dyn FnMut(f64) -> Sized, a: f64, b: f64, rules: u32) -> Sized {
    fn halve(
        f: &mut dyn FnMut(f64) -> Sized,
        (a, b): (f64, f64),
        whole: Moments,
        size: &[f64; 11],
        depth: u32,
        left_to_spend: &mut u32,
    ) -> Moments {
        if *left_to_spend < 2 {
            return whole;
        }
        *left_to_spend -= 2;
        let middle = (a + b) / 2.0;
        let (left, ..) = rule(f, a, middle);
        let (right, ..) = rule(f, middle, b);
        let mut both = left;
        both.add(&right);
        let close = (0..11).all(|k| (both.0[k] - whole.0[k]).abs() <= SETTLED * size[k]);
        if close || depth >= HALVINGS {
            return both;
        }
        let mut sum = halve(f, (a, middle), left, size, depth + 1, left_to_spend);
        sum.add(&halve(
            f,
            (middle, b),
            right,
            size,
            depth + 1,
            left_to_spend,
        ));
        sum
    }
    if a == b {
        return (Moments::default(), 0.0, 0.0);
    }
    let (whole, area, reach) = rule(f, a, b);
    // Where no area is swept there is nothing to settle.
    if area == 0.0 || reach == 0.0 {
        return (whole, area, reach);
    }
    (
        halve(
            f,
            (a, b),
            whole,
            &natural(area, reach),
            0,
            &mut rules.clone(),
        ),
        area,
        reach,
    )
}

/// Moves `raw` by whole periods to lie nearest `previous`.
fn unwrap(raw: f64, previous: f64, period: Option<f64>) -> f64 {
    match period {
        Some(p) => raw + p * ((previous - raw) / p).round(),
        None => raw,
    }
}

struct FaceIntegrator<'a> {
    surface: &'a Surface,
    origin: Point3,
    sense: f64,
    u_period: Option<f64>,
    v_period: Option<f64>,
    /// The fixed lower limit of every inner integral over `u`.
    u0: f64,
}

impl FaceIntegrator<'_> {
    /// Parameters of `p`, unwrapped to lie nearest `previous`.
    fn uv(&self, p: Point3, previous: (f64, f64)) -> (f64, f64) {
        let (u, v) = self.surface.closest_parameters(p);
        (
            unwrap(u, previous.0, self.u_period),
            unwrap(v, previous.1, self.v_period),
        )
    }

    /// `M(u, v)`: the integrands integrated over `u` from `u0`.
    fn inner(&self, u: f64, v: f64) -> Moments {
        self.inner_sized(u, v).0
    }

    /// `M(u, v)`, with the area it sweeps and its furthest reach, which
    /// are reckoned only on a freeform surface.
    fn inner_sized(&self, u: f64, v: f64) -> Sized {
        let mut m = Moments::default();
        let max = self.u_period.map(|_| MAX_ANGLE);
        // A NURBS surface is smooth only within each knot span, and a
        // rational one, as a stretched circle is, is no polynomial there:
        // each span is settled by halving, where one rule alone put the
        // area of an ellipse's wall out by a part in a million.
        if let Surface::Nurbs(n) = self.surface {
            let (lo, hi) = (self.u0.min(u), self.u0.max(u));
            let (mut area, mut reach) = (0.0, 0.0_f64);
            let mut cuts = vec![self.u0];
            let mut inside: Vec<f64> = n
                .knots()
                .0
                .iter()
                .copied()
                .filter(|&k| k > lo && k < hi)
                .collect();
            inside.dedup();
            if u < self.u0 {
                inside.reverse();
            }
            cuts.extend(inside);
            cuts.push(u);
            for w2 in cuts.windows(2) {
                let mut at = |s: f64| {
                    let d = self.surface.derivatives(s, v);
                    let (p, n) = (d.point - self.origin, d.du.cross(d.dv));
                    (Moments::at(p, n, self.sense), n.norm(), p.norm())
                };
                let (sum, swept, far) = settled(&mut at, w2[0], w2[1], ACROSS);
                m.add(&sum);
                area += swept;
                reach = reach.max(far);
            }
            return (m, area, reach);
        }
        for (s, w) in nodes(self.u0, u, max) {
            let d = self.surface.derivatives(s, v);
            let n = d.du.cross(d.dv);
            m.add_scaled(&Moments::at(d.point - self.origin, n, self.sense), w);
        }
        (m, 0.0, 0.0)
    }

    /// `dv/dt` where a curve with tangent `t` crosses the surface at `(u, v)`:
    /// the least-squares solution of `t = Su du/dt + Sv dv/dt`.
    fn dv_dt(&self, u: f64, v: f64, tangent: Vec3) -> f64 {
        let d = self.surface.derivatives(u, v);
        let (a, b, c) = (d.du.dot(d.du), d.du.dot(d.dv), d.dv.dot(d.dv));
        let (p, q) = (d.du.dot(tangent), d.dv.dot(tangent));
        let det = a * c - b * b;
        if det == 0.0 {
            0.0
        } else {
            (a * q - b * p) / det
        }
    }
}

fn face_moments(body: &Body, face: FaceId, origin: Point3) -> Result<Moments, MassError> {
    let f = body.face(face);
    let surface = body.surface(f.surface());
    let open = || MassError::OpenParameterLoop(body.names().text(f.name()).to_owned());
    let first_vertex = f
        .loops()
        .first()
        .and_then(|&l| body.loop_(l).coedges().first())
        .map(|&c| body.vertex(body.coedge_start(c)).point());
    let Some(first_vertex) = first_vertex else {
        return Ok(Moments::default());
    };
    let (u0, _) = surface.closest_parameters(first_vertex);
    let it = FaceIntegrator {
        surface,
        origin,
        sense: match f.sense() {
            Sense::Same => 1.0,
            Sense::Reversed => -1.0,
        },
        u_period: surface.u_period(),
        v_period: surface.v_period(),
        u0,
    };
    let res = body.tolerance().resolution();
    // A pole is a point where the surface's `u` is undefined, such as a
    // cone's tip or a sphere's pole.
    let is_pole = |p: Point3| {
        let (u, v) = surface.closest_parameters(p);
        surface.derivatives(u, v).du.norm() <= res
    };
    let mut total = Moments::default();
    for &l in f.loops() {
        let coedges = body.loop_(l).coedges();
        let Some(&first) = coedges.first() else {
            continue;
        };
        let poles: Vec<usize> = (0..coedges.len())
            .filter(|&k| is_pole(body.vertex(body.coedge_start(coedges[k])).point()))
            .collect();
        if poles.is_empty() {
            let start = body.vertex(body.coedge_start(first)).point();
            let raw = surface.closest_parameters(start);
            // Every loop starts near u0 so that all loops of a face share
            // one unwrapping.
            let begin = it.uv(start, (u0, raw.1));
            let mut here = begin;
            for &c in coedges {
                here = coedge_moments(body, c, &it, here, &mut total);
            }
            let closes = |a: f64, b: f64| (a - b).abs() <= 1e-9 * (1.0 + a.abs());
            if !(closes(here.0, begin.0) && closes(here.1, begin.1)) {
                return Err(open());
            }
            continue;
        }
        // At a pole `u` may jump: the loop's stretch along the pole line has
        // no extent in `v`, so it adds nothing, wherever it runs. What
        // matters is where each stretch between poles lies. With one pole,
        // the loop is one stretch, continuous from pole to pole. With two,
        // each stretch runs from one pole to the other, and the one running
        // up `v` lies one turn of `u` or less from the one running down: on
        // the side the face's orientation puts its region.
        let n = coedges.len();
        let mut sections: Vec<Vec<CoedgeId>> = Vec::new();
        for (i, &p) in poles.iter().enumerate() {
            let next = poles.get(i + 1).copied().unwrap_or(poles[0] + n);
            sections.push((p..next).map(|k| coedges[k % n]).collect());
        }
        if sections.len() > 2 || it.u_period.is_none() {
            return Err(open());
        }
        let start_uv: Vec<(f64, f64)> = sections
            .iter()
            .map(|sec| leaving_uv(body, sec[0], surface))
            .collect();
        let rise = |sec: &[CoedgeId]| {
            let a = body.vertex(body.coedge_start(sec[0])).point();
            let b = body
                .vertex(body.coedge_end(*sec.last().expect("not empty")))
                .point();
            surface.closest_parameters(b).1 - surface.closest_parameters(a).1
        };
        let mut refs: Vec<f64> = vec![unwrap(start_uv[0].0, u0, it.u_period)];
        if sections.len() == 2 {
            let other = unwrap(start_uv[1].0, refs[0], it.u_period);
            // Place the second stretch so the one running up is beyond the
            // one running down, by up to a full turn, in the direction the
            // face's orientation requires.
            let up_first = rise(&sections[0]) > 0.0;
            let want = it.sense * if up_first { -1.0 } else { 1.0 };
            let mut u1 = other;
            let gap = |u: f64| (u - refs[0]) * want;
            while gap(u1) <= 0.0 {
                u1 += TAU_M * want;
            }
            while gap(u1) > TAU_M {
                u1 -= TAU_M * want;
            }
            refs.push(u1);
        }
        for (sec, (&u_ref, uv)) in sections.iter().zip(refs.iter().zip(&start_uv)) {
            let mut here = (u_ref, uv.1);
            for &c in sec {
                here = coedge_moments(body, c, &it, here, &mut total);
            }
        }
    }
    Ok(total)
}

const TAU_M: f64 = 2.0 * scalar::PI;

/// The parameters of a point just after the start of a coedge, which are
/// well defined even when the coedge starts at a pole.
fn leaving_uv(body: &Body, c: CoedgeId, surface: &Surface) -> (f64, f64) {
    let coedge = body.coedge(c);
    let edge = body.edge(coedge.edge());
    let [t0, t1] = edge.interval();
    let t = match coedge.sense() {
        Sense::Same => t0 + (t1 - t0) * 1e-6,
        Sense::Reversed => t1 - (t1 - t0) * 1e-6,
    };
    surface.closest_parameters(body.curve(edge.curve()).point(t))
}

/// Adds the line integral along one coedge and returns the unwrapped
/// parameters of its end.
fn coedge_moments(
    body: &Body,
    c: CoedgeId,
    it: &FaceIntegrator<'_>,
    start: (f64, f64),
    total: &mut Moments,
) -> (f64, f64) {
    let coedge = body.coedge(c);
    let edge = body.edge(coedge.edge());
    let curve = body.curve(edge.curve());
    let [t0, t1] = edge.interval();
    let (from, to) = match coedge.sense() {
        Sense::Same => (t0, t1),
        Sense::Reversed => (t1, t0),
    };
    let max = match curve {
        mogambo_geometry::Curve::Intersection(_) => None,
        _ => curve.period().map(|_| MAX_ANGLE),
    };
    let mut here = start;
    // Each Gauss rule must see the surface parameters change smoothly. A
    // curve passing close to a pole sweeps through `u` quickly there, so
    // pieces are halved until neither parameter turns by more than
    // `MAX_ANGLE` across one.
    let mut spans: Vec<(f64, f64)> = Vec::new();
    let pieces = match max {
        Some(m) => (((to - from).abs() / m).ceil() as usize).max(1),
        None => 1,
    };
    let step = (to - from) / pieces as f64;
    // An intersection curve is a chain of cubics; each rule covers one.
    let mut breaks = curve.breaks(from, to);
    if from > to {
        breaks.reverse();
    }
    if breaks.is_empty() {
        for k in 0..pieces {
            let a = from + step * k as f64;
            split(curve, it, a, a + step, here, 0, &mut spans);
        }
    } else {
        let mut cuts = vec![from];
        cuts.extend(breaks);
        cuts.push(to);
        for w in cuts.windows(2) {
            split(curve, it, w[0], w[1], here, 0, &mut spans);
        }
    }
    // Where nothing needed splitting, the nodes are computed exactly as
    // over the whole stretch, so results do not change by a rounding.
    let all: Vec<(f64, f64)> = if spans.len() == pieces {
        nodes(from, to, max).collect()
    } else {
        spans.iter().flat_map(|&(a, b)| nodes(a, b, None)).collect()
    };
    if matches!(it.surface, Surface::Nurbs(_)) {
        // Round a freeform face the sum along each stretch is settled
        // too: neither the face nor its edge need be a polynomial.
        let stretches: Vec<(f64, f64)> = if spans.len() == pieces {
            (0..pieces)
                .map(|k| (from + step * k as f64, from + step * (k + 1) as f64))
                .collect()
        } else {
            spans.clone()
        };
        // The size of what is summed along a stretch is the area swept
        // up to the edge, across the whole of `v`: where the edge runs
        // along `v` and adds nothing, its sum is held to that, and not
        // to its own rounding.
        let across = match it.surface {
            Surface::Nurbs(n) => {
                let (_, (v0, v1)) = n.domain();
                v1 - v0
            }
            _ => 1.0,
        };
        for (a, b) in stretches {
            let whole_v = across / (b - a).abs().max(f64::MIN_POSITIVE);
            let mut at = |t: f64| {
                let d = curve.derivatives(t);
                here = it.uv(d.point, here);
                let dv = it.dv_dt(here.0, here.1, d.first);
                let (inner, area, reach) = it.inner_sized(here.0, here.1);
                let mut m = Moments::default();
                m.add_scaled(&inner, dv);
                (m, area * (dv.abs() + whole_v), reach)
            };
            total.add(&settled(&mut at, a, b, ALONG).0);
        }
    } else {
        for (t, w) in all {
            let d = curve.derivatives(t);
            here = it.uv(d.point, here);
            let dv = it.dv_dt(here.0, here.1, d.first);
            if dv != 0.0 {
                total.add_scaled(&it.inner(here.0, here.1), w * dv);
            }
        }
    }
    it.uv(body.vertex(body.coedge_end(c)).point(), here)
}

/// Appends to `out` pieces of `[a, b]` across which the curve's surface
/// parameters, followed from `near`, turn by at most `MAX_ANGLE`.
fn split(
    curve: &mogambo_geometry::Curve,
    it: &FaceIntegrator<'_>,
    a: f64,
    b: f64,
    near: (f64, f64),
    depth: u32,
    out: &mut Vec<(f64, f64)>,
) {
    // At a pole `u` means nothing, so poles are left out of the measure.
    let pole = |p: (f64, f64)| {
        let d = it.surface.derivatives(p.0, p.1);
        d.du.norm() <= 1e-9 * d.dv.norm()
    };
    let mut here = it.uv(curve.point(a), near);
    let (mut lo, mut hi) = (
        (f64::INFINITY, f64::INFINITY),
        (f64::NEG_INFINITY, f64::NEG_INFINITY),
    );
    let mut mid = here;
    for k in 0..=8 {
        if k > 0 {
            here = it.uv(curve.point(a + (b - a) * f64::from(k) / 8.0), here);
        }
        if !pole(here) {
            lo = (lo.0.min(here.0), lo.1.min(here.1));
            hi = (hi.0.max(here.0), hi.1.max(here.1));
        }
        if k == 4 {
            mid = here;
        }
    }
    if lo.0 > hi.0 {
        out.push((a, b));
        return;
    }
    let periodic_turn = |lo: f64, hi: f64, period: Option<f64>| {
        if period.is_some() { hi - lo } else { 0.0 }
    };
    let turn = periodic_turn(lo.0, hi.0, it.u_period)
        .max(periodic_turn(lo.1, hi.1, it.v_period))
        .max(if matches!(it.surface, Surface::Sphere(_)) {
            hi.1 - lo.1
        } else {
            0.0
        });
    // The allowance keeps pieces that turn by exactly `MAX_ANGLE`, as
    // circles across the axis do, whole despite rounding.
    if depth >= 24 || turn <= MAX_ANGLE * (1.0 + 1e-9) {
        out.push((a, b));
        return;
    }
    let m = (a + b) / 2.0;
    split(curve, it, a, m, near, depth + 1, out);
    split(curve, it, m, b, mid, depth + 1, out);
}
