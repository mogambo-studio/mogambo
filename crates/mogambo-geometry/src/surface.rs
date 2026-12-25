use mogambo_math::{Frame3, Point3, Tolerance, Transform3, Vec3, scalar};

use crate::{GeometryError, TAU, angle_of, check_length, check_point, wrap_angle};

/// A plane `S(u,v) = o + u·x + v·y`. Its natural normal is the frame's Z.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plane {
    frame: Frame3,
}

impl Plane {
    /// The placement.
    pub const fn frame(&self) -> &Frame3 {
        &self.frame
    }
}

/// A cylinder `S(u,v) = o + r(cos u·x + sin u·y) + v·z`. Its natural normal
/// points away from the axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cylinder {
    frame: Frame3,
    radius: f64,
}

impl Cylinder {
    /// The placement: Z along the axis.
    pub const fn frame(&self) -> &Frame3 {
        &self.frame
    }

    /// The radius.
    pub const fn radius(&self) -> f64 {
        self.radius
    }
}

/// A cone `S(u,v) = o + (r + v tan α)(cos u·x + sin u·y) + v·z`.
///
/// `r` is the radius in the frame's XY plane and `α` the half-angle, so the
/// cone widens towards positive Z. Only one nappe is used: `v` runs from the
/// apex, at `v = -r / tan α`, upwards. Its natural normal points away from
/// the axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cone {
    frame: Frame3,
    radius: f64,
    half_angle: f64,
    sin: f64,
    cos: f64,
}

impl Cone {
    /// The placement: Z along the axis.
    pub const fn frame(&self) -> &Frame3 {
        &self.frame
    }

    /// The radius in the frame's XY plane.
    pub const fn radius(&self) -> f64 {
        self.radius
    }

    /// The half-angle in radians.
    pub const fn half_angle(&self) -> f64 {
        self.half_angle
    }

    /// The parameter `v` of the apex.
    pub fn apex_v(&self) -> f64 {
        -self.radius * self.cos / self.sin
    }

    fn tan(&self) -> f64 {
        self.sin / self.cos
    }
}

/// A sphere `S(u,v) = o + r(cos v cos u·x + cos v sin u·y + sin v·z)`, with
/// `v` the latitude in `[-π/2, π/2]`. Its natural normal points outwards.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sphere {
    frame: Frame3,
    radius: f64,
}

impl Sphere {
    /// The placement: origin at the centre, Z through the poles.
    pub const fn frame(&self) -> &Frame3 {
        &self.frame
    }

    /// The radius.
    pub const fn radius(&self) -> f64 {
        self.radius
    }
}

/// A torus `S(u,v) = o + (R + r cos v)(cos u·x + sin u·y) + r sin v·z`, with
/// `R > r`. Its natural normal points away from the tube's centre circle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Torus {
    frame: Frame3,
    major: f64,
    minor: f64,
}

impl Torus {
    /// The placement: Z along the axis.
    pub const fn frame(&self) -> &Frame3 {
        &self.frame
    }

    /// The major radius `R`, from the axis to the centre of the tube.
    pub const fn major_radius(&self) -> f64 {
        self.major
    }

    /// The minor radius `r` of the tube.
    pub const fn minor_radius(&self) -> f64 {
        self.minor
    }
}

/// A position on a surface and its partial derivatives up to second order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceDerivatives {
    /// `S(u,v)`.
    pub point: Point3,
    /// `∂S/∂u`.
    pub du: Vec3,
    /// `∂S/∂v`.
    pub dv: Vec3,
    /// `∂²S/∂u²`.
    pub duu: Vec3,
    /// `∂²S/∂u∂v`.
    pub duv: Vec3,
    /// `∂²S/∂v²`.
    pub dvv: Vec3,
}

/// A surface in three dimensions.
///
/// Analytic surfaces are small values; a NURBS surface is shared, so
/// cloning any surface is cheap.
#[derive(Debug, Clone, PartialEq)]
pub enum Surface {
    /// A plane.
    Plane(Plane),
    /// A circular cylinder.
    Cylinder(Cylinder),
    /// A circular cone.
    Cone(Cone),
    /// A sphere.
    Sphere(Sphere),
    /// A torus.
    Torus(Torus),
    /// A NURBS surface, for shapes no analytic surface describes
    /// (record 0017).
    Nurbs(std::sync::Arc<crate::NurbsSurface>),
}

