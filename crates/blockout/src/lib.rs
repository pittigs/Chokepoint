//! Turns layout areas and connections into blockout geometry.
//!
//! The output is a polygon mesh (n-gon faces, like Hammer meshes) so it can be
//! exported to `.vmap` without losing quads. [`PolyMesh::triangles`] gives a
//! triangulated version for rendering.

pub mod obj;

use glam::{Vec2, Vec3};
use map_core::geometry::triangulate;
use map_core::{Area, AreaId, Connection, ConnectionKind, MapDocument};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FaceKind {
    Floor,
    Wall,
    Ceiling,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    /// Vertex indices, counter-clockwise when looking at the visible side.
    pub indices: Vec<u32>,
    pub kind: FaceKind,
    pub material: String,
    pub area: AreaId,
}

/// One mesh per area, so areas stay separate objects in Hammer.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PolyMesh {
    pub vertices: Vec<Vec3>,
    pub faces: Vec<Face>,
}

impl PolyMesh {
    fn push_face(&mut self, verts: &[Vec3], kind: FaceKind, material: &str, area: AreaId) {
        let base = self.vertices.len() as u32;
        self.vertices.extend_from_slice(verts);
        self.faces.push(Face {
            indices: (base..base + verts.len() as u32).collect(),
            kind,
            material: material.to_owned(),
            area,
        });
    }

    /// Newell's method; robust for any planar polygon.
    pub fn face_normal(&self, face: &Face) -> Vec3 {
        let mut n = Vec3::ZERO;
        let k = face.indices.len();
        for i in 0..k {
            let a = self.vertices[face.indices[i] as usize];
            let b = self.vertices[face.indices[(i + 1) % k] as usize];
            n += Vec3::new(
                (a.y - b.y) * (a.z + b.z),
                (a.z - b.z) * (a.x + b.x),
                (a.x - b.x) * (a.y + b.y),
            );
        }
        n.normalize_or_zero()
    }

    /// Triangulates every face (counter-clockwise, same orientation as the face).
    /// Returns `(face index, [a, b, c])` with indices into `vertices`.
    pub fn triangles(&self) -> Vec<(usize, [u32; 3])> {
        let mut out = Vec::new();
        for (fi, face) in self.faces.iter().enumerate() {
            let n = self.face_normal(face);
            // Project onto the plane with the largest normal component,
            // keeping orientation so CCW stays CCW.
            let project = |v: Vec3| -> Vec2 {
                let a = n.abs();
                if a.z >= a.x && a.z >= a.y {
                    Vec2::new(v.x, v.y * n.z.signum())
                } else if a.x >= a.y {
                    Vec2::new(v.y, v.z * n.x.signum())
                } else {
                    Vec2::new(v.z, v.x * n.y.signum())
                }
            };
            let poly: Vec<Vec2> = face
                .indices
                .iter()
                .map(|&i| project(self.vertices[i as usize]))
                .collect();
            for t in triangulate(&poly) {
                out.push((fi, t.map(|k| face.indices[k as usize])));
            }
        }
        out
    }
}

#[derive(Debug, Clone, Default)]
pub struct Blockout {
    pub meshes: Vec<PolyMesh>,
}

impl Blockout {
    pub fn face_count(&self) -> usize {
        self.meshes.iter().map(|m| m.faces.len()).sum()
    }
}

/// Generates blockout geometry for the whole document.
pub fn generate(doc: &MapDocument) -> Blockout {
    Blockout {
        meshes: doc
            .areas
            .iter()
            .filter(|a| a.polygon.len() >= 3 && a.height() > 0.0)
            .map(|a| generate_area(doc, a))
            .collect(),
    }
}

