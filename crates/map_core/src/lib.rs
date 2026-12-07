//! The map document: the single source of truth shared by the 2D layout view,
//! the first-person view and the exporters.
//!
//! Conventions (same as Hammer):
//! - Units are Hammer units (1 unit ≈ 1 inch).
//! - Z is up. Layout polygons live in the XY plane.
//! - Area polygons are counter-clockwise when viewed from above.

pub mod geometry;
pub mod history;
pub mod metrics;

use std::collections::BTreeMap;
use std::path::Path;

pub use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

pub use history::History;

/// Current on-disk format version. Bump when the format changes incompatibly.
pub const FORMAT_VERSION: u32 = 1;

macro_rules! id_type {
    ($name:ident) => {
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
        )]
        pub struct $name(pub u32);
    };
}

id_type!(AreaId);
id_type!(ConnectionId);
id_type!(EntityId);
id_type!(PropId);

/// What an area means for gameplay. Affects generation and validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AreaKind {
    #[default]
    Room,
    Corridor,
    /// Outdoor area: no ceiling is generated.
    Open,
    BombsiteA,
    BombsiteB,
    TSpawn,
    CtSpawn,
    BombsiteC,
    BombsiteD,
}

impl AreaKind {
    /// Bombsite kinds in letter order.
    pub const BOMBSITES: [AreaKind; 4] = [AreaKind::BombsiteA, AreaKind::BombsiteB, AreaKind::BombsiteC, AreaKind::BombsiteD];

    pub const ALL: [AreaKind; 9] = [
        AreaKind::Room,
        AreaKind::Corridor,
        AreaKind::Open,
        AreaKind::BombsiteA,
        AreaKind::BombsiteB,
        AreaKind::BombsiteC,
        AreaKind::BombsiteD,
        AreaKind::TSpawn,
        AreaKind::CtSpawn,
    ];

    pub fn label(self) -> &'static str {
        match self {
            AreaKind::Room => "Room",
            AreaKind::Corridor => "Corridor",
            AreaKind::Open => "Open (no ceiling)",
            AreaKind::BombsiteA => "Bombsite A",
            AreaKind::BombsiteB => "Bombsite B",
            AreaKind::BombsiteC => "Bombsite C",
            AreaKind::BombsiteD => "Bombsite D",
            AreaKind::TSpawn => "T Spawn",
            AreaKind::CtSpawn => "CT Spawn",
        }
    }

    pub fn is_bombsite(self) -> bool {
        Self::BOMBSITES.contains(&self)
    }

    pub fn has_ceiling(self) -> bool {
        !matches!(self, AreaKind::Open)
    }
}

/// A walkable space drawn in the layout view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Area {
    pub id: AreaId,
    pub name: String,
    pub kind: AreaKind,
    /// Outline in the XY plane, counter-clockwise, no repeated closing vertex.
    pub polygon: Vec<Vec2>,
    pub floor_z: f32,
    pub ceiling_z: f32,
    pub materials: AreaMaterials,
}

impl Area {
    pub fn height(&self) -> f32 {
        self.ceiling_z - self.floor_z
    }

    /// Edge `i` goes from vertex `i` to vertex `i + 1` (wrapping).
    pub fn edge(&self, i: usize) -> (Vec2, Vec2) {
        let n = self.polygon.len();
        (self.polygon[i % n], self.polygon[(i + 1) % n])
    }

    pub fn contains(&self, p: Vec2) -> bool {
        geometry::point_in_polygon(p, &self.polygon)
    }
}

/// Material paths as CS2 understands them (e.g. `materials/dev/reflectivity_30.vmat`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AreaMaterials {
    pub floor: String,
    pub wall: String,
    pub ceiling: String,
}

