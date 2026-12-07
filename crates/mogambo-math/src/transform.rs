use crate::scalar;
use crate::{Point3, Vec3};

/// A rigid motion: a rotation followed by a translation.
///
/// The rotation is stored as a 3x3 matrix in row order. Only rigid motions can
/// be built through the public constructors, so a `Transform3` never scales or
/// shears.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform3 {
    rows: [[f64; 3]; 3],
    translation: Vec3,
}

impl Transform3 {
    /// The transform that leaves everything where it is.
    pub const IDENTITY: Self = Self {
        rows: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        translation: Vec3::ZERO,
    };

    /// A pure translation.
    pub const fn translation(by: Vec3) -> Self {
        Self {
            rows: Self::IDENTITY.rows,
            translation: by,
        }
    }

    /// A rotation about the line through `about` in the direction `axis`, by
    /// `angle_deg` degrees, counter-clockwise when looking against the axis.
    ///
    /// `axis` must be a unit vector; use [`Vec3::normalized`] first. Multiples
    /// of 90 degrees about a coordinate axis are exact.
    pub fn rotation(about: Point3, axis: Vec3, angle_deg: f64) -> Self {
        debug_assert!(
            (axis.norm_squared() - 1.0).abs() < 1e-12,
            "rotation axis must be a unit vector"
        );
        let (s, c) = scalar::sin_cos_deg(angle_deg);
        let t = 1.0 - c;
        let Vec3 { x, y, z } = axis;
        // Rodrigues' rotation formula.
        let rows = [
            [t * x * x + c, t * x * y - s * z, t * x * z + s * y],
            [t * x * y + s * z, t * y * y + c, t * y * z - s * x],
            [t * x * z - s * y, t * y * z + s * x, t * z * z + c],
        ];
        // Rotating about a point p is: move p to the origin, rotate, move back.
        let rotated_origin = rotate(&rows, about.to_vec());
        Self {
            rows,
            translation: about.to_vec() - rotated_origin,
        }
    }

    /// Applies the transform to a position.
    pub fn apply_point(&self, p: Point3) -> Point3 {
        let r = rotate(&self.rows, p.to_vec()) + self.translation;
        Point3::new(r.x, r.y, r.z)
    }

    /// Applies the transform to a direction. Translation does not affect
    /// directions.
    pub fn apply_vector(&self, v: Vec3) -> Vec3 {
        rotate(&self.rows, v)
    }

    /// Returns the transform that applies `self` first and `next` second.
    pub fn then(&self, next: &Self) -> Self {
        let mut rows = [[0.0; 3]; 3];
        for (i, row) in rows.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().enumerate() {
                *cell = next.rows[i][0] * self.rows[0][j]
                    + next.rows[i][1] * self.rows[1][j]
                    + next.rows[i][2] * self.rows[2][j];
            }
        }
        Self {
            rows,
            translation: rotate(&next.rows, self.translation) + next.translation,
        }
    }
}

fn rotate(rows: &[[f64; 3]; 3], v: Vec3) -> Vec3 {
    Vec3::new(
        rows[0][0] * v.x + rows[0][1] * v.y + rows[0][2] * v.z,
        rows[1][0] * v.x + rows[1][1] * v.y + rows[1][2] * v.z,
        rows[2][0] * v.x + rows[2][1] * v.y + rows[2][2] * v.z,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quarter_turn_about_z_is_exact() {
        let t = Transform3::rotation(Point3::ORIGIN, Vec3::Z, 90.0);
        assert_eq!(
            t.apply_point(Point3::new(1.0, 0.0, 0.0)),
            Point3::new(0.0, 1.0, 0.0)
        );
        assert_eq!(t.apply_vector(Vec3::Y), -Vec3::X);
    }

    #[test]
    fn rotation_about_a_point_fixes_that_point() {
        let p = Point3::new(3.0, -2.0, 7.0);
        let axis = Vec3::new(1.0, 2.0, 2.0).normalized().unwrap();
        let t = Transform3::rotation(p, axis, 37.0);
        assert!(t.apply_point(p).distance(p) < 1e-14);
    }

    #[test]
    fn rotation_preserves_distance() {
        let axis = Vec3::new(1.0, 1.0, 1.0).normalized().unwrap();
        let t = Transform3::rotation(Point3::new(1.0, 0.0, 0.0), axis, 123.4);
        let a = Point3::new(1.0, 2.0, 3.0);
        let b = Point3::new(-4.0, 0.5, 9.0);
        let before = a.distance(b);
        let after = t.apply_point(a).distance(t.apply_point(b));
        assert!((before - after).abs() < 1e-13);
    }

    #[test]
    fn then_composes_in_order() {
        let turn = Transform3::rotation(Point3::ORIGIN, Vec3::Z, 90.0);
        let shift = Transform3::translation(Vec3::new(10.0, 0.0, 0.0));
        let p = Point3::new(1.0, 0.0, 0.0);
        assert_eq!(
            turn.then(&shift).apply_point(p),
            Point3::new(10.0, 1.0, 0.0)
        );
        assert_eq!(
            shift.then(&turn).apply_point(p),
            Point3::new(0.0, 11.0, 0.0)
        );
    }
}
