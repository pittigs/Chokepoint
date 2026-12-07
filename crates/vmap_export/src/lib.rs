//! Exports a [`MapDocument`] as a Hammer `.vmap` (KV3 text).
//!
//! # ⚠ Schema status: UNVERIFIED
//!
//! Valve does not document the `.vmap` schema. The element/field names below
//! (`CMapRootElement`, `CMapWorld`, `CMapMesh`, `CDmePolygonMesh`, `CMapEntity`,
//! data stream names, ...) follow what Hammer writes as far as we know, but they
//! **must be checked against maps saved by the CS2 Workshop Tools** (milestone M1)
//! before relying on the output. Everything schema-specific lives in this file so
//! fixes stay local. The half-edge topology in [`halfedge`] is schema-independent
//! and fully tested.

pub mod halfedge;

use blockout::{Blockout, PolyMesh};
use glam::Vec3;
use kv3::{Document, Header, Object, Value};
use map_core::{MapDocument, PropKind};

pub use halfedge::{HalfEdgeMesh, TopologyError};

#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    #[error("area mesh {index}: {source}")]
    Topology { index: usize, source: TopologyError },
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

/// World units per texture tile for the planar UVs of blockout faces.
const UV_TILE: f32 = 128.0;

/// Hands out unique node ids, as Hammer expects every map node to have one.
struct Ids(i64);

impl Ids {
    fn next(&mut self) -> i64 {
        self.0 += 1;
        self.0
    }
}

pub fn export(doc: &MapDocument) -> Result<String, ExportError> {
    let blockout = blockout::generate(doc);
    Ok(kv3::write(&build_document(doc, &blockout)?))
}

pub fn export_to_file(doc: &MapDocument, path: &std::path::Path) -> Result<(), ExportError> {
    std::fs::write(path, export(doc)?)?;
    Ok(())
}

pub fn build_document(doc: &MapDocument, blockout: &Blockout) -> Result<Document, ExportError> {
    let mut ids = Ids(0);
    let mut world_children = Vec::new();

    for (index, mesh) in blockout.meshes.iter().enumerate() {
        let welded = halfedge::weld(mesh, 0.01);
        let he = halfedge::build(&welded).map_err(|source| ExportError::Topology { index, source })?;
        world_children.push(Value::Object(map_mesh(&mut ids, &welded, &he)));
    }

    for e in &doc.entities {
        let mut props = Object::new()
            .with("_class", "EditGameClassProps")
            .with("classname", e.classname.as_str())
            .with("origin", vec3_string(e.origin))
            .with("angles", vec3_string(e.angles));
        for (k, v) in &e.properties {
            props.insert(k.as_str(), v.as_str());
        }
        world_children.push(Value::Object(map_entity(&mut ids, e.origin, e.angles, Vec3::ONE, props)));
    }

    for p in &doc.props {
        let classname = match p.kind {
            PropKind::Static => "prop_static",
            PropKind::Dynamic => "prop_dynamic",
        };
        let props = Object::new()
            .with("_class", "EditGameClassProps")
            .with("classname", classname)
            .with("model", p.model.as_str())
            .with("origin", vec3_string(p.origin))
            .with("angles", vec3_string(p.angles))
            .with("scales", vec3_string(Vec3::splat(p.scale)));
        world_children.push(Value::Object(map_entity(
            &mut ids,
            p.origin,
            p.angles,
            Vec3::splat(p.scale),
            props,
        )));
    }

    let world = node(&mut ids, "CMapWorld", world_children)
        .with("mapUsageType", "standard")
        .with("entity_properties", Object::new().with("_class", "EditGameClassProps").with("classname", "worldspawn"));

    let root = Object::new()
        .with("meta", Object::new().with("name", doc.name.as_str()))
        .with(
            "rootNode",
            node(&mut ids, "CMapRootElement", vec![Value::Object(world)])
                .with("isprefab", false)
                .with("defaultcamera", camera())
                .with("3dcameras", Object::new().with("activecamera", -1).with("cameras", Vec::<Value>::new()))
                .with("world", Value::Null),
        );

    Ok(Document {
        header: Header { format: "vmap".into(), ..Header::default() },
        root: Value::Object(root),
    })
}

fn vec3(v: Vec3) -> Value {
    Value::Array(vec![v.x.into(), v.y.into(), v.z.into()])
}

fn vec3_string(v: Vec3) -> String {
    format!("{} {} {}", v.x, v.y, v.z)
}