impl Surface {
    /// The plane through the origin of `frame`, spanned by its X and Y axes.
    pub fn plane(tol: &Tolerance, frame: Frame3) -> Result<Self, GeometryError> {
        check_point(tol, "frame origin", frame.origin())?;
        Ok(Self::Plane(Plane { frame }))
    }

    /// A cylinder of `radius` about the Z axis of `frame`.
    pub fn cylinder(tol: &Tolerance, frame: Frame3, radius: f64) -> Result<Self, GeometryError> {
        check_point(tol, "frame origin", frame.origin())?;
        let radius = check_length(tol, "radius", radius)?;
        Ok(Self::Cylinder(Cylinder { frame, radius }))
    }

    /// A cone about the Z axis of `frame`, with `radius` in the frame's XY
    /// plane (zero puts the apex at the origin) and `half_angle` in radians.
    pub fn cone(
        tol: &Tolerance,
        frame: Frame3,
        radius: f64,
        half_angle: f64,
    ) -> Result<Self, GeometryError> {
        check_point(tol, "frame origin", frame.origin())?;
        if radius != 0.0 {
            check_length(tol, "radius", radius)?;
        }
        if !half_angle.is_finite() {
            return Err(GeometryError::NotFinite("half_angle"));
        }
        let (sin, cos) = scalar::sin_cos(half_angle);
        if !(sin > Tolerance::ANGULAR && cos > Tolerance::ANGULAR) || half_angle <= 0.0 {
            return Err(GeometryError::ConeAngleOutOfRange(half_angle));
        }
        Ok(Self::Cone(Cone {
            frame,
            radius,
            half_angle,
            sin,
            cos,
        }))
    }

    /// A sphere of `radius` centred on the origin of `frame`.
    pub fn sphere(tol: &Tolerance, frame: Frame3, radius: f64) -> Result<Self, GeometryError> {
        check_point(tol, "frame origin", frame.origin())?;
        let radius = check_length(tol, "radius", radius)?;
        Ok(Self::Sphere(Sphere { frame, radius }))
    }

    /// A torus about the Z axis of `frame`.
    pub fn torus(
        tol: &Tolerance,
        frame: Frame3,
        major: f64,
        minor: f64,
    ) -> Result<Self, GeometryError> {
        check_point(tol, "frame origin", frame.origin())?;
        let major = check_length(tol, "major radius", major)?;
        let minor = check_length(tol, "minor radius", minor)?;
        if major - minor <= tol.resolution() {
            return Err(GeometryError::TorusSelfIntersects { major, minor });
        }
        Ok(Self::Torus(Torus {
            frame,
            major,
            minor,
        }))
    }

    /// A NURBS surface.
    pub fn nurbs(surface: crate::NurbsSurface) -> Self {
        Self::Nurbs(std::sync::Arc::new(surface))
    }

    /// The period of `u`, if the surface is closed in `u`.
    pub fn u_period(&self) -> Option<f64> {
        match self {
            Self::Plane(_) | Self::Nurbs(_) => None,
            Self::Cylinder(_) | Self::Cone(_) | Self::Sphere(_) | Self::Torus(_) => Some(TAU),
        }
    }

    /// The period of `v`, if the surface is closed in `v`.
    pub fn v_period(&self) -> Option<f64> {
        match self {
            Self::Torus(_) => Some(TAU),
            _ => None,
        }
    }

    /// The point at `(u, v)`.
    pub fn point(&self, u: f64, v: f64) -> Point3 {
        self.derivatives(u, v).point
    }

    /// The unit natural normal at `(u, v)`.
    ///
    /// Computed from the geometry, not from the derivatives, so it is defined
    /// where the parameterisation is singular: at the poles of a sphere it is
    /// the polar axis. At the apex of a cone, where no normal exists, it is
    /// the normal of the generator line through `u`.
    pub fn normal(&self, u: f64, v: f64) -> Vec3 {
        if let Self::Nurbs(n) = self {
            return n.normal(u, v);
        }
        let (su, cu) = scalar::sin_cos(u);
        match self {
            Self::Nurbs(_) => unreachable!("handled above"),
            Self::Plane(p) => p.frame.z(),
            Self::Cylinder(c) => c.frame.vector_to_world(cu, su, 0.0),
            Self::Cone(c) => c.frame.vector_to_world(c.cos * cu, c.cos * su, -c.sin),
            Self::Sphere(s) => {
                let (sv, cv) = scalar::sin_cos(v);
                s.frame.vector_to_world(cv * cu, cv * su, sv)
            }
            Self::Torus(t) => {
                let (sv, cv) = scalar::sin_cos(v);
                t.frame.vector_to_world(cv * cu, cv * su, sv)
            }
        }
    }

