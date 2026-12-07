//! Conversion between Hammer space (Z-up, used by the map document) and Bevy
//! space (Y-up, used for rendering). Units stay the same (1 Hammer unit = 1 Bevy unit).
//!
//! Hammer (x, y, z) → Bevy (x, z, -y). This is a proper rotation, so polygon
//! winding (and therefore face orientation) is preserved.

use bevy::math::{Vec2, Vec3};

pub fn to_bevy(v: map_core::Vec3) -> Vec3 {
    Vec3::new(v.x, v.z, -v.y)
}

#[allow(dead_code)] // used once picking in 3D lands (M5)
pub fn to_hammer(v: Vec3) -> map_core::Vec3 {
    map_core::Vec3::new(v.x, -v.z, v.y)
}

/// A point on the layout plane at height `z` (Hammer units) in Bevy space.
pub fn layout_to_bevy(p: map_core::Vec2, z: f32) -> Vec3 {
    Vec3::new(p.x, z, -p.y)
}

pub fn bevy_to_layout(v: Vec3) -> map_core::Vec2 {
    map_core::Vec2::new(v.x, -v.z)
}

/// Converts between the two crates' `Vec2` (they may be different glam versions).
pub fn hv2(v: Vec2) -> map_core::Vec2 {
    map_core::Vec2::new(v.x, v.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_up_axis() {
        let h = map_core::Vec3::new(1.0, 2.0, 3.0);
        assert_eq!(to_hammer(to_bevy(h)), h);
        assert_eq!(to_bevy(map_core::Vec3::Z), Vec3::Y);
    }

    #[test]
    fn rotation_preserves_handedness() {
        let (x, y) = (to_bevy(map_core::Vec3::X), to_bevy(map_core::Vec3::Y));
        assert_eq!(x.cross(y), to_bevy(map_core::Vec3::Z));
    }
}