pub fn generate_area(doc: &MapDocument, area: &Area) -> PolyMesh {
    let mut mesh = PolyMesh::default();
    let (z0, z1) = (area.floor_z, area.ceiling_z);
    let m = &area.materials;

    // Floor: CCW from above → normal points up.
    let floor: Vec<Vec3> = area.polygon.iter().map(|p| p.extend(z0)).collect();
    mesh.push_face(&floor, FaceKind::Floor, &m.floor, area.id);

    // Ceiling: reversed → normal points down into the room.
    if area.kind.has_ceiling() {
        let ceiling: Vec<Vec3> = area.polygon.iter().rev().map(|p| p.extend(z1)).collect();
        mesh.push_face(&ceiling, FaceKind::Ceiling, &m.ceiling, area.id);
    }

    for edge in 0..area.polygon.len() {
        let (a, b) = area.edge(edge);
        let len = a.distance(b);
        if len <= f32::EPSILON {
            continue;
        }
        let mut openings: Vec<&Connection> = doc.connections_on(area.id, edge).collect();
        if openings.iter().any(|c| c.kind == ConnectionKind::Open) {
            continue;
        }
        openings.sort_by(|x, y| x.offset.total_cmp(&y.offset));

        let dir = (b - a) / len;
        let at = |t: f32| a + dir * t;
        let mut wall = |t0: f32, t1: f32, h0: f32, h1: f32| {
            if t1 - t0 > 1e-3 && h1 - h0 > 1e-3 {
                let (p0, p1) = (at(t0), at(t1));
                // Seen from inside the area (the left side of a CCW edge).
                mesh.push_face(
                    &[p0.extend(h0), p0.extend(h1), p1.extend(h1), p1.extend(h0)],
                    FaceKind::Wall,
                    &m.wall,
                    area.id,
                );
            }
        };

        let mut cursor = 0.0f32;
        for c in openings {
            let start = c.offset.clamp(cursor, len);
            let end = (c.offset + c.width).clamp(start, len);
            let bottom = (z0 + c.bottom).clamp(z0, z1);
            let top = (z0 + c.top).clamp(bottom, z1);
            wall(cursor, start, z0, z1); // solid wall before the opening
            wall(start, end, z0, bottom); // sill
            wall(start, end, top, z1); // lintel
            cursor = end;
        }
        wall(cursor, len, z0, z1);
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use map_core::{AreaKind, ConnectionId};

    fn room() -> (MapDocument, AreaId) {
        let mut doc = MapDocument::new("t");
        let id = doc.add_rect_area(AreaKind::Room, Vec2::ZERO, Vec2::new(256.0, 128.0), 0.0, 128.0);
        (doc, id)
    }

    #[test]
    fn closed_room_has_floor_ceiling_and_four_walls() {
        let (doc, _) = room();
        let b = generate(&doc);
        let mesh = &b.meshes[0];
        assert_eq!(mesh.faces.len(), 6);
        let floor = &mesh.faces[0];
        assert_eq!(floor.kind, FaceKind::Floor);
        assert!(mesh.face_normal(floor).abs_diff_eq(Vec3::Z, 1e-5));
        assert!(mesh.face_normal(&mesh.faces[1]).abs_diff_eq(-Vec3::Z, 1e-5));
    }

    #[test]
    fn walls_face_inward() {
        let (doc, _) = room();
        let mesh = &generate(&doc).meshes[0];
        let center = Vec3::new(128.0, 64.0, 64.0);
        for f in mesh.faces.iter().filter(|f| f.kind == FaceKind::Wall) {
            let p = mesh.vertices[f.indices[0] as usize];
            assert!(mesh.face_normal(f).dot(center - p) > 0.0, "wall faces outward");
        }
    }

    #[test]
    fn doorway_splits_wall_into_left_right_and_lintel() {
        let (mut doc, id) = room();
        doc.add_connection(Connection {
            id: ConnectionId(0),
            kind: ConnectionKind::Doorway,
            area: id,
            edge: 0,
            offset: 96.0,
            width: 64.0,
            bottom: 0.0,
            top: 96.0,
        });
        let mesh = &generate(&doc).meshes[0];
        // floor + ceiling + 3 plain walls + (left, right, lintel) on edge 0
        assert_eq!(mesh.faces.len(), 2 + 3 + 3);
    }

    #[test]
    fn open_edge_and_open_area() {
        let (mut doc, id) = room();
        doc.area_mut(id).unwrap().kind = AreaKind::Open;
        doc.add_connection(Connection {
            id: ConnectionId(0),
            kind: ConnectionKind::Open,
            area: id,
            edge: 2,
            offset: 0.0,
            width: 0.0,
            bottom: 0.0,
            top: 0.0,
        });
        let mesh = &generate(&doc).meshes[0];
        assert_eq!(mesh.faces.len(), 1 + 3); // floor, 3 walls, no ceiling
    }

    #[test]
    fn triangulation_covers_all_faces() {
        let (doc, _) = room();
        let mesh = &generate(&doc).meshes[0];
        let tris = mesh.triangles();
        assert_eq!(tris.len(), 6 * 2);
        for (fi, t) in tris {
            let [a, b, c] = t.map(|i| mesh.vertices[i as usize]);
            let n = (b - a).cross(c - a).normalize();
            assert!(n.abs_diff_eq(mesh.face_normal(&mesh.faces[fi]), 1e-4));
        }
    }
}
