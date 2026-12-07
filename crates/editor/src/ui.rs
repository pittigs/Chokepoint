//! The egui side panel.

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};
use map_core::{classnames, AreaKind};

use crate::layout::LayoutView;
use crate::state::{EditorState, Mode, Tool};

/// Screen-space layout info shared with the viewport systems.
#[derive(Resource, Default)]
pub struct UiLayout {
    /// Logical pixels covered by the left panel (the 3D view ignores clicks there).
    pub left_panel_width: f32,
    /// Units per pixel, for sizing overlay markers.
    pub zoom_hint: f32,
}

/// Tracks whether a multi-frame UI edit (e.g. dragging a number) already
/// recorded its undo step.
#[derive(Default)]
pub struct EditTracker {
    in_progress: bool,
}

/// Buttons that manage history themselves. They run after the panel's
/// snapshot diff, so that diff doesn't record them as a second undo step.
#[derive(Clone, Copy)]
enum Action {
    Undo,
    Redo,
    Load,
    Generate,
}

pub fn panel(
    mut contexts: EguiContexts,
    mut state: ResMut<EditorState>,
    mut layout: ResMut<UiLayout>,
    mut view: ResMut<LayoutView>,
    mut tracker: Local<EditTracker>,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    layout.zoom_hint = view.zoom;

    if state.mode == Mode::FirstPerson {
        layout.left_panel_width = 0.0;
        egui::Area::new("fps_hint".into())
            .anchor(egui::Align2::LEFT_TOP, egui::vec2(12.0, 12.0))
            .show(&ctx, |ui| {
                ui.label(egui::RichText::new(&state.status).color(egui::Color32::WHITE));
            });
        // Crosshair
        let center = ctx.viewport_rect().center();
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, "crosshair".into()));
        let stroke = egui::Stroke::new(2.0, egui::Color32::from_rgb(80, 255, 80));
        painter.line_segment([center - egui::vec2(8.0, 0.0), center - egui::vec2(3.0, 0.0)], stroke);
        painter.line_segment([center + egui::vec2(3.0, 0.0), center + egui::vec2(8.0, 0.0)], stroke);
        painter.line_segment([center - egui::vec2(0.0, 8.0), center - egui::vec2(0.0, 3.0)], stroke);
        painter.line_segment([center + egui::vec2(0.0, 3.0), center + egui::vec2(0.0, 8.0)], stroke);
        return Ok(());
    }

    // Edit the document directly in the UI, then detect changes against a snapshot.
    let before = state.doc.clone();
    let mut action = None;

    let mut root = egui::Ui::new(
        ctx.clone(),
        "root".into(),
        egui::UiBuilder::new().layer_id(egui::LayerId::background()).max_rect(ctx.viewport_rect()),
    );
    let response = egui::Panel::left("editor_panel")
        .default_size(300.0)
        .resizable(true)
        .show(&mut root, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| panel_contents(ui, &mut state, &mut action));
        });
    layout.left_panel_width = response.response.rect.width();

    if state.doc != before {
        if !tracker.in_progress {
            state.history.checkpoint(&before);
            tracker.in_progress = true;
        }
        state.touch();
    }
    if !ctx.egui_is_using_pointer() && !ctx.egui_wants_keyboard_input() {
        tracker.in_progress = false;
    }

    match action {
        Some(Action::Undo) => state.undo(),
        Some(Action::Redo) => state.redo(),
        Some(Action::Load) => state.load(),
        Some(Action::Generate) => state.generate_map(),
        None => {}
    }
    if std::mem::take(&mut state.frame_map) {
        let viewport = ctx.viewport_rect();
        frame_document(&state, &mut view, viewport.width() - layout.left_panel_width, viewport.height(), layout.left_panel_width);
    }
    Ok(())
}

/// Centers and zooms the layout view on all areas, leaving the side panel free.
fn frame_document(state: &EditorState, view: &mut LayoutView, width: f32, height: f32, panel: f32) {
    let mut points = state.doc.areas.iter().flat_map(|a| a.polygon.iter().copied());
    let Some(first) = points.next() else { return };
    let (min, max) = points.fold((first, first), |(lo, hi), p| (lo.min(p), hi.max(p)));
    let size = max - min;
    view.zoom = (size.x / width.max(100.0)).max(size.y / height.max(100.0)) * 1.1;
    // The camera is centered on the whole window, the panel covers its left part.
    view.center = (min + max) / 2.0 - map_core::Vec2::new(panel / 2.0 * view.zoom, 0.0);
}

