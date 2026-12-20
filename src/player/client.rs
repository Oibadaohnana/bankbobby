use super::*;
use crate::dev::Script;
use crate::guard::Guard;
use crate::inventory::Kind;
use crate::movement::{MARCH_SPEED, approach, wrap_angle};
use crate::paint;
use crate::render::{
    Lamps, ShowZones, WorldMaterial, WorldMaterials, things_material, write_params,
};
use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::window::PrimaryWindow;
use std::f32::consts::{PI, TAU};

/// The robber this machine plays, the one its camera, HUD and keys are his.
#[derive(Component)]
pub struct Me;

/// Where he is drawn, between fixed steps, and how far into a crouch.
#[derive(Component, Default)]
pub struct Shown {
    pub pos: Vec2,
    crouch: f32,
}

/// A hand put out to a door as it opens or shuts: where, how long ago, and
/// the `Gestures::reach` it was.
#[derive(Component, Default)]
pub struct Reach(Option<(Vec2, f32)>, u8);

const REACH_TIME: f32 = 0.4;

/// The two-handed grip aimed at `a`: his right hand on the grip, his left
/// cupped under it.
fn grip(a: f32) -> (Vec2, Vec2) {
    let along = Vec2::from_angle(a);
    let at = along * GRIP;
    (
        at - along.perp() * 1.5,
        at - along * 2.0 + along.perp() * 3.0,
    )
}

/// A swing of the crowbar, how long ago, and the `Gestures::swings` it was.
#[derive(Component, Default)]
pub struct Swing(Option<f32>, u8);

const SWING_TIME: f32 = 0.35;

#[derive(Component, Default)]
pub struct Robber;

#[derive(Component, Clone, Copy)]
pub enum Part {
    Foot(i8),
    Knee(i8),
    Bag,
    Torso,
    Arm(i8),
    Hand(i8),
    Lens,
    /// Drawn while it is in his hands.
    Tool(Kind),
    Head,
    /// The pistol, held out in both hands.
    Gun,
    Streak(i8),
}

pub fn add(app: &mut App) {
    if !crate::drawn(app) {
        return;
    }
    app.add_systems(
        PreUpdate,
        read_controls
            .after(crate::guard::client::order)
            .after(crate::inventory_ui::input),
    )
    .add_systems(
        Update,
        (
            dress.run_if(resource_exists::<Terrain>),
            gestured,
            show,
            animate,
            follow,
            zoom,
        )
            .chain(),
    );
}

/// A robber's picture, and the "!" over him.
fn dress(
    robbers: Query<(Entity, &Player, &Gestures), Added<Player>>,
    world_materials: Res<WorldMaterials>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut commands: Commands,
) {
    for (robber, player, g) in &robbers {
        let at = player.body.pos;
        commands.entity(robber).insert((
            Robber,
            Shown {
                pos: at,
                crouch: 0.0,
            },
            Reach(None, g.reach.0),
            Swing(None, g.swings),
        ));
        picture(
            &mut commands,
            &mut meshes,
            things_material(&world_materials),
            robber,
            at,
        );
    }
}

