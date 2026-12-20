//! How far the robber's noise carries, and showing it for a smashed window
//! or a coin landing: a faint ring sweeps out to as far as a guard hears it
//! (`Sight::carry`, round corners and weakly through walls). Drawn tile by
//! tile into a texture the shader draws the ring from.

use crate::movement::Body;

#[cfg(feature = "client")]
pub mod client;

/// How far off a guard hears the robber's feet, in tiles: walking,
/// sprinting, rolling (crouched, nothing).
pub const WALK_LOUD: f32 = 2.5;
pub const SPRINT_LOUD: f32 = 6.0;
pub const ROLL_LOUD: f32 = 3.0;

pub fn feet(b: &Body) -> f32 {
    if b.is_rolling() {
        ROLL_LOUD
    } else if b.speed < 1.0 || b.is_crouching() {
        0.0
    } else if b.is_sprinting() {
        SPRINT_LOUD
    } else {
        WALK_LOUD
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::movement::{Aabb, STEP, Solids, Steer, TILE};
    use bevy::prelude::*;

    #[test]
    fn crouched_feet_make_no_sound() {
        let solids = Solids::new(Aabb::new(Vec2::ZERO, Vec2::splat(20.0 * TILE)), Vec::new());
        let walked = |crouch| {
            let mut b = Body::new(Vec2::splat(10.0 * TILE), 0.0);
            b.set_steer(Steer {
                walk: Some(0.0),
                crouch,
                ..default()
            });
            for _ in 0..30 {
                b.update(STEP, &solids);
            }
            feet(&b)
        };
        assert_eq!(walked(false), WALK_LOUD);
        assert_eq!(walked(true), 0.0);
    }
}
