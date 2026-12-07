//! Bodies built by hand: valid ones must pass the check, and each kind of
//! defect must be caught and reported by name.

use mogambo_geometry::{Curve, Surface};
use mogambo_math::{Frame3, Point3, Tolerance, Vec3, scalar};
use mogambo_topology::{Body, BodyBuilder, BodyKind, EdgeId, NameId, Problem, ProblemCode, Sense};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Defect {
    None,
    MoveVertex,
    AllLoopsBackwards,
    OneLoopBackwards,
    DropCoedge,
    DuplicateName,
    ExtraVertex,
    SeparateShell,
}

const FACES: [(&str, [usize; 4], Vec3); 6] = [
    ("x.min", [0, 4, 6, 2], Vec3::new(-1.0, 0.0, 0.0)),
    ("x.max", [1, 3, 7, 5], Vec3::X),
    ("y.min", [0, 1, 5, 4], Vec3::new(0.0, -1.0, 0.0)),
    ("y.max", [2, 6, 7, 3], Vec3::Y),
    ("z.min", [0, 2, 3, 1], Vec3::new(0.0, 0.0, -1.0)),
    ("z.max", [4, 5, 7, 6], Vec3::Z),
];

/// A block from `origin` with sides `size`, built the way an extrusion's
/// naming contract would name it, with an optional defect.
fn block(origin: Point3, size: [f64; 3], defect: Defect) -> Result<Body, Vec<Problem>> {
    let tol = Tolerance::default();
    let mut b = BodyBuilder::new(BodyKind::Solid, tol);
    let corner = |i: usize| {
        let pick = |bit: usize, len: f64| if i & bit != 0 { len } else { 0.0 };
        origin + Vec3::new(pick(1, size[0]), pick(2, size[1]), pick(4, size[2]))
    };

    let face_names: Vec<NameId> = FACES
        .iter()
        .map(|(role, _, _)| b.names().generated("blk", role, &[]).unwrap())
        .collect();
    let faces_at = |v: &[usize]| -> Vec<NameId> {
        FACES
            .iter()
            .zip(&face_names)
            .filter(|((_, corners, _), _)| v.iter().all(|i| corners.contains(i)))
            .map(|(_, &n)| n)
            .collect()
    };

    let mut vertices = Vec::new();
    for i in 0..8 {
        let name = b.names().vertex(&faces_at(&[i])).unwrap();
        let mut point = corner(i);
        if defect == Defect::MoveVertex && i == 7 {
            point = point + Vec3::new(0.0, 0.0, 1e-3);
        }
        vertices.push(b.add_vertex(point, name));
    }
    if defect == Defect::ExtraVertex {
        let name = b.names().generated("blk", "stray", &[]).unwrap();
        b.add_vertex(origin + Vec3::new(-1.0, -1.0, -1.0), name);
    }

    let mut edges: Vec<((usize, usize), EdgeId)> = Vec::new();
    for i in 0..8 {
        for bit in [1, 2, 4] {
            if i & bit == 0 {
                let j = i | bit;
                let pair = faces_at(&[i, j]);
                let name = b.names().edge(pair[0], pair[1]).unwrap();
                let (p, q) = (corner(i), corner(j));
                let curve = b.add_curve(Curve::line(&tol, p, q - p).unwrap());
                let id = b.add_edge(curve, [0.0, p.distance(q)], vertices[i], vertices[j], name);
                edges.push(((i, j), id));
            }
        }
    }
    let edge_between = |a: usize, c: usize| {
        let key = (a.min(c), a.max(c));
        let id = edges.iter().find(|(k, _)| *k == key).unwrap().1;
        (id, if a < c { Sense::Same } else { Sense::Reversed })
    };

    let mut faces = Vec::new();
    for (k, (role, corners, normal)) in FACES.iter().enumerate() {
        let hint = if normal.x != 0.0 { Vec3::Y } else { Vec3::X };
        let frame = Frame3::new(corner(corners[0]), *normal, hint).unwrap();
        let surface = b.add_surface(Surface::plane(&tol, frame).unwrap());
        let name = if defect == Defect::DuplicateName && *role == "z.max" {
            face_names[4]
        } else {
            face_names[k]
        };
        let face = b.add_face(surface, Sense::Same, name);
        let mut uses: Vec<_> = (0..4)
            .map(|n| edge_between(corners[n], corners[(n + 1) % 4]))
            .collect();
        let backwards = defect == Defect::AllLoopsBackwards
            || (defect == Defect::OneLoopBackwards && *role == "y.max");
        if backwards {
            uses.reverse();
            for u in &mut uses {
                u.1 = u.1.flipped();
            }
        }
        if defect == Defect::DropCoedge && *role == "z.max" {
            uses.pop();
        }
        b.add_loop(face, &uses);
        faces.push(face);
    }

    if defect == Defect::SeparateShell {
        let main = b.add_shell(&faces[..5]);
        let lid = b.add_shell(&faces[5..]);
        b.add_lump(&[main]);
        b.add_lump(&[lid]);
    } else {
        let shell = b.add_shell(&faces);
        b.add_lump(&[shell]);
    }
    b.finish()
}

