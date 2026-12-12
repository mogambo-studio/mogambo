//! STEP (ISO 10303-21), the exchange format of mechanical CAD.
//!
//! Solids are written as AP214 `MANIFOLD_SOLID_BREP`s with their exact
//! analytic geometry, so another system receives planes, cylinders and
//! circles, not facets. Lengths are written in millimetres whatever the
//! document's unit, and the file declares them as such.
//!
//! Every face carries its persistent name as its STEP name, so a face
//! picked in another system can be traced back to the feature that made it.
//!
//! The output is deterministic: the same bodies give the same bytes. The
//! header's time stamp is therefore fixed rather than the time of writing.

use core::fmt;
use core::fmt::Write as _;
use std::collections::BTreeMap;

use mogambo_geometry::{Curve, Surface};
use mogambo_math::{Frame3, Point3, Vec3};
use mogambo_topology::{Body, BodyKind, EdgeId, FaceId, LoopId, Sense, VertexId};

/// Why bodies could not be written as STEP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepError {
    /// Only solids are written. Carries the body's name.
    NotSolid(String),
}

impl fmt::Display for StepError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotSolid(b) => write!(f, "body {b} is not a solid"),
        }
    }
}

impl std::error::Error for StepError {}

/// Writes solids as one AP214 STEP file. `millimetres` is the length of one
/// document unit in millimetres; `product` names the part.
pub fn to_step(
    product: &str,
    bodies: &[(&str, &Body)],
    millimetres: f64,
) -> Result<Vec<u8>, StepError> {
    let mut w = Writer {
        lines: Vec::new(),
        scale: millimetres,
    };
    let mut solids = Vec::new();
    for &(name, body) in bodies {
        if body.kind() != BodyKind::Solid {
            return Err(StepError::NotSolid(name.to_owned()));
        }
        for lump in body.lump_ids() {
            let shells = body.lump(lump).shells();
            let shell = w.shell(body, body.shell(shells[0]).faces(), false);
            if shells.len() == 1 {
                solids.push(w.add(format!("MANIFOLD_SOLID_BREP({},{shell})", text(name))));
                continue;
            }
            // Each void as a closed shell facing away from the void, used
            // reversed, so its faces face out of the material (ISO 10303-42).
            let mut voids = Vec::with_capacity(shells.len() - 1);
            for &v in &shells[1..] {
                let closed = w.shell(body, body.shell(v).faces(), true);
                voids.push(w.add(format!("ORIENTED_CLOSED_SHELL('',*,{closed},.F.)")));
            }
            solids.push(w.add(format!(
                "BREP_WITH_VOIDS({},{shell},({}))",
                text(name),
                voids.join(",")
            )));
        }
    }

    // The shape representation and its units: millimetres, radians.
    let length = w.add("( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) )".into());
    let angle = w.add("( NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.) )".into());
    let solid_angle = w.add("( NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT() )".into());
    let uncertainty = w.add(format!(
        "UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE({}),{length},'distance_accuracy_value','resolution')",
        real(1e-5)
    ));
    let context = w.add(format!(
        "( GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT(({uncertainty})) GLOBAL_UNIT_ASSIGNED_CONTEXT(({length},{angle},{solid_angle})) REPRESENTATION_CONTEXT('','') )"
    ));
    let origin = w.axis(&Frame3::WORLD);
    let items: Vec<String> = core::iter::once(origin).chain(solids).collect();
    let representation = w.add(format!(
        "ADVANCED_BREP_SHAPE_REPRESENTATION('',({}),{context})",
        items.join(",")
    ));

    // The product structure every reader expects around a shape.
    let app = w.add("APPLICATION_CONTEXT('automotive design')".into());
    w.add(format!(
        "APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,{app})"
    ));
    let product_context = w.add(format!("PRODUCT_CONTEXT('',{app},'mechanical')"));
    let product_id = w.add(format!(
        "PRODUCT({0},{0},'',({product_context}))",
        text(product)
    ));
    let formation = w.add(format!("PRODUCT_DEFINITION_FORMATION('','',{product_id})"));
    let definition_context = w.add(format!(
        "PRODUCT_DEFINITION_CONTEXT('part definition',{app},'design')"
    ));
    let definition = w.add(format!(
        "PRODUCT_DEFINITION('design','',{formation},{definition_context})"
    ));
    let shape = w.add(format!("PRODUCT_DEFINITION_SHAPE('','',{definition})"));
    w.add(format!(
        "SHAPE_DEFINITION_REPRESENTATION({shape},{representation})"
    ));

    let mut out = String::new();
    out.push_str("ISO-10303-21;\nHEADER;\n");
    out.push_str("FILE_DESCRIPTION(('Mogambo solid model'),'2;1');\n");
    let _ = writeln!(
        out,
        "FILE_NAME({},'1970-01-01T00:00:00',(''),(''),'Mogambo','Mogambo','');",
        text(product)
    );
    out.push_str("FILE_SCHEMA(('AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }'));\n");
    out.push_str("ENDSEC;\nDATA;\n");
    for (i, line) in w.lines.iter().enumerate() {
        let _ = writeln!(out, "#{}={line};", i + 1);
    }
    out.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    Ok(out.into_bytes())
}

