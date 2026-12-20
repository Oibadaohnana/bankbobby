//! A guard: sent walking with T and a left click, and watching for the robber
//! with the robber's own sight, two tiles shorter where it is lit. Seeing
//! him, he gives chase; losing him, he runs to where he last saw him, which
//! a ghost of the robber marks. Hearing something, he goes to look, and a
//! "?" marks the spot. Come at from behind, E knocks him out for a while.
//! Where the robber may be (`Role::allowed`), he is let be, unless a guard
//! sees him do something suspicious.

use crate::doors::DoorGrid;
use crate::guns::{Gunplay, armed};
use crate::hearing::feet;
use crate::inventory::Inventory;
use crate::map::{Map, RoomKind, Zone, tile_centre, tile_of};
use crate::movement::Aabb;
use crate::movement::{BODY_MARGIN, Body, STEP, Solids, Steer, TILE, approach};
use crate::player::{Controls, Gestures, Player, Terrain};
use crate::sight::{DARK, Sight, VIEW, smoothstep};
use crate::sound::{Clip, Noise};
use crate::{WorldPart, dev};
use bevy::ecs::entity::MapEntities;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};

#[cfg(feature = "client")]
pub mod client;

// Both also in world.wgsl.
const GUARD_VIEW: f32 = VIEW - 2.0;
/// Half his cone of sight, softened by 0.05 rad either side.
const CONE: f32 = FRAC_PI_4;
/// Chasing, he stops this close to the robber.
const CATCH: f32 = 2.0 * BODY_MARGIN;
/// Standing, he looks this far either way of where he stopped, and back, in so many seconds.
const LOOK_ABOUT: f32 = 10.0 * PI / 180.0;
const LOOK_PERIOD: f32 = 5.0;
/// Losing the robber, he goes on this many tiles past where he last saw him,
/// and there sweeps this far either way of where he went, once, before standing.
const FOLLOW_ON: i32 = 2;
const SEARCH: f32 = FRAC_PI_2;
/// Out of his sight, the robber's whereabouts stay known to him this long.
const TRACK: f32 = 1.0;
/// Knocked out, he lies this many seconds; the robber must be this close,
/// behind him.
const KNOCKED: f32 = 30.0;
const KNOCK_REACH: f32 = 1.3 * TILE;
/// A guard knocked out this close shows his pockets.
const NEAR: f32 = 1.6 * TILE;
/// His pistol's grip, held out in both hands, in his own frame.
const GRIP: f32 = 20.0;

// Employees and the chief are still to come.
#[allow(dead_code)]
#[derive(Clone, Copy)]
pub enum Role {
    Public,
    Employee,
    Guard,
    Chief,
}

impl Role {
    pub fn allowed(self, zone: Zone) -> bool {
        match self {
            Role::Public => zone == Zone::Public,
            Role::Employee => zone <= Zone::Staff,
            Role::Guard | Role::Chief => true,
        }
    }
}

pub const ROBBER: Role = Role::Public;

/// What gives a robber away wherever he is: knocking a guard out, or
/// being armed (`guns::armed`).
fn suspicious(p: &Player, armed: bool) -> bool {
    armed || p.struck
}

#[derive(Component, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Guard {
    pub body: Body,
    /// Tile centres to walk through, the next last.
    #[serde(skip)]
    path: Vec<Vec2>,
    /// He sees `target`, the robber he is after.
    pub sees: bool,
    pub target: Option<Entity>,
    /// Robbers he saw do something suspicious: after them in any zone,
    /// until he loses the one he is after (has no `last_seen` left).
    #[serde(skip)]
    wary: Vec<Entity>,
    /// Where the robber was and which way he was going when last known,
    /// until the guard gets there, and how long since he saw him.
    last_seen: Option<(Vec2, f32)>,
    unseen: f32,
    /// What he heard and goes to look at.
    heard: Option<Vec2>,
    /// Which way he faced as he stopped, how long he has stood, and how far
    /// his first look round goes.
    rest: f32,
    idle: f32,
    sweep: f32,
    /// How far his arm is out pointing at the robber, 0 to 1.
    point: f32,
    /// Seconds left knocked out, and how far down he is drawn, 0 to 1.
    out: f32,
    fall: f32,
    /// What he has picked up, by kind, how many.
    pub pockets: Vec<(crate::inventory::Kind, u32)>,
    /// Shots he can take; at none he is down for good.
    pub health: u32,
    /// How long his pistol has been out (0: holstered), and till his next shot.
    pub gun: f32,
    pub cool: f32,
}

