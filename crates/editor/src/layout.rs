//! Top-down layout mode: orthographic camera, drawing tools and the 2D overlay.

use bevy::camera::ScalingMode;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use map_core::geometry::distance_to_segment;
use map_core::{classnames, metrics, AreaKind, Connection, ConnectionId, ConnectionKind};

use crate::coords::{hv2, layout_to_bevy, to_bevy};
use crate::state::{EditorState, Tool};
use crate::ui::UiLayout;

#[derive(Component)]
pub struct EditorCamera;

/// Pan/zoom of the layout view, in Hammer units.
#[derive(Resource)]
pub struct LayoutView {
    pub center: map_core::Vec2,
    /// World units per screen pixel.
    pub zoom: f32,
}

impl Default for LayoutView {
    fn default() -> Self {
        Self { center: map_core::Vec2::new(512.0, 512.0), zoom: 2.0 }
    }
}

/// In-progress mouse interaction.
#[derive(Resource, Default)]
pub struct LayoutDrag {
    /// Rectangle being drawn (start corner, snapped).
    rect_start: Option<map_core::Vec2>,
    /// Area being moved: last snapped cursor position.
    move_from: Option<map_core::Vec2>,
}

const CAMERA_HEIGHT: f32 = 20_000.0;

pub fn setup_camera(mut commands: Commands) {
    commands.spawn((
        EditorCamera,
        Camera3d::default(),
        Projection::Orthographic(OrthographicProjection::default_3d()),
        Transform::default(),
        AmbientLight { brightness: 400.0, ..default() },
    ));
}

pub fn apply_layout_camera(view: &LayoutView, transform: &mut Transform, projection: &mut Projection) {
    // Looking straight down; screen-up = Hammer +Y (= Bevy -Z).
    *transform = Transform::from_translation(layout_to_bevy(view.center, CAMERA_HEIGHT))
        .looking_to(Vec3::NEG_Y, Vec3::NEG_Z);
    *projection = Projection::Orthographic(OrthographicProjection {
        scaling_mode: ScalingMode::WindowSize,
        scale: view.zoom,
        near: 0.0,
        far: CAMERA_HEIGHT * 2.0,
        ..OrthographicProjection::default_3d()
    });
}

/// Cursor position on the layout plane (Hammer XY), if over the viewport.
fn cursor_on_plane(
    window: &Window,
    camera: &Camera,
    camera_transform: &GlobalTransform,
    ui: &UiLayout,
    z: f32,
) -> Option<map_core::Vec2> {
    let cursor = window.cursor_position()?;
    if cursor.x < ui.left_panel_width {
        return None;
    }
    let ray = camera.viewport_to_world(camera_transform, cursor).ok()?;
    let dir = ray.direction.as_vec3();
    if dir.y.abs() < 1e-6 {
        return None;
    }
    let t = (z - ray.origin.y) / dir.y;
    Some(crate::coords::bevy_to_layout(ray.origin + dir * t))
}

pub fn camera_controls(
    mut view: ResMut<LayoutView>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    window: Single<&Window, With<PrimaryWindow>>,
    ui: Res<UiLayout>,
    mut camera: Single<(&mut Transform, &mut Projection), With<EditorCamera>>,
) {
    let over_viewport = window.cursor_position().is_some_and(|c| c.x >= ui.left_panel_width);
    let mut changed = false;

    if buttons.any_pressed([MouseButton::Right, MouseButton::Middle]) && motion.delta != Vec2::ZERO {
        // Screen right = +X, screen down = -Y in Hammer space.
        view.center.x -= motion.delta.x * view.zoom;
        view.center.y += motion.delta.y * view.zoom;
        changed = true;
    }
    if over_viewport && scroll.delta.y != 0.0 {
        let steps = match scroll.unit {
            MouseScrollUnit::Line => scroll.delta.y,
            MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
        };
        // Zoom around the cursor: keep the world point under it fixed.
        let factor = 0.85f32.powf(steps);
        let new_zoom = (view.zoom * factor).clamp(0.05, 64.0);
        if let Some(c) = window.cursor_position() {
            // The camera is centered on the full window (the panel overlays it).
            let offset = c - Vec2::new(window.width(), window.height()) / 2.0;
            let world_offset = map_core::Vec2::new(offset.x, -offset.y);
            let old_zoom = view.zoom;
            view.center += world_offset * (old_zoom - new_zoom);
        }
        view.zoom = new_zoom;
        changed = true;
    }
    if changed || view.is_changed() {
        let (ref mut t, ref mut p) = *camera;
        apply_layout_camera(&view, t, p);
    }
}