fn panel_contents(ui: &mut egui::Ui, state: &mut EditorState, action: &mut Option<Action>) {
    ui.heading("Chokepoint");
    ui.horizontal(|ui| {
        ui.label("Map name");
        ui.text_edit_singleline(&mut state.doc.name);
    });
    if ui.button("▶ Walk through map  [Tab]").clicked() {
        state.mode = Mode::FirstPerson;
    }
    ui.separator();

    ui.label(egui::RichText::new("Tools").strong());
    for tool in Tool::ALL {
        ui.radio_value(&mut state.tool, tool, tool.label());
    }
    ui.separator();

    ui.label(egui::RichText::new("New areas").strong());
    egui::ComboBox::from_label("Type")
        .selected_text(state.new_area_kind.label())
        .show_ui(ui, |ui| {
            for k in AreaKind::ALL {
                ui.selectable_value(&mut state.new_area_kind, k, k.label());
            }
        });
    ui.horizontal(|ui| {
        ui.label("Level (floor Z)");
        ui.add(egui::DragValue::new(&mut state.level_z).speed(8.0));
    });
    ui.horizontal(|ui| {
        ui.label("Height");
        ui.add(egui::DragValue::new(&mut state.new_area_height).speed(8.0).range(16.0..=4096.0));
    });
    ui.horizontal(|ui| {
        ui.label("Grid");
        for g in [8.0, 16.0, 32.0, 64.0] {
            ui.selectable_value(&mut state.doc.grid_size, g, format!("{g}"));
        }
    });
    ui.separator();

    if let Some(id) = state.selected {
        let mut delete = false;
        if let Some(area) = state.doc.area_mut(id) {
            ui.label(egui::RichText::new("Selected area").strong());
            ui.text_edit_singleline(&mut area.name);
            egui::ComboBox::from_id_salt("sel_kind")
                .selected_text(area.kind.label())
                .show_ui(ui, |ui| {
                    for k in AreaKind::ALL {
                        ui.selectable_value(&mut area.kind, k, k.label());
                    }
                });
            ui.horizontal(|ui| {
                ui.label("Floor Z");
                let floor = area.floor_z;
                if ui.add(egui::DragValue::new(&mut area.floor_z).speed(4.0)).changed() {
                    area.ceiling_z += area.floor_z - floor; // keep height
                }
            });
            ui.horizontal(|ui| {
                ui.label("Ceiling Z");
                let min = area.floor_z + 16.0;
                ui.add(egui::DragValue::new(&mut area.ceiling_z).speed(4.0).range(min..=f32::MAX));
            });
            ui.label(format!("Height {:.0} units, {} vertices", area.height(), area.polygon.len()));
            delete = ui.button("Delete area  [Del]").clicked();
        }
        if delete {
            state.selected = None;
            state.doc.remove_area(id);
        }
        ui.separator();
    }

    generator_section(ui, state, action);
    ui.separator();

    ui.label(egui::RichText::new("Map").strong());
    let t = state.doc.entities.iter().filter(|e| e.classname == classnames::T_SPAWN).count();
    let ct = state.doc.entities.iter().filter(|e| e.classname == classnames::CT_SPAWN).count();
    ui.label(format!(
        "{} areas · {} openings · {t} T / {ct} CT spawns · {} props",
        state.doc.areas.len(),
        state.doc.connections.len(),
        state.doc.props.len()
    ));
    if !state.doc.entities.is_empty() && ui.small_button("Remove all spawns").clicked() {
        state.doc.entities.clear();
    }
    ui.horizontal(|ui| {
        if ui.add_enabled(state.history.can_undo(), egui::Button::new("Undo")).clicked() {
            *action = Some(Action::Undo);
        }
        if ui.add_enabled(state.history.can_redo(), egui::Button::new("Redo")).clicked() {
            *action = Some(Action::Redo);
        }
    });
    ui.separator();

    ui.label(egui::RichText::new("File").strong());
    let mut path = state.file_path.to_string_lossy().into_owned();
    if ui.text_edit_singleline(&mut path).changed() {
        state.file_path = path.into();
    }
    ui.horizontal(|ui| {
        if ui.button("Save").clicked() {
            state.save();
        }
        if ui.button("Load").clicked() {
            *action = Some(Action::Load);
        }
    });
    ui.horizontal(|ui| {
        if ui.button("Export .vmap").clicked() {
            state.export_vmap();
        }
        if ui.button("Export .obj").clicked() {
            state.export_obj();
        }
    });
    ui.separator();
    ui.label(egui::RichText::new(&state.status).italics());
    ui.separator();
    ui.collapsing("Controls", |ui| {
        ui.label("Left drag: draw / move · Right or middle drag: pan · Wheel: zoom");
        ui.label("1-6: tools · Del: delete · Ctrl+Z / Ctrl+Y: undo / redo · Ctrl+S: save");
        ui.label("Tab: first person (WASD, Space, Ctrl, Shift, V noclip, Esc frees mouse)");
    });
}