fn node(ids: &mut Ids, class: &str, children: Vec<Value>) -> Object {
    Object::new()
        .with("_class", class)
        .with("id", ids.next())
        .with("children", children)
        .with("editorOnly", false)
        .with("force_hidden", false)
        .with("transformLocked", false)
        .with("variableTargetKeys", Vec::<Value>::new())
        .with("variableNames", Vec::<Value>::new())
}

fn transform(obj: Object, ids: &mut Ids, origin: Vec3, angles: Vec3, scales: Vec3) -> Object {
    obj.with("origin", vec3(origin))
        .with("angles", vec3(angles))
        .with("scales", vec3(scales))
        .with("nodeID", ids.next())
        .with("referenceID", 0)
}

fn map_entity(ids: &mut Ids, origin: Vec3, angles: Vec3, scales: Vec3, props: Object) -> Object {
    let n = node(ids, "CMapEntity", Vec::new());
    transform(n, ids, origin, angles, scales)
        .with("entity_properties", props)
        .with("hitNormal", vec3(Vec3::Z))
        .with("isProceduralEntity", false)
}

fn camera() -> Object {
    Object::new()
        .with("_class", "CStoredCamera")
        .with("position", vec3(Vec3::new(0.0, -1000.0, 1000.0)))
        .with("lookat", vec3(Vec3::ZERO))
}

/// Planar texture axes for a face normal (like Hammer's world-aligned mapping).
fn texture_axes(n: Vec3) -> (Vec3, Vec3) {
    let a = n.abs();
    if a.z >= a.x && a.z >= a.y {
        (Vec3::X, -Vec3::Y)
    } else if a.x >= a.y {
        (Vec3::Y, -Vec3::Z)
    } else {
        (Vec3::X, -Vec3::Z)
    }
}

fn stream(name: &str, semantic: &str, data: Vec<Value>) -> Value {
    Value::Object(
        Object::new()
            .with("_class", "CDmePolygonMeshDataStream")
            .with("name", format!("{semantic}$0"))
            .with("standardAttributeName", name)
            .with("semanticName", semantic)
            .with("semanticIndex", 0)
            .with("vertexBufferLocation", 0)
            .with("dataStateFlags", 3)
            .with("subdivisionBinding", Value::Null)
            .with("data", data),
    )
}

fn data_array(size: usize, streams: Vec<Value>) -> Object {
    Object::new()
        .with("_class", "CDmePolygonMeshDataArray")
        .with("size", size)
        .with("streams", streams)
}

fn ints(v: &[i32]) -> Value {
    Value::Array(v.iter().map(|&i| Value::Int(i as i64)).collect())
}

