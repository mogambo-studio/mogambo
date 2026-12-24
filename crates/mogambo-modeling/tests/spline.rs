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
    MeshOptions, ProfileError, RevolveError, extrude, loft, mass_properties, profiles, revolve,
    tessellate,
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

/// The area the arch sweeps in a full turn about a line `below` its ends
/// and along them: 2 pi times the sum of its distance from the line along
/// its length.
fn arch_swept(below: f64) -> f64 {
    let pi = scalar::PI;
    2.0 * pi
        * 2.0
        * simpson(|t| {
            let f = 1.5 * t - 0.5 * t * t * t;
            let rise = 9.0 * (1.0 - t * t);
            (below + 6.0 * f) * scalar::sqrt(64.0 + rise * rise)
        })
}

#[test]
fn a_spline_revolves() {
    let pi = scalar::PI;
    // The arched block about a line 7 below its base and along it. A
    // slice across the axis is a ring from 7 out to 10 + 6f, and x runs 8
    // to each half of the arch, so the volume is 16 pi times the integral
    // of (10 + 6f)^2 - 49: with 5/8 for f and 17/35 for f^2, that is
    // 51 + 75 + 612/35. Its faces are the bore, two flat rings, and the
    // arch's in two halves.
    let volume = 16.0 * pi * (126.0 + 612.0 / 35.0);
    let area = 2.0 * pi * 7.0 * 16.0 + 2.0 * pi * (100.0 - 49.0) + arch_swept(10.0);
    let sketch = arched(0.0, true);
    let whole = revolve("f", "k", &sketch, at(0.0), [0.0, -10.0], [1.0, 0.0], 360.0).unwrap();
    meshed(&whole);
    assert_eq!(whole.face_ids().count(), 5);
    let mp = mass_properties(&whole).unwrap();
    close("volume", mp.volume, volume, 1e-12);
    close("area", mp.area, area, 1e-11);
    // A quarter of the turn, either way: a quarter of each, and the two
    // ends, each the block's outline, 108.
    for angle in [90.0, -90.0] {
        let part = revolve("f", "k", &sketch, at(0.0), [0.0, -10.0], [1.0, 0.0], angle).unwrap();
        meshed(&part);
        assert_eq!(part.face_ids().count(), 6);
        let mp = mass_properties(&part).unwrap();
        close("quarter volume", mp.volume, volume / 4.0, 1e-12);
        close("quarter area", mp.area, area / 4.0 + 2.0 * 108.0, 1e-11);
    }
    // Three quarters: the arch's face is one, in three arcs.
    let most = revolve("f", "k", &sketch, at(0.0), [0.0, -10.0], [1.0, 0.0], 270.0).unwrap();
    meshed(&most);
    assert_eq!(most.face_ids().count(), 6);
    let mp = mass_properties(&most).unwrap();
    close("most volume", mp.volume, volume * 0.75, 1e-12);
    close("most area", mp.area, area * 0.75 + 2.0 * 108.0, 1e-11);
    // About its own base: slices are discs out to 3 + 6f, so 16 pi times
    // 9 + 36 * 5/8 + 612/35; two flat ends of radius 3 and the arch.
    let solid = revolve("f", "k", &sketch, at(0.0), [0.0, -3.0], [1.0, 0.0], 360.0).unwrap();
    assert_eq!(solid.face_ids().count(), 4);
    let mp = mass_properties(&solid).unwrap();
    close(
        "solid volume",
        mp.volume,
        16.0 * pi * (31.5 + 612.0 / 35.0),
        1e-12,
    );
    close(
        "solid area",
        mp.area,
        2.0 * pi * 9.0 + arch_swept(3.0),
        1e-11,
    );
    meshed(&solid);
}

/// The length round an ellipse, by the Gauss-Kummer series.
fn round_an_ellipse(a: f64, b: f64) -> f64 {
    let h = ((a - b) / (a + b)) * ((a - b) / (a + b));
    let (mut sum, mut term) = (1.0, 1.0);
    for n in 1..60 {
        let ratio = (2.0 * n as f64 - 3.0) / (2.0 * n as f64);
        term *= ratio * ratio * h;
        sum += term;
    }
    scalar::PI * (a + b) * sum
}

