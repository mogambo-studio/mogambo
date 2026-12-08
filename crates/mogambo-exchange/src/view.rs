//! The view format: what a viewport needs to show bodies, and nothing
//! else. It is Mogambo's own and meant only for its own clients, such as
//! the application's viewport; for exchange use STEP, STL or 3MF.
//!
//! Each face is a triangle mesh of its own, with a normal at every vertex
//! taken from the exact surface, so curved faces shade smoothly and edges
//! between faces stay sharp. Each edge between two faces is a polyline, for
//! drawing crisp lines; seams, where a closed face meets itself, are left
//! out. Faces and edges carry their persistent names, so a pick in the
//! viewport maps straight back to the model.
//!
//! Layout, little-endian throughout; a string is a `u32` byte count and
//! UTF-8; coordinates are `f32` millimetres:
//!
//! ```text
//! "MOGVIEW1"
//! u32 bodies
//!   string name
//!   u32 faces
//!     string name
//!     u32 vertices, then per vertex: x y z  nx ny nz
//!     u32 triangles, then per triangle: three u32 vertex indices
//!   u32 edges
//!     string name
//!     u32 points, then per point: x y z
//! ```

use std::collections::BTreeMap;

use mogambo_math::Vec3;
use mogambo_modeling::MeshParts;
use mogambo_topology::{Body, Sense};

/// The first eight bytes of every view file.
pub const MAGIC: &[u8; 8] = b"MOGVIEW1";

fn string(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u32).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
}

fn count(out: &mut Vec<u8>, n: usize) {
    out.extend_from_slice(&(n as u32).to_le_bytes());
}

fn f32s(out: &mut Vec<u8>, values: [f64; 3], scale: f64) {
    for v in values {
        out.extend_from_slice(&((v * scale) as f32).to_le_bytes());
    }
}

/// Writes named bodies, each with its mesh, in a document whose unit is
/// `mm` millimetres.
pub fn to_view(bodies: &[(&str, &Body, &MeshParts)], mm: f64) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    count(&mut out, bodies.len());
    for &(name, body, parts) in bodies {
        string(&mut out, name);
        let names = body.names();
        let mesh = &parts.mesh;
        count(&mut out, parts.faces.len());
        for (f, range) in &parts.faces {
            let face = body.face(*f);
            string(&mut out, names.text(face.name()));
            let surface = body.surface(face.surface());
            let flip = if face.sense() == Sense::Same {
                1.0
            } else {
                -1.0
            };
            // The face's own vertices, numbered from zero.
            let mut local: BTreeMap<u32, u32> = BTreeMap::new();
            let mut order: Vec<u32> = Vec::new();
            let triangles: Vec<[u32; 3]> = mesh.triangles[range.clone()]
                .iter()
                .map(|t| {
                    t.map(|i| {
                        *local.entry(i).or_insert_with(|| {
                            order.push(i);
                            (order.len() - 1) as u32
                        })
                    })
                })
                .collect();
            // Where the surface has no normal, as at a cone's tip, the
            // triangles' own normals stand in.
            let mut fallback = vec![Vec3::ZERO; order.len()];
            for (t, global) in triangles.iter().zip(&mesh.triangles[range.clone()]) {
                let n = mesh.normal(*global);
                for &k in t {
                    fallback[k as usize] = fallback[k as usize] + n;
                }
            }
            count(&mut out, order.len());
            for (k, &i) in order.iter().enumerate() {
                let p = mesh.positions[i as usize];
                let (u, v) = surface.closest_parameters(p);
                let n = surface.normal(u, v) * flip;
                let n = if n.is_finite() && n.norm() > 0.5 {
                    n
                } else {
                    fallback[k].normalized().unwrap_or(Vec3::Z)
                };
                f32s(&mut out, p.to_array(), mm);
                f32s(&mut out, [n.x, n.y, n.z], 1.0);
            }
            count(&mut out, triangles.len());
            for t in &triangles {
                for i in t {
                    out.extend_from_slice(&i.to_le_bytes());
                }
            }
        }
        // A seam, where a closed face meets itself, is not drawn.
        let shown: Vec<&(mogambo_topology::EdgeId, Vec<u32>)> = parts
            .edges
            .iter()
            .filter(|(e, _)| {
                let faces: Vec<_> = body
                    .edge(*e)
                    .coedges()
                    .iter()
                    .map(|&c| body.loop_(body.coedge(c).owner()).face())
                    .collect();
                !(faces.len() == 2 && faces[0] == faces[1])
            })
            .collect();
        count(&mut out, shown.len());
        for (e, samples) in shown {
            string(&mut out, names.text(body.edge(*e).name()));
            count(&mut out, samples.len());
            for &i in samples {
                f32s(&mut out, mesh.positions[i as usize].to_array(), mm);
            }
        }
    }
    out
}