struct Writer {
    lines: Vec<String>,
    scale: f64,
}

impl Writer {
    /// Adds an entity and returns its reference, `#n`.
    fn add(&mut self, entity: String) -> String {
        self.lines.push(entity);
        format!("#{}", self.lines.len())
    }

    fn point(&mut self, p: Point3) -> String {
        let s = self.scale;
        self.add(format!(
            "CARTESIAN_POINT('',({},{},{}))",
            real(p.x * s),
            real(p.y * s),
            real(p.z * s)
        ))
    }

    fn direction(&mut self, v: Vec3) -> String {
        self.add(format!(
            "DIRECTION('',({},{},{}))",
            real(v.x),
            real(v.y),
            real(v.z)
        ))
    }

    fn axis(&mut self, f: &Frame3) -> String {
        let (o, z, x) = (
            self.point(f.origin()),
            self.direction(f.z()),
            self.direction(f.x()),
        );
        self.add(format!("AXIS2_PLACEMENT_3D('',{o},{z},{x})"))
    }

    fn length(&self, l: f64) -> String {
        real(l * self.scale)
    }

    fn surface(&mut self, s: &Surface) -> String {
        match s {
            Surface::Plane(p) => {
                let a = self.axis(p.frame());
                self.add(format!("PLANE('',{a})"))
            }
            Surface::Cylinder(c) => {
                let a = self.axis(c.frame());
                let r = self.length(c.radius());
                self.add(format!("CYLINDRICAL_SURFACE('',{a},{r})"))
            }
            Surface::Cone(c) => {
                let a = self.axis(c.frame());
                let r = self.length(c.radius());
                self.add(format!(
                    "CONICAL_SURFACE('',{a},{r},{})",
                    real(c.half_angle())
                ))
            }
            Surface::Sphere(sp) => {
                let a = self.axis(sp.frame());
                let r = self.length(sp.radius());
                self.add(format!("SPHERICAL_SURFACE('',{a},{r})"))
            }
            Surface::Torus(t) => {
                let a = self.axis(t.frame());
                let (big, small) = (self.length(t.major_radius()), self.length(t.minor_radius()));
                self.add(format!("TOROIDAL_SURFACE('',{a},{big},{small})"))
            }
            Surface::Nurbs(n) => {
                let (p, q) = n.degrees();
                let (cu, cv) = n.counts();
                let (ku, kv) = n.knots();
                let mut rows = Vec::with_capacity(cu);
                for i in 0..cu {
                    let row: Vec<String> = (0..cv)
                        .map(|j| self.point(n.points()[i * cv + j]))
                        .collect();
                    rows.push(format!("({})", row.join(",")));
                }
                let rows = rows.join(",");
                let (mu, uu) = knot_runs(ku);
                let (mv, uv) = knot_runs(kv);
                let knots = format!("({mu}),({mv}),({uu}),({uv}),.UNSPECIFIED.");
                if n.weights().iter().all(|&w| w == 1.0) {
                    self.add(format!(
                        "B_SPLINE_SURFACE_WITH_KNOTS('',{p},{q},({rows}),.UNSPECIFIED.,.F.,.F.,.F.,{knots})"
                    ))
                } else {
                    let weights: Vec<String> = (0..cu)
                        .map(|i| {
                            let w: Vec<String> =
                                (0..cv).map(|j| real(n.weights()[i * cv + j])).collect();
                            format!("({})", w.join(","))
                        })
                        .collect();
                    self.add(format!(
                        "( BOUNDED_SURFACE() B_SPLINE_SURFACE({p},{q},({rows}),.UNSPECIFIED.,.F.,.F.,.F.) B_SPLINE_SURFACE_WITH_KNOTS({knots}) GEOMETRIC_REPRESENTATION_ITEM() RATIONAL_B_SPLINE_SURFACE(({})) REPRESENTATION_ITEM('') SURFACE() )",
                        weights.join(",")
                    ))
                }
            }
        }
    }

