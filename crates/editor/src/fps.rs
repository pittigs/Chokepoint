//! First-person mode with CS2 movement metrics.
//!
//! Collision is intentionally simple for now (milestone M4 replaces it): you
//! stand on the highest floor under you and cannot leave the drawn areas or
//! step up more than `STEP_HEIGHT`. Walls between touching areas are not yet
//! solid.

use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use map_core::metrics::*;
use map_core::{MapDocument, Vec2 as HVec2, Vec3 as HVec3};

use crate::coords::to_bevy;
use crate::layout::EditorCamera;
use crate::state::EditorState;

const MOUSE_SENSITIVITY: f32 = 0.0022;
const NOCLIP_SPEED: f32 = 600.0;

#[derive(Resource, Default)]
pub struct FpsState {
    /// Feet position in Hammer space.
    pub feet: HVec3,
    pub velocity_z: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub on_ground: bool,
    pub crouched: bool,
    pub noclip: bool,
    /// Smoothed eye height (crouch transition).
    pub eye: f32,
}

impl FpsState {
    /// Spawns at the layout view center if it is inside an area, else at the first spawn
    /// or the first area.
    pub fn enter(&mut self, doc: &MapDocument, layout_center: HVec2) {
        let spawn = doc
            .floor_at(layout_center, f32::MAX)
            .map(|z| layout_center.extend(z))
            .or_else(|| doc.entities.first().map(|e| e.origin))
            .or_else(|| {
                doc.areas.first().map(|a| {
                    let c = a.polygon.iter().copied().sum::<HVec2>() / a.polygon.len() as f32;
                    c.extend(a.floor_z)
                })
            })
            .unwrap_or(HVec3::ZERO);
        self.feet = spawn;
        self.velocity_z = 0.0;
        self.eye = EYE_HEIGHT;
        self.on_ground = true;
    }
}

pub fn controller(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    state: Res<EditorState>,
    mut fps: ResMut<FpsState>,
    mut cursor: Single<&mut CursorOptions, With<PrimaryWindow>>,
    mut camera: Single<&mut Transform, With<EditorCamera>>,
) {
    let dt = time.delta_secs().min(0.05);
    let doc = &state.doc;

    // Mouse capture: Esc frees the cursor, clicking captures it again.
    if keys.just_pressed(KeyCode::Escape) {
        cursor.grab_mode = CursorGrabMode::None;
        cursor.visible = true;
    }
    let captured = cursor.grab_mode != CursorGrabMode::None;
    if !captured && buttons.just_pressed(MouseButton::Left) {
        cursor.grab_mode = CursorGrabMode::Locked;
        cursor.visible = false;
    }
    if captured {
        fps.yaw -= motion.delta.x * MOUSE_SENSITIVITY;
        fps.pitch = (fps.pitch - motion.delta.y * MOUSE_SENSITIVITY).clamp(-1.54, 1.54);
    }
    if keys.just_pressed(KeyCode::KeyV) {
        fps.noclip = !fps.noclip;
        fps.velocity_z = 0.0;
    }

    let forward = HVec2::new(fps.yaw.cos(), fps.yaw.sin());
    let right = HVec2::new(forward.y, -forward.x);
    let mut wish = HVec2::ZERO;
    if keys.pressed(KeyCode::KeyW) {
        wish += forward;
    }
    if keys.pressed(KeyCode::KeyS) {
        wish -= forward;
    }
    if keys.pressed(KeyCode::KeyD) {
        wish += right;
    }
    if keys.pressed(KeyCode::KeyA) {
        wish -= right;
    }
    let wish = wish.normalize_or_zero();

    if fps.noclip {
        let axis = |pos: KeyCode, neg: KeyCode| (keys.pressed(pos) as i32 - keys.pressed(neg) as i32) as f32;
        let (sy, cy) = fps.yaw.sin_cos();
        let (sp, cp) = fps.pitch.sin_cos();
        let look = HVec3::new(cy * cp, sy * cp, sp);
        let fly = look * axis(KeyCode::KeyW, KeyCode::KeyS)
            + right.extend(0.0) * axis(KeyCode::KeyD, KeyCode::KeyA)
            + HVec3::Z * axis(KeyCode::KeyE, KeyCode::KeyQ);
        let boost = if keys.pressed(KeyCode::ShiftLeft) { 3.0 } else { 1.0 };
        fps.feet += fly.normalize_or_zero() * NOCLIP_SPEED * boost * dt;
    } else {
        fps.crouched = keys.pressed(KeyCode::ControlLeft);
        let speed = if fps.crouched {
            CROUCH_SPEED
        } else if keys.pressed(KeyCode::ShiftLeft) {
            WALK_SPEED
        } else {
            RUN_SPEED
        };

        // Horizontal move, accepted only onto walkable floor within step height.
        let step_limit = fps.feet.z + STEP_HEIGHT;
        let try_move = |from: HVec3, delta: HVec2| -> Option<HVec2> {
            let to = from.truncate() + delta;
            doc.floor_at(to, step_limit).map(|_| to)
        };
        let delta = wish * speed * dt;
        // Slide along blocked axes.
        let moved = try_move(fps.feet, delta)
            .or_else(|| try_move(fps.feet, HVec2::new(delta.x, 0.0)))
            .or_else(|| try_move(fps.feet, HVec2::new(0.0, delta.y)));
        if let Some(xy) = moved {
            fps.feet.x = xy.x;
            fps.feet.y = xy.y;
        }

        // Vertical: gravity, jumping, landing.
        let ground = doc.floor_at(fps.feet.truncate(), step_limit);
        if fps.on_ground && keys.just_pressed(KeyCode::Space) {
            fps.velocity_z = JUMP_SPEED;
            fps.on_ground = false;
        }
        fps.velocity_z -= GRAVITY * dt;
        fps.feet.z += fps.velocity_z * dt;
        match ground {
            Some(g) if fps.feet.z <= g => {
                fps.feet.z = g;
                fps.velocity_z = 0.0;
                fps.on_ground = true;
            }
            Some(g) => fps.on_ground = fps.feet.z - g < 0.5,
            None => fps.on_ground = false,
        }
        if fps.feet.z < -4096.0 {
            let center = fps.feet.truncate();
            fps.enter(doc, center);
        }
    }

    let target_eye = if fps.crouched && !fps.noclip { CROUCH_EYE_HEIGHT } else { EYE_HEIGHT };
    fps.eye += (target_eye - fps.eye) * (dt * 12.0).min(1.0);

    // Hammer yaw 0 looks along +X. In Bevy that is +X, i.e. a rotation of (yaw - 90°) about Y.
    camera.translation = to_bevy(fps.feet + HVec3::Z * fps.eye);
    camera.rotation = Quat::from_euler(EulerRot::YXZ, fps.yaw - std::f32::consts::FRAC_PI_2, fps.pitch, 0.0);
}

pub fn draw_markers(state: Res<EditorState>, mut gizmos: Gizmos) {
    crate::layout::draw_entities(&state, &mut gizmos, 1.0);
}