fn generator_section(ui: &mut egui::Ui, state: &mut EditorState, action: &mut Option<Action>) {
    ui.label(egui::RichText::new("Generate map").strong());
    ui.horizontal(|ui| {
        if ui.button("🎲 New map").on_hover_text("Random seed, then generate").clicked() {
            state.gen_params.seed = random_seed();
            *action = Some(Action::Generate);
        }
        if ui.button("Regenerate").on_hover_text("Generate again with the current seed and settings").clicked() {
            *action = Some(Action::Generate);
        }
    });
    ui.label(egui::RichText::new("Replaces the current layout (Ctrl+Z undoes it).").small().weak());
    egui::CollapsingHeader::new("Generator settings").id_salt("gen_settings").show(ui, |ui| {
        let p = &mut state.gen_params;
        egui::Grid::new("gen_grid").num_columns(2).show(ui, |ui| {
            ui.label("Seed");
            ui.add(egui::DragValue::new(&mut p.seed).speed(1.0));
            ui.end_row();
            ui.label("Size");
            egui::ComboBox::from_id_salt("gen_size")
                .selected_text(state.gen_size.label())
                .show_ui(ui, |ui| {
                    for s in procgen::MapSize::ALL {
                        ui.selectable_value(&mut state.gen_size, s, s.label());
                    }
                });
            ui.end_row();
            ui.label("Cell size");
            ui.add(egui::DragValue::new(&mut p.cell_size).speed(16.0).range(192.0..=512.0).suffix(" u"));
            ui.end_row();
            ui.label("Max bombsites");
            ui.add(egui::DragValue::new(&mut p.max_bombsites).range(2..=4))
                .on_hover_text("2 = always A and B. More sites appear only by chance and only where they fit.");
            ui.end_row();
            ui.label("Extra site chance");
            let mut percent = p.extra_bombsite_chance * 100.0;
            if ui
                .add_enabled(p.max_bombsites > 2, egui::Slider::new(&mut percent, 0.0..=100.0).suffix(" %"))
                .on_hover_text("Chance per seed for each site beyond B (C, then D)")
                .changed()
            {
                p.extra_bombsite_chance = percent / 100.0;
            }
            ui.end_row();
            ui.label("Side rooms");
            ui.add(egui::DragValue::new(&mut p.extra_rooms).range(0..=12));
            ui.end_row();
            ui.label("Extra routes");
            ui.add(egui::DragValue::new(&mut p.extra_routes).range(0..=8));
            ui.end_row();
            ui.label("Corridor width");
            ui.add(egui::DragValue::new(&mut p.corridor_width).speed(8.0).range(64.0..=256.0).suffix(" u"));
            ui.end_row();
            ui.label("Corridor height");
            ui.add(egui::DragValue::new(&mut p.corridor_height).speed(8.0).range(112.0..=256.0).suffix(" u"));
            ui.end_row();
            ui.label("Spawns per team");
            ui.add(egui::DragValue::new(&mut p.spawns_per_team).range(1..=10));
            ui.end_row();
        });
        ui.checkbox(&mut p.height_variation, "Height variation (16-unit steps)");
    });
}

/// A fresh seed from the clock; no RNG dependency needed for this.
fn random_seed() -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    // SplitMix64 finalizer so consecutive clicks give unrelated, short-ish seeds.
    let mut z = nanos.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    (z ^ (z >> 31)) % 1_000_000
}