    /// A curve for an edge spanning `[t0, t1]`. Intersection curves are
    /// written as the B-spline of just that span, which is exactly the
    /// curve Mogambo holds.
    fn curve(&mut self, c: &Curve, t0: f64, t1: f64) -> String {
        match c {
            Curve::Nurbs(n) => {
                // The whole curve; the edge's vertices bound it.
                let poles: Vec<String> = n.points().iter().map(|&p| self.point(p)).collect();
                let poles = poles.join(",");
                let (m, u) = knot_runs(n.knots());
                let p = n.degree();
                if n.weights().iter().all(|&w| w == 1.0) {
                    self.add(format!(
                        "B_SPLINE_CURVE_WITH_KNOTS('',{p},({poles}),.UNSPECIFIED.,.F.,.F.,({m}),({u}),.UNSPECIFIED.)"
                    ))
                } else {
                    let w: Vec<String> = n.weights().iter().map(|&w| real(w)).collect();
                    self.add(format!(
                        "( BOUNDED_CURVE() B_SPLINE_CURVE({p},({poles}),.UNSPECIFIED.,.F.,.F.) B_SPLINE_CURVE_WITH_KNOTS(({m}),({u}),.UNSPECIFIED.) CURVE() GEOMETRIC_REPRESENTATION_ITEM() RATIONAL_B_SPLINE_CURVE(({})) REPRESENTATION_ITEM('') )",
                        w.join(",")
                    ))
                }
            }
            Curve::Intersection(i) => {
                let pieces = i.bezier_pieces(t0, t1);
                let mut poles = Vec::with_capacity(3 * pieces.len() + 1);
                for (k, piece) in pieces.iter().enumerate() {
                    let from = if k == 0 { 0 } else { 1 };
                    for &p in &piece[from..] {
                        poles.push(self.point(p));
                    }
                }
                let n = pieces.len();
                let mults: Vec<String> = (0..=n)
                    .map(|k| if k == 0 || k == n { "4" } else { "3" }.to_owned())
                    .collect();
                let knots: Vec<String> = (0..=n).map(|k| real(k as f64)).collect();
                self.add(format!(
                    "B_SPLINE_CURVE_WITH_KNOTS('',3,({}),.UNSPECIFIED.,.F.,.F.,({}),({}),.PIECEWISE_BEZIER_KNOTS.)",
                    poles.join(","),
                    mults.join(","),
                    knots.join(",")
                ))
            }
            Curve::Line(l) => {
                let p = self.point(l.origin());
                let d = self.direction(l.direction());
                let v = self.add(format!("VECTOR('',{d},{})", real(1.0)));
                self.add(format!("LINE('',{p},{v})"))
            }
            Curve::Circle(c) => {
                let a = self.axis(c.frame());
                let r = self.length(c.radius());
                self.add(format!("CIRCLE('',{a},{r})"))
            }
            Curve::Ellipse(e) => {
                let a = self.axis(e.frame());
                let (big, small) = (self.length(e.major_radius()), self.length(e.minor_radius()));
                self.add(format!("ELLIPSE('',{a},{big},{small})"))
            }
        }
    }

    fn edge_curve(
        &mut self,
        body: &Body,
        e: EdgeId,
        vertices: &mut BTreeMap<VertexId, String>,
    ) -> String {
        let edge = body.edge(e);
        let mut vertex = |w: &mut Self, v: VertexId| {
            vertices
                .entry(v)
                .or_insert_with(|| {
                    let p = w.point(body.vertex(v).point());
                    w.add(format!("VERTEX_POINT('',{p})"))
                })
                .clone()
        };
        let start = vertex(self, edge.start());
        let end = vertex(self, edge.end());
        let [t0, t1] = edge.interval();
        let curve = self.curve(body.curve(edge.curve()), t0, t1);
        let name = text(body.names().text(edge.name()));
        self.add(format!("EDGE_CURVE({name},{start},{end},{curve},.T.)"))
    }