    /// The two principal curvatures at `(u, v)`, the smaller first: how
    /// sharply the surface bends in the directions it bends least and
    /// most, each one over a radius, negative where it bends away from
    /// its natural normal as a sphere does and positive where it bends
    /// towards it. `None` where the parameterisation is singular, at a
    /// pole or an apex, where they are not found this way.
    pub fn curvatures(&self, u: f64, v: f64) -> Option<[f64; 2]> {
        let d = self.derivatives(u, v);
        // The first and second fundamental forms.
        let (e, f, g) = (d.du.dot(d.du), d.du.dot(d.dv), d.dv.dot(d.dv));
        let area = e * g - f * f;
        // Singular where one direction has shrunk to nothing beside the
        // other, as at a pole, or the two have come to lie along one
        // another.
        let singular = e.min(g) <= 1e-20 * e.max(g) || area <= 1e-20 * e * g;
        if singular || !area.is_finite() {
            return None;
        }
        let n = self.normal(u, v);
        let (l, m, nn) = (d.duu.dot(n), d.duv.dot(n), d.dvv.dot(n));
        // The bending along two directions square to one another in the
        // surface, the first along u, and the twist between them. From
        // these the two curvatures are a mean and a spread that is a sum
        // of squares, so that where the surface bends alike every way,
        // as a sphere does, nothing is lost to a difference of nearly
        // equal numbers.
        let across = area / e;
        let along_u = l / e;
        let along_other = (f * f / (e * e) * l - 2.0 * f / e * m + nn) / across;
        let twist = (m - f / e * l) / scalar::sqrt(e * across);
        let mean = (along_u + along_other) / 2.0;
        let half = (along_u - along_other) / 2.0;
        let spread = scalar::sqrt(half * half + twist * twist);
        Some([mean - spread, mean + spread])
    }

    /// The point at `(u, v)` and its partial derivatives.
    pub fn derivatives(&self, u: f64, v: f64) -> SurfaceDerivatives {
        if let Self::Nurbs(n) = self {
            return n.derivatives(u, v);
        }
        let (su, cu) = scalar::sin_cos(u);
        match self {
            Self::Nurbs(_) => unreachable!("handled above"),
            Self::Plane(p) => SurfaceDerivatives {
                point: p.frame.to_world(u, v, 0.0),
                du: p.frame.x(),
                dv: p.frame.y(),
                duu: Vec3::ZERO,
                duv: Vec3::ZERO,
                dvv: Vec3::ZERO,
            },
            Self::Cylinder(c) => {
                let (f, r) = (&c.frame, c.radius);
                SurfaceDerivatives {
                    point: f.to_world(r * cu, r * su, v),
                    du: f.vector_to_world(-r * su, r * cu, 0.0),
                    dv: f.z(),
                    duu: f.vector_to_world(-r * cu, -r * su, 0.0),
                    duv: Vec3::ZERO,
                    dvv: Vec3::ZERO,
                }
            }
            Self::Cone(c) => {
                let (f, t) = (&c.frame, c.tan());
                let rho = c.radius + v * t;
                SurfaceDerivatives {
                    point: f.to_world(rho * cu, rho * su, v),
                    du: f.vector_to_world(-rho * su, rho * cu, 0.0),
                    dv: f.vector_to_world(t * cu, t * su, 1.0),
                    duu: f.vector_to_world(-rho * cu, -rho * su, 0.0),
                    duv: f.vector_to_world(-t * su, t * cu, 0.0),
                    dvv: Vec3::ZERO,
                }
            }
            Self::Sphere(s) => {
                let (f, r) = (&s.frame, s.radius);
                let (sv, cv) = scalar::sin_cos(v);
                SurfaceDerivatives {
                    point: f.to_world(r * cv * cu, r * cv * su, r * sv),
                    du: f.vector_to_world(-r * cv * su, r * cv * cu, 0.0),
                    dv: f.vector_to_world(-r * sv * cu, -r * sv * su, r * cv),
                    duu: f.vector_to_world(-r * cv * cu, -r * cv * su, 0.0),
                    duv: f.vector_to_world(r * sv * su, -r * sv * cu, 0.0),
                    dvv: f.vector_to_world(-r * cv * cu, -r * cv * su, -r * sv),
                }
            }
            Self::Torus(t) => {
                let (f, big, r) = (&t.frame, t.major, t.minor);
                let (sv, cv) = scalar::sin_cos(v);
                let rho = big + r * cv;
                SurfaceDerivatives {
                    point: f.to_world(rho * cu, rho * su, r * sv),
                    du: f.vector_to_world(-rho * su, rho * cu, 0.0),
                    dv: f.vector_to_world(-r * sv * cu, -r * sv * su, r * cv),
                    duu: f.vector_to_world(-rho * cu, -rho * su, 0.0),
                    duv: f.vector_to_world(r * sv * su, -r * sv * cu, 0.0),
                    dvv: f.vector_to_world(-r * cv * cu, -r * cv * su, -r * sv),
                }
            }
        }
    }

