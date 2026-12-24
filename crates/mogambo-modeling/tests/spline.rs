//! Splines in profiles, extruded and lofted, checked against figures
//! worked out by hand.
//!
//! Two shapes have closed forms. With `f(u) = 1.5u - 0.5u^3`:
//!
//! - The closed spline through `(r,0)`, `(0,r)`, `(-r,0)`, `(0,-r)` runs,
//!   on its first piece, through `(r f(1-t), r f(t))`: the second
//!   derivatives of x are `(-3r, 0, 3r, 0)` a step, from
//!   `(M[i-1] + 4M[i] + M[i+1])/6` being the second difference of
//!   `(r, 0, -r, 0)`. A quarter of its area is `r^2` times the integral of
//!   `f(1-t) f'(t)`, which is `61/80`; so it encloses `61 r^2 / 20`.
//! - The open spline through `(-a,0)`, `(0,b)`, `(a,0)` does not bend at
//!   its ends and bends by `(0, -3b)` a step in the middle, so on its
//!   first piece it is `(-a + a t, b f(t))`. The area between it and the
//!   x axis is twice `a b` times the integral of `f`, `5/8`: `1.25 a b`.
//!
//! Their lengths have no closed form, and are summed here by Simpson's
//! rule from those formulas.

use mogambo_math::{Frame3, Point3, Tolerance, Vec3, scalar};
use mogambo_modeling::{
    ExtrudeError, MeshOptions, ProfileError, RevolveError, extrude, loft, mass_properties,
    profiles, revolve, tessellate,
};
use mogambo_sketch::Sketch;
use mogambo_topology::Body;

fn at(z: f64) -> Frame3 {
    Frame3::new(Point3::new(0.0, 0.0, z), Vec3::Z, Vec3::X).unwrap()
}

fn close(what: &str, got: f64, want: f64, rel: f64) {
    assert!(
        (got - want).abs() <= rel * want.abs(),
        "{what}: {got} vs {want}"
    );
}

/// Simpson's rule on 0 to 1.
fn simpson(f: impl Fn(f64) -> f64) -> f64 {
    let n = 20_000;
    let h = 1.0 / n as f64;
    let mut sum = f(0.0) + f(1.0);
    for k in 1..n {
        sum += if k % 2 == 1 { 4.0 } else { 2.0 } * f(k as f64 * h);
    }
    sum * h / 3.0
}

/// The length of the closed spline through a square's corners `r` out.
fn round_length(r: f64) -> f64 {
    4.0 * simpson(|t| {
        let (u, v) = (1.0 - (1.0 - t) * (1.0 - t), 1.0 - t * t);
        1.5 * r * scalar::sqrt(u * u + v * v)
    })
}

/// The length of the arch through `(-a,0)`, `(0,b)`, `(a,0)`.
fn arch_length(a: f64, b: f64) -> f64 {
    2.0 * simpson(|t| {
        let rise = 1.5 * b * (1.0 - t * t);
        scalar::sqrt(a * a + rise * rise)
    })
}

/// The closed spline through a square's corners `r` out.
fn round(r: f64) -> Sketch {
    let mut sk = Sketch::new(Tolerance::default());
    for (p, x, y) in [("e", r, 0.0), ("n", 0.0, r), ("w", -r, 0.0), ("s", 0.0, -r)] {
        sk.add_point(p, x, y).unwrap();
    }
    sk.add_spline("c", &["e", "n", "w", "s"], true).unwrap();
    sk
}

/// A block 16 wide from y = -3 up to `sides`, under an arch that rises 6
/// more, or with `arch` false a flat top.
fn arched(sides: f64, arch: bool) -> Sketch {
    let mut sk = Sketch::new(Tolerance::default());
    for (p, x, y) in [
        ("a", -8.0, -3.0),
        ("b", 8.0, -3.0),
        ("c", 8.0, sides),
        ("d", -8.0, sides),
        ("top", 0.0, sides + 6.0),
    ] {
        sk.add_point(p, x, y).unwrap();
    }
    for (l, p, q) in [("base", "a", "b"), ("right", "b", "c"), ("left", "d", "a")] {
        sk.add_line(l, p, q).unwrap();
    }
    if arch {
        sk.add_spline("roof", &["d", "top", "c"], false).unwrap();
    } else {
        sk.add_line("roof", "c", "d").unwrap();
    }
    sk
}