/// The tiles a body fits on, for paths.
#[derive(Resource)]
pub struct Walkable {
    w: i32,
    free: Vec<bool>,
}

/// On a robber: a guard sees him.
#[derive(Component, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Spotted(pub bool);

/// A guard goes to see what he heard.
#[derive(Resource, Default)]
pub struct Heard(pub bool);

pub struct GuardPlugin;

impl Plugin for GuardPlugin {
    fn build(&self, app: &mut App) {
        let ready = resource_exists::<Terrain>.and_then(resource_exists::<Sight>);
        app.init_resource::<Heard>()
            .add_systems(
                FixedUpdate,
                walk.run_if(resource_exists::<Terrain>.and_then(crate::net::offline)),
            )
            .add_systems(
                Update,
                (knock, detect)
                    .chain()
                    .run_if(ready.clone().and_then(crate::net::offline)),
            );
        #[cfg(feature = "client")]
        client::add(app, ready);
    }
}

pub fn spawn_guard(commands: &mut Commands, map: &Map) {
    let free = map.free();
    let at = dev::tile("BB_GUARD").unwrap_or_else(|| post(map, &free));
    commands.spawn((WorldPart, Guard::new(at)));
    commands.insert_resource(Walkable::new(map));
}

/// The free tile nearest the middle of the security room, else the lobby.
fn post(map: &Map, free: &[bool]) -> Vec2 {
    let room = [RoomKind::Security, RoomKind::Lobby]
        .iter()
        .find_map(|&k| map.rooms.iter().find(|r| r.kind == k));
    let Some(r) = room else {
        return map.spawn;
    };
    let mid = tile_centre((r.x0 + r.x1) / 2, (r.y0 + r.y1) / 2);
    (r.y0..=r.y1)
        .flat_map(|y| (r.x0..=r.x1).map(move |x| (x, y)))
        .filter(|&(x, y)| free[map.idx(x, y)])
        .map(|(x, y)| tile_centre(x, y))
        .min_by(|a, b| a.distance_squared(mid).total_cmp(&b.distance_squared(mid)))
        .unwrap_or(map.spawn)
}

impl Walkable {
    pub fn new(map: &Map) -> Self {
        Walkable {
            w: map.w,
            free: map.free(),
        }
    }

    /// Tile centres from `from` to the reachable free tile nearest `to`, the
    /// next last. Diagonals only between two free sides.
    fn path(&self, from: Vec2, to: Vec2) -> Vec<Vec2> {
        let (w, h) = (self.w, self.free.len() as i32 / self.w);
        let ok =
            |x: i32, y: i32| x >= 0 && y >= 0 && x < w && y < h && self.free[(y * w + x) as usize];
        let (sx, sy) = tile_of(from);
        if sx < 0 || sy < 0 || sx >= w || sy >= h {
            return Vec::new();
        }
        let start = (sy * w + sx) as usize;
        let mut cost = vec![u32::MAX; self.free.len()];
        let mut prev = vec![start; self.free.len()];
        let mut heap = BinaryHeap::from([Reverse((0, start))]);
        cost[start] = 0;
        while let Some(Reverse((c, i))) = heap.pop() {
            if c > cost[i] {
                continue;
            }
            let (x, y) = (i as i32 % w, i as i32 / w);
            for (dx, dy) in [
                (1, 0),
                (-1, 0),
                (0, 1),
                (0, -1),
                (1, 1),
                (1, -1),
                (-1, 1),
                (-1, -1),
            ] {
                let diagonal = dx != 0 && dy != 0;
                if !ok(x + dx, y + dy) || (diagonal && !(ok(x + dx, y) && ok(x, y + dy))) {
                    continue;
                }
                let n = ((y + dy) * w + x + dx) as usize;
                let nc = c + if diagonal { 7 } else { 5 };
                if nc < cost[n] {
                    cost[n] = nc;
                    prev[n] = i;
                    heap.push(Reverse((nc, n)));
                }
            }
        }
        let centre = |i: usize| tile_centre(i as i32 % w, i as i32 / w);
        let near = |i: usize| centre(i).distance_squared(to);
        let Some(mut i) = (0..cost.len())
            .filter(|&i| cost[i] < u32::MAX)
            .min_by(|&a, &b| near(a).total_cmp(&near(b)))
        else {
            return Vec::new();
        };
        let mut path = Vec::new();
        while i != start {
            path.push(centre(i));
            i = prev[i];
        }
        path
    }