fn codes(problems: &[Problem]) -> Vec<ProblemCode> {
    let mut codes: Vec<_> = problems.iter().map(|p| p.code).collect();
    codes.sort();
    codes.dedup();
    codes
}

fn problems(defect: Defect) -> Vec<Problem> {
    block(Point3::new(5.0, -3.0, 2.0), [30.0, 20.0, 10.0], defect).unwrap_err()
}

#[test]
fn a_block_is_valid_and_named() {
    let body = block(
        Point3::new(5.0, -3.0, 2.0),
        [30.0, 20.0, 10.0],
        Defect::None,
    )
    .unwrap();
    assert_eq!(body.face_ids().len(), 6);
    assert_eq!(body.edge_ids().len(), 12);
    assert_eq!(body.vertex_ids().len(), 8);
    assert_eq!(body.lump_ids().len(), 1);

    let top = body.face_named("blk:z.max").unwrap();
    assert_eq!(body.face(top).loops().len(), 1);
    let edge = body.edge_named("edge(blk:x.max; blk:z.max)").unwrap();
    assert_eq!(body.edge(edge).coedges().len(), 2);
    let corner = body
        .vertex_named("vertex(blk:x.max; blk:y.max; blk:z.max)")
        .unwrap();
    assert_eq!(body.vertex(corner).point(), Point3::new(35.0, 17.0, 12.0));
}

#[test]
fn a_vertex_off_its_edges_is_reported_by_name() {
    let found = problems(Defect::MoveVertex);
    assert_eq!(codes(&found), vec![ProblemCode::VertexOffCurve]);
    assert!(
        found[0]
            .message
            .contains("vertex(blk:x.max; blk:y.max; blk:z.max)"),
        "{}",
        found[0]
    );
}

#[test]
fn an_inside_out_block_is_reported() {
    assert_eq!(
        codes(&problems(Defect::AllLoopsBackwards)),
        vec![ProblemCode::LoopOrientation]
    );
}

#[test]
fn one_backwards_face_breaks_orientation_at_its_edges() {
    let found = problems(Defect::OneLoopBackwards);
    assert_eq!(codes(&found), vec![ProblemCode::InconsistentOrientation]);
    assert_eq!(found.len(), 4);
    assert!(found.iter().all(|p| p.message.contains("blk:y.max")));
}

#[test]
fn a_missing_coedge_opens_the_loop() {
    let found = codes(&problems(Defect::DropCoedge));
    assert!(found.contains(&ProblemCode::OpenLoop), "{found:?}");
    assert!(found.contains(&ProblemCode::EdgeUse), "{found:?}");
}

#[test]
fn duplicate_names_are_refused() {
    assert_eq!(
        codes(&problems(Defect::DuplicateName)),
        vec![ProblemCode::DuplicateName]
    );
}

#[test]
fn unused_vertices_are_refused() {
    assert_eq!(
        codes(&problems(Defect::ExtraVertex)),
        vec![ProblemCode::Unused]
    );
}

#[test]
fn a_shell_split_across_an_edge_is_refused() {
    assert!(codes(&problems(Defect::SeparateShell)).contains(&ProblemCode::ShellConnectivity));
}

#[test]
fn a_block_thinner_than_the_resolution_is_refused() {
    let found = block(Point3::ORIGIN, [10.0, 10.0, 5e-6], Defect::None).unwrap_err();
    assert!(codes(&found).contains(&ProblemCode::ShortEdge), "{found:?}");
}