fn picture(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    material: Handle<WorldMaterial>,
    robber: Entity,
    at: Vec2,
) {
    let p = paint::robber();
    let [foot, knee, arm, glove, crowbar, torch, lens, streak] = [
        p.foot, p.knee, p.arm, p.glove, p.crowbar, p.torch, p.lens, p.streak,
    ]
    .map(|m| Mesh2d(meshes.add(m)));
    let coin = Mesh2d(meshes.add(paint::coin()));
    let pistol = Mesh2d(meshes.add(paint::pistol()));
    let mat = MeshMaterial2d(material);
    commands
        .entity(robber)
        .insert((Transform::from_xyz(at.x, at.y, 10.0), Visibility::default()))
        .with_children(|r| {
            r.spawn((
                Mesh2d(meshes.add(p.shadow)),
                mat.clone(),
                Transform::from_xyz(0.0, 0.0, -0.9),
            ));
            for side in [-1i8, 1] {
                r.spawn((
                    Part::Foot(side),
                    foot.clone(),
                    mat.clone(),
                    Transform::from_xyz(0.0, 8.0 * side as f32, -0.6),
                ));
                r.spawn((
                    Part::Knee(side),
                    knee.clone(),
                    mat.clone(),
                    Transform::from_xyz(0.0, 0.0, -0.3).with_scale(Vec3::ZERO),
                ));
            }
            r.spawn((
                Part::Torso,
                Mesh2d(meshes.add(p.torso)),
                mat.clone(),
                Transform::from_xyz(-1.0, 0.0, 0.0),
            ));
            r.spawn((
                Part::Bag,
                Mesh2d(meshes.add(p.bag)),
                mat.clone(),
                Transform::from_xyz(-13.0, 0.0, 0.2),
            ));
            for side in [-1i8, 1] {
                r.spawn((
                    Part::Hand(side),
                    glove.clone(),
                    mat.clone(),
                    Transform::from_xyz(16.0, 14.0 * side as f32, 0.36),
                ));
                let hand = Transform::from_xyz(15.0, 0.0, 0.05);
                r.spawn((
                    Part::Arm(side),
                    arm.clone(),
                    mat.clone(),
                    Transform::from_xyz(1.0, 14.0 * side as f32, 0.3),
                ))
                .with_children(|a| {
                    if side < 0 {
                        a.spawn((
                            Part::Tool(Kind::Crowbar),
                            crowbar.clone(),
                            mat.clone(),
                            hand.with_rotation(Quat::from_rotation_z(0.35)),
                        ));
                        a.spawn((
                            Part::Tool(Kind::Coin),
                            coin.clone(),
                            mat.clone(),
                            hand.with_translation(vec3(17.0, 0.0, 0.1)),
                        ));
                    } else {
                        a.spawn((
                            Part::Tool(Kind::Flashlight),
                            torch.clone(),
                            mat.clone(),
                            hand.with_rotation(Quat::from_rotation_z(0.42)),
                        ))
                        .with_children(|t| {
                            t.spawn((
                                Part::Lens,
                                lens.clone(),
                                mat.clone(),
                                Transform::from_xyz(0.0, 0.0, 0.01),
                                Visibility::Hidden,
                            ));
                        });
                    }
                });
            }
            r.spawn((
                Part::Gun,
                pistol.clone(),
                mat.clone(),
                Transform::from_xyz(GRIP, 0.0, 0.33),
                Visibility::Hidden,
            ));
            r.spawn((
                Part::Head,
                Mesh2d(meshes.add(p.head)),
                mat.clone(),
                Transform::from_xyz(2.0, 0.0, 0.5),
            ));
            for k in [-1i8, 0, 1] {
                r.spawn((
                    Part::Streak(k),
                    streak.clone(),
                    mat.clone(),
                    Transform::from_xyz(-24.0, 9.0 * k as f32, -0.8),
                    Visibility::Hidden,
                ));
            }
        });
    commands.spawn((
        WorldPart,
        crate::guard::client::Alarm::new(robber),
        Mesh2d(meshes.add(paint::alarm())),
        mat,
        Transform::from_xyz(0.0, 0.0, 30.0),
        Visibility::Hidden,
    ));
}

pub fn read_controls(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    script: Res<Script>,
    window: Query<&Window, With<PrimaryWindow>>,
    camera: Query<(&Camera, &GlobalTransform)>,
    open: Res<crate::inventory_ui::Open>,
    me: Single<(&Shown, &Inventory, &mut Controls), With<Me>>,
) {
    let (shown, inventory, mut controls) = me.into_inner();
    let held = |k: KeyCode, name: &str| keys.pressed(k) || script.held(name);
    let mut d = Vec2::ZERO;
    if held(KeyCode::KeyW, "W") || held(KeyCode::ArrowUp, "Up") {
        d.y += 1.0;
    }
    if held(KeyCode::KeyS, "S") || held(KeyCode::ArrowDown, "Down") {
        d.y -= 1.0;
    }
    if held(KeyCode::KeyA, "A") || held(KeyCode::ArrowLeft, "Left") {
        d.x -= 1.0;
    }
    if held(KeyCode::KeyD, "D") || held(KeyCode::ArrowRight, "Right") {
        d.x += 1.0;
    }
    controls.walk = (d != Vec2::ZERO).then(|| d.y.atan2(d.x));
    controls.sprint = held(KeyCode::ShiftLeft, "Shift") || keys.pressed(KeyCode::ShiftRight);
    if keys.just_pressed(KeyCode::KeyC) || script.pressed("Crouch") {
        controls.crouch = !controls.crouch;
    }
    if controls.sprint && controls.walk.is_some() {
        controls.crouch = false;
    }
    if keys.just_pressed(KeyCode::Space)
        || keys.just_pressed(KeyCode::AltLeft)
        || keys.just_pressed(KeyCode::AltRight)
        || script.pressed("Roll")
    {
        controls.roll = controls.roll.wrapping_add(1);
    }
    if keys.just_pressed(KeyCode::KeyF) || script.pressed("Torch") {
        controls.torch = !controls.torch;
    }
    // Only a flashlight in his hand shines; put away, it goes off.
    controls.torch &= inventory.holds(Kind::Flashlight);
    // The keys and the pointer are the inventory's while it is open.
    let shut = !open.0;
    controls.act = shut && (keys.just_pressed(KeyCode::KeyE) || script.pressed("Use"));
    controls.fire = shut
        && (mouse.just_pressed(MouseButton::Left)
            || ["Fire", "Smash", "Throw"].iter().any(|s| script.pressed(s)));
    controls.reload = shut && (keys.just_pressed(KeyCode::KeyR) || script.pressed("Reload"));
    if open.0 {
        return;
    }
    if let Some(aim) = script.aim {
        controls.aim = aim;
        return;
    }
    let (Ok(window), Ok((camera, at))) = (window.single(), camera.single()) else {
        return;
    };
    controls.pointer = window
        .cursor_position()
        .and_then(|c| camera.viewport_to_world_2d(at, c).ok());
    if let Some(world) = controls.pointer {
        let off = world - shown.pos;
        if off.length() > 1.0 {
            controls.aim = off.y.atan2(off.x);
        }
    }
}

