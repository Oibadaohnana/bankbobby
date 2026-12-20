use super::*;
use crate::movement::MARCH_SPEED;
use crate::paint;
use crate::player::{Me, Shown};
use crate::render::{WorldMaterial, WorldMaterials, ghost_material, things_material};
use bevy::window::PrimaryWindow;

/// His left shoulder in his own frame (the right is mirrored).
const SHOULDER: Vec2 = vec2(1.0, 14.5);

#[derive(Component, Clone, Copy)]
enum Limb {
    Foot(i8),
    Hand(i8),
    Arm(i8),
    Torso,
    Head,
    /// His pistol, in his left hand while it is out.
    Gun,
}

/// The "Zz" over this guard while he is knocked out.
#[derive(Component)]
struct Asleep(Entity);

/// The "!" over a robber a guard sees.
#[derive(Component)]
pub struct Alarm {
    robber: Entity,
    since: f32,
}

impl Alarm {
    pub fn new(robber: Entity) -> Self {
        Alarm { robber, since: 0.0 }
    }
}

/// The robber where this guard last saw him, facing the way he went.
#[derive(Component)]
struct Ghost(Entity);

/// The "?" where this guard heard something.
#[derive(Component)]
struct Puzzled(Entity);

/// T was pressed: the next left click sends the guard there.
#[derive(Resource, Default)]
pub struct Order(pub bool);

pub fn add(app: &mut App, ready: impl SystemCondition<()> + Clone) {
    app.init_resource::<Order>();
    if !crate::drawn(app) {
        return;
    }
    app.add_systems(
        PreUpdate,
        order
            .after(bevy::input::InputSystems)
            .run_if(resource_exists::<Walkable>),
    )
    .add_systems(
        Update,
        (dress, offer, show, alarm, ghost, puzzled, asleep)
            .chain()
            .after(detect)
            .run_if(ready),
    );
}

/// A guard's picture, the robber's ghost where he last saw him, his "Zz"
/// and his "?".
fn dress(
    guards: Query<(Entity, &Guard), Added<Guard>>,
    world_materials: Res<WorldMaterials>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut commands: Commands,
) {
    for (guard, g) in &guards {
        picture(
            &mut commands,
            &mut meshes,
            things_material(&world_materials),
            ghost_material(&world_materials),
            guard,
            g.body.pos,
        );
    }
}

fn picture(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    material: Handle<WorldMaterial>,
    ghost: Handle<WorldMaterial>,
    guard: Entity,
    at: Vec2,
) {
    let p = paint::guard();
    let [foot, arm, glove] = [p.foot, p.arm, p.glove].map(|m| Mesh2d(meshes.add(m)));
    let mat = MeshMaterial2d(material);
    commands
        .entity(guard)
        .insert((
            Transform::from_translation(at.extend(9.0)),
            Visibility::default(),
        ))
        .with_children(|g| {
            g.spawn((
                Mesh2d(meshes.add(p.shadow)),
                mat.clone(),
                Transform::from_xyz(0.0, 0.0, -0.9),
            ));
            for side in [-1i8, 1] {
                let sd = side as f32;
                g.spawn((
                    Limb::Foot(side),
                    foot.clone(),
                    mat.clone(),
                    Transform::from_xyz(0.0, 8.0 * sd, -0.6),
                ));
                g.spawn((
                    Limb::Arm(side),
                    arm.clone(),
                    mat.clone(),
                    Transform::from_translation((SHOULDER * vec2(1.0, sd)).extend(0.3)),
                ));
                g.spawn((
                    Limb::Hand(side),
                    glove.clone(),
                    mat.clone(),
                    Transform::from_xyz(0.0, 0.0, 0.35),
                ));
            }
            g.spawn((
                Limb::Gun,
                Mesh2d(meshes.add(paint::pistol())),
                mat.clone(),
                Transform::from_xyz(0.0, 0.0, 0.34),
                Visibility::Hidden,
            ));
            g.spawn((
                Limb::Torso,
                Mesh2d(meshes.add(p.torso)),
                mat.clone(),
                Transform::from_xyz(-1.0, 0.0, 0.0),
            ));
            g.spawn((
                Limb::Head,
                Mesh2d(meshes.add(p.head)),
                mat.clone(),
                Transform::from_xyz(2.0, 0.0, 0.5),
            ));
        });
    // The robber standing, without his tools.
    let r = paint::robber();
    let parts = [
        (r.foot.clone(), vec3(0.0, -8.0, -0.6), 0.0),
        (r.foot, vec3(0.0, 8.0, -0.6), 0.0),
        (r.bag, vec3(-13.0, 0.0, 0.2), 0.0),
        (r.torso, vec3(-1.0, 0.0, 0.0), 0.0),
        (r.arm.clone(), vec3(1.0, -14.0, 0.3), 0.42),
        (r.arm, vec3(1.0, 14.0, 0.3), -0.42),
        (r.head, vec3(2.0, 0.0, 0.5), 0.0),
    ];
    commands
        .spawn((
            WorldPart,
            Ghost(guard),
            Transform::default(),
            Visibility::Hidden,
        ))
        .with_children(|g| {
            for (mesh, at, turn) in parts {
                g.spawn((
                    Mesh2d(meshes.add(mesh)),
                    MeshMaterial2d(ghost.clone()),
                    Transform::from_translation(at).with_rotation(Quat::from_rotation_z(turn)),
                ));
            }
        });
    commands.spawn((
        WorldPart,
        Asleep(guard),
        Mesh2d(meshes.add(paint::snore())),
        mat.clone(),
        Transform::from_xyz(0.0, 0.0, 29.0),
        Visibility::Hidden,
    ));
    commands.spawn((
        WorldPart,
        Puzzled(guard),
        Mesh2d(meshes.add(paint::question())),
        mat.clone(),
        Transform::from_xyz(0.0, 0.0, 29.0),
        Visibility::Hidden,
    ));
}

