//! Half-edge topology, the representation Hammer's `CDmePolygonMesh` stores.
//!
//! Conventions:
//! - Half-edges come in opposite pairs: `h ^ 1` is the twin of `h`.
//! - `edge_vertex[h]` is the vertex `h` points **to**.
//! - `edge_face[h]` is the face on the left of `h`, or `-1` for an open boundary.
//! - `edge_next[h]` is the next half-edge around the same face (or boundary loop).
//! - `vertex_edge[v]` is one half-edge leaving `v`.
//! - `face_edge[f]` is one half-edge of face `f`.

use std::collections::HashMap;

use blockout::PolyMesh;
use glam::Vec3;

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum TopologyError {
    #[error("face {0} has fewer than 3 vertices")]
    DegenerateFace(usize),
    #[error("edge {0}->{1} is used twice in the same direction (flipped or non-manifold face)")]
    NonManifold(u32, u32),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct HalfEdgeMesh {
    pub positions: Vec<Vec3>,
    pub vertex_edge: Vec<i32>,
    pub edge_vertex: Vec<i32>,
    pub edge_next: Vec<i32>,
    pub edge_face: Vec<i32>,
    pub face_edge: Vec<i32>,
    /// Index into the material list for each face.
    pub face_material: Vec<i32>,
    pub materials: Vec<String>,
}

impl HalfEdgeMesh {
    pub fn half_edge_count(&self) -> usize {
        self.edge_vertex.len()
    }

    pub fn origin(&self, h: usize) -> usize {
        self.edge_vertex[h ^ 1] as usize
    }

    /// Vertices of face `f` in order.
    pub fn face_vertices(&self, f: usize) -> Vec<usize> {
        let start = self.face_edge[f] as usize;
        let mut out = Vec::new();
        let mut h = start;
        loop {
            out.push(self.origin(h));
            h = self.edge_next[h] as usize;
            if h == start || out.len() > self.edge_vertex.len() {
                break;
            }
        }
        out
    }
}

/// Merges vertices closer than `epsilon` and drops faces collapsed by the merge.
pub fn weld(mesh: &PolyMesh, epsilon: f32) -> PolyMesh {
    let key = |v: Vec3| {
        let q = v / epsilon;
        (q.x.round() as i64, q.y.round() as i64, q.z.round() as i64)
    };
    let mut lookup: HashMap<(i64, i64, i64), u32> = HashMap::new();
    let mut out = PolyMesh::default();
    let remap: Vec<u32> = mesh
        .vertices
        .iter()
        .map(|&v| {
            *lookup.entry(key(v)).or_insert_with(|| {
                out.vertices.push(v);
                out.vertices.len() as u32 - 1
            })
        })
        .collect();
    for face in &mesh.faces {
        let mut indices: Vec<u32> = face.indices.iter().map(|&i| remap[i as usize]).collect();
        indices.dedup();
        while indices.len() > 1 && indices.first() == indices.last() {
            indices.pop();
        }
        if indices.len() >= 3 {
            out.faces.push(blockout::Face { indices, ..face.clone() });
        }
    }
    out
}

/// Builds half-edge topology from a (welded) polygon mesh.
pub fn build(mesh: &PolyMesh) -> Result<HalfEdgeMesh, TopologyError> {
    let mut he = HalfEdgeMesh {
        positions: mesh.vertices.clone(),
        vertex_edge: vec![-1; mesh.vertices.len()],
        ..Default::default()
    };

    // directed (from, to) -> half-edge index
    let mut directed: HashMap<(u32, u32), usize> = HashMap::new();
    let mut material_index: HashMap<&str, i32> = HashMap::new();

    for (fi, face) in mesh.faces.iter().enumerate() {
        let n = face.indices.len();
        if n < 3 {
            return Err(TopologyError::DegenerateFace(fi));
        }
        let mut loop_edges = Vec::with_capacity(n);
        for k in 0..n {
            let (a, b) = (face.indices[k], face.indices[(k + 1) % n]);
            let h = match directed.get(&(a, b)) {
                // Created earlier as the twin of (b, a) and still a boundary: claim it.
                Some(&h) if he.edge_face[h] == -1 => h,
                Some(_) => return Err(TopologyError::NonManifold(a, b)),
                None => {
                    let h = he.edge_vertex.len();
                    // h: a -> b, h ^ 1: b -> a
                    he.edge_vertex.extend([b as i32, a as i32]);
                    he.edge_face.extend([-1, -1]);
                    he.edge_next.extend([-1, -1]);
                    directed.insert((a, b), h);
                    directed.insert((b, a), h + 1);
                    h
                }
            };
            he.edge_face[h] = fi as i32;
            if he.vertex_edge[a as usize] == -1 {
                he.vertex_edge[a as usize] = h as i32;
            }
            loop_edges.push(h);
        }
        for k in 0..n {
            he.edge_next[loop_edges[k]] = loop_edges[(k + 1) % n] as i32;
        }
        he.face_edge.push(loop_edges[0] as i32);

        let next_material = material_index.len() as i32;
        let mi = *material_index.entry(face.material.as_str()).or_insert_with(|| {
            he.materials.push(face.material.clone());
            next_material
        });
        he.face_material.push(mi);
    }

    // Link boundary half-edges into loops: a boundary edge ending at v continues
    // with a boundary edge leaving v.
    let mut boundary_from: HashMap<usize, Vec<usize>> = HashMap::new();
    for h in 0..he.edge_vertex.len() {
        if he.edge_face[h] == -1 {
            boundary_from.entry(he.origin(h)).or_default().push(h);
        }
    }
    for h in 0..he.edge_vertex.len() {
        if he.edge_face[h] == -1 {
            let to = he.edge_vertex[h] as usize;
            if let Some(next) = boundary_from.get_mut(&to).and_then(|v| v.pop()) {
                he.edge_next[h] = next as i32;
            }
        }
    }
    Ok(he)
}

#[cfg(test)]
mod tests {
    use super::*;
    use blockout::{Face, FaceKind};
    use map_core::AreaId;

    fn quad_mesh(faces: Vec<Vec<u32>>, verts: Vec<Vec3>) -> PolyMesh {
        PolyMesh {
            vertices: verts,
            faces: faces
                .into_iter()
                .map(|indices| Face {
                    indices,
                    kind: FaceKind::Floor,
                    material: "m.vmat".into(),
                    area: AreaId(1),
                })
                .collect(),
        }
    }

    fn check_invariants(he: &HalfEdgeMesh) {
        for h in 0..he.half_edge_count() {
            assert_eq!(he.origin(h ^ 1), he.edge_vertex[h] as usize, "twin symmetry at {h}");
            let next = he.edge_next[h];
            assert!(next >= 0, "half-edge {h} has no next");
            assert_eq!(he.origin(next as usize), he.edge_vertex[h] as usize, "next continuity at {h}");
            if he.edge_face[h] >= 0 {
                assert_eq!(he.edge_face[next as usize], he.edge_face[h], "face loop at {h}");
            }
        }
        for (v, &h) in he.vertex_edge.iter().enumerate() {
            assert_eq!(he.origin(h as usize), v);
        }
    }

    #[test]
    fn single_quad_is_open_with_boundary_loop() {
        let m = quad_mesh(
            vec![vec![0, 1, 2, 3]],
            vec![Vec3::ZERO, Vec3::X, Vec3::new(1.0, 1.0, 0.0), Vec3::Y],
        );
        let he = build(&m).unwrap();
        assert_eq!(he.half_edge_count(), 8);
        check_invariants(&he);
        assert_eq!(he.face_vertices(0), vec![0, 1, 2, 3]);
    }

    #[test]
    fn two_quads_share_an_edge() {
        let verts = vec![
            Vec3::ZERO,
            Vec3::X,
            Vec3::new(2.0, 0.0, 0.0),
            Vec3::new(2.0, 1.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::Y,
        ];
        let m = quad_mesh(vec![vec![0, 1, 4, 5], vec![1, 2, 3, 4]], verts);
        let he = build(&m).unwrap();
        assert_eq!(he.half_edge_count(), 7 * 2);
        check_invariants(&he);
    }

    #[test]
    fn flipped_neighbour_is_rejected() {
        let verts = vec![Vec3::ZERO, Vec3::X, Vec3::new(1.0, 1.0, 0.0), Vec3::Y];
        let m = quad_mesh(vec![vec![0, 1, 2], vec![0, 1, 3]], verts);
        assert_eq!(build(&m), Err(TopologyError::NonManifold(0, 1)));
    }

    #[test]
    fn generated_room_welds_into_closed_box() {
        let mut doc = map_core::MapDocument::new("t");
        doc.add_rect_area(map_core::AreaKind::Room, glam::Vec2::ZERO, glam::Vec2::splat(128.0), 0.0, 128.0);
        let raw = &blockout::generate(&doc).meshes[0];
        let welded = weld(raw, 0.01);
        assert_eq!(welded.vertices.len(), 8);
        let he = build(&welded).unwrap();
        check_invariants(&he);
        assert!(he.edge_face.iter().all(|&f| f >= 0), "a closed box has no boundary");
        assert_eq!(he.half_edge_count(), 24);
        assert_eq!(he.materials.len(), 3);
    }
}
