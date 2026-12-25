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

use core::cell::Cell;
use mogambo_geometry::{Curve, Surface};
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
    /// How far out the volume may be. Two things can put it out: sums
    /// over freeform faces that did not settle, and edges that do not lie
    /// quite on their faces, as an edge traced where two surfaces cross
    /// lies only within the tracing's reach of them. Nothing for a body
    /// of flat and round faces with exact edges.
    pub volume_error: f64,
    /// The same for the area.
    pub area_error: f64,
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
    let mut unsettled = [0.0; 11];
    for face in body.face_ids() {
        let (moments, left) = face_moments(body, face, origin)?;
        total.add(&moments);
        for (sum, e) in unsettled.iter_mut().zip(left) {
            *sum += e;
        }
    }
    let (stray_volume, stray_area) = stray_edges(body, origin);
    unsettled[0] += stray_volume;
    unsettled[1] += stray_area;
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
        volume_error: unsettled[0],
        area_error: unsettled[1],
    })
}

/// What edges that stray from their faces may put the volume and the area
/// out by.
///
/// A face is summed out to its edges. An edge with a closed form lies on
/// both its faces; one with none, traced where two surfaces cross or read
/// from a file as a spline, lies only near them, and where it is `d` off
/// a face that face is summed over a strip about `d` wide too much or too
/// little along the edge's length `l`. The strip is `l d` of area; and in
/// volume, which is a third of the sum over the skin of each patch times
/// its height above the point the sums are taken about, as much times how
/// far the edge is from that point. How far each such edge is off each of
/// its faces is measured, at points along it, and both are allowed twice
/// over, for what lies between the points.
fn stray_edges(body: &Body, origin: Point3) -> (f64, f64) {
    const POINTS: u32 = 64;
    let (mut volume, mut area) = (0.0, 0.0);
    for e in body.edge_ids() {
        let edge = body.edge(e);
        let curve = body.curve(edge.curve());
        if !matches!(curve, Curve::Intersection(_) | Curve::Nurbs(_)) {
            continue;
        }
        let [t0, t1] = edge.interval();
        let length = curve.length(t0, t1);
        for &c in edge.coedges() {
            let face = body.face(body.loop_(body.coedge(c).owner()).face());
            let surface = body.surface(face.surface());
            let (mut off, mut reach) = (0.0f64, 0.0f64);
            // Each point's place on the face is followed from the one
            // before, as the sums follow it: the nearest point of the
            // whole face may be on another part of a face that folds
            // back beside itself, and how far that is says nothing of
            // how far the edge is off the face.
            let mut before: Option<(f64, (f64, f64))> = None;
            for k in 0..=POINTS {
                let t = t0 + (t1 - t0) * f64::from(k) / f64::from(POINTS);
                let p = curve.point(t);
                let followed = before.and_then(|from| {
                    let mut halvings = 16u32;
                    along(surface, curve, from, t, &mut halvings)
                });
                let (u, v) = followed.unwrap_or_else(|| surface.closest_parameters(p));
                before = Some((t, (u, v)));
                off = off.max(surface.point(u, v).distance(p));
                reach = reach.max((p - origin).norm());
            }
            // Rounding is not straying.
            if off > 1e-11 * (1.0 + reach) {
                area += 2.0 * length * off;
                volume += 2.0 * length * off * reach;
            }
        }
    }
    (volume, area)
}

/// Where the point of `curve` at `t` lies on `surface`, followed along
/// the curve from `from`, a parameter and its place: by going on from
/// that place, and where that reaches nothing, by finding the half way
/// point first, with `halvings` of those to spend. None if it is not
/// reached. Parameters are as the surface gives them, not unwrapped.
fn along(
    surface: &Surface,
    curve: &Curve,
    (from_t, from_uv): (f64, (f64, f64)),
    t: f64,
    halvings: &mut u32,
) -> Option<(f64, f64)> {
    if let Some(uv) = surface.parameters_from(curve.point(t), from_uv, ON_FACE) {
        return Some(uv);
    }
    if *halvings == 0 || (t - from_t).abs() <= 1e-12 * (1.0 + t.abs()) {
        return None;
    }
    *halvings -= 1;
    let middle = (from_t + t) / 2.0;
    let at_middle = along(surface, curve, (from_t, from_uv), middle, halvings)?;
    along(surface, curve, (middle, at_middle), t, halvings)
}