impl Guard {
    /// Where a glove is in his frame: hanging under his shoulder (the right on
    /// his holster), swung against his feet; seeing the robber, the left
    /// points at him; his pistol out, both on it.
    fn hand(&self, side: i8) -> Vec2 {
        let sd = side as f32;
        let b = &self.body;
        let s = b.stride.sin() * (b.speed / MARCH_SPEED).clamp(0.0, 1.0);
        let hang = vec2(3.0 - 5.0 * s * sd, 18.5 * sd);
        let up = if side > 0 {
            hang.lerp(vec2(17.0, 7.0), self.point)
        } else {
            hang
        };
        // His pistol out, both hands on it at arm's length ahead.
        let held = if side < 0 {
            vec2(GRIP, -1.5)
        } else {
            vec2(GRIP - 2.0, 3.0)
        };
        let up = up.lerp(held, (self.gun / 0.25).min(1.0));
        // Down, his arms lie flung out.
        up.lerp(vec2(7.0, 25.0 * sd), self.fall)
    }
}

#[allow(clippy::too_many_arguments)]
pub fn order(
    keys: Res<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    window: Query<&Window, With<PrimaryWindow>>,
    camera: Query<(&Camera, &GlobalTransform)>,
    walkable: Res<Walkable>,
    open: Res<crate::inventory_ui::Open>,
    mut armed: ResMut<Order>,
    mut guards: Query<&mut Guard>,
) {
    if keys.just_pressed(KeyCode::KeyT) {
        armed.0 = !armed.0;
    }
    if !armed.0 || open.0 || !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    // The click is the order's, not the crowbar's.
    mouse.clear_just_pressed(MouseButton::Left);
    let (Ok(window), Ok((camera, at))) = (window.single(), camera.single()) else {
        return;
    };
    let Some(to) = window
        .cursor_position()
        .and_then(|c| camera.viewport_to_world_2d(at, c).ok())
    else {
        return;
    };
    armed.0 = false;
    for mut g in &mut guards {
        g.path = walkable.path(g.body.pos, to);
        g.last_seen = None;
    }
}

