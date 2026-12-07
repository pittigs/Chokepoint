//! Chokepoint, a CS2 map editor: draw the layout top-down, then walk through it in first person.

mod coords;
mod fps;
mod layout;
mod scene;
mod state;
mod ui;

use bevy::prelude::*;
use bevy_egui::{EguiPlugin, EguiPrimaryContextPass};

use state::{EditorState, Mode};

fn main() {
    App::new()
        .insert_resource(ClearColor(Color::srgb(0.11, 0.12, 0.14)))
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Chokepoint".into(),
                resolution: (1600, 900).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(EguiPlugin::default())
        .init_resource::<EditorState>()
        .init_resource::<ui::UiLayout>()
        .init_resource::<layout::LayoutView>()
        .init_resource::<layout::LayoutDrag>()
        .init_resource::<fps::FpsState>()
        .add_systems(Startup, (scene::setup, layout::setup_camera))
        .add_systems(EguiPrimaryContextPass, ui::panel)
        .add_systems(
            Update,
            (
                state::shortcuts,
                state::apply_mode_change,
                layout::camera_controls.run_if(in_mode(Mode::Layout)),
                layout::tools.run_if(in_mode(Mode::Layout)),
                layout::draw_overlay.run_if(in_mode(Mode::Layout)),
                fps::controller.run_if(in_mode(Mode::FirstPerson)),
                fps::draw_markers.run_if(in_mode(Mode::FirstPerson)),
                scene::rebuild_blockout,
            )
                .chain(),
        )
        .run();
}

fn in_mode(mode: Mode) -> impl Fn(Res<EditorState>) -> bool {
    move |state: Res<EditorState>| state.mode == mode
}
