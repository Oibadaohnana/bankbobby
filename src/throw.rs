//! Coins: in hand, a left click throws one at the pointer, up to `THROW`
//! tiles, stopping short of anything solid in the way. Landing, it plings,
//! guards `LOUD` tiles off hear it and go to look, and it lies on the floor
//! till one of them pockets it, or the robber picks it up again (E).

use crate::guard::Guard;
use crate::inventory::{Inventory, Kind};
use crate::movement::{Solids, TILE};
use crate::paint;
use crate::player::{Controls, Me, Player, Shown, Swing, Terrain};
use crate::render::{WorldMaterials, WorldPart, things_material};
use crate::sound::{Clip, Noise};
use bevy::prelude::*;
use std::f32::consts::PI;

const THROW: f32 = 8.0;
const LOUD: f32 = 7.0;
/// Tiles a second through the air, and the shortest flight.
const SPEED: f32 = 10.0;
const QUICKEST: f32 = 0.2;
/// A guard this close to a coin on the floor picks it up; the robber, this
/// close, can.
const PICK: f32 = 0.7 * TILE;
const REACH: f32 = 0.8 * TILE;

#[derive(Component)]
struct Flying {
    from: Vec2,
    to: Vec2,
    age: f32,
    time: f32,
}

/// A coin on the floor.
#[derive(Component)]
struct Dropped;

#[derive(Resource)]
struct CoinMesh(Handle<Mesh>);

/// With coins in hand: the ring of how far they go, and where one would land.
#[derive(Component)]
enum Aim {
    Reach,
    Spot,
}

pub struct ThrowPlugin;

impl Plugin for ThrowPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (throw, fly, pick_up, collect.after(crate::guard::knock))
                .chain()
                .run_if(resource_exists::<Terrain>.and_then(crate::net::offline)),
        );
        if crate::render::drawn(app) {
            app.add_systems(Startup, spawn).add_systems(
                Update,
                (aim, dress.after(throw), offer.after(crate::guard::offer))
                    .run_if(resource_exists::<Terrain>),
            );
        }
    }
}

/// The aim's marks, over everything and in any light (not the world's material).
fn spawn(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    commands.insert_resource(CoinMesh(meshes.add(paint::coin())));
    let flat = MeshMaterial2d(materials.add(ColorMaterial::default()));
    for (aim, mesh) in [
        (Aim::Reach, paint::ring(THROW * TILE)),
        (Aim::Spot, paint::target()),
    ] {
        commands.spawn((
            aim,
            Mesh2d(meshes.add(mesh)),
            flat.clone(),
            Transform::from_xyz(0.0, 0.0, 26.0),
            Visibility::Hidden,
        ));
    }
}

/// Coins in hand, the ring round him and the spot under the pointer.
fn aim(
    me: Single<(&Inventory, &Player, &Controls, &Shown), With<Me>>,
    open: Res<crate::inventory_ui::Open>,
    terrain: Res<Terrain>,
    mut marks: Query<(&Aim, &mut Transform, &mut Visibility)>,
) {
    let (inventory, player, controls, shown) = *me;
    let on = !open.0 && inventory.holds(Kind::Coin);
    let b = &player.body;
    let spot = controls.pointer.map(|p| {
        landing(
            b.pos + Vec2::from_angle(b.heading) * 16.0,
            p,
            &terrain.solids,
        )
    });
    for (aim, mut t, mut vis) in &mut marks {
        let at = match aim {
            Aim::Reach => Some(shown.pos),
            Aim::Spot => spot,
        };
        *vis = match at {
            Some(_) if on => Visibility::Inherited,
            _ => Visibility::Hidden,
        };
        if let Some(at) = at {
            t.translation = at.extend(26.0);
        }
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
    mut robbers: Query<(&Player, &Controls, &mut Inventory, &mut Swing)>,
    mut commands: Commands,
) {
    for (player, controls, mut inventory, mut strike) in &mut robbers {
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
        strike.0 = Some(0.0);
        commands.spawn((
            WorldPart,
            Flying {
                from,
                to,
                age: 0.0,
                time: (from.distance(to) / (SPEED * TILE)).max(QUICKEST),
            },
            Transform::from_translation(from.extend(25.0)),
        ));
        inventory.use_one(held);
    }
}

/// A coin thrown is drawn.
fn dress(
    coin: Res<CoinMesh>,
    world_materials: Res<WorldMaterials>,
    coins: Query<Entity, Added<Flying>>,
    mut commands: Commands,
) {
    for e in &coins {
        commands.entity(e).insert((
            Mesh2d(coin.0.clone()),
            MeshMaterial2d(things_material(&world_materials)),
            Visibility::default(),
        ));
    }
}

/// Up and down again as it goes; landed, it plings.
fn fly(
    time: Res<Time>,
    mut coins: Query<(Entity, &mut Flying, &mut Transform)>,
    mut noises: MessageWriter<Noise>,
    mut commands: Commands,
) {
    for (e, mut f, mut t) in &mut coins {
        f.age += time.delta_secs();
        let share = (f.age / f.time).min(1.0);
        t.translation = f.from.lerp(f.to, share).extend(25.0);
        t.scale = Vec3::splat(1.0 + 0.8 * (PI * share).sin());
        if share >= 1.0 {
            t.translation.z = 3.0;
            commands.entity(e).remove::<Flying>().insert(Dropped);
            noises.write(Noise {
                clip: Some(Clip::Coin),
                at: f.to,
                loud: LOUD,
            });
        }
    }
}

fn pick_up(
    coins: Query<(Entity, &Transform), With<Dropped>>,
    mut guards: Query<&mut Guard>,
    mut commands: Commands,
) {
    for (e, t) in &coins {
        let at = t.translation.truncate();
        if let Some(mut g) = guards
            .iter_mut()
            .find(|g| g.awake() && g.body.pos.distance(at) < PICK)
        {
            g.pocket(Kind::Coin, 1);
            commands.entity(e).despawn();
        }
    }
}

/// The coin on the floor within his reach.
fn near(pos: Vec2, coins: &Query<(Entity, &Transform), With<Dropped>>) -> Option<(Entity, Vec2)> {
    coins
        .iter()
        .map(|(e, t)| (e, t.translation.truncate()))
        .find(|(_, at)| at.distance(pos) < REACH)
}

/// E, with a coin within his reach, picks it up.
fn collect(
    mut robbers: Query<(&Player, &mut Controls, &mut Inventory)>,
    coins: Query<(Entity, &Transform), With<Dropped>>,
    mut commands: Commands,
) {
    for (player, mut controls, mut inventory) in &mut robbers {
        if !controls.act {
            continue;
        }
        if let Some((e, _)) = near(player.body.pos, &coins) {
            controls.act = false;
            if inventory.add(Kind::Coin, 1, None) {
                commands.entity(e).despawn();
            }
        }
    }
}

/// The prompt over a coin he could pick up, if nothing else wants E.
fn offer(
    me: Single<&Player, With<Me>>,
    coins: Query<(Entity, &Transform), With<Dropped>>,
    mut prompt: ResMut<crate::prompt::Prompt>,
) {
    if prompt.0.is_none()
        && let Some((_, at)) = near(me.body.pos, &coins)
    {
        prompt.0 = Some((at + vec2(0.0, 28.0), "Pick up"));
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
