use crate::{Point3, Tolerance, Transform3, Vec3};

/// A placement: an origin and a right-handed orthonormal basis.
///
/// Analytic geometry is defined in a frame's local coordinates. The basis
/// satisfies `y = z × x`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame3 {
    origin: Point3,
    x: Vec3,
    y: Vec3,
    z: Vec3,
}

impl Frame3 {
    /// The world frame: origin at the origin, axes along X, Y and Z.
    pub const WORLD: Self = Self {
        origin: Point3::ORIGIN,
        x: Vec3::X,
        y: Vec3::Y,
        z: Vec3::Z,
    };

    /// Builds a frame from an origin, a `z` direction and an approximate `x`
    /// direction. `x` is made exactly perpendicular to `z`.
    ///
    /// Returns `None` if either direction has no length, or if they are
    /// parallel, so that no `x` perpendicular to `z` can be chosen from them.
    pub fn new(origin: Point3, z: Vec3, x_hint: Vec3) -> Option<Self> {
        let z = z.normalized()?;
        let hint = x_hint.normalized()?;
        if z.cross(hint).norm() <= Tolerance::ANGULAR {
            return None;
        }
        let x = (hint - z * hint.dot(z)).normalized()?;
        Some(Self {
            origin,
            x,
            y: z.cross(x),
            z,
        })
    }

    /// The origin.
    pub const fn origin(&self) -> Point3 {
        self.origin
    }

    /// The unit X axis.
    pub const fn x(&self) -> Vec3 {
        self.x
    }

    /// The unit Y axis.
    pub const fn y(&self) -> Vec3 {
        self.y
    }

    /// The unit Z axis.
    pub const fn z(&self) -> Vec3 {
        self.z
    }

    /// The world position of the local coordinates `(a, b, c)`.
    pub fn to_world(&self, a: f64, b: f64, c: f64) -> Point3 {
        self.origin + self.vector_to_world(a, b, c)
    }

    /// The world direction of the local components `(a, b, c)`.
    pub fn vector_to_world(&self, a: f64, b: f64, c: f64) -> Vec3 {
        self.x * a + self.y * b + self.z * c
    }

    /// The local coordinates of a world position.
    pub fn to_local(&self, p: Point3) -> [f64; 3] {
        self.vector_to_local(p - self.origin)
    }

    /// The local components of a world direction.
    pub fn vector_to_local(&self, v: Vec3) -> [f64; 3] {
        [v.dot(self.x), v.dot(self.y), v.dot(self.z)]
    }

    /// The frame moved by a rigid transform.
    pub fn transformed(&self, t: &Transform3) -> Self {
        Self {
            origin: t.apply_point(self.origin),
            x: t.apply_vector(self.x),
            y: t.apply_vector(self.y),
            z: t.apply_vector(self.z),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn construction_orthogonalises_x() {
        let f = Frame3::new(
            Point3::new(1.0, 2.0, 3.0),
            Vec3::Z,
            Vec3::new(1.0, 0.0, 5.0),
        )
        .unwrap();
        assert_eq!(f.x(), Vec3::X);
        assert_eq!(f.y(), Vec3::Y);
        assert_eq!(f.z(), Vec3::Z);
    }

    #[test]
    fn parallel_or_zero_directions_are_rejected() {
        assert!(Frame3::new(Point3::ORIGIN, Vec3::Z, Vec3::new(0.0, 0.0, -2.0)).is_none());
        assert!(Frame3::new(Point3::ORIGIN, Vec3::ZERO, Vec3::X).is_none());
        assert!(Frame3::new(Point3::ORIGIN, Vec3::Z, Vec3::ZERO).is_none());
    }

    #[test]
    fn local_and_world_coordinates_are_inverse() {
        let f = Frame3::new(
            Point3::new(10.0, -4.0, 2.5),
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(-1.0, 0.5, 0.0),
        )
        .unwrap();
        let p = f.to_world(3.0, -7.0, 0.25);
        let [a, b, c] = f.to_local(p);
        assert!((a - 3.0).abs() < 1e-14 && (b + 7.0).abs() < 1e-14 && (c - 0.25).abs() < 1e-14);
        assert!((f.x().cross(f.y()) - f.z()).norm() < 1e-15);
    }
}
