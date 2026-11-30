//! The 3D assembly as a binary STL file (millimetres), for 3D printing, other CAD programs or
//! viewers. Every part's faces go in; engraving and scored lines are surface marks and do not.

use super::render3d::Scene;
use crate::library::Library;
use crate::model::State;

/// The parts (or only `parts`, when not empty) as binary STL.
pub fn stl(s: &State, lib: &Library, parts: &[u64]) -> anyhow::Result<Vec<u8>> {
    let scene = Scene::new(s, lib);
    let tris: Vec<_> = scene
        .parts
        .iter()
        .filter(|(p, _)| parts.is_empty() || parts.contains(&p.part))
        .flat_map(|(p, _)| p.faces.iter())
        .collect();
    anyhow::ensure!(
        !tris.is_empty(),
        "there is nothing to export: the assembly has no parts (with an outline)"
    );
    let mut out = Vec::with_capacity(84 + 50 * tris.len());
    let mut header = b"Scriber 3D assembly, mm".to_vec();
    header.resize(80, b' ');
    out.extend(header);
    out.extend((tris.len() as u32).to_le_bytes());
    for t in tris {
        let (u, v) = (
            [0, 1, 2].map(|k| t[1][k] - t[0][k]),
            [0, 1, 2].map(|k| t[2][k] - t[0][k]),
        );
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-12);
        for x in n
            .map(|c| c / l)
            .into_iter()
            .chain(t.iter().flatten().copied())
        {
            out.extend((x as f32).to_le_bytes());
        }
        out.extend([0, 0]);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use crate::library::Library;
    use crate::model::{Contour, Document, Op, Shape};

    #[test]
    fn a_plate_becomes_a_closed_stl() {
        let lib = Library::default();
        let mut d = Document::new(100.0, 100.0);
        assert!(super::stl(&d.s, &lib, &[]).is_err());
        let a = d.add(
            "p",
            Op::Cut,
            Shape::path(Contour::rect(0.0, 0.0, 40.0, 20.0, 0.0)),
        );
        d.add_part("p", vec![a], &lib).unwrap();
        let b = super::stl(&d.s, &lib, &[]).unwrap();
        let n = u32::from_le_bytes(b[80..84].try_into().unwrap()) as usize;
        // Two triangles each for top, bottom and four walls.
        assert_eq!((n, b.len()), (12, 84 + 50 * 12));
    }
}
