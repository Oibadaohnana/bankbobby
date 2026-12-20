use crate::render::WorldMaterials;
use crate::sight::{Sight, smoothstep};
use crate::sound::{Clip, Noise};
use bevy::prelude::*;

/// The ring sweeps out to its reach in this long, then fades between these ages.
const SPREAD: f32 = 0.4;
const FADE: (f32, f32) = (0.6, 1.3);
/// Tiles of reach left, as a texel: a sixteenth of a tile a step.
const STEPS: f32 = 16.0;

/// Noises still showing: where, how many tiles they carry, how old.
#[derive(Resource, Default)]
struct Ripples(Vec<(Vec2, f32, f32)>);

pub struct HearingPlugin;

impl Plugin for HearingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Ripples>()
            .add_systems(Update, ripple.run_if(resource_exists::<Sight>));
    }
}

fn ripple(
    time: Res<Time>,
    sight: Res<Sight>,
    world_materials: Res<WorldMaterials>,
    doors: Res<crate::doors::DoorGrid>,
    mut images: ResMut<Assets<Image>>,
    mut noises: MessageReader<Noise>,
    mut ripples: ResMut<Ripples>,
) {
    let dt = time.delta_secs();
    for r in &mut ripples.0 {
        r.2 += dt;
    }
    ripples.0.retain(|r| r.2 < FADE.1);
    ripples.0.extend(
        noises
            .read()
            .filter(|n| matches!(n.clip, Some(Clip::Glass | Clip::Coin)))
            .map(|n| (n.at, n.loud, 0.0)),
    );
    let shown = ripples.0.iter().map(|&(at, loud, age)| {
        let strength = 1.0 - smoothstep(FADE.0, FADE.1, age);
        (at, loud * (age / SPREAD).min(1.0), strength)
    });
    // Per tile: the tiles of reach left there (just reached is 1, so it is
    // not mistaken for silence), and how strongly to show it.
    let Some(mut image) = images.get_mut(&world_materials.heard) else {
        return;
    };
    let Some(data) = image.data.as_mut() else {
        return;
    };
    data.fill(0);
    for (at, reach, strength) in shown {
        if reach <= 0.0 {
            continue;
        }
        for (i, left) in sight.carry(at, reach, &doors.0).into_iter().enumerate() {
            if left > 0.0 && i * 4 + 1 < data.len() {
                let left = ((left * STEPS).min(255.0) as u8).max(1);
                data[i * 4] = data[i * 4].max(left);
                data[i * 4 + 1] = data[i * 4 + 1].max((strength * 255.0) as u8);
            }
        }
    }
}
