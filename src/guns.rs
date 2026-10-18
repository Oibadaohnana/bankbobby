//! Guns. The robber's pistol, in hand, aims at the pointer as bims' does
//! (`player::gun_line`), a reticle on it; a left click fires, R reloads from
//! his rounds. A guard draws his only once the robber is armed (a pistol in
//! hand, or a shot fired lately) and he sees him, then fires every
//! `GUARD_EVERY`, not quite straight. A shot stops at walls, windows, tall
//! things and shut doors, or at the first body it reaches, and is heard
//! `LOUD` tiles off.

use crate::doors::DoorGrid;
use crate::guard::Guard;
use crate::inventory::{Inventory, Kind};
use crate::movement::TILE;
use crate::paint::{self, hex};
use crate::player::{Controls, Me, Player, gun_line};
use crate::rng::Rng;
use crate::sight::Sight;
use crate::sound::{Clip, Noise};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

const MAG: u32 = 8;
const RELOAD: f32 = 1.4;
const EVERY: f32 = 0.22;
const RANGE: f32 = 20.0;
const LOUD: f32 = 26.0;
/// How near a body's middle a shot must pass to hit it.
const HIT: f32 = 16.0;
/// A shot fired, he counts as armed this long.
const ARMED_FOR: f32 = 20.0;
const GUARD_DRAW: f32 = 0.6;
const GUARD_EVERY: f32 = 0.8;
const GUARD_SPREAD: f32 = 0.12;
const HEALTH: u32 = 3;

/// A robber's health and his pistol's state.
#[derive(Component, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Gunplay {
    pub health: u32,
    /// Seconds of a reload left (0: none), till the next shot, since the last.
    pub reload: f32,
    cool: f32,
    since: f32,
    hurt: f32,
    /// His pistol is out.
    drawn: bool,
    #[serde(skip, default = "spread")]
    rng: Rng,
}

/// A shot, from the muzzle to where it stopped: drawn as a streak.
#[derive(Message, Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shot {
    from: Vec2,
    to: Vec2,
}

fn spread() -> Rng {
    Rng::new(7)
}

impl Default for Gunplay {
    fn default() -> Self {
        Gunplay {
            health: HEALTH,
            reload: 0.0,
            cool: 0.0,
            since: f32::INFINITY,
            hurt: 0.0,
            drawn: false,
            rng: Rng::new(7),
        }
    }
}

#[derive(Resource)]
struct Looks {
    tracer: Handle<Mesh>,
    flash: Handle<Mesh>,
    flat: Handle<ColorMaterial>,
}

/// A streak or flash, gone in this many seconds.
#[derive(Component)]
struct Fade(f32);

/// The reticle: within the pistol's reach, or past it.
#[derive(Component)]
struct Reticle(bool);

/// The red over the screen when he is hit.
#[derive(Component)]
struct Hurt;

pub struct GunsPlugin;

impl Plugin for GunsPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Shot>().add_systems(
            Update,
            (holster, trigger, guard_guns.after(crate::guard::detect))
                .chain()
                .run_if(resource_exists::<Sight>.and_then(crate::net::offline)),
        );
        if crate::render::drawn(app) {
            app.add_systems(Startup, spawn)
                .add_systems(Update, (tracers, fade, reticle).after(guard_guns));
        }
    }
}

fn spawn(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    let flat = materials.add(ColorMaterial::default());
    for (inside, colour) in [(true, hex(0xf0ead8)), (false, hex(0x80868c))] {
        commands.spawn((
            Reticle(inside),
            Mesh2d(meshes.add(paint::reticle(colour.alpha(0.85)))),
            MeshMaterial2d(flat.clone()),
            Transform::from_xyz(0.0, 0.0, 28.0),
            Visibility::Hidden,
        ));
    }
    commands.spawn((
        Hurt,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        BackgroundColor(Color::NONE),
    ));
    commands.insert_resource(Looks {
        tracer: meshes.add(paint::tracer()),
        flash: meshes.add(paint::flash()),
        flat,
    });
}

/// A shot from `from` along `dir`: where it stops, and which of `bodies`
/// (their middles) it hit there, if one.
fn shoot(
    sight: &Sight,
    doors: &[u8],
    from: Vec2,
    dir: Vec2,
    bodies: &[Vec2],
) -> (Vec2, Option<usize>) {
    let steps = (RANGE * TILE / 4.0) as usize;
    for k in 1..=steps {
        let p = from + dir * (k as f32 * 4.0);
        if let Some(i) = bodies.iter().position(|b| b.distance(p) < HIT) {
            return (p, Some(i));
        }
        if sight.stops(p, doors) {
            return (p, None);
        }
    }
    (from + dir * RANGE * TILE, None)
}