#[test]
fn closed_curves_revolve_into_rings() {
    let pi = scalar::PI;
    // By Pappus: a flat shape turned about a line in its plane sweeps its
    // area times the path of its centre, and its outline its length times
    // the same path. Both shapes here have their centre in the middle.
    //
    // The closed spline 10 out, its centre 20 from the axis.
    let (area, length) = (61.0 * 100.0 / 20.0, round_length(10.0));
    let ring = revolve(
        "f",
        "k",
        &round(10.0),
        at(0.0),
        [-20.0, 0.0],
        [0.0, 1.0],
        360.0,
    )
    .unwrap();
    meshed(&ring);
    // Two halves of the curve, each in two halves of the turn.
    assert_eq!(ring.face_ids().count(), 4);
    let mp = mass_properties(&ring).unwrap();
    close("ring volume", mp.volume, 2.0 * pi * 20.0 * area, 1e-12);
    close("ring area", mp.area, 2.0 * pi * 20.0 * length, 1e-11);
    let part = revolve(
        "f",
        "k",
        &round(10.0),
        at(0.0),
        [-20.0, 0.0],
        [0.0, 1.0],
        -90.0,
    )
    .unwrap();
    meshed(&part);
    assert_eq!(part.face_ids().count(), 4);
    let mp = mass_properties(&part).unwrap();
    close("part volume", mp.volume, pi * 10.0 * area, 1e-12);
    close("part area", mp.area, pi * 10.0 * length + 2.0 * area, 1e-11);

    // An ellipse of radii 8 and 3, turned 30 degrees, its centre 30 out.
    let mut egg = Sketch::new(Tolerance::default());
    egg.add_point("o", 30.0, 5.0).unwrap();
    egg.add_ellipse("e", "o", 8.0, 3.0, 30.0).unwrap();
    let (area, length) = (pi * 24.0, round_an_ellipse(8.0, 3.0));
    let ring = revolve("f", "k", &egg, at(0.0), [0.0, 0.0], [0.0, 1.0], 360.0).unwrap();
    meshed(&ring);
    assert_eq!(ring.face_ids().count(), 4);
    let mp = mass_properties(&ring).unwrap();
    close("egg ring volume", mp.volume, 2.0 * pi * 30.0 * area, 1e-12);
    close("egg ring area", mp.area, 2.0 * pi * 30.0 * length, 1e-11);
    let part = revolve("f", "k", &egg, at(0.0), [0.0, 0.0], [0.0, 1.0], 120.0).unwrap();
    meshed(&part);
    assert_eq!(part.face_ids().count(), 4);
    let mp = mass_properties(&part).unwrap();
    close("egg part volume", mp.volume, 2.0 * pi * 10.0 * area, 1e-12);
    close(
        "egg part area",
        mp.area,
        2.0 * pi * 10.0 * length + 2.0 * area,
        1e-11,
    );
    // Every name is its own.
    let n = ring.names();
    let mut names: Vec<String> = ring
        .face_ids()
        .map(|f| n.text(ring.face(f).name()).to_owned())
        .chain(
            ring.edge_ids()
                .map(|e| n.text(ring.edge(e).name()).to_owned()),
        )
        .chain(
            ring.vertex_ids()
                .map(|v| n.text(ring.vertex(v).name()).to_owned()),
        )
        .collect();
    let count = names.len();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), count, "{names:?}");

    // An ellipse reaching across the axis is refused.
    let mut across = Sketch::new(Tolerance::default());
    across.add_point("o", 5.0, 0.0).unwrap();
    across.add_ellipse("e", "o", 8.0, 3.0, 0.0).unwrap();
    assert_eq!(
        revolve("f", "k", &across, at(0.0), [0.0, 0.0], [0.0, 1.0], 360.0).unwrap_err(),
        RevolveError::CrossesAxis("e".into())
    );
}

#[test]
fn a_spline_ending_on_the_axis_makes_a_point() {
    let pi = scalar::PI;
    // The spline through (0,0), (5,5) and (0,10), with the line joining
    // its ends on the axis: it is x = 5 f(t) at y = 5t and its mirror,
    // f(u) = 1.5u - 0.5u^3. Turned about that line it is a spindle with a
    // point at each end. A slice is a disc of radius 5f, so the volume is
    // pi times 2 * 5 * 25 times the integral of f^2, 17/35: 850 pi / 7.
    // Its skin is 2 pi times its distance from the axis summed along it.
    let mut bulb = Sketch::new(Tolerance::default());
    for (p, x, y) in [("a", 0.0, 0.0), ("b", 5.0, 5.0), ("c", 0.0, 10.0)] {
        bulb.add_point(p, x, y).unwrap();
    }
    bulb.add_spline("s", &["a", "b", "c"], false).unwrap();
    bulb.add_line("l", "c", "a").unwrap();
    let volume = 850.0 * pi / 7.0;
    let skin = 2.0
        * pi
        * 2.0
        * simpson(|t| {
            let f = 1.5 * t - 0.5 * t * t * t;
            let out = 7.5 * (1.0 - t * t);
            5.0 * f * scalar::sqrt(25.0 + out * out)
        });
    let whole = revolve("f", "k", &bulb, at(0.0), [0.0, 0.0], [0.0, 1.0], 360.0).unwrap();
    meshed(&whole);
    // Its skin in two halves, and nothing else.
    assert_eq!(whole.face_ids().count(), 2);
    assert!(whole.vertex_named("f:pole(k:a)").is_some());
    assert!(whole.vertex_named("f:pole(k:c)").is_some());
    let mp = mass_properties(&whole).unwrap();
    close("volume", mp.volume, volume, 1e-12);
    close("skin", mp.area, skin, 1e-11);
    // A quarter of the turn, either way: a quarter of each, and two flat
    // ends, each the outline: 1.25 * 5 * 5.
    for angle in [90.0, -90.0] {
        let part = revolve("f", "k", &bulb, at(0.0), [0.0, 0.0], [0.0, 1.0], angle).unwrap();
        meshed(&part);
        assert_eq!(part.face_ids().count(), 3);
        let mp = mass_properties(&part).unwrap();
        close("quarter volume", mp.volume, volume / 4.0, 1e-12);
        close("quarter skin", mp.area, skin / 4.0 + 2.0 * 31.25, 1e-11);
    }
    // One end on the axis and one off it: the same spline moved 3 out
    // would not touch the axis at all, so a flat base is put under half
    // of it. The arch's rising half, from (0,0) up to (5,5), with a line
    // back to the axis at y = 5 and the axis down: turned, its slices are
    // discs of radius 5f for y from 0 to 5, half the spindle.
    let mut half = Sketch::new(Tolerance::default());
    for (p, x, y) in [
        ("a", 0.0, 0.0),
        ("b", 5.0, 5.0),
        ("c", 0.0, 10.0),
        ("m", 0.0, 5.0),
    ] {
        half.add_point(p, x, y).unwrap();
    }
    half.add_spline("s", &["a", "b", "c"], false).unwrap();
    half.add_line("l", "c", "a").unwrap();
    let spindle = revolve("f", "k", &half, at(0.0), [0.0, 0.0], [0.0, 1.0], 360.0).unwrap();
    close(
        "spindle",
        mass_properties(&spindle).unwrap().volume,
        volume,
        1e-12,
    );
}