pub fn tools(
    mut state: ResMut<EditorState>,
    mut drag: ResMut<LayoutDrag>,
    buttons: Res<ButtonInput<MouseButton>>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform), With<EditorCamera>>,
    ui: Res<UiLayout>,
    mut gizmos: Gizmos,
) {
    let (camera, cam_t) = *camera;
    let z = state.level_z;
    let cursor = cursor_on_plane(&window, camera, cam_t, &ui, z);
    let snapped = cursor.map(|c| state.doc.snap2(c));

    // Cursor crosshair at the snapped position.
    if let Some(p) = snapped {
        let c = layout_to_bevy(p, z + 2.0);
        let s = 6.0 * ui.zoom_hint.max(1.0);
        gizmos.line(c - Vec3::X * s, c + Vec3::X * s, Color::WHITE);
        gizmos.line(c - Vec3::Z * s, c + Vec3::Z * s, Color::WHITE);
    }

    match state.tool {
        Tool::Room => {
            if buttons.just_pressed(MouseButton::Left) {
                drag.rect_start = snapped;
            }
            if let (Some(start), Some(end)) = (drag.rect_start, snapped) {
                draw_rect(&mut gizmos, start, end, z + 2.0, Color::srgb(1.0, 0.8, 0.2));
                if buttons.just_released(MouseButton::Left) {
                    let size = (end - start).abs();
                    if size.x >= state.doc.grid_size && size.y >= state.doc.grid_size {
                        let (kind, height) = (state.new_area_kind, state.new_area_height);
                        let id = state.edit(|d| d.add_rect_area(kind, start, end, z, height));
                        state.selected = Some(id);
                        state.status = format!("Added area ({:.0} × {:.0} units)", size.x, size.y);
                    }
                }
            }
            if !buttons.pressed(MouseButton::Left) {
                drag.rect_start = None;
            }
        }
        Tool::Select => {
            if buttons.just_pressed(MouseButton::Left) {
                if let Some(p) = cursor {
                    let hit = state.doc.area_at(p).map(|a| a.id);
                    state.selected = hit;
                    if hit.is_some() {
                        // Checkpoint once per move; the area then follows the cursor.
                        let doc = state.doc.clone();
                        state.history.checkpoint(&doc);
                        drag.move_from = snapped;
                    }
                }
            }
            if let (Some(from), Some(to), Some(id)) = (drag.move_from, snapped, state.selected) {
                if buttons.pressed(MouseButton::Left) && to != from {
                    let delta = to - from;
                    if let Some(area) = state.doc.area_mut(id) {
                        for v in &mut area.polygon {
                            *v += delta;
                        }
                    }
                    drag.move_from = Some(to);
                    state.touch();
                }
            }
            if !buttons.pressed(MouseButton::Left) {
                drag.move_from = None;
            }
        }
        Tool::Doorway | Tool::OpenEdge => {
            let Some(p) = cursor else { return };
            let Some((area_id, edge, t, len)) = nearest_edge(&state, p, 24.0 * ui.zoom_hint.max(1.0)) else {
                return;
            };
            let area = state.doc.area(area_id).unwrap();
            let (a, b) = area.edge(edge);
            let doorway = state.tool == Tool::Doorway;
            let width = if doorway { metrics::DEFAULT_DOOR_WIDTH.min(len) } else { len };
            let offset = if doorway { state.doc.snap(t * len - width / 2.0).clamp(0.0, len - width) } else { 0.0 };
            let dir = (b - a) / len;
            let (p0, p1) = (a + dir * offset, a + dir * (offset + width));
            gizmos.line(layout_to_bevy(p0, z + 3.0), layout_to_bevy(p1, z + 3.0), Color::srgb(0.2, 1.0, 0.4));
            if buttons.just_pressed(MouseButton::Left) {
                let kind = if doorway { ConnectionKind::Doorway } else { ConnectionKind::Open };
                state.edit(|d| {
                    d.add_connection(Connection {
                        id: ConnectionId(0),
                        kind,
                        area: area_id,
                        edge,
                        offset,
                        width,
                        bottom: 0.0,
                        top: metrics::DEFAULT_DOOR_HEIGHT,
                    })
                });
                state.status = if doorway { "Added doorway".into() } else { "Opened edge".into() };
            }
        }
        Tool::TSpawn | Tool::CtSpawn => {
            if buttons.just_pressed(MouseButton::Left) {
                if let Some(p) = snapped {
                    let floor = state.doc.floor_at(p, f32::MAX).unwrap_or(z);
                    let class = if state.tool == Tool::TSpawn { classnames::T_SPAWN } else { classnames::CT_SPAWN };
                    state.edit(|d| d.add_entity(class, p.extend(floor), 0.0));
                    state.status = format!("Placed {class}");
                }
            }
        }
    }
}

/// Finds the area edge closest to `p` within `max_dist`. Returns (area, edge, t, edge length).
fn nearest_edge(state: &EditorState, p: map_core::Vec2, max_dist: f32) -> Option<(map_core::AreaId, usize, f32, f32)> {
    let mut best = None;
    let mut best_d = max_dist;
    for area in &state.doc.areas {
        for e in 0..area.polygon.len() {
            let (a, b) = area.edge(e);
            let (d, t) = distance_to_segment(p, a, b);
            if d < best_d {
                best_d = d;
                best = Some((area.id, e, t, a.distance(b)));
            }
        }
    }
    best
}