/// How near the surface must be to a point of an edge, at the place found
/// by going on from the place before, for that place to be taken as the
/// point's: more than a traced edge strays from its face, and far less
/// than two parts of a face that a tool could make stand apart.
const ON_FACE: f64 = 1e-6;

/// The contribution of one face to the volume its shell encloses. Summed
/// over a closed shell, it is the shell's signed volume. Zero if the face
/// cannot be integrated.
pub(crate) fn face_volume(body: &Body, face: FaceId) -> f64 {
    face_moments(body, face, Point3::ORIGIN).map_or(0.0, |m| m.0.0[0])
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
/// less than this part of that moment's natural size on the face: the
/// face's area, times its reach from the reference point to the power
/// the moment has. The face's size and not the stretch's or the sum's
/// own, because a moment that is nothing by symmetry, or a stretch along
/// the edge the sums across the face start from, sums to nothing but
/// rounding, and held to its own size would never settle. The change on
/// halving an eight-point Gauss rule overstates the error left in the
/// halves many times over, so what is left is smaller still. The bound
/// is a thousand times the rounding of the numbers themselves.
const SETTLED: f64 = 1e-13;

/// The most times a stretch is halved to settle it.
const HALVINGS: u32 = 40;

/// The most rules spent settling one stretch across a face, and one
/// along an edge of it. A kink takes four to a halving; a stretch rough
/// all along would take twice as many at each, without end. A stretch
/// not settled when these are spent is summed as finely as they reached,
/// and the last change seen on halving is added to what the measure says
/// it may be out by. Each sum along an edge holds a sum across the face
/// at every point, so the two multiply.
const ACROSS: u32 = 96;
const ALONG: u32 = 24;

thread_local! {
    /// The rules a stretch may spend, across a face and along an edge, on
    /// this thread.
    static WORK: Cell<(u32, u32)> = const { Cell::new((ACROSS, ALONG)) };
}

/// Sets the rules a stretch may spend settling, across a face and along
/// an edge, for measures made on this thread from now on, and returns
/// what they were. It is for tests, which have no other way to see a
/// measure that did not settle: every body there is settles with the
/// work it is ordinarily allowed.
#[doc(hidden)]
pub fn set_measuring_work(across: u32, along: u32) -> (u32, u32) {
    WORK.with(|w| w.replace((across, along)))
}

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
fn rule(f: &mut dyn FnMut(f64) -> Moments, a: f64, b: f64) -> Moments {
    let mut sum = Moments::default();
    for (t, w) in nodes(a, b, None) {
        sum.add_scaled(&f(t), w);
    }
    sum
}

/// The integral of `f` over `[a, b]`, settled as [`SETTLED`] says against
/// `size`, spending at most `rules`. What did not settle is added to
/// `unsettled`: the last change seen on halving, in each moment.
fn settled(
    f: &mut dyn FnMut(f64) -> Moments,
    (a, b): (f64, f64),
    rules: u32,
    size: &[f64; 11],
    unsettled: &Cell<[f64; 11]>,
) -> Moments {
    struct Halving<'a> {
        size: &'a [f64; 11],
        unsettled: &'a Cell<[f64; 11]>,
        left_to_spend: u32,
    }
    impl Halving<'_> {
        fn note(&self, change: &[f64; 11]) {
            let mut sum = self.unsettled.get();
            for (s, c) in sum.iter_mut().zip(change) {
                *s += c;
            }
            self.unsettled.set(sum);
        }

        /// `whole` is one rule's sum over the stretch; `before` is how
        /// much the stretch's share changed when its parent was halved.
        fn halve(
            &mut self,
            f: &mut dyn FnMut(f64) -> Moments,
            (a, b): (f64, f64),
            whole: Moments,
            before: &[f64; 11],
            depth: u32,
        ) -> Moments {
            if self.left_to_spend < 2 {
                self.note(before);
                return whole;
            }
            self.left_to_spend -= 2;
            let middle = (a + b) / 2.0;
            let left = rule(f, a, middle);
            let right = rule(f, middle, b);
            let mut both = left;
            both.add(&right);
            let mut change = [0.0; 11];
            for (k, c) in change.iter_mut().enumerate() {
                *c = (both.0[k] - whole.0[k]).abs();
            }
            if (0..11).all(|k| change[k] <= SETTLED * self.size[k]) {
                return both;
            }
            if depth >= HALVINGS {
                self.note(&change);
                return both;
            }
            let mut sum = self.halve(f, (a, middle), left, &change, depth + 1);
            sum.add(&self.halve(f, (middle, b), right, &change, depth + 1));
            sum
        }
    }
    if a == b {
        return Moments::default();
    }
    let whole = rule(f, a, b);
    let mut halving = Halving {
        size,
        unsettled,
        left_to_spend: rules,
    };
    // Before the first halving nothing is known of the change: were not
    // even that afforded, the whole sum would be in doubt.
    let all = whole.0.map(f64::abs);
    halving.halve(f, (a, b), whole, &all, 0)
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
    /// The natural size of each moment over the face: on a freeform face
    /// from the face itself, on any other from its edges, and there only
    /// if one of them is a B-spline, since no other is settled against it.
    size: [f64; 11],
    /// What sums across the face, and along its edges, did not settle by.
    across: Cell<[f64; 11]>,
    along: Cell<[f64; 11]>,
}

