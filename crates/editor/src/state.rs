use std::path::PathBuf;

use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use bevy_egui::input::EguiWantsInput;
use map_core::{AreaId, AreaKind, History, MapDocument};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Layout,
    FirstPerson,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Select,
    Room,
    Doorway,
    OpenEdge,
    TSpawn,
    CtSpawn,
}

impl Tool {
    pub const ALL: [Tool; 6] = [Tool::Select, Tool::Room, Tool::Doorway, Tool::OpenEdge, Tool::TSpawn, Tool::CtSpawn];

    pub fn label(self) -> &'static str {
        match self {
            Tool::Select => "Select / Move  [1]",
            Tool::Room => "Draw area  [2]",
            Tool::Doorway => "Doorway  [3]",
            Tool::OpenEdge => "Open edge  [4]",
            Tool::TSpawn => "T spawn  [5]",
            Tool::CtSpawn => "CT spawn  [6]",
        }
    }
}

#[derive(Resource)]
pub struct EditorState {
    pub doc: MapDocument,
    pub history: History,
    pub mode: Mode,
    /// Mode the rest of the app has been set up for (camera, cursor, ...).
    pub applied_mode: Option<Mode>,
    pub tool: Tool,
    pub selected: Option<AreaId>,
    /// Kind, floor height and height used for newly drawn areas.
    pub new_area_kind: AreaKind,
    pub level_z: f32,
    pub new_area_height: f32,
    pub file_path: PathBuf,
    pub status: String,
    /// Bumped on every document change; the scene rebuilds when it changes.
    pub revision: u64,
    /// Settings for "Generate map".
    pub gen_params: procgen::Params,
    pub gen_size: procgen::MapSize,
    /// Set after a map was generated so the layout view can frame it.
    pub frame_map: bool,
}

impl Default for EditorState {
    fn default() -> Self {
        Self {
            doc: MapDocument::new("de_untitled"),
            history: History::new(200),
            mode: Mode::Layout,
            applied_mode: None,
            tool: Tool::Room,
            selected: None,
            new_area_kind: AreaKind::Room,
            level_z: 0.0,
            new_area_height: map_core::metrics::DEFAULT_ROOM_HEIGHT,
            file_path: PathBuf::from("maps/de_untitled.cs2map.ron"),
            status: "Draw areas with the left mouse button. Tab = walk through the map.".into(),
            revision: 1,
            gen_params: procgen::Params::default(),
            gen_size: procgen::MapSize::default(),
            frame_map: false,
        }
    }
}

impl EditorState {
    /// Records an undo step, applies `f` and marks the document as changed.
    pub fn edit<R>(&mut self, f: impl FnOnce(&mut MapDocument) -> R) -> R {
        let r = self.history.edit(&mut self.doc, f);
        self.touch();
        r
    }

    pub fn touch(&mut self) {
        self.revision += 1;
    }

    pub fn undo(&mut self) {
        if self.history.undo(&mut self.doc) {
            self.after_history_jump();
            self.status = "Undo".into();
        }
    }

    pub fn redo(&mut self) {
        if self.history.redo(&mut self.doc) {
            self.after_history_jump();
            self.status = "Redo".into();
        }
    }

    fn after_history_jump(&mut self) {
        if self.selected.is_some_and(|id| self.doc.area(id).is_none()) {
            self.selected = None;
        }
        self.touch();
    }

    pub fn save(&mut self) {
        if let Some(parent) = self.file_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        self.status = match self.doc.save(&self.file_path) {
            Ok(()) => format!("Saved {}", self.file_path.display()),
            Err(e) => format!("Save failed: {e}"),
        };
    }

    pub fn load(&mut self) {
        match MapDocument::load(&self.file_path) {
            Ok(doc) => {
                self.doc = doc;
                self.history.clear();
                self.selected = None;
                self.touch();
                self.status = format!("Loaded {}", self.file_path.display());
            }
            Err(e) => self.status = format!("Load failed: {e}"),
        }
    }