/// The streak from the muzzle to where it stopped, and the flash.
fn streak(commands: &mut Commands, looks: &Looks, from: Vec2, to: Vec2) {
    let d = to - from;
    commands.spawn((
        Fade(0.07),
        Mesh2d(looks.tracer.clone()),
        MeshMaterial2d(looks.flat.clone()),
        Transform::from_translation(from.extend(27.0))
            .with_rotation(Quat::from_rotation_z(d.to_angle()))
            .with_scale(vec3(d.length(), 1.0, 1.0)),
    ));
    commands.spawn((
        Fade(0.05),
        Mesh2d(looks.flash.clone()),
        MeshMaterial2d(looks.flat.clone()),
        Transform::from_translation(from.extend(27.0)),
    ));
}

/// Out and away again: the pistol's sounds, a reload cut short.
fn holster(
    mut robbers: Query<(&Player, &Inventory, &mut Gunplay)>,
    mut noises: MessageWriter<Noise>,
) {
    for (player, inventory, mut gun) in &mut robbers {
        let held = inventory.holds(Kind::Pistol);
        if held != gun.drawn {
            let clip = if held { Clip::Unholster } else { Clip::Holster };
            noises.write(Noise {
                clip: Some(clip),
                at: player.body.pos,
                loud: 0.0,
            });
            gun.reload = 0.0;
            gun.drawn = held;
        }
    }
}

/// A robber's pistol: R reloads, a left click fires.
#[allow(clippy::too_many_arguments)]
fn trigger(
    time: Res<Time>,
    mut robbers: Query<(&Controls, &Player, &mut Inventory, &mut Gunplay)>,
    sight: Res<Sight>,
    grid: Res<DoorGrid>,
    mut guards: Query<&mut Guard>,
    mut noises: MessageWriter<Noise>,
    mut shots: MessageWriter<Shot>,
) {
    let dt = time.delta_secs();
    for (controls, player, mut inventory, mut gun) in &mut robbers {
        gun.cool -= dt;
        gun.since += dt;
        gun.hurt = (gun.hurt - dt * 3.0).max(0.0);
        let b = &player.body;
        let Some(id) = inventory.held().filter(|_| inventory.holds(Kind::Pistol)) else {
            continue;
        };
        let rounds = inventory.items.iter().position(|i| i.kind == Kind::Rounds);
        if gun.reload > 0.0 {
            gun.reload -= dt;
            if gun.reload <= 0.0
                && let Some(r) = rounds
            {
                let n = (MAG - inventory.items[id].count).min(inventory.items[r].count);
                inventory.items[id].count += n;
                inventory.items[r].count -= n;
                if inventory.items[r].count == 0 {
                    inventory.remove(r);
                }
            }
            continue;
        }
        if controls.reload && inventory.items[id].count < MAG && rounds.is_some() {
            gun.reload = RELOAD;
            noises.write(Noise {
                clip: Some(Clip::Reload),
                at: b.pos,
                loud: 0.0,
            });
            continue;
        }
        if !controls.fire
            || gun.cool > 0.0
            || inventory.items[id].count == 0
            || b.is_rolling()
            || b.is_sprinting()
        {
            continue;
        }
        let pointer = controls
            .pointer
            .unwrap_or(b.pos + Vec2::from_angle(b.heading) * TILE * 4.0);
        let (from, dir) = gun_line(b.pos, b.heading, pointer);
        let bodies: Vec<Vec2> = guards
            .iter()
            .map(|g| {
                if g.health > 0 {
                    g.body.pos
                } else {
                    Vec2::INFINITY
                }
            })
            .collect();
        let (to, hit) = shoot(&sight, &grid.0, from, dir, &bodies);
        if let Some(i) = hit
            && let Some(mut g) = guards.iter_mut().nth(i)
        {
            g.hit();
        }
        shots.write(Shot { from, to });
        noises.write(Noise {
            clip: Some(Clip::Shot),
            at: from,
            loud: LOUD,
        });
        inventory.items[id].count -= 1;
        gun.cool = EVERY;
        gun.since = 0.0;
    }
}

/// His pistol in hand, or a shot fired lately.
pub fn armed(inventory: &Inventory, gun: &Gunplay) -> bool {
    inventory.holds(Kind::Pistol) || gun.since < ARMED_FOR
}