impl FaceIntegrator<'_> {
    /// Parameters of `p`, unwrapped to lie nearest `previous`.
    fn uv(&self, p: Point3, previous: (f64, f64)) -> (f64, f64) {
        // On a freeform face the place is looked for from the place
        // before it along the edge, and taken if the surface is at `p`
        // there. The nearest point of the whole face may be on another
        // part of it: where a face folds back beside itself, as the wall
        // of a cup does at its rim, the other side of the fold is as
        // near as makes no difference, and a stretch of the edge taken
        // for that side is a stretch of the face not summed.
        let wrap = |x: f64, period: Option<f64>| match period {
            Some(period) => x.rem_euclid(period),
            None => x,
        };
        let near = (
            wrap(previous.0, self.u_period),
            wrap(previous.1, self.v_period),
        );
        let (u, v) = self.surface.closest_parameters_near(p, near, ON_FACE);
        (
            unwrap(u, previous.0, self.u_period),
            unwrap(v, previous.1, self.v_period),
        )
    }

    /// Where the point of `curve` at `t` lies on the face, followed along
    /// the curve from `from`, a parameter of the curve and where its
    /// point lies.
    ///
    /// On a freeform face the place is found by going on from the place
    /// before. From far along the curve that may reach nothing, or the
    /// wrong part of a face that folds back beside itself; so where it
    /// reaches nothing the way there is halved, and the half way point
    /// found first, until each step is short enough to land. There are
    /// so many halvings to spend, and then the nearest point of the
    /// whole face is taken, as it once always was.
    fn follow(
        &self,
        curve: &mogambo_geometry::Curve,
        from: (f64, (f64, f64)),
        t: f64,
    ) -> (f64, f64) {
        if !matches!(self.surface, Surface::Nurbs(_)) {
            return self.uv(curve.point(t), from.1);
        }
        let mut halvings = 64u32;
        self.step(curve, from, t, &mut halvings)
    }

    fn step(
        &self,
        curve: &mogambo_geometry::Curve,
        (from_t, from_uv): (f64, (f64, f64)),
        t: f64,
        halvings: &mut u32,
    ) -> (f64, f64) {
        let p = curve.point(t);
        let wrap = |x: f64, period: Option<f64>| match period {
            Some(period) => x.rem_euclid(period),
            None => x,
        };
        let near = (
            wrap(from_uv.0, self.u_period),
            wrap(from_uv.1, self.v_period),
        );
        if let Some((u, v)) = self.surface.parameters_from(p, near, ON_FACE) {
            return (
                unwrap(u, from_uv.0, self.u_period),
                unwrap(v, from_uv.1, self.v_period),
            );
        }
        if *halvings == 0 || (t - from_t).abs() <= 1e-12 * (1.0 + t.abs()) {
            return self.uv(p, from_uv);
        }
        *halvings -= 1;
        let middle = (from_t + t) / 2.0;
        let at_middle = self.step(curve, (from_t, from_uv), middle, halvings);
        self.step(curve, (middle, at_middle), t, halvings)
    }

    /// `M(u, v)`: the integrands integrated over `u` from `u0`.
    fn inner(&self, u: f64, v: f64) -> Moments {
        let mut m = Moments::default();
        let max = self.u_period.map(|_| MAX_ANGLE);
        // A NURBS surface is smooth only within each knot span, and a
        // rational one, as a stretched circle is, is no polynomial there:
        // each span is settled by halving, where one rule alone put the
        // area of an ellipse's wall out by a part in a million.
        if let Surface::Nurbs(n) = self.surface {
            let (lo, hi) = (self.u0.min(u), self.u0.max(u));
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
                    Moments::at(d.point - self.origin, d.du.cross(d.dv), self.sense)
                };
                m.add(&settled(
                    &mut at,
                    (w2[0], w2[1]),
                    WORK.with(Cell::get).0,
                    &self.size,
                    &self.across,
                ));
            }
            return m;
        }
        for (s, w) in nodes(self.u0, u, max) {
            let d = self.surface.derivatives(s, v);
            let n = d.du.cross(d.dv);
            m.add_scaled(&Moments::at(d.point - self.origin, n, self.sense), w);
        }
        m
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