    /// A closed shell of `faces`, each turned to face the other way if
    /// `reversed`.
    fn shell(&mut self, body: &Body, faces: &[FaceId], reversed: bool) -> String {
        let mut vertices: BTreeMap<VertexId, String> = BTreeMap::new();
        let mut edges: BTreeMap<EdgeId, String> = BTreeMap::new();
        let mut written = Vec::with_capacity(faces.len());
        for &f in faces {
            let face = body.face(f);
            let outer = outer_loop(body, f);
            let mut bounds = Vec::new();
            for &l in face.loops() {
                let mut oriented = Vec::new();
                for &c in body.loop_(l).coedges() {
                    let coedge = body.coedge(c);
                    let e = coedge.edge();
                    let edge_ref = match edges.get(&e) {
                        Some(r) => r.clone(),
                        None => {
                            let r = self.edge_curve(body, e, &mut vertices);
                            edges.insert(e, r.clone());
                            r
                        }
                    };
                    let sense = flag(coedge.sense() == Sense::Same);
                    let id = self.add(format!("ORIENTED_EDGE('',*,*,{edge_ref},{sense})"));
                    oriented.push(id);
                }
                let lp = self.add(format!("EDGE_LOOP('',({}))", oriented.join(",")));
                let kind = if outer == Some(l) {
                    "FACE_OUTER_BOUND"
                } else {
                    "FACE_BOUND"
                };
                let along = flag(!reversed);
                bounds.push(self.add(format!("{kind}('',{lp},{along})")));
            }
            let surface = self.surface(body.surface(face.surface()));
            let name = text(body.names().text(face.name()));
            let same = flag((face.sense() == Sense::Same) != reversed);
            written.push(self.add(format!(
                "ADVANCED_FACE({name},({}),{surface},{same})",
                bounds.join(",")
            )));
        }
        self.add(format!("CLOSED_SHELL('',({}))", written.join(",")))
    }
}

/// The outer loop of a planar face: the one enclosing positive area seen
/// from the side the face points to. Other faces mark no loop as outer,
/// which STEP allows.
fn outer_loop(body: &Body, f: FaceId) -> Option<LoopId> {
    let face = body.face(f);
    let Surface::Plane(plane) = body.surface(face.surface()) else {
        return None;
    };
    if face.loops().len() == 1 {
        return face.loops().first().copied();
    }
    let sign = if face.sense() == Sense::Same {
        1.0
    } else {
        -1.0
    };
    face.loops().iter().copied().find(|&l| {
        let mut pts = Vec::new();
        for &c in body.loop_(l).coedges() {
            let coedge = body.coedge(c);
            let edge = body.edge(coedge.edge());
            let curve = body.curve(edge.curve());
            let [t0, t1] = edge.interval();
            let n = if curve.period().is_some() { 16 } else { 1 };
            let ts: Vec<f64> = (0..n)
                .map(|k| t0 + (t1 - t0) * k as f64 / n as f64)
                .collect();
            let samples: Vec<Point3> = if coedge.sense() == Sense::Same {
                ts.iter().map(|&t| curve.point(t)).collect()
            } else {
                ts.iter().map(|&t| curve.point(t1 + t0 - t)).collect()
            };
            pts.extend(samples.into_iter().map(|p| plane.frame().to_local(p)));
        }
        let area: f64 = (0..pts.len())
            .map(|i| {
                let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                a[0] * b[1] - a[1] * b[0]
            })
            .sum();
        area * sign > 0.0
    })
}

fn flag(b: bool) -> &'static str {
    if b { ".T." } else { ".F." }
}

/// A STEP string literal: apostrophes doubled, and anything outside
/// printable ASCII replaced, since names here are ASCII by construction.
fn text(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for ch in s.chars() {
        match ch {
            '\'' => out.push_str("''"),
            '\\' => out.push_str("\\\\"),
            ' '..='~' => out.push(ch),
            _ => out.push('?'),
        }
    }
    out.push('\'');
    out
}

/// A STEP real: the shortest decimal that reads back as the same `f64`,
/// always with a decimal point and an upper-case exponent.
/// A knot vector as STEP writes it: the multiplicities and the distinct
/// values, each comma-separated.
fn knot_runs(knots: &[f64]) -> (String, String) {
    let mut mult: Vec<usize> = Vec::new();
    let mut vals: Vec<f64> = Vec::new();
    for &k in knots {
        if vals.last() == Some(&k) {
            *mult.last_mut().expect("a value has a count") += 1;
        } else {
            vals.push(k);
            mult.push(1);
        }
    }
    (
        mult.iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(","),
        vals.iter().map(|&v| real(v)).collect::<Vec<_>>().join(","),
    )
}

fn real(x: f64) -> String {
    let x = if x == 0.0 { 0.0 } else { x };
    let s = format!("{x:?}");
    match s.split_once('e') {
        Some((mantissa, exponent)) => {
            let mantissa = if mantissa.contains('.') {
                mantissa.to_owned()
            } else {
                format!("{mantissa}.")
            };
            format!("{mantissa}E{exponent}")
        }
        None if s.contains('.') => s,
        None => format!("{s}."),
    }
}

#[cfg(test)]
mod tests {
    use super::real;

    #[test]
    fn reals_are_written_in_step_syntax() {
        assert_eq!(real(1.0), "1.0");
        assert_eq!(real(-0.0), "0.0");
        assert_eq!(real(1e-5), "1.E-5");
        assert_eq!(real(2.5e20), "2.5E20");
        assert_eq!(real(0.1), "0.1");
    }
}
