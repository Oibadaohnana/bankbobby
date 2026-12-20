use super::*;
use crate::paint::{self, hex};
use crate::player::Me;

pub fn add(app: &mut App) {
    if crate::drawn(app) {
        app.add_systems(Startup, spawn)
            .add_systems(Update, (tracers, fade, reticle).after(guard_guns));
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
