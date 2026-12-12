//! The hollow a shell cuts from a revolution that turns less than a whole
//! turn (record 0017).
//!
//! The profile moves inward as for a whole turn and is turned the same way.
//! What lies within the wall's thickness of a closed cap is then taken from
//! it: a slab on the cap's half-plane, and a cylinder about the axis, where
//! the two caps meet. Together they are exactly the points nearer a cap
//! face than the thickness, so the walls at the caps are as thick as the
//! others and every surface keeps its kind. An open cap gets no slab, and
//! the hollow is turned a little past it so the cut breaks through.

use mogambo_math::{Frame3, Transform3, Vec3};
use mogambo_sketch::Sketch;
use mogambo_topology::Body;

use crate::{BooleanOp, boolean, extrude, revolve, shell_revolved_profile};

/// How far past an open cap the hollow turns, in degrees.
const PAST: f64 = 1.0;

/// The hollow to cut from the body that `sketch`, turned `angle_deg` about
/// the axis through `axis_origin` along `axis_direction` (sketch
/// coordinates), made: walls `thickness` thick, without the face of profile
/// curve `open_curve` if given, and without the start or end cap if
/// `open_start` or `open_end`.
#[allow(clippy::too_many_arguments)]
pub fn revolved_shell_tool(
    feature: &str,
    sketch_id: &str,
    sketch: &Sketch,
    plane: Frame3,
    axis_origin: [f64; 2],
    axis_direction: [f64; 2],
    angle_deg: f64,
    thickness: f64,
    open_curve: Option<&str>,
    (open_start, open_end): (bool, bool),
) -> Result<Body, String> {
    let t = thickness;
    let inner = shell_revolved_profile(sketch, axis_origin, axis_direction, t, open_curve)?;
    let fail = |what: &str, e: String| format!("the hollow's {what}: {e}");
    let a = plane.to_world(axis_origin[0], axis_origin[1], 0.0);
    let u = plane
        .vector_to_world(axis_direction[0], axis_direction[1], 0.0)
        .normalized()
        .ok_or("the axis has no direction")?;
    let sign = angle_deg.signum();
    // Turned past each open cap, but never more than a whole turn.
    let before = if open_start { PAST } else { 0.0 };
    let after = if open_end { PAST } else { 0.0 };
    let span = (angle_deg.abs() + before + after).min(360.0);
    let start = Transform3::rotation(a, u, -sign * before);
    let mut hollow = revolve(
        feature,
        sketch_id,
        &inner,
        plane.transformed(&start),
        axis_origin,
        axis_direction,
        sign * span,
    )
    .map_err(|e| fail("turn", e.to_string()))?;
    if open_start && open_end {
        return Ok(hollow);
    }
    // The radial direction towards the profile, at the start and the end.
    let mut size: f64 = t;
    let mut side = Vec3::ZERO;
    for (_, e) in sketch.entities() {
        if let mogambo_sketch::Entity::Point { x, y } = e {
            let p = plane.to_world(*x, *y, 0.0) - a;
            let radial = p - u * p.dot(u);
            if radial.norm() > side.norm() {
                side = radial;
            }
            size = size.max(p.norm());
        }
    }
    let d0 = side.normalized().ok_or("the profile lies on the axis")?;
    let d1 = Transform3::rotation(a, u, angle_deg).apply_vector(d0);
    let far = 4.0 * size + 10.0 * t;
    let cut = |body: Body, tool: Body, what: &str| -> Result<Body, String> {
        boolean(&body, &tool, BooleanOp::Subtract)
            .map_err(|e| fail(what, e.to_string()))?
            .ok_or_else(|| format!("the walls are thicker than the {what} leaves room for"))
    };
    // A slab on each closed cap's half-plane, as thick as the wall each
    // side of it, the length of the axis and more.
    let slab = |d: Vec3| -> Result<Body, String> {
        let frame = Frame3::new(a - u * far, u, d).ok_or("a cap's frame")?;
        let mut sk = Sketch::new(*sketch.tolerance());
        let corner = |sk: &mut Sketch, id: &str, x: f64, y: f64| {
            sk.add_point(id, x, y).map_err(|e| e.to_string())
        };
        corner(&mut sk, "a", 0.0, -t)?;
        corner(&mut sk, "b", far, -t)?;
        corner(&mut sk, "c", far, t)?;
        corner(&mut sk, "d", 0.0, t)?;
        for (id, p, q) in [
            ("ab", "a", "b"),
            ("bc", "b", "c"),
            ("cd", "c", "d"),
            ("da", "d", "a"),
        ] {
            sk.add_line(id, p, q).map_err(|e| e.to_string())?;
        }
        extrude(feature, "cap", &sk, frame, 2.0 * far).map_err(|e| e.to_string())
    };
    if !open_start {
        hollow = cut(hollow, slab(d0)?, "start cap")?;
    }
    if !open_end {
        hollow = cut(hollow, slab(d1)?, "end cap")?;
    }
    // About the axis, where the caps meet: within the wall's thickness of
    // it is within that of a cap.
    let frame = Frame3::new(a - u * far, u, d0).ok_or("the axis's frame")?;
    let mut sk = Sketch::new(*sketch.tolerance());
    sk.add_point("o", 0.0, 0.0).map_err(|e| e.to_string())?;
    sk.add_circle("rim", "o", t).map_err(|e| e.to_string())?;
    let core = extrude(feature, "axis", &sk, frame, 2.0 * far).map_err(|e| e.to_string())?;
    match boolean(&hollow, &core, BooleanOp::Subtract) {
        Ok(Some(b)) => Ok(b),
        Ok(None) => Err(String::from("the walls leave no hollow")),
        Err(e) => Err(fail("axis", e.to_string())),
    }
}