/// The moments of one face, and what its sums did not settle by.
fn face_moments(
    body: &Body,
    face: FaceId,
    origin: Point3,
) -> Result<(Moments, [f64; 11]), MassError> {
    let f = body.face(face);
    let surface = body.surface(f.surface());
    let open = || MassError::OpenParameterLoop(body.names().text(f.name()).to_owned());
    let first_vertex = f
        .loops()
        .first()
        .and_then(|&l| body.loop_(l).coedges().first())
        .map(|&c| body.vertex(body.coedge_start(c)).point());
    let Some(first_vertex) = first_vertex else {
        return Ok((Moments::default(), [0.0; 11]));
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
        size: match surface {
            Surface::Nurbs(n) => size_of(n, origin),
            _ => size_within(body, f, origin),
        },
        across: Cell::new([0.0; 11]),
        along: Cell::new([0.0; 11]),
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
        if sections.len() > 2 {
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
        if sections.len() == 2 && it.u_period.is_none() {
            // On a surface that does not close on itself each stretch lies
            // where it is.
            refs.push(start_uv[1].0);
        } else if sections.len() == 2 {
            let other = unwrap(start_uv[1].0, refs[0], it.u_period);
            // Place the second stretch so the one running up is beyond the
            // one running down, by up to a full turn, in the direction the
            // face's orientation requires.
            let up_first = rise(&sections[0]) > 0.0;
            let want = it.sense * if up_first { -1.0 } else { 1.0 };
            // Past the first by more than nothing and at most a turn,
            // the way wanted.
            let gap = (other - refs[0]) * want;
            let u1 = refs[0] + want * (TAU_M - scalar::raised_to(-gap, 0.0, TAU_M));
            refs.push(u1);
        }
        for (sec, (&u_ref, uv)) in sections.iter().zip(refs.iter().zip(&start_uv)) {
            let mut here = (u_ref, uv.1);
            for &c in sec {
                here = coedge_moments(body, c, &it, here, &mut total);
            }
        }
    }
    Ok((total, it.along.get()))
}

/// The natural size of each moment over a face on an analytic surface
/// that has a B-spline among its edges: the area a circle as long round
/// as its edges would hold, which no flat face exceeds and a round one
/// is of the order of, and its furthest reach from `origin` along them.
/// Nothing, when no edge is a B-spline.
fn size_within(body: &Body, f: &mogambo_topology::Face, origin: Point3) -> [f64; 11] {
    let edges = || {
        f.loops()
            .iter()
            .flat_map(|&l| body.loop_(l).coedges())
            .map(|&c| body.edge(body.coedge(c).edge()))
    };
    let b_spline = |e: &mogambo_topology::Edge| {
        matches!(body.curve(e.curve()), mogambo_geometry::Curve::Nurbs(_))
    };
    if !edges().any(b_spline) {
        return [0.0; 11];
    }
    let (mut around, mut reach) = (0.0, 0.0_f64);
    for e in edges() {
        let curve = body.curve(e.curve());
        let [t0, t1] = e.interval();
        let at = |k: usize| curve.point(t0 + (t1 - t0) * k as f64 / 16.0);
        for k in 0..16 {
            around += at(k).distance(at(k + 1));
            reach = reach.max((at(k) - origin).norm());
        }
    }
    natural(around * around / (4.0 * scalar::PI), reach)
}

/// The natural size of each moment over a freeform surface: its area,
/// near enough, from a rule each way over every knot span, and its
/// furthest reach from `origin` among the points sampled.
fn size_of(n: &mogambo_geometry::NurbsSurface, origin: Point3) -> [f64; 11] {
    let spans = |knots: &[f64]| -> Vec<(f64, f64)> {
        knots
            .windows(2)
            .filter(|w| w[1] > w[0])
            .map(|w| (w[0], w[1]))
            .collect()
    };
    let (ku, kv) = n.knots();
    let (mut area, mut reach) = (0.0, 0.0_f64);
    for &(u0, u1) in &spans(ku) {
        for &(v0, v1) in &spans(kv) {
            for (u, wu) in nodes(u0, u1, None) {
                for (v, wv) in nodes(v0, v1, None) {
                    let d = n.derivatives(u, v);
                    area += d.du.cross(d.dv).norm() * wu * wv;
                    reach = reach.max((d.point - origin).norm());
                }
            }
        }
    }
    natural(area, reach)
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
    // The parameter of the curve that `here` is the place of.
    let mut here_at = from;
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
            split(curve, it, a, a + step, (from, here), 0, &mut spans);
        }
    } else {
        let mut cuts = vec![from];
        cuts.extend(breaks);
        cuts.push(to);
        for w in cuts.windows(2) {
            split(curve, it, w[0], w[1], (from, here), 0, &mut spans);
        }
    }
    // Where nothing needed splitting, the nodes are computed exactly as
    // over the whole stretch, so results do not change by a rounding.
    let all: Vec<(f64, f64)> = if spans.len() == pieces {
        nodes(from, to, max).collect()
    } else {
        spans.iter().flat_map(|&(a, b)| nodes(a, b, None)).collect()
    };
    // The stretches the nodes above cover, one rule each.
    let stretches = || -> Vec<(f64, f64)> {
        if spans.len() == pieces {
            (0..pieces)
                .map(|k| (from + step * k as f64, from + step * (k + 1) as f64))
                .collect()
        } else {
            spans.clone()
        }
    };
    if matches!(it.surface, Surface::Nurbs(_)) {
        // Round a freeform face the sum along each stretch is settled
        // too: neither the face nor its edge need be a polynomial.
        // A sum across the face that did not settle puts each point
        // along the edge in doubt by as much: the worst of them, over the
        // whole of `v`, is what the stretch may be out by for it.
        let whole_v = match it.surface {
            Surface::Nurbs(n) => {
                let (_, (v0, v1)) = n.domain();
                v1 - v0
            }
            _ => 1.0,
        };
        for (a, b) in stretches() {
            let mut worst = [0.0_f64; 11];
            let mut at = |t: f64| {
                let d = curve.derivatives(t);
                here = it.follow(curve, (here_at, here), t);
                here_at = t;
                let dv = it.dv_dt(here.0, here.1, d.first);
                it.across.set([0.0; 11]);
                let inner = it.inner(here.0, here.1);
                for (w, e) in worst.iter_mut().zip(it.across.get()) {
                    *w = w.max(e);
                }
                let mut m = Moments::default();
                m.add_scaled(&inner, dv);
                m
            };
            let along = WORK.with(Cell::get).1;
            total.add(&settled(&mut at, (a, b), along, &it.size, &it.along));
            let mut along = it.along.get();
            for (sum, w) in along.iter_mut().zip(worst) {
                *sum += w * whole_v;
            }
            it.along.set(along);
        }
    } else if matches!(curve, mogambo_geometry::Curve::Nurbs(_)) {
        // A B-spline edge of a flat or round face: across the face the
        // sum is exact, but along the edge it is a polynomial's only if
        // the edge has no weights and the face is flat, so it is settled
        // as it is round a freeform face.
        for (a, b) in stretches() {
            let mut at = |t: f64| {
                let d = curve.derivatives(t);
                here = it.follow(curve, (here_at, here), t);
                here_at = t;
                let dv = it.dv_dt(here.0, here.1, d.first);
                let mut m = Moments::default();
                if dv != 0.0 {
                    m.add_scaled(&it.inner(here.0, here.1), dv);
                }
                m
            };
            let along = WORK.with(Cell::get).1;
            total.add(&settled(&mut at, (a, b), along, &it.size, &it.along));
        }
    } else {
        for (t, w) in all {
            let d = curve.derivatives(t);
            here = it.follow(curve, (here_at, here), t);
            here_at = t;
            let dv = it.dv_dt(here.0, here.1, d.first);
            if dv != 0.0 {
                total.add_scaled(&it.inner(here.0, here.1), w * dv);
            }
        }
    }
    // To the end of the curve, followed; and from there to the vertex the
    // edge ends at, which the next edge starts from. On a traced edge
    // the two are a hair apart, and a loop is closed by its vertices.
    let end = it.follow(curve, (here_at, here), to);
    it.uv(body.vertex(body.coedge_end(c)).point(), end)
}

