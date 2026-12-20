//! The sounds of `../bankbobbery`, as its `audio.js` places them: quieter
//! with distance, and quieter still (`WALL`) where the robber cannot see.
//! Doors are one-shots; footsteps a loop on each walker, at the pace he goes.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

#[cfg(feature = "client")]
mod client;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Clip {
    DoorOpen,
    DoorClose,
    Glass,
    Knockout,
    Coin,
    Shot,
    Reload,
    Unholster,
    Holster,
}

/// A noise at a point in the building: its sample, if it has one, and how
/// many tiles off a guard hears it (half as far through walls; 0, never).
#[derive(Message, Clone, Debug, Serialize, Deserialize)]
pub struct Noise {
    pub clip: Option<Clip>,
    pub at: Vec2,
    pub loud: f32,
}

pub struct SoundPlugin;

impl Plugin for SoundPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Noise>();
        #[cfg(feature = "client")]
        client::add(app);
    }
}
