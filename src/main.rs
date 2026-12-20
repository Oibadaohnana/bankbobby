// Much of the map, sight and the HUD's helpers is read only by what draws.
#![cfg_attr(not(feature = "client"), allow(dead_code))]

#[cfg(feature = "client")]
mod client;
mod dev;
mod doors;
mod guard;
mod guns;
mod hearing;
mod inventory;
#[cfg(feature = "client")]
mod inventory_ui;
mod map;
mod movement;
mod net;
#[cfg(feature = "client")]
mod paint;
mod player;
#[cfg(feature = "client")]
mod prompt;
#[cfg(feature = "client")]
mod render;
mod rng;
mod sight;
mod smash;
mod sound;
mod throw;
#[cfg(feature = "client")]
mod zones;

use bevy::app::ScheduleRunnerPlugin;
use bevy::prelude::*;
use std::time::Duration;

use crate::movement::Solids;
use crate::player::{Player, PlayerPlugin, Terrain};

#[derive(Resource)]
pub struct NewMap(pub Option<u64>);

/// Everything spawned for a map, gone with it.
#[derive(Component)]
pub struct WorldPart;

fn main() {
    let seed = dev::env("BB_SEED")
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(clock_seed);
    #[cfg(feature = "client")]
    {
        let args: Vec<String> = std::env::args().collect();
        if !args.iter().any(|a| a == "--server") {
            return client::run(seed, &args);
        }
    }
    serve(seed);
}

fn clock_seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() % 100_000)
        .unwrap_or(1)
}

/// Whether this app draws at all: not on a headless server.
pub fn drawn(_app: &App) -> bool {
    #[cfg(feature = "client")]
    return _app.is_plugin_added::<bevy::render::RenderPlugin>();
    #[cfg(not(feature = "client"))]
    return false;
}

/// What the game itself needs of a bank, the server's as much as anyone's:
/// the doors, the guard, and what sight, walking and hearing go by.
/// The doors and the guard only where the game is run, not on a client.
fn open_bank(
    commands: &mut Commands,
    old: &Query<Entity, With<WorldPart>>,
    seed: u64,
    run: bool,
) -> map::Map {
    for e in old {
        commands.entity(e).despawn();
    }
    let map = map::generate(seed);
    if run {
        doors::spawn_doors(commands, &map);
        guard::spawn_guard(commands, &map);
    }
    commands.insert_resource(sight::Sight::new(&map));
    commands.insert_resource(doors::DoorGrid::new(&map));
    commands.insert_resource(Terrain {
        solids: Solids::new(map.bounds(), map.solids()),
        cover: map
            .props
            .iter()
            .filter(|p| p.kind.is_low())
            .map(|p| p.body)
            .collect(),
        hideouts: map
            .props
            .iter()
            .filter(|p| p.kind.is_hideout())
            .map(|p| p.block)
            .collect(),
    });
    info!(
        "bank {seed}: {}x{} tiles, {} rooms, {} props, {} lamps",
        map.w,
        map.h,
        map.rooms.len(),
        map.props.len(),
        map.lights.len()
    );
    map
}

/// `--server`: the bank with nobody watching, as a server runs it.
fn serve(seed: u64) {
    App::new()
        .add_plugins((
            MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(Duration::from_secs_f64(
                1.0 / 60.0,
            ))),
            bevy::log::LogPlugin::default(),
            bevy::state::app::StatesPlugin,
        ))
        .add_plugins(game())
        .add_plugins(net::ServerPlugin)
        .insert_resource(NewMap(Some(seed)))
        .add_systems(Update, (serve_bank, report).chain())
        .run();
}

fn serve_bank(
    mut commands: Commands,
    mut new_map: ResMut<NewMap>,
    old: Query<Entity, With<WorldPart>>,
) {
    if let Some(seed) = new_map.0.take() {
        let map = open_bank(&mut commands, &old, seed, true);
        net::share_bank(&mut commands, seed);
        commands.insert_resource(smash::Bank(map, seed));
    }
}

/// Every few seconds, what the server's bank is doing.
fn report(
    time: Res<Time>,
    mut next: Local<f32>,
    robbers: Query<&Player>,
    guards: Query<&guard::Guard>,
) {
    if time.elapsed_secs() < *next {
        return;
    }
    *next = time.elapsed_secs() + 5.0;
    for g in &guards {
        info!(
            "server: {} robbers; guard at {:.0}, {}",
            robbers.iter().len(),
            g.body.pos / movement::TILE,
            if g.awake() { "awake" } else { "out" }
        );
    }
}

/// What runs the game, drawn or not.
fn game() -> (
    PlayerPlugin,
    doors::DoorsPlugin,
    guard::GuardPlugin,
    sound::SoundPlugin,
    smash::SmashPlugin,
    throw::ThrowPlugin,
    guns::GunsPlugin,
) {
    (
        PlayerPlugin,
        doors::DoorsPlugin,
        guard::GuardPlugin,
        sound::SoundPlugin,
        smash::SmashPlugin,
        throw::ThrowPlugin,
        guns::GunsPlugin,
    )
}