/// Appends to `out` pieces of `[a, b]` across which the curve's surface
/// parameters, followed from `near`, turn by at most `MAX_ANGLE`.
fn split(
    curve: &mogambo_geometry::Curve,
    it: &FaceIntegrator<'_>,
    a: f64,
    b: f64,
    near: (f64, (f64, f64)),
    depth: u32,
    out: &mut Vec<(f64, f64)>,
) {
    // At a pole `u` means nothing, so poles are left out of the measure.
    let pole = |p: (f64, f64)| {
        let d = it.surface.derivatives(p.0, p.1);
        d.du.norm() <= 1e-9 * d.dv.norm()
    };
    let mut here = it.follow(curve, near, a);
    let mut here_at = a;
    let (mut lo, mut hi) = (
        (f64::INFINITY, f64::INFINITY),
        (f64::NEG_INFINITY, f64::NEG_INFINITY),
    );
    let mut mid = here;
    for k in 0..=8 {
        if k > 0 {
            let t = a + (b - a) * f64::from(k) / 8.0;
            here = it.follow(curve, (here_at, here), t);
            here_at = t;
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
    // Twenty-four halvings deep at most, and no more than so many pieces
    // of one edge in all; and a turn that is not a number, which is not
    // more than anything, ends it too.
    if depth >= 24 || out.len() >= 4096 || turn.is_nan() || turn <= MAX_ANGLE * (1.0 + 1e-9) {
        out.push((a, b));
        return;
    }
    let m = (a + b) / 2.0;
    split(curve, it, a, m, near, depth + 1, out);
    split(curve, it, m, b, (m, mid), depth + 1, out);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every moment the same number, to try the summing on plain functions.
    fn all(x: f64) -> Moments {
        Moments([x; 11])
    }

    #[test]
    fn a_smooth_sum_settles_and_says_nothing_is_in_doubt() {
        // The cube of t from 0 to 2 is 4, which one rule has exactly.
        let unsettled = Cell::new([0.0; 11]);
        let sum = settled(
            &mut |t| all(t * t * t),
            (0.0, 2.0),
            24,
            &[4.0; 11],
            &unsettled,
        );
        assert!((sum.0[0] - 4.0).abs() <= 1e-14, "{}", sum.0[0]);
        assert_eq!(unsettled.get(), [0.0; 11]);
    }

    #[test]
    fn a_kink_is_closed_in_on() {
        // The size of t - 1/3 from 0 to 1: 1/18 below the kink and 2/9
        // above, 5/18 in all. No halving lands on a third, so the kink is
        // closed in on, four rules to a halving.
        let unsettled = Cell::new([0.0; 11]);
        let mut f = |t: f64| all((t - 1.0 / 3.0).abs());
        let sum = settled(&mut f, (0.0, 1.0), 96, &[1.0; 11], &unsettled);
        let out = (sum.0[0] - 5.0 / 18.0).abs();
        assert!(out <= 1e-12, "{out}");
        assert!(
            out <= unsettled.get()[0] + 1e-13,
            "{out} {:?}",
            unsettled.get()[0]
        );
    }

    #[test]
    fn what_does_not_settle_is_said_and_covers_the_error() {
        // The root of t from 0 to 1 is 2/3, and no rule sums it well at
        // 0. With work for only two halvings it is still out, and says by
        // at least as much as it is.
        let unsettled = Cell::new([0.0; 11]);
        let mut f = |t: f64| all(t.sqrt());
        let sum = settled(&mut f, (0.0, 1.0), 4, &[1.0; 11], &unsettled);
        let out = (sum.0[0] - 2.0 / 3.0).abs();
        assert!(out > 1e-9, "{out}");
        assert!(unsettled.get()[0] >= out, "{out} {}", unsettled.get()[0]);
        // A jump is the same: 1 from 0.3 on, summing to 0.7.
        let unsettled = Cell::new([0.0; 11]);
        let mut f = |t: f64| all(if t >= 0.3 { 1.0 } else { 0.0 });
        let sum = settled(&mut f, (0.0, 1.0), 8, &[1.0; 11], &unsettled);
        let out = (sum.0[0] - 0.7).abs();
        assert!(out > 1e-9, "{out}");
        assert!(unsettled.get()[0] >= out, "{out} {}", unsettled.get()[0]);
    }
}
