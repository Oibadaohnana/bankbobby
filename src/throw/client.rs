use super::*;
use crate::paint;
use crate::player::{Me, Shown};
use crate::render::{WorldMaterials, things_material};
use std::f32::consts::PI;

#[derive(Resource)]
struct CoinMesh(Handle<Mesh>);

/// With coins in hand: the ring of how far they go, and where one would land.
#[derive(Component)]
enum Aim {
    Reach,
    Spot,
}

/// How long ago this coin was seen thrown.
#[derive(Component, Default)]
struct Airborne(f32);

pub fn add(app: &mut App) {
    if crate::drawn(app) {
        app.add_systems(Startup, spawn).add_systems(
            Update,
            (
                aim,
                (dress, show).chain().after(throw),
                offer.after(crate::guard::client::offer),
            )
                .run_if(resource_exists::<Terrain>),
        );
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

/// A coin thrown is drawn.
fn dress(
    coin: Res<CoinMesh>,
    world_materials: Res<WorldMaterials>,
    coins: Query<Entity, Added<Coin>>,
    mut commands: Commands,
) {
    for e in &coins {
        commands.entity(e).insert((
            Airborne::default(),
            Mesh2d(coin.0.clone()),
            MeshMaterial2d(things_material(&world_materials)),
            Transform::default(),
            Visibility::default(),
        ));
    }
}

/// Up and down again as it goes, and down on the floor once it has landed.
fn show(time: Res<Time>, mut coins: Query<(&Coin, &mut Airborne, &mut Transform)>) {
    for (coin, mut air, mut t) in &mut coins {
        air.0 += time.delta_secs();
        let share = if coin.landed {
            1.0
        } else {
            (air.0 / coin.time).min(1.0)
        };
        let up = if coin.landed { 0.0 } else { (PI * share).sin() };
        t.translation = coin
            .from
            .lerp(coin.to, share)
            .extend(if coin.landed { 3.0 } else { 25.0 });
        t.scale = Vec3::splat(1.0 + 0.8 * up);
    }
}

/// The prompt over a coin he could pick up, if nothing else wants E.
fn offer(
    me: Single<&Player, With<Me>>,
    coins: Query<(Entity, &Coin)>,
    mut prompt: ResMut<crate::prompt::Prompt>,
) {
    if prompt.0.is_none()
        && let Some((_, at)) = near(me.body.pos, coins.iter())
    {
        prompt.0 = Some((at + vec2(0.0, 28.0), "Pick up"));
    }
}