    /// Replaces the document with a procedurally generated layout (undoable).
    pub fn generate_map(&mut self) {
        let (cols, rows) = self.gen_size.grid();
        let params = procgen::Params { cols, rows, ..self.gen_params.clone() };
        match procgen::generate(&params) {
            Some(generated) => {
                let (name, grid) = (self.doc.name.clone(), self.doc.grid_size);
                self.edit(|d| {
                    *d = generated.doc;
                    d.name = name;
                    d.grid_size = grid;
                });
                self.selected = None;
                self.frame_map = true;
                self.status = format!("Generated seed {}: {}", params.seed, generated.report.summary());
            }
            None => self.status = format!("Seed {} failed; try a larger size or fewer rooms", params.seed),
        }
    }

    fn export_path(&self, extension: &str) -> PathBuf {
        let mut p = self.file_path.clone();
        // strip ".cs2map.ron" → name
        let name = p
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.split('.').next().unwrap_or(n).to_owned())
            .unwrap_or_else(|| self.doc.name.clone());
        p.set_file_name(format!("{name}.{extension}"));
        p
    }

    pub fn export_vmap(&mut self) {
        let path = self.export_path("vmap");
        self.status = match vmap_export::export_to_file(&self.doc, &path) {
            Ok(()) => format!("Exported {} (schema not yet verified in Hammer)", path.display()),
            Err(e) => format!("VMAP export failed: {e}"),
        };
    }

    pub fn export_obj(&mut self) {
        let path = self.export_path("obj");
        let obj = blockout::obj::to_obj(&blockout::generate(&self.doc));
        self.status = match std::fs::write(&path, obj) {
            Ok(()) => format!("Exported {}", path.display()),
            Err(e) => format!("OBJ export failed: {e}"),
        };
    }
}

/// Global keyboard shortcuts (ignored while typing in a text field).
pub fn shortcuts(
    keys: Res<ButtonInput<KeyCode>>,
    egui_input: Res<EguiWantsInput>,
    mut state: ResMut<EditorState>,
) {
    if egui_input.wants_any_keyboard_input() {
        return;
    }
    let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    if keys.just_pressed(KeyCode::Tab) {
        state.mode = match state.mode {
            Mode::Layout => Mode::FirstPerson,
            Mode::FirstPerson => Mode::Layout,
        };
    }
    if state.mode == Mode::Layout {
        if ctrl && keys.just_pressed(KeyCode::KeyZ) {
            state.undo();
        }
        if ctrl && keys.just_pressed(KeyCode::KeyY) {
            state.redo();
        }
        if ctrl && keys.just_pressed(KeyCode::KeyS) {
            state.save();
        }
        if keys.just_pressed(KeyCode::Delete) {
            if let Some(id) = state.selected.take() {
                state.edit(|d| d.remove_area(id));
            }
        }
        let tool_keys = [
            KeyCode::Digit1,
            KeyCode::Digit2,
            KeyCode::Digit3,
            KeyCode::Digit4,
            KeyCode::Digit5,
            KeyCode::Digit6,
        ];
        for (key, tool) in tool_keys.into_iter().zip(Tool::ALL) {
            if !ctrl && keys.just_pressed(key) {
                state.tool = tool;
            }
        }
    }
}

/// Switches camera projection and cursor capture when the mode changes.
pub fn apply_mode_change(
    mut state: ResMut<EditorState>,
    mut cursor: Single<&mut CursorOptions, With<PrimaryWindow>>,
    mut camera: Single<(&mut Transform, &mut Projection), With<crate::layout::EditorCamera>>,
    mut fps: ResMut<crate::fps::FpsState>,
    layout_view: Res<crate::layout::LayoutView>,
) {
    if state.applied_mode == Some(state.mode) {
        return;
    }
    let (ref mut transform, ref mut projection) = *camera;
    match state.mode {
        Mode::Layout => {
            cursor.grab_mode = CursorGrabMode::None;
            cursor.visible = true;
            crate::layout::apply_layout_camera(&layout_view, transform, projection);
        }
        Mode::FirstPerson => {
            cursor.grab_mode = CursorGrabMode::Locked;
            cursor.visible = false;
            fps.enter(&state.doc, layout_view.center);
            **projection = Projection::Perspective(PerspectiveProjection {
                fov: 74f32.to_radians(),
                near: 2.0,
                far: 30_000.0,
                ..default()
            });
            state.status = "First person: WASD move, Space jump, Ctrl crouch, Shift walk, V noclip, Esc free mouse, Tab back".into();
        }
    }
    state.applied_mode = Some(state.mode);
}