impl Default for AreaMaterials {
    fn default() -> Self {
        Self {
            floor: "materials/dev/reflectivity_30.vmat".into(),
            wall: "materials/dev/reflectivity_50.vmat".into(),
            ceiling: "materials/dev/reflectivity_70.vmat".into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ConnectionKind {
    /// A hole in the wall from `bottom` to `top`.
    #[default]
    Doorway,
    /// Like a doorway but usually with a sill (`bottom > 0`).
    Window,
    /// The whole edge has no wall (areas flow into each other).
    Open,
}

/// An opening on one edge of an area.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Connection {
    pub id: ConnectionId,
    pub kind: ConnectionKind,
    pub area: AreaId,
    pub edge: usize,
    /// Distance from the edge's start vertex to the opening's start.
    pub offset: f32,
    pub width: f32,
    /// Bottom of the opening, relative to the area's floor.
    pub bottom: f32,
    /// Top of the opening, relative to the area's floor.
    pub top: f32,
}

/// A point entity (spawn, light, ...). `classname` is the CS2 entity class.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entity {
    pub id: EntityId,
    pub classname: String,
    pub origin: Vec3,
    /// Pitch, yaw, roll in degrees (Hammer order).
    pub angles: Vec3,
    /// Extra key/values passed through to the exported entity.
    pub properties: BTreeMap<String, String>,
}

pub mod classnames {
    pub const T_SPAWN: &str = "info_player_terrorist";
    pub const CT_SPAWN: &str = "info_player_counterterrorist";
    pub const LIGHT_OMNI: &str = "light_omni2";
    pub const LIGHT_ENVIRONMENT: &str = "light_environment";
    pub const ENV_CUBEMAP: &str = "env_cubemap";
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PropKind {
    #[default]
    Static,
    Dynamic,
}

/// A placed CS2 model, referenced by its source path (e.g. `models/props/.../crate.vmdl`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Prop {
    pub id: PropId,
    pub kind: PropKind,
    pub model: String,
    pub origin: Vec3,
    pub angles: Vec3,
    pub scale: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MapDocument {
    pub format_version: u32,
    pub name: String,
    pub grid_size: f32,
    pub areas: Vec<Area>,
    pub connections: Vec<Connection>,
    pub entities: Vec<Entity>,
    pub props: Vec<Prop>,
    next_id: u32,
}

impl Default for MapDocument {
    fn default() -> Self {
        Self::new("untitled")
    }
}

#[derive(Debug, thiserror::Error)]
pub enum DocError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("parse: {0}")]
    Parse(#[from] ron::error::SpannedError),
    #[error("serialize: {0}")]
    Serialize(#[from] ron::Error),
    #[error("unsupported format version {0} (this build supports {FORMAT_VERSION})")]
    Version(u32),
}

impl MapDocument {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            format_version: FORMAT_VERSION,
            name: name.into(),
            grid_size: 16.0,
            areas: Vec::new(),
            connections: Vec::new(),
            entities: Vec::new(),
            props: Vec::new(),
            next_id: 1,
        }
    }

    fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn snap(&self, v: f32) -> f32 {
        if self.grid_size > 0.0 {
            (v / self.grid_size).round() * self.grid_size
        } else {
            v
        }
    }

    pub fn snap2(&self, p: Vec2) -> Vec2 {
        Vec2::new(self.snap(p.x), self.snap(p.y))
    }

    /// Adds an area. The polygon is normalized to counter-clockwise order.
    pub fn add_area(&mut self, kind: AreaKind, mut polygon: Vec<Vec2>, floor_z: f32, height: f32) -> AreaId {
        geometry::make_ccw(&mut polygon);
        let id = AreaId(self.alloc_id());
        let name = format!("{} {}", kind.label(), id.0);
        self.areas.push(Area {
            id,
            name,
            kind,
            polygon,
            floor_z,
            ceiling_z: floor_z + height,
            materials: AreaMaterials::default(),
        });
        id
    }

