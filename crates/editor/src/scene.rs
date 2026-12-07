//! Turns the document's blockout into Bevy meshes whenever the document changes.

use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use blockout::FaceKind;
use map_core::AreaKind;

use crate::coords::to_bevy;
use crate::state::{EditorState, Mode};

#[derive(Component)]
pub struct BlockoutMesh;

/// Ceilings are hidden in the top-down view.
#[derive(Component)]
pub struct Ceiling;

#[derive(Resource)]
pub struct BlockoutMaterials {
    wall: Handle<StandardMaterial>,
    ceiling: Handle<StandardMaterial>,
    floors: HashMap<AreaKind, Handle<StandardMaterial>>,
}

pub fn setup(mut commands: Commands, mut materials: ResMut<Assets<StandardMaterial>>) {
    let mut mat = |c: Color| {
        materials.add(StandardMaterial { base_color: c, perceptual_roughness: 0.9, ..default() })
    };
    let floors = AreaKind::ALL
        .into_iter()
        .map(|k| (k, mat(crate::layout::kind_color(k))))
        .collect();
    commands.insert_resource(BlockoutMaterials {
        // Orange-ish "dev texture" walls make scale easy to read.
        wall: mat(Color::srgb(0.85, 0.55, 0.3)),
        ceiling: mat(Color::srgb(0.75, 0.75, 0.78)),
        floors,
    });
    commands.spawn((
        DirectionalLight { illuminance: 6_000.0, shadow_maps_enabled: false, ..default() },
        Transform::from_xyz(0.3, 1.0, 0.5).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

#[derive(Default)]
struct MeshBuffers {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

impl MeshBuffers {
    fn into_mesh(self) -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
            .with_inserted_indices(Indices::U32(self.indices))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Group {
    Floor(AreaKind),
    Wall,
    Ceiling,
}

#[allow(clippy::too_many_arguments)]
pub fn rebuild_blockout(
    mut commands: Commands,
    state: Res<EditorState>,
    mut built: Local<(u64, Option<Mode>)>,
    existing: Query<Entity, With<BlockoutMesh>>,
    mut ceilings: Query<&mut Visibility, With<Ceiling>>,
    mut meshes: ResMut<Assets<Mesh>>,
    materials: Res<BlockoutMaterials>,
) {
    let ceiling_visibility = match state.mode {
        Mode::Layout => Visibility::Hidden,
        Mode::FirstPerson => Visibility::Inherited,
    };
    if built.0 == state.revision {
        if built.1 != Some(state.mode) {
            for mut v in &mut ceilings {
                *v = ceiling_visibility;
            }
            built.1 = Some(state.mode);
        }
        return;
    }
    *built = (state.revision, Some(state.mode));

    for e in &existing {
        commands.entity(e).despawn();
    }

    let blockout = blockout::generate(&state.doc);
    let mut groups: HashMap<Group, MeshBuffers> = HashMap::new();
    for mesh in &blockout.meshes {
        let normals: Vec<_> = mesh.faces.iter().map(|f| mesh.face_normal(f)).collect();
        for (fi, tri) in mesh.triangles() {
            let face = &mesh.faces[fi];
            let group = match face.kind {
                FaceKind::Floor => Group::Floor(state.doc.area(face.area).map_or(AreaKind::Room, |a| a.kind)),
                FaceKind::Wall => Group::Wall,
                FaceKind::Ceiling => Group::Ceiling,
            };
            let buf = groups.entry(group).or_default();
            let n = normals[fi];
            let nb = to_bevy(n);
            for i in tri {
                let p = mesh.vertices[i as usize];
                // World-aligned planar UVs (128 units per tile).
                let uv = if n.z.abs() > 0.5 { [p.x, p.y] } else if n.x.abs() > n.y.abs() { [p.y, p.z] } else { [p.x, p.z] };
                buf.indices.push(buf.positions.len() as u32);
                buf.positions.push(to_bevy(p).to_array());
                buf.normals.push(nb.to_array());
                buf.uvs.push([uv[0] / 128.0, uv[1] / 128.0]);
            }
        }
    }

    for (group, buf) in groups {
        let material = match group {
            Group::Floor(kind) => materials.floors[&kind].clone(),
            Group::Wall => materials.wall.clone(),
            Group::Ceiling => materials.ceiling.clone(),
        };
        let mut e = commands.spawn((
            BlockoutMesh,
            Mesh3d(meshes.add(buf.into_mesh())),
            MeshMaterial3d(material),
            Transform::default(),
        ));
        if group == Group::Ceiling {
            e.insert((Ceiling, ceiling_visibility));
        }
    }
}