    /// Whether the straight line from `a` to `b` keeps to free tiles.
    fn clear(&self, a: Vec2, b: Vec2) -> bool {
        let n = (a.distance(b) / (TILE / 4.0)).ceil().max(1.0);
        (1..=n as i32).all(|k| {
            let (x, y) = tile_of(a.lerp(b, k as f32 / n));
            let i = (y * self.w + x) as usize;
            x >= 0 && y >= 0 && x < self.w && i < self.free.len() && self.free[i]
        })
    }

    /// `path`, ending on `to` itself: a spot the robber stood on.
    fn path_to(&self, from: Vec2, to: Vec2) -> Vec<Vec2> {
        let mut path = self.path(from, to);
        match path.first() {
            Some(&end) if tile_of(end) == tile_of(to) => path[0] = to,
            _ => path.insert(0, to),
        }
        path
    }
}

impl MapEntities for Guard {
    fn map_entities<M: EntityMapper>(&mut self, mapper: &mut M) {
        self.target = self.target.map(|t| mapper.get_mapped(t));
    }
}

impl Guard {
    fn new(at: Vec2) -> Self {
        Guard {
            body: Body::new(at, -FRAC_PI_2),
            path: Vec::new(),
            sees: false,
            target: None,
            wary: Vec::new(),
            last_seen: None,
            unseen: 0.0,
            heard: None,
            rest: -FRAC_PI_2,
            idle: 0.0,
            sweep: LOOK_ABOUT,
            point: 0.0,
            out: 0.0,
            fall: 0.0,
            pockets: Vec::new(),
            health: 3,
            gun: 0.0,
            cool: 0.0,
        }
    }

    /// Hit by a shot: down for good at the last.
    pub fn hit(&mut self) {
        self.health = self.health.saturating_sub(1);
        if self.health == 0 {
            self.out = f32::INFINITY;
            self.gun = 0.0;
            self.path.clear();
        }
    }

    /// Where his shot leaves his pistol, out in his left hand.
    pub fn muzzle(&self) -> Vec2 {
        self.body.pos + Vec2::from_angle(self.body.heading) * (GRIP + 16.0)
    }

    pub fn awake(&self) -> bool {
        self.out <= 0.0
    }

    pub fn pocket(&mut self, kind: crate::inventory::Kind, n: u32) {
        crate::inventory::pocket(&mut self.pockets, kind, n);
    }

    /// Where he looks from and which way (cos, sin), between fixed steps.
    pub fn view(&self, between: f32) -> Vec4 {
        if self.out > 0.0 {
            return Vec4::ZERO;
        }
        let at = self.body.was.lerp(self.body.pos, between);
        at.extend(self.body.heading.cos())
            .extend(self.body.heading.sin())
    }

    fn in_cone(&self, at: Vec2) -> f32 {
        let ahead = Vec2::from_angle(self.body.heading);
        let c = (at - self.body.pos).normalize_or_zero().dot(ahead);
        smoothstep((CONE + 0.05).cos(), (CONE - 0.05).cos(), c)
    }