fn map_mesh(ids: &mut Ids, mesh: &PolyMesh, he: &HalfEdgeMesh) -> Object {
    let face_count = he.face_edge.len();
    let half_edges = he.half_edge_count();
    let normals: Vec<Vec3> = mesh.faces.iter().map(|f| mesh.face_normal(f)).collect();

    // Per face-vertex (= per half-edge with a face) attributes, stored at the
    // half-edge's index; boundary half-edges get zeros.
    let mut texcoords = vec![Value::Array(vec![0.0.into(), 0.0.into()]); half_edges];
    let mut fv_normals = vec![vec3(Vec3::ZERO); half_edges];
    for h in 0..half_edges {
        let f = he.edge_face[h];
        if f < 0 {
            continue;
        }
        let n = normals[f as usize];
        let (u, v) = texture_axes(n);
        // Attribute belongs to the vertex the half-edge points to.
        let p = he.positions[he.edge_vertex[h] as usize];
        texcoords[h] = Value::Array(vec![(p.dot(u) / UV_TILE).into(), (p.dot(v) / UV_TILE).into()]);
        fv_normals[h] = vec3(n);
    }

    let face_data = data_array(
        face_count,
        vec![
            stream(
                "textureScale",
                "textureScale",
                vec![Value::Array(vec![0.25.into(), 0.25.into()]); face_count],
            ),
            stream(
                "textureAxisU",
                "textureAxisU",
                normals.iter().map(|&n| {
                    let u = texture_axes(n).0;
                    Value::Array(vec![u.x.into(), u.y.into(), u.z.into(), 0.0.into()])
                }).collect(),
            ),
            stream(
                "textureAxisV",
                "textureAxisV",
                normals.iter().map(|&n| {
                    let v = texture_axes(n).1;
                    Value::Array(vec![v.x.into(), v.y.into(), v.z.into(), 0.0.into()])
                }).collect(),
            ),
            stream("materialindex", "materialindex", he.face_material.iter().map(|&m| m.into()).collect()),
            stream("flags", "flags", vec![0.into(); face_count]),
        ],
    );

    let mesh_data = Object::new()
        .with("_class", "CDmePolygonMesh")
        .with("name", "meshData")
        .with("vertexEdgeIndices", ints(&he.vertex_edge))
        .with("vertexDataIndices", ints(&(0..he.positions.len() as i32).collect::<Vec<_>>()))
        .with("edgeVertexIndices", ints(&he.edge_vertex))
        .with("edgeOppositeIndices", ints(&(0..half_edges as i32).map(|h| h ^ 1).collect::<Vec<_>>()))
        .with("edgeNextIndices", ints(&he.edge_next))
        .with("edgeFaceIndices", ints(&he.edge_face))
        .with("edgeDataIndices", ints(&(0..half_edges as i32).map(|h| h / 2).collect::<Vec<_>>()))
        .with("edgeVertexDataIndices", ints(&(0..half_edges as i32).collect::<Vec<_>>()))
        .with("faceEdgeIndices", ints(&he.face_edge))
        .with("faceDataIndices", ints(&(0..face_count as i32).collect::<Vec<_>>()))
        .with("materials", Value::Array(he.materials.iter().map(|m| m.as_str().into()).collect()))
        .with(
            "vertexData",
            data_array(he.positions.len(), vec![stream("position", "position", he.positions.iter().map(|&p| vec3(p)).collect())]),
        )
        .with(
            "faceVertexData",
            data_array(
                half_edges,
                vec![stream("texcoord", "texcoord", texcoords), stream("normal", "normal", fv_normals)],
            ),
        )
        .with("edgeData", data_array(half_edges / 2, vec![stream("flags", "flags", vec![0.into(); half_edges / 2])]))
        .with("faceData", face_data)
        .with("subdivisionData", Object::new().with("_class", "CDmePolygonMeshSubdivisionData"));

    let n = node(ids, "CMapMesh", Vec::new());
    transform(n, ids, Vec3::ZERO, Vec3::ZERO, Vec3::ONE)
        .with("meshData", mesh_data)
        .with("physicsType", "default")
        .with("useAsOccluder", false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec2;
    use map_core::{classnames, AreaKind};

    fn sample_doc() -> MapDocument {
        let mut doc = MapDocument::new("de_sample");
        doc.add_rect_area(AreaKind::TSpawn, Vec2::ZERO, Vec2::splat(512.0), 0.0, 160.0);
        doc.add_entity(classnames::T_SPAWN, Vec3::new(128.0, 128.0, 0.0), 90.0);
        doc.add_entity(classnames::CT_SPAWN, Vec3::new(384.0, 384.0, 0.0), 270.0);
        doc.add_prop(PropKind::Static, "models/props/de_dust/hr_dust/dust_crates/dust_crate_style_01_32x32x32.vmdl", Vec3::new(256.0, 256.0, 0.0));
        doc
    }

    #[test]
    fn export_is_valid_kv3_with_expected_structure() {
        let text = export(&sample_doc()).unwrap();
        let parsed = kv3::parse(&text).unwrap();
        assert_eq!(parsed.header.format, "vmap");
        let world = parsed.root.pointer("rootNode/children/0").unwrap();
        assert_eq!(world.pointer("_class").and_then(Value::as_str), Some("CMapWorld"));
        let children = world.pointer("children").and_then(Value::as_array).unwrap();
        // 1 mesh + 2 spawns + 1 prop
        assert_eq!(children.len(), 4);
        assert_eq!(children[0].pointer("_class").and_then(Value::as_str), Some("CMapMesh"));
        assert_eq!(
            children[1].pointer("entity_properties/classname").and_then(Value::as_str),
            Some(classnames::T_SPAWN)
        );
        assert_eq!(
            children[3].pointer("entity_properties/classname").and_then(Value::as_str),
            Some("prop_static")
        );
    }

    #[test]
    fn node_ids_are_unique() {
        let parsed = kv3::parse(&export(&sample_doc()).unwrap()).unwrap();
        let mut ids = Vec::new();
        fn collect(v: &Value, out: &mut Vec<i64>) {
            match v {
                Value::Object(o) => {
                    for (k, v) in &o.0 {
                        if let ("id" | "nodeID", Value::Int(i)) = (k.as_str(), v) {
                            out.push(*i);
                        }
                        collect(v, out);
                    }
                }
                Value::Array(a) => a.iter().for_each(|v| collect(v, out)),
                _ => {}
            }
        }
        collect(&parsed.root, &mut ids);
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), n);
    }
}