/// What the others do, as the server tells it: their flashlights and aim,
/// and every robber's swings and reaches, each played once.
#[allow(clippy::type_complexity)]
fn gestured(
    mut robbers: Query<
        (&Gestures, &mut Controls, &mut Swing, &mut Reach, Has<Me>),
        Changed<Gestures>,
    >,
) {
    for (g, mut c, mut swing, mut reach, me) in &mut robbers {
        if !me {
            (c.torch, c.pointer) = (g.torch, g.pointer);
        }
        if swing.1 != g.swings {
            *swing = Swing(Some(0.0), g.swings);
        }
        if reach.1 != g.reach.0 {
            *reach = Reach(Some((g.reach.1, 0.0)), g.reach.0);
        }
    }
}

fn show(time: Res<Time<Fixed>>, mut robbers: Query<(&Player, &mut Shown)>) {
    for (player, mut shown) in &mut robbers {
        let b = &player.body;
        shown.pos = if b.pos.distance(b.was) > 52.0 {
            b.pos
        } else {
            b.was + (b.pos - b.was) * time.overstep_fraction()
        };
    }
}

#[allow(clippy::type_complexity)]
fn animate(
    time: Res<Time>,
    mut robbers: Query<
        (
            Entity,
            &Player,
            &Controls,
            &Inventory,
            &mut Shown,
            &mut Reach,
            &mut Swing,
            &mut Transform,
        ),
        Without<Part>,
    >,
    children: Query<&Children>,
    mut parts: Query<(&Part, &mut Transform, &mut Visibility), Without<Robber>>,
) {
    for (robber, player, controls, inventory, mut shown, mut reach, mut strike, mut t) in
        &mut robbers
    {
        let b = &player.body;
        let rolling = b.roll_share();
        reach.0 = reach.0.map(|(at, age)| (at, age + time.delta_secs()));
        reach.0 = reach
            .0
            .filter(|&(_, age)| age < REACH_TIME && rolling.is_none());
        strike.0 = strike
            .0
            .map(|age| age + time.delta_secs())
            .filter(|&age| age < SWING_TIME && rolling.is_none());
        // The arm on the door's side turns to it and stretches, and back.
        let push = reach.0.map(|(at, age)| {
            let rel = wrap_angle((at - shown.pos).to_angle() - b.heading);
            (rel, (PI * age / REACH_TIME).sin())
        });
        t.translation = shown.pos.extend(10.0);
        t.rotation = Quat::from_rotation_z(b.heading);
        let down = if b.is_crouching() { 1.0 } else { 0.0 };
        shown.crouch += (down - shown.crouch) * approach(14.0, time.delta_secs());
        // A roll tucks into the crouch pose, quickly, and back out at the end.
        let tuck = rolling.map_or(0.0, |s| ((PI * s).sin() * 2.0).min(1.0));
        let c = shown.crouch.max(tuck);
        // Crouched from above: folded forward, knees out in front, a kneeling stance.
        let m = |stand: f32, low: f32| stand + (low - stand) * c;
        t.scale = Vec3::splat(m(1.0, 0.92) * (1.0 - 0.12 * tuck));
        // Rolling, every part turns head over heels about the axis across the
        // body: a part `up` above the middle goes forward, under, and back over
        // the top. Draw order follows height.
        let (sin, cos) = rolling.map_or((0.0, 1.0), |s| (s * TAU).sin_cos());
        let flip = |pt: &mut Transform, x: f32, up: f32, z: f32| {
            pt.translation.x = x * cos + up * sin;
            pt.translation.z = if rolling.is_some() {
                (up * cos - x * sin) * 0.03
            } else {
                z
            };
        };

        let sprint = b.is_sprinting();
        // The pistol in hand (not mid-roll): at the pointer, or ahead.
        let aim = (inventory.holds(Kind::Pistol) && rolling.is_none()).then(|| {
            controls.pointer.map_or(0.0, |p| {
                aim_at(Vec2::from_angle(-b.heading).rotate(p - shown.pos))
            })
        });
        let pace = if rolling.is_some() {
            0.0
        } else {
            (b.speed / MARCH_SPEED).clamp(0.0, 1.0)
        };
        let s = b.stride.sin();
        let reach = if sprint { 15.0 } else { 9.5 };
        let clock = time.elapsed_secs();
        for d in children.iter_descendants(robber) {
            let Ok((part, mut pt, mut vis)) = parts.get_mut(d) else {
                continue;
            };
            match *part {
                Part::Foot(side) => {
                    let sd = side as f32;
                    let shuffle = s * sd * 4.0 * pace;
                    flip(
                        &mut pt,
                        m(s * sd * reach * pace, -1.0 - 9.0 * sd + shuffle),
                        -14.0,
                        -0.6,
                    );
                    pt.translation.y = m(8.0, 10.0) * sd;
                }
                Part::Knee(side) => {
                    let sd = side as f32;
                    flip(&mut pt, m(4.0, 23.0) + s * sd * 2.0 * pace, 0.0, -0.3);
                    pt.translation.y = 7.5 * sd;
                    pt.scale = Vec3::splat(c);
                }
                Part::Arm(side) | Part::Hand(side) => {
                    let sd = side as f32;
                    let swing = if sprint { 0.55 } else { m(0.14, 0.05) };
                    let mut a = m(-0.42, -0.2) * sd - s * sd * swing * pace;
                    let mut x = if sprint {
                        1.0 - s * sd * 3.0
                    } else {
                        m(1.0, 6.0)
                    };
                    let mut k = 0.0;
                    if let Some((rel, kk)) = push.filter(|&(rel, _)| (rel > 0.0) == (sd > 0.0)) {
                        a += (rel.clamp(-2.4, 2.4) - a) * kk;
                        x += 5.0 * kk;
                        k = kk;
                    }
                    if aim.is_some() {
                        x = 3.0;
                    }
                    // The crowbar's swing: out to his side, then hard across.
                    if let Some(age) = strike.0
                        && side < 0
                    {
                        let t = age / SWING_TIME;
                        a += sd * (TAU * t).sin() * 1.1;
                        x += 4.0 * (PI * t).sin();
                    }
                    let shoulder = vec2(x, m(14.0, 13.0) * sd);
                    let out = shoulder + Vec2::from_angle(a) * 15.0;
                    // An empty hand hangs by his hip, swung against his step (on
                    // his knee, crouched), unless it goes out to a door.
                    let held = if side < 0 {
                        [Kind::Crowbar, Kind::Coin, Kind::Pistol]
                            .iter()
                            .any(|&k| inventory.holds(k))
                    } else {
                        inventory.holds(Kind::Flashlight)
                    };
                    let hand = if held {
                        out
                    } else {
                        let pump = if sprint { 10.0 } else { 6.0 };
                        let hang = vec2(m(-2.0 - s * sd * pump * pace, 19.0), m(19.5, 9.5) * sd);
                        hang.lerp(out, k)
                    };
                    // The pistol held out in both hands.
                    let hand = aim.map_or(hand, |a| {
                        let (right, left) = grip(a);
                        if side < 0 { right } else { left }
                    });
                    // Head over heels, as `flip` turns the rest.
                    let fx = |v: f32| v * cos + 8.0 * sin;
                    let z = if rolling.is_some() {
                        (8.0 * cos - shoulder.x * sin) * 0.03
                    } else {
                        0.3
                    };
                    if matches!(*part, Part::Hand(_)) {
                        pt.translation = vec3(fx(hand.x), hand.y, z + 0.06);
                    } else {
                        let d = vec2(fx(hand.x) - fx(shoulder.x), hand.y - shoulder.y);
                        pt.translation = vec3(fx(shoulder.x), shoulder.y, z);
                        pt.rotation = Quat::from_rotation_z(d.to_angle());
                        pt.scale.x = d.length() / 15.0;
                    }
                }
                Part::Torso => {
                    pt.rotation = Quat::from_rotation_z(0.07 * s * pace);
                    flip(&mut pt, m(-1.0, 3.0), 2.0, 0.0);
                    // Mid-roll it shows its back or chest, longer than the shoulders.
                    let long = cos.abs() + 1.7 * sin.abs();
                    pt.scale = vec3(m(1.0, 1.25) * long, m(1.0, 0.85), 1.0);
                }
                Part::Bag => {
                    let bob = 1.0 + 0.04 * (2.0 * b.stride).sin() * pace;
                    pt.scale = Vec3::new(bob, 1.0 / bob, 1.0) * m(1.0, 0.92);
                    pt.rotation = Quat::from_rotation_z(-0.1 * s * pace);
                    flip(&mut pt, m(-13.0, -6.0), 6.0, 0.2);
                }
                Part::Gun => {
                    *vis = if aim.is_some() {
                        Visibility::Inherited
                    } else {
                        Visibility::Hidden
                    };
                    if let Some(a) = aim {
                        pt.translation = (Vec2::from_angle(a) * GRIP).extend(0.33);
                        pt.rotation = Quat::from_rotation_z(a);
                    }
                }
                Part::Head => {
                    let x = if sprint { 4.5 } else { m(2.0, 11.0) };
                    flip(&mut pt, x, 16.0, 0.5);
                    pt.scale = Vec3::splat(m(1.0, 0.9));
                }
                Part::Streak(k) => {
                    *vis = if sprint && rolling.is_none() {
                        Visibility::Inherited
                    } else {
                        Visibility::Hidden
                    };
                    let flicker = 0.6 + 0.4 * ((clock * 30.0 + k as f32 * 2.1).sin() * 0.5 + 0.5);
                    pt.scale = Vec3::new(flicker * (1.0 + 0.4 * (k as f32).abs()), 1.0, 1.0);
                }
                Part::Tool(kind) => {
                    *vis = if inventory.holds(kind) {
                        Visibility::Inherited
                    } else {
                        Visibility::Hidden
                    };
                }
                Part::Lens => {
                    *vis = if controls.torch {
                        Visibility::Inherited
                    } else {
                        Visibility::Hidden
                    };
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn follow(
    me: Single<(&Shown, &Player, &Controls), With<Me>>,
    zones: Res<ShowZones>,
    guards: Query<&Guard>,
    time: Res<Time<Fixed>>,
    mut camera: Query<&mut Transform, (With<Camera2d>, Without<Robber>)>,
    world_materials: Res<WorldMaterials>,
    lamps: Res<Lamps>,
    mut materials: ResMut<Assets<WorldMaterial>>,
) {
    let (shown, player, controls) = *me;
    if let Ok(mut c) = camera.single_mut() {
        c.translation.x = shown.pos.x;
        c.translation.y = shown.pos.y;
    }
    write_params(
        shown.pos,
        player.body.heading,
        controls.torch,
        player.body.is_crouching(),
        zones.0,
        guards
            .iter()
            .next()
            .map_or(Vec4::ZERO, |g| g.view(time.overstep_fraction())),
        &world_materials,
        &lamps,
        &mut materials,
    );
}

fn zoom(
    mut wheel: MessageReader<MouseWheel>,
    mut projection: Query<&mut Projection, With<Camera2d>>,
    mut goal: Local<Option<f32>>,
    time: Res<Time>,
) {
    let Ok(mut projection) = projection.single_mut() else {
        return;
    };
    let Projection::Orthographic(ortho) = &mut *projection else {
        return;
    };
    // Zoomed out at most to 12.5 tiles above and below the robber.
    let most = match ortho.area.height() {
        h if h > 0.0 => ortho.scale * 25.0 * TILE / h,
        _ => f32::MAX,
    };
    let goal = goal.get_or_insert(ortho.scale);
    for e in wheel.read() {
        let notches = match e.unit {
            MouseScrollUnit::Line => e.y,
            MouseScrollUnit::Pixel => e.y / 40.0,
        };
        *goal *= 0.88f32.powf(notches);
    }
    *goal = goal.clamp(0.45f32.min(most), most);
    ortho.scale += (*goal - ortho.scale) * approach(14.0, time.delta_secs());
}