    /// One fixed step: on to a corner's tile from a third of a tile out, all
    /// the way to the last.
    fn step(&mut self, solids: &Solids) {
        let down = if self.out > 0.0 { 1.0 } else { 0.0 };
        self.fall += (down - self.fall) * approach(10.0, STEP);
        if self.out > 0.0 {
            self.out -= STEP;
            self.body.set_steer(Steer {
                aim: self.body.heading,
                ..default()
            });
            self.body.update(STEP, solids);
            return;
        }
        while let Some(&next) = self.path.last() {
            let close = if self.path.len() > 1 { TILE / 3.0 } else { 2.0 };
            if next.distance(self.body.pos) > close {
                break;
            }
            self.path.pop();
        }
        let walk = self.path.last().map(|&p| (p - self.body.pos).to_angle());
        // Seeing the robber he keeps his eyes on him, else on the way ahead.
        let look = self
            .last_seen
            .filter(|_| self.sees)
            .map(|(p, _)| (p - self.body.pos).to_angle());
        let aim = if let Some(a) = look.or(walk) {
            self.idle = 0.0;
            a
        } else {
            if self.idle == 0.0 {
                // There and nobody: he searches about the way the robber
                // went, or about where he heard something.
                let lost = (self.unseen >= TRACK)
                    .then(|| self.last_seen.take())
                    .flatten();
                let heard = self.heard.take();
                self.rest = lost.map_or(self.body.heading, |l| l.1);
                self.sweep = if lost.is_some() || heard.is_some() {
                    SEARCH
                } else {
                    LOOK_ABOUT
                };
            }
            self.idle += STEP;
            let sweep = if self.idle < LOOK_PERIOD {
                self.sweep
            } else {
                LOOK_ABOUT
            };
            self.rest + sweep * (self.idle * TAU / LOOK_PERIOD).sin()
        };
        self.body.set_steer(Steer {
            walk,
            aim,
            ..default()
        });
        self.body.update(STEP, solids);
        let goal = if self.sees { 1.0 } else { 0.0 };
        self.point += (goal - self.point) * approach(12.0, STEP);
    }
}

fn walk(terrain: Res<Terrain>, mut guards: Query<&mut Guard>) {
    for mut g in &mut guards {
        g.step(&terrain.solids);
    }
}

/// One robber as the guards find him this frame.
struct Suspect {
    robber: Entity,
    pos: Vec2,
    going: f32,
    crouch: bool,
    reach: f32,
    den: Option<Aabb>,
    allowed: bool,
    act: bool,
    feet: f32,
}

