//! How near two edges come to one another, exactly where it can be said
//! exactly.
//!
//! A straight edge and an arc of a circle are each given by a few
//! numbers, and the least distance between two of them is found from
//! those numbers with no walking along either: it is attained at an end
//! of one, or where the two cross, or at one of a few places in the
//! middle of both that their shapes fix. That holds for two straight
//! edges anywhere; for a straight edge and an arc where the edge lies
//! across the circle's axis or along it; and for two arcs whose circles
//! lie in the same plane or in planes side by side. Those are the edges
//! of flat faces and of round walls square to them, which is what a
//! blend looks at. For any other pair, and for edges that are traced or
//! are splines, there is no such answer here, and the caller goes along
//! the edge instead and says so.

use mogambo_geometry::{Circle, Curve};
use mogambo_math::{Point3, Vec3, scalar};

/// A straight edge or an arc, as its ends or its circle and its angles.
#[derive(Clone, Copy)]
enum Piece<'a> {
    Straight {
        a: Point3,
        b: Point3,
    },
    Arc {
        circle: &'a Circle,
        lo: f64,
        hi: f64,
    },
}

const TURN: f64 = 2.0 * scalar::PI;

fn piece(curve: &Curve, [t0, t1]: [f64; 2]) -> Option<Piece<'_>> {
    let (lo, hi) = (t0.min(t1), t0.max(t1));
    match curve {
        Curve::Line(_) => Some(Piece::Straight {
            a: curve.point(lo),
            b: curve.point(hi),
        }),
        Curve::Circle(circle) => Some(Piece::Arc { circle, lo, hi }),
        _ => None,
    }
}

/// Whether the arc from `lo` to `hi` has the angle `angle` in it.
fn within(angle: f64, lo: f64, hi: f64) -> bool {
    if hi - lo >= TURN - 1e-12 {
        return true;
    }
    let mut past = (angle - lo) % TURN;
    if past < 0.0 {
        past += TURN;
    }
    // An end counts, to rounding either way round.
    past <= hi - lo + 1e-12 || past >= TURN - 1e-12
}

/// A point as the circle sees it: its angle round, how far out, how high.
fn about(circle: &Circle, p: Point3) -> (f64, f64, f64) {
    let [x, y, h] = circle.frame().to_local(p);
    (scalar::atan2(y, x), scalar::sqrt(x * x + y * y), h)
}

fn on(circle: &Circle, angle: f64) -> Point3 {
    let (sin, cos) = scalar::sin_cos(angle);
    circle
        .frame()
        .to_world(circle.radius() * cos, circle.radius() * sin, 0.0)
}