    /// As [`closest_parameters`](Self::closest_parameters) for `p`, a point
    /// meant to be on the surface, but a freeform surface first looks near
    /// `near` and takes what it finds there if within `within` of `p`.
    pub fn closest_parameters_near(&self, p: Point3, near: (f64, f64), within: f64) -> (f64, f64) {
        match self {
            Self::Nurbs(n) => n.closest_parameters_near(p, near, within),
            _ => self.closest_parameters(p),
        }
    }

    /// The parameters of `p`, a point meant to be on the surface, found
    /// by going on from `near` and not otherwise: None if a freeform
    /// surface has no point within `within` of `p` that is reached from
    /// there. Any other surface has one place for a point, and gives it.
    pub fn parameters_from(&self, p: Point3, near: (f64, f64), within: f64) -> Option<(f64, f64)> {
        match self {
            Self::Nurbs(n) => n.parameters_from(p, near, within),
            _ => Some(self.closest_parameters(p)),
        }
    }

    /// The parameters of the point on the surface closest to `p`.
    ///
    /// Periodic parameters are returned in `[0, 2π)`. Where several points
    /// are equally close, a fixed rule chooses: a point on the axis of a
    /// surface of revolution gets `u = 0`; the centre of a sphere gets
    /// `(0, 0)`; a point on the centre circle of a torus gets `v = 0`.
    pub fn closest_parameters(&self, p: Point3) -> (f64, f64) {
        match self {
            Self::Nurbs(n) => n.closest_parameters(p),
            Self::Plane(pl) => {
                let [a, b, _] = pl.frame.to_local(p);
                (a, b)
            }
            Self::Cylinder(c) => {
                let [a, b, z] = c.frame.to_local(p);
                (angle_of(a, b), z)
            }
            Self::Cone(c) => {
                let [a, b, z] = c.frame.to_local(p);
                let rho = scalar::sqrt(a * a + b * b);
                // Project (rho, z) onto the generator through (r, 0) with
                // direction (sin α, cos α); clamp at the apex.
                let along = (rho - c.radius) * c.sin + z * c.cos;
                let v = (along * c.cos).max(c.apex_v());
                (angle_of(a, b), v)
            }
            Self::Sphere(s) => {
                let [a, b, z] = s.frame.to_local(p);
                let rho = scalar::sqrt(a * a + b * b);
                (angle_of(a, b), scalar::atan2(z, rho))
            }
            Self::Torus(t) => {
                let [a, b, z] = t.frame.to_local(p);
                let rho = scalar::sqrt(a * a + b * b);
                (angle_of(a, b), wrap_angle(scalar::atan2(z, rho - t.major)))
            }
        }
    }