fn draw_rect(gizmos: &mut Gizmos, a: map_core::Vec2, b: map_core::Vec2, z: f32, color: Color) {
    let corners = [a, map_core::Vec2::new(b.x, a.y), b, map_core::Vec2::new(a.x, b.y)];
    for i in 0..4 {
        gizmos.line(layout_to_bevy(corners[i], z), layout_to_bevy(corners[(i + 1) % 4], z), color);
    }
}

pub fn kind_color(kind: AreaKind) -> Color {
    match kind {
        AreaKind::Room => Color::srgb(0.55, 0.57, 0.62),
        AreaKind::Corridor => Color::srgb(0.45, 0.5, 0.58),
        AreaKind::Open => Color::srgb(0.5, 0.6, 0.45),
        AreaKind::BombsiteA | AreaKind::BombsiteB | AreaKind::BombsiteC | AreaKind::BombsiteD => {
            Color::srgb(0.85, 0.3, 0.25)
        }
        AreaKind::TSpawn => Color::srgb(0.85, 0.65, 0.25),
        AreaKind::CtSpawn => Color::srgb(0.3, 0.5, 0.9),
    }
}

pub fn draw_overlay(
    state: Res<EditorState>,
    view: Res<LayoutView>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut gizmos: Gizmos,
) {
    let doc = &state.doc;
    // Grid: pick a spacing that stays readable at the current zoom.
    let mut spacing = doc.grid_size.max(1.0);
    while spacing / view.zoom < 12.0 {
        spacing *= 2.0;
    }
    let half = hv2(Vec2::new(window.width(), window.height())) * view.zoom / 2.0;
    let (min, max) = (view.center - half, view.center + half);
    let grid_z = state.level_z - 1.0;
    let faint = Color::srgba(1.0, 1.0, 1.0, 0.06);
    let major = Color::srgba(1.0, 1.0, 1.0, 0.14);
    let mut x = (min.x / spacing).floor() * spacing;
    while x <= max.x {
        let c = if (x / (spacing * 8.0)).fract() == 0.0 { major } else { faint };
        gizmos.line(layout_to_bevy(map_core::Vec2::new(x, min.y), grid_z), layout_to_bevy(map_core::Vec2::new(x, max.y), grid_z), c);
        x += spacing;
    }
    let mut y = (min.y / spacing).floor() * spacing;
    while y <= max.y {
        let c = if (y / (spacing * 8.0)).fract() == 0.0 { major } else { faint };
        gizmos.line(layout_to_bevy(map_core::Vec2::new(min.x, y), grid_z), layout_to_bevy(map_core::Vec2::new(max.x, y), grid_z), c);
        y += spacing;
    }
    // World origin axes.
    gizmos.line(layout_to_bevy(map_core::Vec2::ZERO, grid_z), layout_to_bevy(map_core::Vec2::new(128.0, 0.0), grid_z), Color::srgb(0.9, 0.2, 0.2));
    gizmos.line(layout_to_bevy(map_core::Vec2::ZERO, grid_z), layout_to_bevy(map_core::Vec2::new(0.0, 128.0), grid_z), Color::srgb(0.2, 0.9, 0.2));

    // Area outlines (above everything so they read like a floor plan).
    for area in &doc.areas {
        let selected = state.selected == Some(area.id);
        let color = if selected { Color::srgb(1.0, 0.85, 0.2) } else { Color::srgba(1.0, 1.0, 1.0, 0.8) };
        let top = area.ceiling_z + 2.0;
        for e in 0..area.polygon.len() {
            let (a, b) = area.edge(e);
            gizmos.line(layout_to_bevy(a, top), layout_to_bevy(b, top), color);
        }
    }
    for c in &doc.connections {
        let Some(area) = doc.area(c.area) else { continue };
        let (a, b) = area.edge(c.edge);
        let len = a.distance(b);
        if len <= 0.0 {
            continue;
        }
        let dir = (b - a) / len;
        let (s, e) = match c.kind {
            ConnectionKind::Open => (a, b),
            _ => (a + dir * c.offset, a + dir * (c.offset + c.width).min(len)),
        };
        let top = area.ceiling_z + 3.0;
        gizmos.line(layout_to_bevy(s, top), layout_to_bevy(e, top), Color::srgb(0.2, 1.0, 0.4));
    }
    draw_entities(&state, &mut gizmos, 4000.0);
}

/// Spawn markers: a circle with a direction tick, colored per team.
pub fn draw_entities(state: &EditorState, gizmos: &mut Gizmos, lift: f32) {
    for e in &state.doc.entities {
        let color = match e.classname.as_str() {
            classnames::T_SPAWN => Color::srgb(0.95, 0.7, 0.2),
            classnames::CT_SPAWN => Color::srgb(0.3, 0.6, 1.0),
            _ => Color::WHITE,
        };
        let pos = to_bevy(e.origin) + Vec3::Y * lift;
        gizmos.circle(
            Isometry3d::new(pos, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
            metrics::HULL_WIDTH / 2.0,
            color,
        );
        let yaw = e.angles.y.to_radians();
        let fwd = to_bevy(map_core::Vec3::new(yaw.cos(), yaw.sin(), 0.0));
        gizmos.line(pos, pos + fwd * 24.0, color);
    }
}