/// Sight goes both ways, so it is traced from the robber as the shader
/// traces his: crouched, the cover that hides a guard from him hides him.
/// His flashlight on, he is lit, as world.wgsl's `watched` finds it.
#[allow(clippy::too_many_arguments)]
pub fn detect(
    terrain: Res<Terrain>,
    sight: Res<Sight>,
    walkable: Res<Walkable>,
    bank: Res<crate::smash::Bank>,
    mut robbers: Query<(
        Entity,
        &mut Player,
        &Controls,
        &Inventory,
        &Gunplay,
        &mut Spotted,
    )>,
    mut guards: Query<&mut Guard>,
    grid: Res<DoorGrid>,
    time: Res<Time>,
    mut noises: MessageReader<Noise>,
    mut heard: ResMut<Heard>,
) {
    let doors = &grid.0[..];
    heard.0 = false;
    let dt = time.delta_secs();
    let suspects: Vec<Suspect> = robbers
        .iter()
        .map(|(robber, p, c, inv, gun, _)| {
            let b = &p.body;
            let (x, y) = tile_of(b.pos);
            Suspect {
                robber,
                pos: b.pos,
                going: if b.speed > 1.0 { b.intent } else { b.heading },
                crouch: b.is_crouching(),
                reach: if c.torch || sight.lit_at(b.pos) {
                    GUARD_VIEW
                } else {
                    DARK
                },
                den: p.hideout(&terrain),
                allowed: ROBBER.allowed(bank.0.zone(x, y)),
                act: suspicious(p, armed(inv, gun)),
                feet: feet(b),
            }
        })
        .collect();
    // What there is to hear: noises made this frame, and the robbers' feet.
    let sounds = noises
        .read()
        .filter(|n| n.loud > 0.0)
        .map(|n| (n.at, n.loud))
        .chain(
            suspects
                .iter()
                .filter(|r| r.feet > 0.0)
                .map(|r| (r.pos, r.feet)),
        );
    // How far each carries, tile by tile.
    let carried: Vec<(Vec2, Vec<f32>)> = sounds
        .map(|(at, loud)| (at, sight.carry(at, loud, doors)))
        .collect();
    let mut spotted = Vec::new();
    for mut g in &mut guards {
        if g.out > 0.0 || (!g.sees && g.last_seen.is_none()) {
            g.wary.clear();
        }
        if g.out > 0.0 {
            continue;
        }
        // Whom he sees and will not let be: where they may not be, or seen
        // doing something suspicious. In a thicket a robber is hidden from a
        // guard who did not see him go in, unless that guard is in it with him.
        let mut noticed = Vec::new();
        for r in &suspects {
            let watching = g.sees && g.target == Some(r.robber);
            let hidden = !watching && r.den.is_some_and(|d| !d.contains(g.body.pos));
            let visible = !hidden
                && g.in_cone(r.pos) * sight.seen(r.pos, g.body.pos, r.reach, r.crouch, doors) > 0.5;
            if visible && r.act && !g.wary.contains(&r.robber) {
                g.wary.push(r.robber);
            }
            if visible && (!r.allowed || g.wary.contains(&r.robber)) {
                noticed.push(r);
            }
        }
        // He keeps to the one he is after, else takes the nearest.
        let near = |r: &&Suspect| r.pos.distance(g.body.pos);
        let chosen = noticed
            .iter()
            .find(|r| g.target == Some(r.robber))
            .or_else(|| noticed.iter().min_by(|a, b| near(a).total_cmp(&near(b))));
        g.sees = chosen.is_some();
        if let Some(r) = chosen {
            g.target = Some(r.robber);
            spotted.push(r.robber);
        }
        g.unseen = if g.sees { 0.0 } else { g.unseen + dt };
        let target = suspects.iter().find(|r| g.target == Some(r.robber));
        // Seen, or just out of sight: he goes for where the robber is.
        if (g.sees || (g.last_seen.is_some() && g.unseen < TRACK))
            && let Some(r) = target
        {
            g.last_seen = Some((r.pos, r.going));
            g.path = if g.sees && g.body.pos.distance(r.pos) < CATCH {
                Vec::new()
            } else {
                walkable.path_to(g.body.pos, r.pos)
            };
        } else if g.unseen - dt < TRACK
            && let Some((at, going)) = g.last_seen
        {
            let on = (1..=FOLLOW_ON)
                .rev()
                .map(|k| at + Vec2::from_angle(going) * (k as f32 * TILE))
                .find(|&p| walkable.clear(at, p))
                .unwrap_or(at);
            g.path = walkable.path_to(g.body.pos, on);
        }
        // Not after a robber, he goes to look at the nearest thing he hears.
        let after = g.sees || (g.last_seen.is_some() && g.unseen < TRACK);
        let near = |at: &Vec2| at.distance(g.body.pos);
        if !after
            && let Some(ear) = sight.index(g.body.pos)
            && let Some(at) = carried
                .iter()
                .filter(|(_, left)| left[ear] > 0.0)
                .map(|&(at, _)| at)
                .min_by(|a, b| near(a).total_cmp(&near(b)))
        {
            g.last_seen = None;
            g.heard = Some(at);
            g.path = walkable.path_to(g.body.pos, at);
        }
        if g.sees {
            g.heard = None;
        }
        heard.0 |= g.heard.is_some();
    }
    for (robber, mut p, .., mut s) in &mut robbers {
        s.0 = spotted.contains(&robber);
        p.struck = false;
    }
}

/// Whether a robber at `pos` is right behind `g`, who does not see him: E
/// knocks him out.
fn behind(robber: Entity, pos: Vec2, g: &Guard) -> bool {
    let off = pos - g.body.pos;
    g.out <= 0.0
        && !(g.sees && g.target == Some(robber))
        && off.length() < KNOCK_REACH
        && off
            .normalize_or_zero()
            .dot(Vec2::from_angle(g.body.heading))
            < -0.2
}