/// Valid, and meshes to a closed shell enclosing about the same volume.
fn meshed(b: &Body) {
    let o = MeshOptions::for_tolerance(b.tolerance());
    let m = tessellate(b, &o).unwrap();
    assert!(m.is_closed(), "the mesh is open");
    let mp = mass_properties(b).unwrap();
    assert!(
        (m.volume() - mp.volume).abs() <= 2.0 * o.chord * mp.area,
        "mesh {} vs {}",
        m.volume(),
        mp.volume
    );
}

#[test]
fn a_profile_s_area_counts_its_splines() {
    let found = profiles(&round(10.0)).unwrap();
    assert_eq!(found.len(), 1);
    close("round", found[0].area(), 61.0 * 100.0 / 20.0, 1e-13);
    let found = profiles(&arched(0.0, true)).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].outer.segments.len(), 4);
    close("arched", found[0].area(), 48.0 + 1.25 * 8.0 * 6.0, 1e-13);
}

#[test]
fn a_closed_spline_extrudes() {
    let r = 10.0;
    let body = extrude("f", "k", &round(r), at(0.0), 5.0).unwrap();
    meshed(&body);
    // Two caps and the wall in two halves, as a circle's is.
    assert_eq!(body.face_ids().count(), 4);
    let mp = mass_properties(&body).unwrap();
    let area = 61.0 * r * r / 20.0;
    close("volume", mp.volume, area * 5.0, 1e-12);
    close("area", mp.area, 2.0 * area + round_length(r) * 5.0, 1e-11);
    assert!(mp.volume_error <= 1e-12 * mp.volume && mp.area_error <= 1e-11 * mp.area);
    // Below the plane, the same.
    let down = extrude("f", "k", &round(r), at(0.0), -5.0).unwrap();
    meshed(&down);
    close(
        "volume below",
        mass_properties(&down).unwrap().volume,
        area * 5.0,
        1e-12,
    );
}

#[test]
fn a_spline_among_lines_extrudes() {
    let body = extrude("f", "k", &arched(0.0, true), at(0.0), 4.0).unwrap();
    meshed(&body);
    // Two caps, three flat sides and the roof, one face.
    assert_eq!(body.face_ids().count(), 6);
    let mp = mass_properties(&body).unwrap();
    let area = 48.0 + 1.25 * 8.0 * 6.0;
    close("volume", mp.volume, area * 4.0, 1e-12);
    let around = 16.0 + 3.0 + 3.0 + arch_length(8.0, 6.0);
    close("area", mp.area, 2.0 * area + around * 4.0, 1e-11);
}

#[test]
fn splines_loft_to_one_another() {
    // The same shape half the size, 6 up: every section between is the
    // shape again, so the volume is a frustum's.
    let (big, small) = (round(10.0), round(5.0));
    let body = loft("f", ("k1", &big, at(0.0)), ("k2", &small, at(6.0))).unwrap();
    meshed(&body);
    assert_eq!(body.face_ids().count(), 4);
    let (a0, a1) = (61.0 * 100.0 / 20.0, 61.0 * 25.0 / 20.0);
    let frustum = 6.0 / 3.0 * (a0 + scalar::sqrt(a0 * a1) + a1);
    close(
        "volume",
        mass_properties(&body).unwrap().volume,
        frustum,
        1e-12,
    );
}

#[test]
fn a_spline_lofts_to_a_line() {
    // The arched block below, a block with a flat top 2 higher above. At
    // the same share of the way along, the arch and the flat top are at
    // the same x, so a section a share s of the way up is the block with
    // its top at (1 - s) of the arch plus s of the flat: its area runs
    // straight from 48 + 60 to 48 + 32, and the volume is the mean times
    // the height.
    let (below, above) = (arched(0.0, true), arched(2.0, false));
    let body = loft("f", ("k1", &below, at(0.0)), ("k2", &above, at(5.0))).unwrap();
    meshed(&body);
    assert_eq!(body.face_ids().count(), 6);
    let mean = 48.0 + (60.0 + 32.0) / 2.0;
    close(
        "volume",
        mass_properties(&body).unwrap().volume,
        mean * 5.0,
        1e-12,
    );
}