/// From a point to the nearest of a piece.
fn from_point(p: Point3, to: Piece<'_>) -> f64 {
    match to {
        Piece::Straight { a, b } => {
            let d = b - a;
            let len2 = d.dot(d);
            let s = if len2 > 0.0 {
                ((p - a).dot(d) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (a + d * s).distance(p)
        }
        Piece::Arc { circle, lo, hi } => {
            let (angle, out, h) = about(circle, p);
            let r = circle.radius();
            // On the axis every point of the circle is as near.
            if out <= 1e-12 * (1.0 + r) || within(angle, lo, hi) {
                scalar::sqrt((out - r) * (out - r) + h * h)
            } else {
                on(circle, lo).distance(p).min(on(circle, hi).distance(p))
            }
        }
    }
}

fn ends(piece: Piece<'_>) -> [Point3; 2] {
    match piece {
        Piece::Straight { a, b } => [a, b],
        Piece::Arc { circle, lo, hi } => [on(circle, lo), on(circle, hi)],
    }
}

/// The least distance between the edge on `first` over its interval and
/// the edge on `second` over its own, if both are straight or arcs of
/// circles and stand to one another in one of the ways this module has
/// an exact answer for; `None` if not.
pub(crate) fn least_distance(
    first: &Curve,
    first_interval: [f64; 2],
    second: &Curve,
    second_interval: [f64; 2],
) -> Option<f64> {
    let (p, q) = (
        piece(first, first_interval)?,
        piece(second, second_interval)?,
    );
    // At an end of one or the other.
    let mut least = f64::INFINITY;
    for e in ends(p) {
        least = least.min(from_point(e, q));
    }
    for e in ends(q) {
        least = least.min(from_point(e, p));
    }
    // Or in the middle of both.
    let middle = match (p, q) {
        (Piece::Straight { a, b }, Piece::Straight { a: c, b: d }) => Some(straights(a, b, c, d)),
        (Piece::Straight { a, b }, arc @ Piece::Arc { .. })
        | (arc @ Piece::Arc { .. }, Piece::Straight { a, b }) => straight_and_arc(a, b, arc),
        (
            Piece::Arc { circle, lo, hi },
            Piece::Arc {
                circle: other,
                lo: other_lo,
                hi: other_hi,
            },
        ) => arcs((circle, lo, hi), (other, other_lo, other_hi)),
    }?;
    Some(least.min(middle))
}

/// Two straight edges, in the middle of both: where the lines they lie
/// on come nearest, if that is on both edges.
fn straights(a: Point3, b: Point3, c: Point3, d: Point3) -> f64 {
    let (u, v, w) = (b - a, d - c, a - c);
    let (uu, uv, vv, uw, vw) = (u.dot(u), u.dot(v), v.dot(v), u.dot(w), v.dot(w));
    let den = uu * vv - uv * uv;
    // Parallel, or one of no length: the ends have it.
    if den <= 1e-12 * uu * vv || uu == 0.0 || vv == 0.0 {
        return f64::INFINITY;
    }
    let (s, t) = ((uv * vw - vv * uw) / den, (uu * vw - uv * uw) / den);
    if (0.0..=1.0).contains(&s) && (0.0..=1.0).contains(&t) {
        (a + u * s).distance(c + v * t)
    } else {
        f64::INFINITY
    }
}

/// A straight edge and an arc, in the middle of both. `None` unless the
/// edge lies across the circle's axis, as in its plane or one beside it,
/// or along the axis.
fn straight_and_arc(a: Point3, b: Point3, arc: Piece<'_>) -> Option<f64> {
    let Piece::Arc { circle, lo, hi } = arc else {
        return None;
    };
    let (axis, centre, r) = (circle.frame().z(), circle.frame().origin(), circle.radius());
    let length = a.distance(b);
    if length == 0.0 {
        return Some(f64::INFINITY);
    }
    let d = (b - a) * (1.0 / length);
    let lean = d.dot(axis);
    if lean.abs() >= 1.0 - 1e-12 {
        // Along the axis: where it comes through the circle's plane.
        let s = -(a - centre).dot(axis) / lean;
        return Some(if (0.0..=length).contains(&s) {
            from_point(a + d * s, arc)
        } else {
            f64::INFINITY
        });
    }
    if lean.abs() > 1e-12 {
        return None;
    }
    // Across the axis, at one height above the circle's plane. Seen
    // along the axis: the edge crosses the circle, or comes nearest it
    // at the foot of the line from the centre square to the edge.
    let height = (a - centre).dot(axis);
    let flat = |p: Point3| p - axis * (p - centre).dot(axis);
    let s = (centre - a).dot(d);
    let foot = flat(a + d * s);
    let off = foot.distance(centre);
    let mut least = f64::INFINITY;
    if off < r {
        let half = scalar::sqrt(r * r - off * off);
        for t in [s - half, s + half] {
            if (0.0..=length).contains(&t) && within(about(circle, flat(a + d * t)).0, lo, hi) {
                least = least.min(height.abs());
            }
        }
    } else if (0.0..=length).contains(&s) && within(about(circle, foot).0, lo, hi) {
        least = least.min(scalar::sqrt((off - r) * (off - r) + height * height));
    }
    Some(least)
}

/// Two arcs, in the middle of both. `None` unless their circles lie in
/// one plane or in planes side by side.
fn arcs(
    (first, lo, hi): (&Circle, f64, f64),
    (second, other_lo, other_hi): (&Circle, f64, f64),
) -> Option<f64> {
    let axis = first.frame().z();
    if axis.cross(second.frame().z()).norm() > 1e-12 {
        return None;
    }
    let (c, r) = (first.frame().origin(), first.radius());
    let (k, q) = (second.frame().origin(), second.radius());
    let height = (k - c).dot(axis);
    // The second centre seen in the first's plane.
    let across: Vec3 = (k - c) - axis * height;
    let apart = across.norm();
    let on_first = |p: Point3| within(about(first, p).0, lo, hi);
    let on_second = |p: Point3| within(about(second, p + axis * height).0, other_lo, other_hi);
    let mut least = f64::INFINITY;
    if apart <= 1e-12 * (1.0 + r + q) {
        // About one axis: the same way out from it on both, wherever
        // both have a point that way. An end of one that the other
        // faces, or either being a whole circle, says so.
        let faces = |p: Point3, own: &Circle, lo: f64, hi: f64| within(about(own, p).0, lo, hi);
        let both = [on(first, lo), on(first, hi)]
            .into_iter()
            .any(|p| faces(p, second, other_lo, other_hi))
            || [on(second, other_lo), on(second, other_hi)]
                .into_iter()
                .any(|p| faces(p, first, lo, hi));
        if both {
            least = scalar::sqrt((r - q) * (r - q) + height * height);
        }
        return Some(least);
    }
    let u = across * (1.0 / apart);
    let centre_two = c + across;
    // Where the circles cross, seen along the axis.
    if (r - q).abs() <= apart && apart <= r + q {
        let along = (apart * apart + r * r - q * q) / (2.0 * apart);
        let half = scalar::sqrt((r * r - along * along).max(0.0));
        let side = axis.cross(u);
        for sign in [1.0, -1.0] {
            let p = c + u * along + side * (half * sign);
            if on_first(p) && on_second(p) {
                least = least.min(height.abs());
            }
        }
    }
    // On the line through both centres, either way out from each.
    for s in [1.0, -1.0] {
        for t in [1.0, -1.0] {
            let (p, w) = (c + u * (r * s), centre_two + u * (q * t));
            if on_first(p) && on_second(w) {
                let flat = p.distance(w);
                least = least.min(scalar::sqrt(flat * flat + height * height));
            }
        }
    }
    Some(least)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mogambo_math::{Frame3, Tolerance};
    use mogambo_testkit::Rng;

    /// By going along both, finely: an answer to compare with, good to
    /// about the step along each.
    fn walked(first: &Curve, a: [f64; 2], second: &Curve, b: [f64; 2]) -> f64 {
        let n = 600;
        let at =
            |c: &Curve, [lo, hi]: [f64; 2], k: usize| c.point(lo + (hi - lo) * k as f64 / n as f64);
        let mut least = f64::INFINITY;
        for i in 0..=n {
            let p = at(first, a, i);
            for j in 0..=n {
                least = least.min(p.distance(at(second, b, j)));
            }
        }
        least
    }

    fn unit(rng: &mut Rng) -> f64 {
        rng.index(2001) as f64 / 1000.0 - 1.0
    }

    #[test]
    fn exact_distances_agree_with_walking_along_both_edges() {
        let tol = Tolerance::default();
        let mut rng = Rng::new(0x004E_4541);
        // Edges of flat faces square to one axis and of round walls
        // about it: straight edges across it or along it, and arcs
        // about lines along it.
        // Most of them at one height, so that pairs lie in one plane and
        // cross.
        let level = |rng: &mut Rng| {
            if rng.index(2) == 0 {
                0.0
            } else {
                2.0 * unit(rng)
            }
        };
        let straight = |rng: &mut Rng| {
            let a = Point3::new(4.0 * unit(rng), 4.0 * unit(rng), level(rng));
            let (dir, length) = if rng.index(3) == 0 {
                (Vec3::Z, 0.5 + 2.0 * unit(rng).abs())
            } else {
                let (sin, cos) = scalar::sin_cos(scalar::PI * unit(rng));
                (Vec3::new(cos, sin, 0.0), 0.5 + 6.0 * unit(rng).abs())
            };
            (Curve::line(&tol, a, dir).unwrap(), [0.0, length])
        };
        let arc = |rng: &mut Rng| {
            let centre = Point3::new(3.0 * unit(rng), 3.0 * unit(rng), level(rng));
            let (sin, cos) = scalar::sin_cos(scalar::PI * unit(rng));
            let up = if rng.index(2) == 0 { Vec3::Z } else { -Vec3::Z };
            let frame = Frame3::new(centre, up, Vec3::new(cos, sin, 0.0)).unwrap();
            let curve = Curve::circle(&tol, frame, 0.5 + 3.0 * unit(rng).abs()).unwrap();
            let lo = scalar::PI * (1.0 + unit(rng));
            let span = if rng.index(4) == 0 {
                TURN
            } else {
                0.2 + 5.0 * unit(rng).abs()
            };
            (curve, [lo, lo + span])
        };
        let mut worst: f64 = 0.0;
        let mut zeros = 0;
        for case in 0..800 {
            let (a, ia) = if rng.index(2) == 0 {
                straight(&mut rng)
            } else {
                arc(&mut rng)
            };
            let (b, ib) = if rng.index(2) == 0 {
                straight(&mut rng)
            } else {
                arc(&mut rng)
            };
            let exact = least_distance(&a, ia, &b, ib)
                .unwrap_or_else(|| panic!("case {case}: no exact answer"));
            let by_walking = walked(&a, ia, &b, ib);
            // Walking is never under the true least, and over it by no
            // more than a step along each edge.
            let step = (a.length(ia[0], ia[1]) + b.length(ib[0], ib[1])) / 600.0;
            assert!(
                exact <= by_walking + 1e-9 && by_walking <= exact + step,
                "case {case}: exactly {exact}, by walking {by_walking}, a step being {step}"
            );
            worst = worst.max(by_walking - exact);
            zeros += usize::from(exact < 1e-12);
        }
        println!("800 pairs of edges: walking is over by at most {worst}; {zeros} pairs cross");
        assert!(zeros > 20, "too few pairs cross to have tested crossing");
    }

    #[test]
    fn pairs_with_no_exact_answer_say_so() {
        let tol = Tolerance::default();
        let tilted = Frame3::new(Point3::ORIGIN, Vec3::new(1.0, 0.0, 1.0), Vec3::Y).unwrap();
        let a = Curve::circle(&tol, tilted, 2.0).unwrap();
        let b = Curve::circle(&tol, Frame3::WORLD, 2.0).unwrap();
        assert_eq!(least_distance(&a, [0.0, 1.0], &b, [0.0, 1.0]), None);
        let slant = Curve::line(&tol, Point3::ORIGIN, Vec3::new(1.0, 0.0, 1.0)).unwrap();
        assert_eq!(least_distance(&slant, [0.0, 1.0], &b, [0.0, 1.0]), None);
    }
}
