use super::*;
use crate::paint;
use crate::player::{Controls, Me};
use crate::render::{WorldMaterials, things_material};
use crate::sight::Sight;
use std::f32::consts::FRAC_PI_2;

pub fn add(app: &mut App) {
    if crate::drawn(app) {
        app.add_systems(
            Update,
            (dress, show).after(swing).run_if(resource_exists::<Sight>),
        );
    }
}

/// How open a leaf is drawn: as the robber last saw it.
#[derive(Component, Default)]
struct Drawn(f32);

fn dress(
    leaves: Query<(Entity, &Leaf), Added<Leaf>>,
    world_materials: Res<WorldMaterials>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut commands: Commands,
) {
    for (e, leaf) in &leaves {
        let d = leaf.door;
        commands.entity(e).insert((
            Drawn::default(),
            Mesh2d(meshes.add(paint::door_leaf(d.kind))),
            MeshMaterial2d(things_material(&world_materials)),
            Transform::from_translation(d.hinge.extend(5.0))
                .with_rotation(Quat::from_rotation_z(d.along.to_angle())),
        ));
    }
}

/// The doorway on `eye`'s side of the leaf, so the door's own slab is not in
/// the way of seeing (or hearing) it.
fn near_side(d: Door, eye: Vec2) -> Vec2 {
    let centre = tile_centre(d.x, d.y);
    centre + d.across * (eye - centre).dot(d.across).signum() * 0.3 * TILE
}

/// Each leaf drawn as the robber last saw it.
fn show(
    me: Single<(&Player, &Controls), With<Me>>,
    sight: Res<Sight>,
    grid: Res<DoorGrid>,
    mut leaves: Query<(&Leaf, &mut Drawn, &mut Transform)>,
) {
    let (player, controls) = *me;
    let doors = &grid.0[..];
    let b = &player.body;
    for (leaf, mut drawn, mut t) in &mut leaves {
        if drawn.0 == leaf.open {
            continue;
        }
        let d = leaf.door;
        let at = near_side(d, b.pos);
        let reach = sight.robber_reach(b.pos, b.heading, controls.torch, at);
        if sight.seen(b.pos, at, reach, b.is_crouching(), doors) < 0.1 {
            continue;
        }
        drawn.0 = leaf.open;
        let s = drawn.0;
        let a = s * s * (3.0 - 2.0 * s) * FRAC_PI_2;
        let dir = d.along * a.cos() + d.across * leaf.side * a.sin();
        t.rotation = Quat::from_rotation_z(dir.to_angle());
    }
}