#[test]
fn bad_splines_are_explained() {
    let tol = Tolerance::default();
    // Crossing itself: a figure of eight through four points.
    let mut eight = Sketch::new(tol);
    for (p, x, y) in [
        ("a", 0.0, 0.0),
        ("b", 10.0, 10.0),
        ("c", 10.0, 0.0),
        ("d", 0.0, 10.0),
    ] {
        eight.add_point(p, x, y).unwrap();
    }
    eight.add_spline("s", &["a", "b", "c", "d"], true).unwrap();
    let err = profiles(&eight).unwrap_err();
    assert_eq!(err, ProfileError::Crossing("s".into(), "s".into()));
    assert_eq!(
        err.to_string(),
        "s crosses itself; a profile's outline may not cross"
    );
    // A line through the arch.
    let mut cut = arched(0.0, true);
    cut.add_point("p", -4.0, 20.0).unwrap();
    cut.add_point("q", 4.0, 1.0).unwrap();
    cut.add_line("bar", "p", "q").unwrap();
    cut.add_line("back", "q", "p2").unwrap_err();
    cut.add_point("p2", -4.5, 20.0).unwrap();
    cut.add_line("back", "q", "p2").unwrap();
    cut.add_line("over", "p2", "p").unwrap();
    assert!(matches!(
        profiles(&cut).unwrap_err(),
        ProfileError::Crossing(a, b) if (a == "roof") != (b == "roof")
    ));
    // A line ending on a point the spline passes through.
    let mut joined = arched(0.0, true);
    joined.add_point("up", 0.0, 12.0).unwrap();
    joined.add_line("mast", "top", "up").unwrap();
    assert_eq!(
        profiles(&joined).unwrap_err(),
        ProfileError::Joined("roof".into(), "top".into())
    );
    // Two points in a row in one place.
    let mut doubled = Sketch::new(tol);
    for (p, x, y) in [
        ("a", 0.0, 0.0),
        ("b", 5.0, 5.0),
        ("c", 5.0, 5.0),
        ("d", 9.0, 0.0),
    ] {
        doubled.add_point(p, x, y).unwrap();
    }
    doubled
        .add_spline("s", &["a", "b", "c", "d"], true)
        .unwrap();
    assert_eq!(
        profiles(&doubled).unwrap_err(),
        ProfileError::Spline("s".into())
    );
    // Given too few points, or one twice.
    let mut few = Sketch::new(tol);
    few.add_point("a", 0.0, 0.0).unwrap();
    few.add_point("b", 5.0, 5.0).unwrap();
    assert!(few.add_spline("s", &["a", "b"], true).is_err());
    assert!(few.add_spline("s", &["a"], false).is_err());
    assert!(few.add_spline("s", &["a", "b", "a"], false).is_err());
    few.add_spline("s", &["a", "b"], false).unwrap();
}

#[test]
fn what_is_not_made_with_a_spline_yet_says_so() {
    // Revolved.
    let err = revolve(
        "f",
        "k",
        &arched(0.0, true),
        at(0.0),
        [-20.0, 0.0],
        [0.0, 1.0],
        360.0,
    )
    .unwrap_err();
    assert_eq!(
        err,
        RevolveError::Unsupported("roof is a spline, and a spline is not revolved yet".into())
    );
    // With a hole in the outline.
    let mut holed = arched(0.0, true);
    holed.add_point("o", 0.0, 0.0).unwrap();
    holed.add_circle("hole", "o", 1.0).unwrap();
    assert_eq!(
        extrude("f", "k", &holed, at(0.0), 4.0).unwrap_err(),
        ExtrudeError::Unsupported(
            "a spline is extruded so far only in an outline with no hole in it".into()
        )
    );
}
