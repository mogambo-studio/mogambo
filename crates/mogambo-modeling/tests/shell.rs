//! Shells of revolutions that turn less than a whole turn, against closed
//! forms.

use mogambo_math::{Frame3, Tolerance, scalar};
use mogambo_modeling::{BooleanOp, boolean, mass_properties, revolve, revolved_shell_tool};
use mogambo_sketch::Sketch;

/// A rectangle 20 wide and 30 high beside the y axis.
fn section() -> Sketch {
    let mut sk = Sketch::new(Tolerance::default());
    for (p, x, y) in [
        ("a", 0.0, 0.0),
        ("b", 20.0, 0.0),
        ("c", 20.0, 30.0),
        ("d", 0.0, 30.0),
    ] {
        sk.add_point(p, x, y).unwrap();
    }
    for (l, a, b) in [
        ("bottom", "a", "b"),
        ("wall", "b", "c"),
        ("top", "c", "d"),
        ("axis", "d", "a"),
    ] {
        sk.add_line(l, a, b).unwrap();
    }
    sk
}

#[test]
fn a_quarter_cup_keeps_walls_at_its_caps() {
    let sk = section();
    let quarter = revolve("q", "s", &sk, Frame3::WORLD, [0.0, 0.0], [0.0, 1.0], 90.0).unwrap();
    let hollow = revolved_shell_tool(
        "h",
        "s",
        &sk,
        Frame3::WORLD,
        [0.0, 0.0],
        [0.0, 1.0],
        90.0,
        2.0,
        Some("top"),
        (false, false),
    )
    .unwrap();
    let cup = boolean(&quarter, &hollow, BooleanOp::Subtract)
        .unwrap()
        .unwrap();
    // The hollow, from y = 2 up through the open top, is what of the quarter
    // disc of radius 18 lies 2 or more from both caps: area
    // ∫ (√(18² − x²) − 2) dx from 2 to √(18² − 2²).
    let f = |x: f64| 0.5 * (x * scalar::sqrt(324.0 - x * x) + 324.0 * scalar::asin(x / 18.0));
    let top = scalar::sqrt(320.0);
    let area = f(top) - f(2.0) - 2.0 * (top - 2.0);
    let want = 0.25 * scalar::PI * 400.0 * 30.0 - 28.0 * area;
    let got = mass_properties(&cup).unwrap().volume;
    assert!((got - want).abs() <= 1e-9 * want, "{got} vs {want}");
    // Open at its end cap instead of its top: the hollow runs through that
    // cap, 2 in from the start cap, the bottom, the wall and the top.
    let hollow = revolved_shell_tool(
        "h",
        "s",
        &sk,
        Frame3::WORLD,
        [0.0, 0.0],
        [0.0, 1.0],
        90.0,
        2.0,
        None,
        (false, true),
    )
    .unwrap();
    let trough = boolean(&quarter, &hollow, BooleanOp::Subtract)
        .unwrap()
        .unwrap();
    // Section: the quarter disc of radius 18 at 2 or more from the start
    // cap only, from y = 2 to 28.
    let g = |x: f64| 0.5 * (x * scalar::sqrt(324.0 - x * x) + 324.0 * scalar::asin(x / 18.0));
    let open_area = g(18.0) - g(2.0) - 0.0;
    // Points at distance 2 or more from the start cap with radius 18 or
    // less: ∫ over the other coordinate from 2 to 18 of √(18² − z²).
    let want = 0.25 * scalar::PI * 400.0 * 30.0 - 26.0 * open_area;
    let got = mass_properties(&trough).unwrap().volume;
    assert!((got - want).abs() <= 1e-9 * want, "{got} vs {want}");
}
