//! Wavefront OBJ export: a fallback that Hammer (and any DCC tool) can import.

use std::fmt::Write;

use crate::Blockout;

/// Writes all meshes as OBJ objects, keeping n-gon faces.
/// Coordinates are written unchanged (Z-up, Hammer units).
pub fn to_obj(blockout: &Blockout) -> String {
    let mut out = String::from("# Chokepoint blockout (Z-up, Hammer units)\n");
    let mut base = 1usize;
    for (i, mesh) in blockout.meshes.iter().enumerate() {
        let _ = writeln!(out, "o area_{i}");
        for v in &mesh.vertices {
            let _ = writeln!(out, "v {} {} {}", v.x, v.y, v.z);
        }
        let mut current_material = None;
        for f in &mesh.faces {
            if current_material != Some(&f.material) {
                let _ = writeln!(out, "usemtl {}", f.material);
                current_material = Some(&f.material);
            }
            out.push('f');
            for idx in &f.indices {
                let _ = write!(out, " {}", base + *idx as usize);
            }
            out.push('\n');
        }
        base += mesh.vertices.len();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec2;
    use map_core::{AreaKind, MapDocument};

    #[test]
    fn obj_indices_are_global_and_one_based() {
        let mut doc = MapDocument::new("t");
        doc.add_rect_area(AreaKind::Room, Vec2::ZERO, Vec2::splat(64.0), 0.0, 64.0);
        doc.add_rect_area(AreaKind::Room, Vec2::splat(64.0), Vec2::splat(128.0), 0.0, 64.0);
        let b = crate::generate(&doc);
        let obj = to_obj(&b);
        let total_verts = b.meshes.iter().map(|m| m.vertices.len()).sum::<usize>();
        let max_idx = obj
            .lines()
            .filter(|l| l.starts_with("f "))
            .flat_map(|l| l[2..].split(' ').map(|s| s.parse::<usize>().unwrap()))
            .max()
            .unwrap();
        assert_eq!(max_idx, total_verts);
        assert_eq!(obj.lines().filter(|l| l.starts_with("o ")).count(), 2);
    }
}
