//! Doors swing open, away from whoever comes: pushed by hand within reach
//! (the robber puts his arm out, and back as it shuts behind him), the glass
//! entrance by its sensor. How shut each is goes to the ray tracer, so a shut door stops
//! sight and lamplight. The leaf is drawn as the robber last saw it: in the
//! fog, nobody is seen opening doors.

use crate::WorldPart;
use crate::guard::Guard;
use crate::map::{Door, DoorKind, Map, tile_centre};
use crate::movement::{BODY_MARGIN, TILE};
use crate::player::{Gestures, Player};
use crate::sound::{Clip, Noise};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

#[cfg(feature = "client")]
mod client;

/// A hand-opened door: someone this close to the doorway's line, in front of it.
const REACH: f32 = BODY_MARGIN + 0.5 * TILE;
/// The entrance's sensor: this close to the doorway's middle.
const SENSOR: f32 = 1.6 * TILE;
const OPENING: f32 = 0.15;
const CLOSING: f32 = 0.4;
/// How far off a guard hears the robber at a door, in tiles (crouched, not at all).
const LOUD: f32 = 4.0;

#[derive(Component, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Leaf {
    door: Door,
    tile: usize,
    open: f32,
    /// Which way across the wall it swings, picked as it starts to open.
    side: f32,
    /// Opened by this robber, whose arm goes out to it.
    #[serde(skip)]
    robber: Option<Entity>,
}

/// Per tile, four bytes: how shut its door is (0 open, 255 shut), lying
/// along x, glass, and the tile's `Zone`. What sight, hearing and shots
/// read, and the doors texture is a copy of.
#[derive(Resource)]
pub struct DoorGrid(pub Vec<u8>);

impl DoorGrid {
    pub fn new(map: &Map) -> Self {
        let mut bytes = Vec::with_capacity(map.tiles.len() * 4);
        for y in 0..map.h {
            for x in 0..map.w {
                bytes.extend([0, 0, 0, map.zone(x, y) as u8]);
            }
        }
        for d in map.doors() {
            let i = map.idx(d.x, d.y) * 4;
            bytes[i] = 255;
            bytes[i + 1] = if d.along.x != 0.0 { 255 } else { 0 };
            bytes[i + 2] = if d.kind == DoorKind::Glass { 255 } else { 0 };
        }
        DoorGrid(bytes)
    }
}

pub struct DoorsPlugin;

impl Plugin for DoorsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (swing.run_if(crate::net::offline), shut)
                .chain()
                .run_if(resource_exists::<DoorGrid>),
        );
        #[cfg(feature = "client")]
        client::add(app);
    }
}

pub fn spawn_doors(commands: &mut Commands, map: &Map) {
    for door in map.doors() {
        commands.spawn((
            WorldPart,
            Leaf {
                door,
                tile: map.idx(door.x, door.y),
                open: 0.0,
                side: 1.0,
                robber: None,
            },
        ));
    }
}

fn swing(
    time: Res<Time>,
    guards: Query<&Guard>,
    mut robbers: Query<(Entity, &Player, &mut Gestures)>,
    mut leaves: Query<&mut Leaf>,
    mut noises: MessageWriter<Noise>,
) {
    let walkers: Vec<_> = robbers
        .iter()
        .map(|(e, p, _)| (Some(e), &p.body))
        .chain(guards.iter().map(|g| (None, &g.body)))
        .map(|(e, b)| (e, b.pos, b.speed))
        .collect();
    let dt = time.delta_secs();
    for mut leaf in &mut leaves {
        let d = leaf.door;
        let centre = tile_centre(d.x, d.y);
        let by_hand = d.kind != DoorKind::Glass;
        let opener = walkers.iter().find_map(|&(who, pos, speed)| {
            let off = pos - centre;
            let gap = off.dot(d.across).abs();
            let near = if by_hand {
                gap < REACH && off.dot(d.along).abs() < TILE * 0.5 + BODY_MARGIN
            } else {
                off.length() < SENSOR
            };
            near.then_some((who, off, gap, speed))
        });
        let near = opener.is_some();
        let was = leaf.open;
        if let Some((robber, off, _, _)) = opener
            && was == 0.0
        {
            leaf.side = if off.dot(d.across) > 0.0 { -1.0 } else { 1.0 };
            leaf.robber = robber;
        }
        let (opens, shuts) = (near && was == 0.0, !near && was == 1.0);
        if by_hand
            && (opens || shuts)
            && let Some((_, _, mut gestures)) = leaf.robber.and_then(|r| robbers.get_mut(r).ok())
        {
            gestures.reach(centre);
        }
        let loud = leaf
            .robber
            .and_then(|r| robbers.get(r).ok())
            .is_some_and(|(_, p, _)| !p.body.is_crouching());
        if opens || shuts {
            let clip = if opens {
                Clip::DoorOpen
            } else {
                Clip::DoorClose
            };
            noises.write(Noise {
                clip: Some(clip),
                // On the side it was opened from, clear of its own slab.
                at: centre - d.across * leaf.side * 0.3 * TILE,
                loud: if loud { LOUD } else { 0.0 },
            });
        }
        // Coming at it fast, it is shoved open in time.
        let (goal, rate) = match opener {
            Some((_, _, gap, speed)) => (1.0, OPENING.min((gap / speed.max(1.0)).max(0.05))),
            None => (0.0, CLOSING),
        };
        leaf.open += (goal - was).clamp(-dt / rate, dt / rate);
    }
}

/// How shut each door is, for sight, hearing and shots.
fn shut(leaves: Query<&Leaf, Changed<Leaf>>, mut grid: ResMut<DoorGrid>) {
    for leaf in &leaves {
        grid.0[leaf.tile * 4] = ((1.0 - leaf.open) * 255.0) as u8;
    }
}
