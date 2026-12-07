//! STL, the triangle format every slicer reads.
//!
//! STL has no units. By near-universal convention its numbers are
//! millimetres, so positions are converted to millimetres whatever unit the
//! document uses.

use mogambo_modeling::Mesh;

/// The 80-byte header of every binary STL written.
const HEADER: &[u8] = b"binary STL from Mogambo; units: millimetres";

/// Writes meshes as one binary STL. `millimetres` is the length of one
/// document unit in millimetres.
///
/// Normals are computed from each triangle's corners. Coordinates are
/// rounded to 32-bit floats, as the format requires.
pub fn to_binary<'a>(meshes: impl IntoIterator<Item = &'a Mesh>, millimetres: f64) -> Vec<u8> {
    let meshes: Vec<&Mesh> = meshes.into_iter().collect();
    let count: usize = meshes.iter().map(|m| m.triangles.len()).sum();
    let mut out = Vec::with_capacity(84 + 50 * count);
    let mut header = [b' '; 80];
    header[..HEADER.len()].copy_from_slice(HEADER);
    out.extend_from_slice(&header);
    out.extend_from_slice(&u32::try_from(count).unwrap_or(u32::MAX).to_le_bytes());
    for mesh in meshes {
        for &t in &mesh.triangles {
            let n = mesh.normal(t);
            for c in [n.x, n.y, n.z] {
                out.extend_from_slice(&(c as f32).to_le_bytes());
            }
            for i in t {
                let p = mesh.positions[i as usize];
                for c in [p.x, p.y, p.z] {
                    out.extend_from_slice(&((c * millimetres) as f32).to_le_bytes());
                }
            }
            out.extend_from_slice(&0u16.to_le_bytes());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use mogambo_math::{Frame3, Tolerance};
    use mogambo_modeling::{MeshOptions, extrude, tessellate};
    use mogambo_sketch::Sketch;

    use super::*;

    #[test]
    fn a_box_in_inches_is_written_in_millimetres() {
        let mut sk = Sketch::new(Tolerance::default());
        for (id, x, y) in [
            ("a", 0.0, 0.0),
            ("b", 2.0, 0.0),
            ("c", 2.0, 1.0),
            ("d", 0.0, 1.0),
        ] {
            sk.add_point(id, x, y).unwrap();
        }
        for (id, p, q) in [
            ("ab", "a", "b"),
            ("bc", "b", "c"),
            ("cd", "c", "d"),
            ("da", "d", "a"),
        ] {
            sk.add_line(id, p, q).unwrap();
        }
        let body = extrude("f", "s", &sk, Frame3::WORLD, 1.0).unwrap();
        let mesh = tessellate(&body, &MeshOptions::for_tolerance(&Tolerance::default())).unwrap();
        let bytes = to_binary([&mesh], 25.4);
        assert_eq!(bytes.len(), 84 + 50 * 12);
        assert_eq!(&bytes[80..84], &12u32.to_le_bytes());
        assert!(bytes[..80].starts_with(b"binary STL"));
        // Every coordinate is 0, 25.4 or 50.8.
        let mut values = Vec::new();
        for t in 0..12 {
            let base = 84 + 50 * t + 12;
            for k in 0..9 {
                let at = base + 4 * k;
                values.push(f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()));
            }
        }
        assert!(values.iter().all(|&v| v == 0.0 || v == 25.4 || v == 50.8));
        assert!(values.contains(&50.8));
    }
}
