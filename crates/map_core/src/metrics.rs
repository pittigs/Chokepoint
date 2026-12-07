//! CS2 player metrics in Hammer units. Used for first-person movement and
//! gameplay helpers so that what you feel in the editor matches the game.

/// Knife / default run speed (units per second).
pub const RUN_SPEED: f32 = 250.0;
/// Shift-walk speed.
pub const WALK_SPEED: f32 = RUN_SPEED * 0.52;
/// Crouch movement speed.
pub const CROUCH_SPEED: f32 = RUN_SPEED * 0.34;

pub const EYE_HEIGHT: f32 = 64.0;
pub const CROUCH_EYE_HEIGHT: f32 = 46.0;

pub const HULL_WIDTH: f32 = 32.0;
pub const HULL_HEIGHT: f32 = 72.0;
pub const CROUCH_HULL_HEIGHT: f32 = 54.0;

/// Max height the player steps up without jumping.
pub const STEP_HEIGHT: f32 = 18.0;
pub const GRAVITY: f32 = 800.0;
/// Vertical take-off speed, gives roughly a 57 unit jump.
pub const JUMP_SPEED: f32 = 301.993_38;

/// Comfortable minimum sizes for blockout. Rules of thumb, not engine limits.
pub const MIN_DOOR_WIDTH: f32 = 48.0;
pub const DEFAULT_DOOR_WIDTH: f32 = 64.0;
pub const DEFAULT_DOOR_HEIGHT: f32 = 112.0;
pub const DEFAULT_ROOM_HEIGHT: f32 = 160.0;

/// Seconds to run `distance` units at full speed.
pub fn run_time(distance: f32) -> f32 {
    distance / RUN_SPEED
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jump_height_is_about_57_units() {
        let h = JUMP_SPEED * JUMP_SPEED / (2.0 * GRAVITY);
        assert!((h - 57.0).abs() < 0.1, "{h}");
    }
}
