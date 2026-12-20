use crate::WorldPart;
use crate::guard::{Guard, Spotted, knocked_near};
use crate::guns::Gunplay;
use crate::inventory::{Inventory, Op};
use crate::movement::{Aabb, BODY_MARGIN, Body, STEP, Solids, Steer, TILE};
use bevy::prelude::*;
use lightyear::prelude::Interpolated;
use serde::{Deserialize, Serialize};

#[cfg(feature = "client")]
pub mod client;
#[cfg(feature = "client")]
pub use client::{Me, Shown};

/// What the bank's furniture and walls are to anyone on foot; rebuilt as
/// windows are smashed.
#[derive(Resource)]
pub struct Terrain {
    pub solids: Solids,
    /// The half-height props' bodies.
    pub cover: Vec<Aabb>,
    /// The thickets he can hide in.
    pub hideouts: Vec<Aabb>,
}

/// A robber, with his `Controls`, `Inventory`, `Gunplay` and `Gestures`.
#[derive(Component, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[require(Controls, Inventory, Gunplay, Spotted, Gestures, Ops)]
pub struct Player {
    pub body: Body,
    /// He knocked a guard out this frame.
    pub struck: bool,
    /// `Controls::roll` as far as his steps have taken it.
    pub rolls: u8,
}

impl Player {
    /// The thicket he is in.
    pub fn hideout(&self, t: &Terrain) -> Option<Aabb> {
        t.hideouts
            .iter()
            .copied()
            .find(|h| h.contains(self.body.pos))
    }

    pub fn in_cover(&self, t: &Terrain) -> bool {
        self.body.is_crouching()
            && t.cover
                .iter()
                .any(|c| c.expand(BODY_MARGIN + TILE * 0.5).contains(self.body.pos))
    }
}

#[derive(Component, Default)]
pub struct Controls {
    pub walk: Option<f32>,
    pub aim: f32,
    pub sprint: bool,
    /// Rolls asked for so far: one more starts one.
    pub roll: u8,
    pub torch: bool,
    pub crouch: bool,
    /// The pointer in the world, while it is in the window.
    pub pointer: Option<Vec2>,
    /// This frame: E (knock out, pick up), a left click (uses what is in
    /// hand), R (reload). Whatever acts on one may clear it.
    pub act: bool,
    pub fire: bool,
    pub reload: bool,
    /// A quick slot's key (0–3): what it binds goes into his hands, or away.
    pub slot: Option<usize>,
}

/// What everyone sees a robber do besides walk: his flashlight on, where
/// he points, and how many times he has swung his arm (the crowbar, a
/// coin) or put it out to a door or a guard (and to where), counted so
/// that each is played once, wherever it is drawn.
#[derive(Component, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Gestures {
    pub torch: bool,
    pub pointer: Option<Vec2>,
    pub swings: u8,
    pub reach: (u8, Vec2),
}

impl Gestures {
    pub fn swing(&mut self) {
        self.swings = self.swings.wrapping_add(1);
    }

    pub fn reach(&mut self, at: Vec2) {
        self.reach = (self.reach.0.wrapping_add(1), at);
    }
}

/// Changes to his things asked for and not yet made.
#[derive(Component, Default)]
pub struct Ops(pub Vec<Op>);

/// The pistol held in both hands this far out from his chest, its barrel
/// this long, swung onto the pointer within `AIM_ACROSS` of his facing
/// (bims').
const GRIP: f32 = 20.0;
const GUN_LENGTH: f32 = 16.0;
const AIM_ACROSS: f32 = 1.15;

/// The aim's angle in his frame, the pointer `off` him in his frame.
fn aim_at(off: Vec2) -> f32 {
    off.to_angle().clamp(-AIM_ACROSS, AIM_ACROSS)
}

/// Where a shot leaves his pistol and which way, at `pos` facing `heading`:
/// the grip is on the line from his chest to the pointer, and the barrel
/// runs on along it.
pub fn gun_line(pos: Vec2, heading: f32, pointer: Vec2) -> (Vec2, Vec2) {
    let turn = Vec2::from_angle(heading);
    let along = Vec2::from_angle(aim_at(Vec2::from_angle(-heading).rotate(pointer - pos)));
    (
        pos + turn.rotate(along * (GRIP + GUN_LENGTH)),
        turn.rotate(along),
    )
}

pub struct PlayerPlugin;

impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Time::<Fixed>::from_seconds(STEP as f64))
            .add_systems(FixedUpdate, step.run_if(resource_exists::<Terrain>))
            .add_systems(
                Update,
                (quick, rearrange, gesture).run_if(crate::net::offline),
            )
            .add_systems(PostUpdate, settle);
        #[cfg(feature = "client")]
        client::add(app);
    }
}

pub fn spawn_robber(commands: &mut Commands, at: Vec2) -> Entity {
    commands
        .spawn((
            WorldPart,
            Player {
                body: Body::new(at, std::f32::consts::FRAC_PI_2),
                struck: false,
                rolls: 0,
            },
        ))
        .id()
}

/// Robbers stepped here: not those a client only shows as the server sends
/// them. Online, a client's own robber is stepped again as it rolls back,
/// so this keeps to `Player`, `Controls` and `Terrain`.
pub fn step(
    terrain: Res<Terrain>,
    mut robbers: Query<(&mut Player, &Controls), Without<Interpolated>>,
) {
    for (mut player, controls) in &mut robbers {
        let thick = player.hideout(&terrain).is_some();
        player.body.set_steer(Steer {
            walk: controls.walk,
            aim: controls.aim,
            sprint: controls.sprint,
            crouch: controls.crouch,
            thick,
        });
        if controls.roll != player.rolls {
            player.rolls = controls.roll;
            player.body.start_roll();
        }
        player.body.update(STEP, &terrain.solids);
    }
}

/// A quick slot's key takes its item into his hands or puts it away.
fn quick(mut robbers: Query<(&Controls, &mut Inventory)>) {
    for (controls, mut inventory) in &mut robbers {
        if let Some(i) = controls.slot {
            inventory.quick(i);
        }
    }
}

/// What he asked of his things (and a knocked-out guard's pockets) is done.
fn rearrange(
    mut robbers: Query<(&Player, &mut Inventory, &mut Ops)>,
    mut guards: Query<(Entity, &mut Guard)>,
) {
    for (player, mut inventory, mut ops) in &mut robbers {
        for op in ops.0.drain(..) {
            let near = knocked_near(player.body.pos, guards.iter());
            let mut guard = near.and_then(|e| guards.get_mut(e).ok());
            inventory.apply(&op, guard.as_mut().map(|(_, g)| &mut g.pockets));
        }
    }
}

/// His flashlight and pointer, for everyone to see.
fn gesture(mut robbers: Query<(&Controls, &mut Gestures)>) {
    for (c, mut g) in &mut robbers {
        if (g.torch, g.pointer) != (c.torch, c.pointer) {
            (g.torch, g.pointer) = (c.torch, c.pointer);
        }
    }
}

/// This frame's presses have been acted on, or not at all.
fn settle(mut robbers: Query<&mut Controls>) {
    for mut c in &mut robbers {
        (c.act, c.fire, c.reload, c.slot) = (false, false, false, None);
    }
}