/// A guard who sees the robber he is after armed draws, and fires at him.
#[allow(clippy::too_many_arguments)]
fn guard_guns(
    time: Res<Time>,
    sight: Res<Sight>,
    grid: Res<DoorGrid>,
    mut robbers: Query<(&Player, &Inventory, &mut Gunplay)>,
    mut guards: Query<&mut Guard>,
    mut noises: MessageWriter<Noise>,
    mut shots: MessageWriter<Shot>,
) {
    let dt = time.delta_secs();
    let doors = &grid.0[..];
    for mut g in &mut guards {
        g.cool -= dt;
        let aimed = g
            .target
            .filter(|_| g.awake() && g.sees)
            .and_then(|t| robbers.get_mut(t).ok())
            .filter(|(_, inv, gun)| armed(inv, gun));
        let Some((p, _, mut gun)) = aimed else {
            if g.gun > 0.0 && g.awake() {
                noises.write(Noise {
                    clip: Some(Clip::Holster),
                    at: g.body.pos,
                    loud: 0.0,
                });
            }
            g.gun = 0.0;
            continue;
        };
        let target = p.body.pos;
        if g.gun == 0.0 {
            noises.write(Noise {
                clip: Some(Clip::Unholster),
                at: g.body.pos,
                loud: 0.0,
            });
        }
        g.gun += dt;
        if g.gun < GUARD_DRAW || g.cool > 0.0 {
            continue;
        }
        let from = g.muzzle();
        let off = (gun.rng.f32() * 2.0 - 1.0) * GUARD_SPREAD;
        let dir = Vec2::from_angle(off).rotate((target - from).normalize_or_zero());
        let (to, hit) = shoot(&sight, doors, from, dir, &[target]);
        if hit.is_some() {
            gun.health = gun.health.saturating_sub(1);
            gun.hurt = 1.0;
        }
        shots.write(Shot { from, to });
        noises.write(Noise {
            clip: Some(Clip::Shot),
            at: from,
            loud: LOUD,
        });
        g.cool = GUARD_EVERY;
    }
}

/// Every shot's streak and flash.
fn tracers(looks: Res<Looks>, mut shots: MessageReader<Shot>, mut commands: Commands) {
    for s in shots.read() {
        streak(&mut commands, &looks, s.from, s.to);
    }
}

fn fade(
    time: Res<Time>,
    me: Single<&Gunplay, With<Me>>,
    mut fading: Query<(Entity, &mut Fade)>,
    mut hurt: Query<&mut BackgroundColor, With<Hurt>>,
    mut commands: Commands,
) {
    for (e, mut f) in &mut fading {
        f.0 -= time.delta_secs();
        if f.0 <= 0.0 {
            commands.entity(e).despawn();
        }
    }
    if let Ok(mut red) = hurt.single_mut() {
        red.0 = Color::srgba(0.7, 0.0, 0.0, 0.35 * me.hurt);
    }
}

/// On the pointer while the pistol is in hand: light within its reach, grey past it.
fn reticle(
    me: Single<(&Inventory, &Controls, &Player), With<Me>>,
    open: Res<crate::inventory_ui::Open>,
    mut marks: Query<(&Reticle, &mut Transform, &mut Visibility)>,
) {
    let (inventory, controls, player) = *me;
    let on = !open.0 && inventory.holds(Kind::Pistol);
    let b = &player.body;
    for (mark, mut t, mut vis) in &mut marks {
        let at = controls
            .pointer
            .filter(|p| on && (p.distance(b.pos) <= RANGE * TILE) == mark.0);
        *vis = if at.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if let Some(at) = at {
            t.translation = at.extend(28.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shot_hits_the_first_body_and_stops_at_walls() {
        let map = crate::map::generate(6);
        let sight = Sight::new(&map);
        // Along the pavement: the nearer of two bodies takes it.
        let from = crate::map::tile_centre(24, 8);
        let bodies = [from + vec2(6.0 * TILE, 0.0), from + vec2(3.0 * TILE, 0.0)];
        assert_eq!(shoot(&sight, &[], from, Vec2::X, &bodies).1, Some(1));
        // Up into the bank's brick front, nobody behind it is hit.
        let wall = crate::map::tile_centre(21, 8);
        let behind = [wall + vec2(0.0, 3.0 * TILE)];
        let (to, hit) = shoot(&sight, &[], wall, Vec2::Y, &behind);
        assert!(hit.is_none() && to.y < wall.y + 1.5 * TILE, "{to}");
    }
}