#[test]
fn splines_and_ellipses_extrude_with_holes() {
    let pi = scalar::PI;
    // The arched block with a hole of radius 1 through it, by 4: the
    // outline less the hole, and in area the hole's wall for its two
    // openings.
    let mut holed = arched(0.0, true);
    holed.add_point("o", 0.0, 0.0).unwrap();
    holed.add_circle("hole", "o", 1.0).unwrap();
    let body = extrude("f", "k", &holed, at(0.0), 4.0).unwrap();
    meshed(&body);
    assert_eq!(body.face_ids().count(), 7);
    let mp = mass_properties(&body).unwrap();
    close("volume", mp.volume, (108.0 - pi) * 4.0, 1e-12);
    let around = 16.0 + 3.0 + 3.0 + arch_length(8.0, 6.0);
    close(
        "area",
        mp.area,
        2.0 * (108.0 - pi) + around * 4.0 + 2.0 * pi * 4.0,
        1e-11,
    );
    // A plate 40 by 20 with a hole through it that is an ellipse of
    // radii 10 and 5, by 3, above the plane and below it.
    for distance in [3.0, -3.0] {
        let mut plate = Sketch::new(Tolerance::default());
        for (p, x, y) in [
            ("a", -20.0, -10.0),
            ("b", 20.0, -10.0),
            ("c", 20.0, 10.0),
            ("d", -20.0, 10.0),
        ] {
            plate.add_point(p, x, y).unwrap();
        }
        for (l, p, q) in [
            ("ab", "a", "b"),
            ("bc", "b", "c"),
            ("cd", "c", "d"),
            ("da", "d", "a"),
        ] {
            plate.add_line(l, p, q).unwrap();
        }
        plate.add_point("o", 2.0, 1.0).unwrap();
        plate.add_ellipse("e", "o", 10.0, 5.0, 25.0).unwrap();
        let body = extrude("f", "k", &plate, at(0.0), distance).unwrap();
        meshed(&body);
        // Six of the plate's, and the hole's wall in two halves.
        assert_eq!(body.face_ids().count(), 8);
        let mp = mass_properties(&body).unwrap();
        let outline = 800.0 - 50.0 * pi;
        close("plate volume", mp.volume, outline * 3.0, 1e-12);
        close(
            "plate area",
            mp.area,
            2.0 * outline + 3.0 * (120.0 + round_an_ellipse(10.0, 5.0)),
            1e-11,
        );
    }
    // Two ellipses apart in one sketch: two lumps.
    let mut pair = Sketch::new(Tolerance::default());
    pair.add_point("o1", 0.0, 0.0).unwrap();
    pair.add_point("o2", 30.0, 0.0).unwrap();
    pair.add_ellipse("e1", "o1", 10.0, 5.0, 0.0).unwrap();
    pair.add_ellipse("e2", "o2", 6.0, 2.0, 90.0).unwrap();
    let body = extrude("f", "k", &pair, at(0.0), 2.0).unwrap();
    assert_eq!(body.face_ids().count(), 8);
    close(
        "pair volume",
        mass_properties(&body).unwrap().volume,
        (50.0 + 12.0) * pi * 2.0,
        1e-12,
    );
}