    pub fn add_rect_area(&mut self, kind: AreaKind, a: Vec2, b: Vec2, floor_z: f32, height: f32) -> AreaId {
        let min = a.min(b);
        let max = a.max(b);
        self.add_area(
            kind,
            vec![min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)],
            floor_z,
            height,
        )
    }

    /// Removes an area together with its connections.
    pub fn remove_area(&mut self, id: AreaId) {
        self.areas.retain(|a| a.id != id);
        self.connections.retain(|c| c.area != id);
    }

    pub fn area(&self, id: AreaId) -> Option<&Area> {
        self.areas.iter().find(|a| a.id == id)
    }

    pub fn area_mut(&mut self, id: AreaId) -> Option<&mut Area> {
        self.areas.iter_mut().find(|a| a.id == id)
    }

    /// The topmost area whose outline contains `p` (last drawn wins).
    pub fn area_at(&self, p: Vec2) -> Option<&Area> {
        self.areas.iter().rev().find(|a| a.contains(p))
    }

    /// Floor height under `p`, if `p` is inside any area. Picks the highest floor
    /// that is not above `max_z` (so you can stand under overhangs).
    pub fn floor_at(&self, p: Vec2, max_z: f32) -> Option<f32> {
        self.areas
            .iter()
            .filter(|a| a.contains(p) && a.floor_z <= max_z)
            .map(|a| a.floor_z)
            .reduce(f32::max)
    }

    pub fn add_connection(&mut self, mut c: Connection) -> ConnectionId {
        c.id = ConnectionId(self.alloc_id());
        let id = c.id;
        self.connections.push(c);
        id
    }

    pub fn connections_on(&self, area: AreaId, edge: usize) -> impl Iterator<Item = &Connection> {
        self.connections
            .iter()
            .filter(move |c| c.area == area && c.edge == edge)
    }

    pub fn add_entity(&mut self, classname: impl Into<String>, origin: Vec3, yaw: f32) -> EntityId {
        let id = EntityId(self.alloc_id());
        self.entities.push(Entity {
            id,
            classname: classname.into(),
            origin,
            angles: Vec3::new(0.0, yaw, 0.0),
            properties: BTreeMap::new(),
        });
        id
    }

    pub fn add_prop(&mut self, kind: PropKind, model: impl Into<String>, origin: Vec3) -> PropId {
        let id = PropId(self.alloc_id());
        self.props.push(Prop {
            id,
            kind,
            model: model.into(),
            origin,
            angles: Vec3::ZERO,
            scale: 1.0,
        });
        id
    }

    pub fn to_ron(&self) -> Result<String, DocError> {
        Ok(ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())?)
    }

    pub fn from_ron(s: &str) -> Result<Self, DocError> {
        let doc: Self = ron::from_str(s)?;
        if doc.format_version != FORMAT_VERSION {
            return Err(DocError::Version(doc.format_version));
        }
        Ok(doc)
    }

    pub fn save(&self, path: &Path) -> Result<(), DocError> {
        Ok(std::fs::write(path, self.to_ron()?)?)
    }

    pub fn load(path: &Path) -> Result<Self, DocError> {
        Self::from_ron(&std::fs::read_to_string(path)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_area_is_ccw_and_snapped_bounds() {
        let mut doc = MapDocument::new("t");
        let id = doc.add_rect_area(AreaKind::Room, Vec2::new(256.0, 256.0), Vec2::ZERO, 0.0, 128.0);
        let area = doc.area(id).unwrap();
        assert!(geometry::signed_area(&area.polygon) > 0.0);
        assert_eq!(area.height(), 128.0);
        assert!(area.contains(Vec2::new(10.0, 10.0)));
        assert!(!area.contains(Vec2::new(-10.0, 10.0)));
    }

    #[test]
    fn ron_roundtrip() {
        let mut doc = MapDocument::new("roundtrip");
        let a = doc.add_rect_area(AreaKind::TSpawn, Vec2::ZERO, Vec2::splat(512.0), 0.0, 160.0);
        doc.add_connection(Connection {
            id: ConnectionId(0),
            kind: ConnectionKind::Doorway,
            area: a,
            edge: 1,
            offset: 128.0,
            width: 64.0,
            bottom: 0.0,
            top: 112.0,
        });
        doc.add_entity(classnames::T_SPAWN, Vec3::new(64.0, 64.0, 0.0), 90.0);
        doc.add_prop(PropKind::Static, "models/props/crate.vmdl", Vec3::ZERO);
        let back = MapDocument::from_ron(&doc.to_ron().unwrap()).unwrap();
        assert_eq!(doc, back);
        // ids keep increasing after a reload
        let mut back = back;
        let new_id = back.add_rect_area(AreaKind::Room, Vec2::ZERO, Vec2::ONE, 0.0, 1.0);
        assert!(doc.areas.iter().all(|x| x.id != new_id));
    }

    #[test]
    fn remove_area_drops_its_connections() {
        let mut doc = MapDocument::new("t");
        let a = doc.add_rect_area(AreaKind::Room, Vec2::ZERO, Vec2::splat(64.0), 0.0, 64.0);
        doc.add_connection(Connection {
            id: ConnectionId(0),
            kind: ConnectionKind::Open,
            area: a,
            edge: 0,
            offset: 0.0,
            width: 64.0,
            bottom: 0.0,
            top: 64.0,
        });
        doc.remove_area(a);
        assert!(doc.connections.is_empty());
    }

    #[test]
    fn floor_at_picks_highest_reachable_floor() {
        let mut doc = MapDocument::new("t");
        doc.add_rect_area(AreaKind::Room, Vec2::ZERO, Vec2::splat(100.0), 0.0, 300.0);
        doc.add_rect_area(AreaKind::Room, Vec2::ZERO, Vec2::splat(50.0), 128.0, 128.0);
        assert_eq!(doc.floor_at(Vec2::splat(10.0), 1000.0), Some(128.0));
        assert_eq!(doc.floor_at(Vec2::splat(10.0), 64.0), Some(0.0));
        assert_eq!(doc.floor_at(Vec2::splat(75.0), 1000.0), Some(0.0));
        assert_eq!(doc.floor_at(Vec2::splat(500.0), 1000.0), None);
    }
}