#[test]
fn a_cylinder_with_a_seam_is_valid() {
    let tol = Tolerance::default();
    let (r, h) = (4.0, 9.0);
    let mut b = BodyBuilder::new(BodyKind::Solid, tol);
    let names = b.names();
    let bottom_name = names.generated("cyl", "cap.start", &[]).unwrap();
    let top_name = names.generated("cyl", "cap.end", &[]).unwrap();
    let side_name = names.generated("cyl", "side", &[]).unwrap();
    let seam_name = names.generated("cyl", "seam", &[]).unwrap();
    let bottom_edge_name = names.edge(bottom_name, side_name).unwrap();
    let top_edge_name = names.edge(top_name, side_name).unwrap();
    let vb_name = names.vertex(&[bottom_name, side_name]).unwrap();
    let vt_name = names.vertex(&[top_name, side_name]).unwrap();

    let top_frame = Frame3::new(Point3::new(0.0, 0.0, h), Vec3::Z, Vec3::X).unwrap();
    let down = Frame3::new(Point3::ORIGIN, -Vec3::Z, Vec3::X).unwrap();
    let bottom_plane = b.add_surface(Surface::plane(&tol, down).unwrap());
    let top_plane = b.add_surface(Surface::plane(&tol, top_frame).unwrap());
    let side = b.add_surface(Surface::cylinder(&tol, Frame3::WORLD, r).unwrap());
    let bottom_circle = b.add_curve(Curve::circle(&tol, Frame3::WORLD, r).unwrap());
    let top_circle = b.add_curve(Curve::circle(&tol, top_frame, r).unwrap());
    let seam_line = b.add_curve(Curve::line(&tol, Point3::new(r, 0.0, 0.0), Vec3::Z).unwrap());

    let vb = b.add_vertex(Point3::new(r, 0.0, 0.0), vb_name);
    let vt = b.add_vertex(Point3::new(r, 0.0, h), vt_name);
    let tau = 2.0 * scalar::PI;
    let e_bottom = b.add_edge(bottom_circle, [0.0, tau], vb, vb, bottom_edge_name);
    let e_top = b.add_edge(top_circle, [0.0, tau], vt, vt, top_edge_name);
    let seam = b.add_edge(seam_line, [0.0, h], vb, vt, seam_name);

    let f_bottom = b.add_face(bottom_plane, Sense::Same, bottom_name);
    b.add_loop(f_bottom, &[(e_bottom, Sense::Reversed)]);
    let f_top = b.add_face(top_plane, Sense::Same, top_name);
    b.add_loop(f_top, &[(e_top, Sense::Same)]);
    let f_side = b.add_face(side, Sense::Same, side_name);
    b.add_loop(
        f_side,
        &[
            (e_bottom, Sense::Same),
            (seam, Sense::Same),
            (e_top, Sense::Reversed),
            (seam, Sense::Reversed),
        ],
    );
    let shell = b.add_shell(&[f_bottom, f_top, f_side]);
    b.add_lump(&[shell]);

    let body = b.finish().unwrap_or_else(|p| panic!("{p:#?}"));
    assert_eq!(
        body.edge(body.edge_named("cyl:seam").unwrap())
            .coedges()
            .len(),
        2
    );
}

#[test]
fn an_open_sheet_and_a_wire_are_valid() {
    let tol = Tolerance::default();

    let mut sheet = BodyBuilder::new(BodyKind::Sheet, tol);
    let face_name = sheet.names().generated("sq", "face", &[]).unwrap();
    let plane = sheet.add_surface(Surface::plane(&tol, Frame3::WORLD).unwrap());
    let corners = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
    let mut vs = Vec::new();
    for (i, (x, y)) in corners.iter().enumerate() {
        let n = sheet
            .names()
            .generated("sq", &format!("v{i}"), &[])
            .unwrap();
        vs.push(sheet.add_vertex(Point3::new(*x, *y, 0.0), n));
    }
    let mut uses = Vec::new();
    for i in 0..4 {
        let (p, q) = (corners[i], corners[(i + 1) % 4]);
        let (p, q) = (Point3::new(p.0, p.1, 0.0), Point3::new(q.0, q.1, 0.0));
        let c = sheet.add_curve(Curve::line(&tol, p, q - p).unwrap());
        let n = sheet
            .names()
            .generated("sq", &format!("e{i}"), &[])
            .unwrap();
        uses.push((
            sheet.add_edge(c, [0.0, 1.0], vs[i], vs[(i + 1) % 4], n),
            Sense::Same,
        ));
    }
    let face = sheet.add_face(plane, Sense::Same, face_name);
    sheet.add_loop(face, &uses);
    sheet.add_shell(&[face]);
    sheet.finish().unwrap_or_else(|p| panic!("{p:#?}"));

    let mut wire = BodyBuilder::new(BodyKind::Wire, tol);
    let names: Vec<NameId> = ["a", "b", "l"]
        .iter()
        .map(|r| wire.names().generated("w", r, &[]).unwrap())
        .collect();
    let a = wire.add_vertex(Point3::ORIGIN, names[0]);
    let z = wire.add_vertex(Point3::new(0.0, 0.0, 3.0), names[1]);
    let c = wire.add_curve(Curve::line(&tol, Point3::ORIGIN, Vec3::Z).unwrap());
    wire.add_edge(c, [0.0, 3.0], a, z, names[2]);
    wire.finish().unwrap_or_else(|p| panic!("{p:#?}"));
}

#[test]
fn foreign_references_are_reported_not_panicked_on() {
    let tol = Tolerance::default();
    let mut other = BodyBuilder::new(BodyKind::Wire, tol);
    let mut stranger = None;
    for i in 0..5 {
        stranger = Some(other.names().generated("x", &format!("n{i}"), &[]).unwrap());
    }
    let mut b = BodyBuilder::new(BodyKind::Wire, tol);
    let a = b.add_vertex(Point3::ORIGIN, stranger.unwrap());
    let c = b.add_curve(Curve::line(&tol, Point3::ORIGIN, Vec3::X).unwrap());
    let own = b.names().generated("w", "l", &[]).unwrap();
    b.add_edge(c, [0.0, 1.0], a, a, own);
    let found = b.finish().unwrap_err();
    assert!(
        codes(&found).contains(&ProblemCode::BadReference),
        "{found:?}"
    );
}