    /// The surface moved by a rigid transform. The parameterisation moves
    /// with it.
    pub fn transformed(&self, t: &Transform3) -> Self {
        match self {
            Self::Plane(p) => Self::Plane(Plane {
                frame: p.frame.transformed(t),
            }),
            Self::Cylinder(c) => Self::Cylinder(Cylinder {
                frame: c.frame.transformed(t),
                ..*c
            }),
            Self::Cone(c) => Self::Cone(Cone {
                frame: c.frame.transformed(t),
                ..*c
            }),
            Self::Sphere(s) => Self::Sphere(Sphere {
                frame: s.frame.transformed(t),
                ..*s
            }),
            Self::Torus(to) => Self::Torus(Torus {
                frame: to.frame.transformed(t),
                ..*to
            }),
            Self::Nurbs(n) => Self::Nurbs(std::sync::Arc::new(n.transformed(t))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mogambo_testkit::Rng;

    fn tol() -> Tolerance {
        Tolerance::default()
    }

    fn random_frame(rng: &mut Rng) -> Frame3 {
        loop {
            let origin = rng.point_in_cube(1000.0);
            if let Some(f) = Frame3::new(origin, rng.unit_vector(), rng.unit_vector()) {
                return f;
            }
        }
    }

    fn random_surface(rng: &mut Rng) -> Surface {
        let t = tol();
        let f = random_frame(rng);
        match rng.index(5) {
            0 => Surface::plane(&t, f).unwrap(),
            1 => Surface::cylinder(&t, f, rng.uniform(0.1, 200.0)).unwrap(),
            2 => Surface::cone(&t, f, rng.uniform(0.0, 100.0), rng.uniform(0.05, 1.5)).unwrap(),
            3 => Surface::sphere(&t, f, rng.uniform(0.1, 200.0)).unwrap(),
            _ => {
                let minor = rng.uniform(0.1, 50.0);
                Surface::torus(&t, f, minor * rng.uniform(1.1, 5.0), minor).unwrap()
            }
        }
    }

    /// Parameters well inside the region where the closest point is unique,
    /// and an offset along the normal that keeps it so.
    fn random_parameters(rng: &mut Rng, s: &Surface) -> (f64, f64, f64) {
        let u = rng.uniform(0.0, TAU);
        match s {
            Surface::Plane(_) => (
                rng.uniform(-500.0, 500.0),
                rng.uniform(-500.0, 500.0),
                rng.uniform(-100.0, 100.0),
            ),
            Surface::Cylinder(c) => (
                u,
                rng.uniform(-500.0, 500.0),
                c.radius * rng.uniform(-0.5, 1.0),
            ),
            Surface::Cone(c) => {
                let v = c.apex_v() + rng.uniform(1.0, 300.0);
                let rho = c.radius + v * c.tan();
                (u, v, rho * rng.uniform(-0.4, 1.0))
            }
            Surface::Sphere(sp) => (
                u,
                rng.uniform(-1.5, 1.5),
                sp.radius * rng.uniform(-0.5, 1.0),
            ),
            Surface::Torus(t) => {
                // Stay clear of the axis on the inner side and of the tube centre.
                let limit = 0.5 * t.minor.min(t.major - t.minor);
                (u, rng.uniform(0.0, TAU), rng.uniform(-limit, limit))
            }
            Surface::Nurbs(_) => unreachable!("random surfaces are analytic"),
        }
    }

    fn same(a: f64, b: f64, period: Option<f64>, scale: f64) -> bool {
        match period {
            Some(p) => {
                let d = (a - b).rem_euclid(p);
                d < 1e-9 || p - d < 1e-9
            }
            None => (a - b).abs() < 1e-9 * scale.max(1.0),
        }
    }

    #[test]
    fn derivatives_match_finite_differences() {
        let mut rng = Rng::new(11);
        let h = 1e-5;
        for _ in 0..500 {
            let s = random_surface(&mut rng);
            let (u, v, _) = random_parameters(&mut rng, &s);
            let d = s.derivatives(u, v);
            let scale = d.du.norm().max(d.dv.norm()).max(1.0);
            let close = |a: Vec3, b: Vec3| (a - b).norm() < 1e-4 * scale;
            let du = (s.point(u + h, v) - s.point(u - h, v)) * (0.5 / h);
            let dv = (s.point(u, v + h) - s.point(u, v - h)) * (0.5 / h);
            assert!(close(du, d.du) && close(dv, d.dv), "{s:?}");
            let duu = (s.derivatives(u + h, v).du - s.derivatives(u - h, v).du) * (0.5 / h);
            let duv = (s.derivatives(u, v + h).du - s.derivatives(u, v - h).du) * (0.5 / h);
            let dvv = (s.derivatives(u, v + h).dv - s.derivatives(u, v - h).dv) * (0.5 / h);
            assert!(
                close(duu, d.duu) && close(duv, d.duv) && close(dvv, d.dvv),
                "{s:?}"
            );
        }
    }

    #[test]
    fn normal_is_unit_perpendicular_and_agrees_with_derivatives() {
        let mut rng = Rng::new(12);
        for _ in 0..1000 {
            let s = random_surface(&mut rng);
            let (u, v, _) = random_parameters(&mut rng, &s);
            let n = s.normal(u, v);
            let d = s.derivatives(u, v);
            assert!((n.norm() - 1.0).abs() < 1e-14);
            assert!(n.dot(d.du).abs() < 1e-10 * d.du.norm().max(1.0));
            assert!(n.dot(d.dv).abs() < 1e-10 * d.dv.norm().max(1.0));
            let natural = d.du.cross(d.dv).normalized().unwrap();
            assert!((natural - n).norm() < 1e-9, "{s:?}");
        }
    }

    #[test]
    fn poles_and_apex_have_normals() {
        let t = tol();
        let sphere = Surface::sphere(&t, Frame3::WORLD, 2.0).unwrap();
        assert_eq!(sphere.normal(1.0, scalar::PI / 2.0).z, 1.0);
        let cone = Surface::cone(&t, Frame3::WORLD, 0.0, 0.5).unwrap();
        let n = cone.normal(0.0, 0.0);
        assert!((n.norm() - 1.0).abs() < 1e-15 && n.z < 0.0);
    }

    /// A point offset along the normal comes back to its own parameters.
    #[test]
    fn closest_parameters_invert_evaluation() {
        let mut rng = Rng::new(13);
        for _ in 0..3000 {
            let s = random_surface(&mut rng);
            let (u, v, offset) = random_parameters(&mut rng, &s);
            let p = s.point(u, v) + s.normal(u, v) * offset;
            let (fu, fv) = s.closest_parameters(p);
            assert!(
                same(fu, u, s.u_period(), u.abs()) && same(fv, v, s.v_period(), v.abs()),
                "{s:?}: ({u}, {v}) + {offset} came back as ({fu}, {fv})"
            );
        }
    }

    #[test]
    fn closest_point_beats_sampling() {
        let mut rng = Rng::new(14);
        for _ in 0..200 {
            let s = random_surface(&mut rng);
            let (u0, v0, _) = random_parameters(&mut rng, &s);
            let p = s.point(u0, v0) + rng.unit_vector() * rng.uniform(0.0, 50.0);
            let (u, v) = s.closest_parameters(p);
            let best = p.distance(s.point(u, v));
            for _ in 0..500 {
                let (su, sv, _) = random_parameters(&mut rng, &s);
                assert!(best <= p.distance(s.point(su, sv)) + 1e-9, "{s:?}");
            }
        }
    }

    #[test]
    fn ties_follow_the_fixed_rules() {
        let t = tol();
        let sphere = Surface::sphere(&t, Frame3::WORLD, 2.0).unwrap();
        assert_eq!(sphere.closest_parameters(Point3::ORIGIN), (0.0, 0.0));
        let cylinder = Surface::cylinder(&t, Frame3::WORLD, 2.0).unwrap();
        assert_eq!(
            cylinder.closest_parameters(Point3::new(0.0, 0.0, 5.0)),
            (0.0, 5.0)
        );
        let torus = Surface::torus(&t, Frame3::WORLD, 5.0, 1.0).unwrap();
        assert_eq!(
            torus.closest_parameters(Point3::new(5.0, 0.0, 0.0)),
            (0.0, 0.0)
        );
        let cone = Surface::cone(&t, Frame3::WORLD, 1.0, 0.5).unwrap();
        let (_, v) = cone.closest_parameters(Point3::new(0.0, 0.0, -100.0));
        let Surface::Cone(c) = cone else {
            unreachable!()
        };
        assert_eq!(v, c.apex_v());
    }

    #[test]
    fn transforms_commute_with_evaluation() {
        let mut rng = Rng::new(15);
        for _ in 0..200 {
            let s = random_surface(&mut rng);
            let motion = Transform3::rotation(
                rng.point_in_cube(100.0),
                rng.unit_vector(),
                rng.uniform(-360.0, 360.0),
            );
            let (u, v, _) = random_parameters(&mut rng, &s);
            let moved = s.transformed(&motion);
            assert!(
                moved
                    .point(u, v)
                    .distance(motion.apply_point(s.point(u, v)))
                    < 1e-9
            );
            assert!((moved.normal(u, v) - motion.apply_vector(s.normal(u, v))).norm() < 1e-12);
        }
    }

    #[test]
    fn degenerate_surfaces_are_rejected() {
        let t = tol();
        let f = Frame3::WORLD;
        assert!(matches!(
            Surface::cylinder(&t, f, 0.0),
            Err(GeometryError::LengthOutOfRange { .. })
        ));
        assert!(matches!(
            Surface::cone(&t, f, 1.0, 0.0),
            Err(GeometryError::ConeAngleOutOfRange(_))
        ));
        assert!(matches!(
            Surface::cone(&t, f, 1.0, scalar::PI / 2.0),
            Err(GeometryError::ConeAngleOutOfRange(_))
        ));
        assert!(matches!(
            Surface::cone(&t, f, -1.0, 0.5),
            Err(GeometryError::LengthOutOfRange { .. })
        ));
        assert!(matches!(
            Surface::torus(&t, f, 1.0, 1.0),
            Err(GeometryError::TorusSelfIntersects { .. })
        ));
        assert!(matches!(
            Surface::sphere(&t, f, 2e6),
            Err(GeometryError::LengthOutOfRange { .. })
        ));
    }

    #[test]
    fn curvatures_are_one_over_the_radii() {
        let tol = Tolerance::default();
        let near = |got: Option<[f64; 2]>, want: [f64; 2]| {
            let got = got.expect("not singular");
            assert!(
                (got[0] - want[0]).abs() < 1e-12 && (got[1] - want[1]).abs() < 1e-12,
                "{got:?} vs {want:?}"
            );
        };
        // A plane does not bend; a cylinder bends one way, away from its
        // outward normal, at one over its radius.
        near(
            Surface::plane(&tol, Frame3::WORLD)
                .unwrap()
                .curvatures(3.0, -2.0),
            [0.0, 0.0],
        );
        let cylinder = Surface::cylinder(&tol, Frame3::WORLD, 3.0).unwrap();
        near(cylinder.curvatures(1.1, 7.0), [-1.0 / 3.0, 0.0]);
        // A sphere bends alike every way, and at its pole the
        // parameters are singular.
        let sphere = Surface::sphere(&tol, Frame3::WORLD, 5.0).unwrap();
        near(sphere.curvatures(0.4, 0.9), [-0.2, -0.2]);
        assert!(sphere.curvatures(0.4, scalar::PI / 2.0).is_none());
        // A ring of radius 10 with a tube of radius 2: round the tube at
        // a half everywhere; round the axis at one over 12 on its outer
        // rim, where it bends away, and one over 8 on its inner, where
        // it bends towards.
        let torus = Surface::torus(&tol, Frame3::WORLD, 10.0, 2.0).unwrap();
        near(torus.curvatures(0.3, 0.0), [-0.5, -1.0 / 12.0]);
        near(torus.curvatures(0.3, scalar::PI), [-0.5, 1.0 / 8.0]);
        // A quarter of a cylinder of radius 4 as a NURBS surface.
        let w = crate::arc_weight(scalar::PI / 2.0);
        let quarter = crate::NurbsSurface::new(
            &tol,
            2,
            1,
            vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            vec![0.0, 0.0, 1.0, 1.0],
            3,
            2,
            vec![
                Point3::new(4.0, 0.0, 0.0),
                Point3::new(4.0, 0.0, 6.0),
                Point3::new(4.0, 4.0, 0.0),
                Point3::new(4.0, 4.0, 6.0),
                Point3::new(0.0, 4.0, 0.0),
                Point3::new(0.0, 4.0, 6.0),
            ],
            vec![1.0, 1.0, w, w, 1.0, 1.0],
        )
        .unwrap();
        near(Surface::nurbs(quarter).curvatures(0.3, 0.6), [-0.25, 0.0]);
    }
}