/// The guard knocked out near enough to `pos` to go through his pockets.
pub fn knocked_near<'a>(
    pos: Vec2,
    mut guards: impl Iterator<Item = (Entity, &'a Guard)>,
) -> Option<Entity> {
    guards
        .find(|(_, g)| !g.awake() && g.body.pos.distance(pos) < NEAR)
        .map(|(e, _)| e)
}

/// E, right behind a guard who does not see him: the robber knocks him out.
pub fn knock(
    mut robbers: Query<(Entity, &mut Player, &mut Controls, &mut Gestures)>,
    mut guards: Query<&mut Guard>,
    mut noises: MessageWriter<Noise>,
) {
    for (robber, mut player, mut controls, mut gestures) in &mut robbers {
        let pos = player.body.pos;
        if !controls.act || player.body.is_rolling() {
            continue;
        }
        let Some(mut g) = guards.iter_mut().find(|g| behind(robber, pos, g)) else {
            continue;
        };
        controls.act = false;
        gestures.reach(g.body.pos);
        player.struck = true;
        noises.write(Noise {
            clip: Some(Clip::Knockout),
            at: g.body.pos,
            loud: 0.0,
        });
        g.out = KNOCKED;
        g.path.clear();
        g.last_seen = None;
        g.heard = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::generate;

    #[test]
    fn a_guard_walks_from_the_street_into_the_vault() {
        for seed in 0..8 {
            let map = generate(seed);
            let v = *map
                .rooms
                .iter()
                .find(|r| r.kind == RoomKind::Vault)
                .unwrap();
            let walkable = Walkable {
                w: map.w,
                free: map.free(),
            };
            let path = walkable.path(map.spawn, tile_centre(v.x0, v.y0));
            let end = path[0];
            let (x, y) = tile_of(end);
            assert!((v.x0..=v.x1).contains(&x) && (v.y0..=v.y1).contains(&y));
            let solids = Solids::new(map.bounds(), map.solids());
            let mut g = Guard::new(map.spawn);
            g.path = path;
            for _ in 0..60 * 120 {
                g.step(&solids);
            }
            let at = tile_of(g.body.pos);
            assert!(
                g.body.pos.distance(end) < 3.0,
                "seed {seed}: stuck at {at:?}"
            );
        }
    }

    #[test]
    fn knocked_out_he_lies_still_then_gets_up() {
        let map = generate(6);
        let solids = Solids::new(map.bounds(), map.solids());
        let mut g = Guard::new(map.spawn);
        g.path = Walkable::new(&map).path(map.spawn, map.spawn + vec2(4.0 * TILE, 0.0));
        g.out = KNOCKED;
        for _ in 0..(60.0 * (KNOCKED - 0.5)) as usize {
            g.step(&solids);
        }
        assert_eq!(g.body.pos, map.spawn);
        assert_eq!(g.view(0.0), Vec4::ZERO, "no cone while he is out");
        for _ in 0..120 {
            g.step(&solids);
        }
        assert!(g.out <= 0.0 && g.body.pos != map.spawn, "up and on his way");
    }

    #[test]
    fn noises_go_round_corners_and_lose_reach_to_walls() {
        use crate::hearing::{SPRINT_LOUD, WALK_LOUD};
        let sight = Sight::new(&generate(6));
        let hears = |ear: (i32, i32), at: (i32, i32), loud: f32| {
            let ear = sight.index(tile_centre(ear.0, ear.1)).unwrap();
            sight.carry(tile_centre(at.0, at.1), loud, &[])[ear] > 0.0
        };
        // Along the pavement, 4 tiles: a sprint is heard, a walk is not.
        assert!(hears((30, 8), (34, 8), SPRINT_LOUD));
        assert!(!hears((30, 8), (34, 8), WALK_LOUD));
        // 4 tiles through the bank's brick front cost 4 more (the doors
        // are 8 tiles off, too far to go round by).
        assert!(!hears((21, 8), (21, 12), 7.5));
        assert!(hears((21, 8), (21, 12), 8.5));
    }
}