fn show(
    fixed: Res<Time<Fixed>>,
    mut roots: Query<(&Guard, &mut Transform)>,
    mut limbs: Query<(&Limb, &ChildOf, &mut Transform, &mut Visibility), Without<Guard>>,
) {
    for (g, mut t) in &mut roots {
        let b = &g.body;
        t.translation = b.was.lerp(b.pos, fixed.overstep_fraction()).extend(9.0);
        t.rotation = Quat::from_rotation_z(b.heading);
    }
    for (limb, parent, mut t, mut vis) in &mut limbs {
        let Ok((g, _)) = roots.get(parent.parent()) else {
            continue;
        };
        let b = &g.body;
        let s = b.stride.sin() * (b.speed / MARCH_SPEED).clamp(0.0, 1.0);
        // Down, he lies on his back: head past his shoulders, legs out behind.
        let k = g.fall;
        match *limb {
            Limb::Foot(side) => {
                let sd = side as f32;
                let at = vec2(s * sd * 9.5, 8.0 * sd).lerp(vec2(-25.0, 7.0 * sd), k);
                t.translation = at.extend(t.translation.z);
            }
            Limb::Torso => t.scale.x = 1.0 + 0.2 * k,
            Limb::Head => t.translation.x = 2.0 + 15.0 * k,
            Limb::Gun => {
                *vis = if g.gun > 0.0 {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
                t.translation = vec2(GRIP, 0.0).extend(t.translation.z);
            }
            Limb::Hand(side) => {
                let at = g.hand(side);
                t.translation = at.extend(t.translation.z);
            }
            // The sleeve, from the shoulder to the glove.
            Limb::Arm(side) => {
                let d = g.hand(side) - SHOULDER * vec2(1.0, side as f32);
                t.rotation = Quat::from_rotation_z(d.to_angle());
                t.scale.x = (d.length() - 1.5).max(0.0) / 9.0;
            }
        }
    }
}

fn alarm(
    time: Res<Time>,
    robbers: Query<(&Spotted, &Shown)>,
    mut marks: Query<(&mut Alarm, &mut Transform, &mut Visibility)>,
) {
    for (mut mark, mut t, mut vis) in &mut marks {
        let Ok((spotted, shown)) = robbers.get(mark.robber) else {
            continue;
        };
        mark.since = if spotted.0 {
            mark.since + time.delta_secs()
        } else {
            0.0
        };
        *vis = if spotted.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        // It pops up, a little too big at first.
        let pop = 1.0 - (-12.0 * mark.since).exp() * (20.0 * mark.since).cos();
        t.translation = (shown.pos + vec2(0.0, 36.0)).extend(30.0);
        t.scale = Vec3::splat(pop);
    }
}

fn ghost(guards: Query<&Guard>, mut ghosts: Query<(&Ghost, &mut Transform, &mut Visibility)>) {
    for (ghost, mut t, mut vis) in &mut ghosts {
        let last = guards
            .get(ghost.0)
            .ok()
            .filter(|g| g.unseen >= TRACK)
            .and_then(|g| g.last_seen);
        *vis = if last.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if let Some((at, heading)) = last {
            t.translation = at.extend(8.0);
            t.rotation = Quat::from_rotation_z(heading);
        }
    }
}

/// The prompt, on the far side of a guard he could knock out.
pub fn offer(
    me: Single<(Entity, &Player), With<Me>>,
    guards: Query<&Guard>,
    mut prompt: ResMut<crate::prompt::Prompt>,
) {
    let (robber, player) = *me;
    let pos = player.body.pos;
    if let Some(g) = guards.iter().find(|g| behind(robber, pos, g))
        && !player.body.is_rolling()
    {
        let at = g.body.pos + (g.body.pos - pos).normalize_or_zero() * 40.0;
        prompt.0 = Some((at, "Knock out"));
    }
}

fn asleep(
    time: Res<Time>,
    guards: Query<&Guard>,
    mut marks: Query<(&Asleep, &mut Transform, &mut Visibility)>,
) {
    for (mark, mut t, mut vis) in &mut marks {
        // Asleep, not down for good.
        let out = guards
            .get(mark.0)
            .ok()
            .filter(|g| g.out > 0.0 && g.out.is_finite());
        *vis = if out.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if let Some(g) = out {
            let drift = (time.elapsed_secs() * 1.5).sin();
            t.translation = (g.body.pos + vec2(10.0 + 3.0 * drift, 30.0)).extend(29.0);
        }
    }
}

fn puzzled(
    time: Res<Time>,
    guards: Query<&Guard>,
    mut marks: Query<(&Puzzled, &mut Transform, &mut Visibility)>,
) {
    for (mark, mut t, mut vis) in &mut marks {
        let at = guards.get(mark.0).ok().and_then(|g| g.heard);
        *vis = if at.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if let Some(at) = at {
            let bob = 3.0 * (time.elapsed_secs() * 4.0).sin();
            t.translation = (at + vec2(0.0, bob)).extend(29.0);
        }
    }
}
