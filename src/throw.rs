//! Coins: in hand, a left click throws one at the pointer, up to `THROW`
//! tiles, stopping short of anything solid in the way. Landing, it plings,
//! guards `LOUD` tiles off hear it and go to look, and it lies on the floor
//! till one of them pockets it, or the robber picks it up again (E).

use crate::WorldPart;
use crate::guard::Guard;
use crate::inventory::{Inventory, Kind};
use crate::movement::{Solids, TILE};
use crate::player::{Controls, Gestures, Player, Terrain};
use crate::sound::{Clip, Noise};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

#[cfg(feature = "client")]
mod client;

const THROW: f32 = 8.0;
const LOUD: f32 = 7.0;
/// Tiles a second through the air, and the shortest flight.
const SPEED: f32 = 10.0;
const QUICKEST: f32 = 0.2;
/// A guard this close to a coin on the floor picks it up; the robber, this
/// close, can.
const PICK: f32 = 0.7 * TILE;
const REACH: f32 = 0.8 * TILE;

/// A coin thrown: from where, to where, how many seconds it flies, and
/// whether it has come down.
#[derive(Component, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Coin {
    from: Vec2,
    to: Vec2,
    time: f32,
    landed: bool,
}

/// How long a coin has been in the air, where the game is run.
#[derive(Component, Default)]
struct Flight(f32);

pub struct ThrowPlugin;

impl Plugin for ThrowPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (throw, fly, pick_up, collect.after(crate::guard::knock))
                .chain()
                .run_if(resource_exists::<Terrain>.and_then(crate::net::offline)),
        );
        #[cfg(feature = "client")]
        client::add(app);
    }
}

/// Where a coin thrown from `from` at `to` comes down: no further than
/// `THROW` tiles, and short of the first solid thing on the way.
fn landing(from: Vec2, to: Vec2, solids: &Solids) -> Vec2 {
    let to = from + (to - from).clamp_length_max(THROW * TILE);
    let n = (from.distance(to) / 4.0).ceil().max(1.0) as usize;
    let mut last = from;
    for k in 1..=n {
        let p = from.lerp(to, k as f32 / n as f32);
        if solids.solid_at(p) {
            return last;
        }
        last = p;
    }
    to
}

/// A left click with coins in hand throws one at the pointer (or, with
/// none, as far as it goes the way he faces).
fn throw(
    terrain: Res<Terrain>,
    mut robbers: Query<(&Player, &Controls, &mut Inventory, &mut Gestures)>,
    mut commands: Commands,
) {
    for (player, controls, mut inventory, mut gestures) in &mut robbers {
        let Some(held) = inventory.held() else {
            continue;
        };
        if !inventory.holds(Kind::Coin) || !controls.fire {
            continue;
        }
        let b = &player.body;
        let ahead = Vec2::from_angle(b.heading);
        let aim = controls.pointer.unwrap_or(b.pos + ahead * THROW * TILE);
        let from = b.pos + ahead * 16.0;
        let to = landing(from, aim, &terrain.solids);
        gestures.swing();
        commands.spawn((
            WorldPart,
            Coin {
                from,
                to,
                time: (from.distance(to) / (SPEED * TILE)).max(QUICKEST),
                landed: false,
            },
            Flight::default(),
        ));
        inventory.use_one(held);
    }
}

/// Landed, it plings.
fn fly(
    time: Res<Time>,
    mut coins: Query<(&mut Coin, &mut Flight)>,
    mut noises: MessageWriter<Noise>,
) {
    for (mut coin, mut flight) in &mut coins {
        flight.0 += time.delta_secs();
        if !coin.landed && flight.0 >= coin.time {
            coin.landed = true;
            noises.write(Noise {
                clip: Some(Clip::Coin),
                at: coin.to,
                loud: LOUD,
            });
        }
    }
}

fn pick_up(coins: Query<(Entity, &Coin)>, mut guards: Query<&mut Guard>, mut commands: Commands) {
    for (e, coin) in coins.iter().filter(|(_, c)| c.landed) {
        if let Some(mut g) = guards
            .iter_mut()
            .find(|g| g.awake() && g.body.pos.distance(coin.to) < PICK)
        {
            g.pocket(Kind::Coin, 1);
            commands.entity(e).despawn();
        }
    }
}

/// The coin on the floor within his reach.
fn near<'a>(
    pos: Vec2,
    mut coins: impl Iterator<Item = (Entity, &'a Coin)>,
) -> Option<(Entity, Vec2)> {
    coins
        .find(|(_, c)| c.landed && c.to.distance(pos) < REACH)
        .map(|(e, c)| (e, c.to))
}

/// E, with a coin within his reach, picks it up.
fn collect(
    mut robbers: Query<(&Player, &mut Controls, &mut Inventory)>,
    coins: Query<(Entity, &Coin)>,
    mut commands: Commands,
) {
    for (player, mut controls, mut inventory) in &mut robbers {
        if !controls.act {
            continue;
        }
        if let Some((e, _)) = near(player.body.pos, coins.iter()) {
            controls.act = false;
            if inventory.add(Kind::Coin, 1, None) {
                commands.entity(e).despawn();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::movement::Aabb;

    #[test]
    fn a_coin_flies_its_reach_and_stops_short_of_a_wall() {
        let wall = Aabb::new(vec2(500.0, 0.0), vec2(552.0, 1000.0));
        let solids = Solids::new(Aabb::new(Vec2::ZERO, Vec2::splat(1000.0)), vec![wall]);
        let from = vec2(100.0, 100.0);
        let far = landing(from, vec2(100.0, 900.0), &solids);
        assert!((far.distance(from) - THROW * TILE).abs() < 1.0, "{far}");
        let short = landing(from, vec2(900.0, 100.0), &solids);
        assert!(short.x < 500.0 && short.x > 490.0, "{short}");
    }
}
