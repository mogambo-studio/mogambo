//! 3MF, the 3D Manufacturing Format: meshes with units, for printing.
//!
//! A 3MF file is a ZIP archive holding a content-types list, a relationship
//! pointing at the model, and the model itself: XML listing each object's
//! vertices and triangles. Lengths are written in millimetres, and the file
//! says so.

use core::fmt::Write as _;

use mogambo_modeling::Mesh;

use crate::zip;

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
</Types>
"#;

const RELS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
</Relationships>
"#;

/// Writes named meshes as one 3MF file, one object per mesh. `millimetres`
/// is the length of one document unit in millimetres.
pub fn to_3mf(meshes: &[(&str, &Mesh)], millimetres: f64) -> Vec<u8> {
    let mut model = String::new();
    model.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    model.push_str("<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\">\n");
    model.push_str("  <metadata name=\"Application\">Mogambo</metadata>\n  <resources>\n");
    for (k, &(name, mesh)) in meshes.iter().enumerate() {
        let _ = writeln!(
            model,
            "    <object id=\"{}\" type=\"model\" name=\"{}\">\n      <mesh>\n        <vertices>",
            k + 1,
            escape(name)
        );
        for p in &mesh.positions {
            let _ = writeln!(
                model,
                "          <vertex x=\"{}\" y=\"{}\" z=\"{}\"/>",
                number(p.x * millimetres),
                number(p.y * millimetres),
                number(p.z * millimetres)
            );
        }
        model.push_str("        </vertices>\n        <triangles>\n");
        for t in &mesh.triangles {
            let _ = writeln!(
                model,
                "          <triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>",
                t[0], t[1], t[2]
            );
        }
        model.push_str("        </triangles>\n      </mesh>\n    </object>\n");
    }
    model.push_str("  </resources>\n  <build>\n");
    for k in 0..meshes.len() {
        let _ = writeln!(model, "    <item objectid=\"{}\"/>", k + 1);
    }
    model.push_str("  </build>\n</model>\n");
    zip::store(&[
        ("[Content_Types].xml", CONTENT_TYPES.as_bytes()),
        ("_rels/.rels", RELS.as_bytes()),
        ("3D/3dmodel.model", model.as_bytes()),
    ])
}

/// The shortest decimal that reads back as the same value.
fn number(x: f64) -> String {
    let x = if x == 0.0 { 0.0 } else { x };
    format!("{x:?}")
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use mogambo_math::{Frame3, Tolerance};
    use mogambo_modeling::{MeshOptions, extrude, tessellate};
    use mogambo_sketch::Sketch;

    use super::*;

    #[test]
    fn a_box_is_an_archive_with_a_model() {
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
        let bytes = to_3mf(&[("box & lid", &mesh)], 25.4);
        assert_eq!(&bytes[..4], b"PK\x03\x04");
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("unit=\"millimeter\""));
        assert!(text.contains("name=\"box &amp; lid\""));
        assert_eq!(text.matches("<triangle ").count(), 12);
        assert!(text.contains("x=\"50.8\""));
        assert_eq!(to_3mf(&[("box & lid", &mesh)], 25.4), bytes);
    }
}
