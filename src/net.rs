//! Playing together over WebSockets: `--server` runs the bank and the
//! guards; `--connect <url>` joins one (behind nginx at
//! `wss://bank.buggly.de`, so the server itself listens unencrypted on
//! loopback). The server's game is the only one: a client steps only its own
//! robber, ahead of the server, and is rolled back where the server
//! disagrees; it asks for everything else (presses, changes to his things)
//! and shows what the server sends (guards, doors, coins, the other robbers,
//! noises, shots).

use crate::doors::Leaf;
use crate::guard::{Guard, Spotted};
use crate::guns::{Gunplay, Shot};
use crate::inventory::{Inventory, Kind, Op};
use crate::map::deco;
use crate::movement::{Body, STEP};
use crate::player::{Controls, Gestures, Ops, Player, spawn_robber};
use crate::smash::Bank;
use crate::sound::Noise;
use crate::throw::Coin;
use bevy::ecs::entity::MapEntities;
use bevy::prelude::*;
use core::net::{IpAddr, Ipv4Addr, SocketAddr};
use core::time::Duration;
use lightyear::prelude::input::native::*;
use lightyear::prelude::server::*;
use lightyear::prelude::*;
use serde::{Deserialize, Serialize};

#[cfg(feature = "client")]
pub mod client;

/// Bump when what crosses the line changes, or how a robber is stepped:
/// the server only lets in a client of its own protocol.
pub const PROTOCOL: u32 = 2;
pub const PORT: u16 = 8791;
pub const DEFAULT_URL: &str = "wss://bank.buggly.de";
/// How often the server sends what changed.
const SEND: Duration = Duration::from_millis(50);

/// This app is a client of a server: the game is the server's, not run here.
#[derive(Resource)]
pub struct Online;

pub fn offline(online: Option<Res<Online>>) -> bool {
    online.is_none()
}

/// The bank everyone is in: its seed and the windows smashed so far.
#[derive(Component, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BankState {
    pub seed: u64,
    pub smashed: Vec<(i32, i32)>,
}

/// A client's first word: the protocol it speaks.
#[derive(Message, Clone, Debug, Serialize, Deserialize)]
pub struct Hello(pub u32);

/// The server's answer: the protocol it speaks. A robber follows only if
/// the two are the same.
#[derive(Message, Clone, Debug, Serialize, Deserialize)]
pub struct Welcome(pub u32);

/// One tick of what a robber's player does. Presses are counts, not flags:
/// a tick the server never got is filled with the last one it did, and a
/// count repeated presses nothing twice, while one gone up late still lands.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Reflect)]
pub struct Input {
    walk: Option<f32>,
    aim: f32,
    sprint: bool,
    crouch: bool,
    torch: bool,
    pointer: Option<Vec2>,
    roll: u8,
    act: u8,
    fire: u8,
    reload: u8,
    /// Quick-slot presses, and the last one's key.
    slot: u8,
    key: u8,
}

impl MapEntities for Input {
    fn map_entities<M: EntityMapper>(&mut self, _: &mut M) {}
}

/// The last `Input` a robber's presses were taken from.
#[derive(Component, Default)]
pub struct Taken(Input);

struct Handshake;
struct Events;
struct Orders;

fn tick() -> Duration {
    Duration::from_secs_f32(STEP)
}

/// What both ends agree on: what is replicated, the input, the messages.
struct ProtocolPlugin;

impl Plugin for ProtocolPlugin {
    fn build(&self, app: &mut App) {
        let reliable = || ChannelSettings {
            mode: ChannelMode::OrderedReliable(ReliableSettings::default()),
            ..default()
        };
        // First, so that any two protocols still understand each other this far.
        app.add_channel::<Handshake>(reliable())
            .add_direction(NetworkDirection::Bidirectional);
        app.register_message::<Hello>()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<Welcome>()
            .add_direction(NetworkDirection::ServerToClient);
        app.add_plugins(InputPlugin::<Input>::default());
        app.component::<Player>()
            .replicate()
            .predict()
            // A body stepped on both ends with the same input lands on the
            // same spot, but sin and atan2 may round otherwise between builds.
            .with_rollback_condition(|a, b| a.rolls != b.rolls || a.body.strays(&b.body))
            .add_interpolation_with(|a, mut b, t| {
                b.body = lerp_body(&a.body, b.body, t);
                b
            });
        app.component::<Guard>()
            .replicate()
            .add_interpolation_with(|a, mut b, t| {
                b.body = lerp_body(&a.body, b.body, t);
                b
            });
        app.component::<Inventory>().replicate();
        app.component::<Gunplay>().replicate();
        app.component::<Spotted>().replicate();
        app.component::<Gestures>().replicate();
        app.component::<Leaf>().replicate();
        app.component::<Coin>().replicate();
        app.component::<BankState>().replicate();
        app.add_channel::<Events>(reliable())
            .add_direction(NetworkDirection::ServerToClient);
        app.add_channel::<Orders>(reliable())
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<Noise>()
            .add_direction(NetworkDirection::ServerToClient);
        app.register_message::<Shot>()
            .add_direction(NetworkDirection::ServerToClient);
        app.register_message::<Op>()
            .add_direction(NetworkDirection::ClientToServer);
        app.add_systems(FixedUpdate, take_input.before(crate::player::step));
        if let Some(ms) = crate::dev::env("BB_LAG").and_then(|v| v.parse().ok()) {
            let late = Duration::from_millis(ms);
            app.add_observer(move |link: On<Add, Link>, mut links: Query<&mut Link>| {
                if let Ok(mut link) = links.get_mut(link.entity) {
                    link.recv.conditioner = Some(RecvLinkConditioner::new(
                        LinkConditionerConfig::default()
                            .with_incoming_latency(late)
                            .with_incoming_jitter(late / 4)
                            .with_simple_gilbert_loss(0.01, 2.0),
                    ));
                }
            });
        }
    }
}

/// Where a body is between two of the server's states; the rest is the later's.
fn lerp_body(a: &Body, mut b: Body, t: f32) -> Body {
    let turn = (b.heading - a.heading + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
        - std::f32::consts::PI;
    b.pos = a.pos.lerp(b.pos, t);
    b.was = a.was.lerp(b.was, t);
    b.heading = a.heading + turn * t;
    b
}

/// A tick's input becomes the robber's controls, wherever he is stepped: a
/// count gone up is a press, and only a flashlight in hand shines.
fn take_input(mut robbers: Query<(&ActionState<Input>, &Inventory, &mut Controls, &mut Taken)>) {
    for (input, inventory, mut c, mut taken) in &mut robbers {
        let (i, was) = (&input.0, &taken.0);
        (c.walk, c.aim, c.sprint, c.crouch) = (i.walk, i.aim, i.sprint, i.crouch);
        (c.pointer, c.roll) = (i.pointer, i.roll);
        c.torch = i.torch && inventory.holds(Kind::Flashlight);
        c.act |= i.act != was.act;
        c.fire |= i.fire != was.fire;
        c.reload |= i.reload != was.reload;
        if i.slot != was.slot {
            c.slot = Some(usize::from(i.key) % 4);
        }
        taken.0 = i.clone();
    }
}

/// `--server`: listens on `HOST` (127.0.0.1) and `PORT` (8791).
pub struct ServerPlugin;

impl Plugin for ServerPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(ServerPlugins {
            tick_duration: tick(),
        })
        .add_plugins(ProtocolPlugin)
        .insert_resource(ReplicationMetadata::new(SEND))
        .init_resource::<Visited>()
        .add_systems(Startup, listen)
        .add_systems(
            Update,
            (
                // Before a newcomer's robber is spawned, not after.
                (reopen, greet).chain(),
                orders,
                smashed.run_if(resource_exists_and_changed::<Bank>),
                relay,
            ),
        )
        .add_observer(share::<Guard>(true))
        .add_observer(share::<Leaf>(false))
        .add_observer(share::<Coin>(false));
    }
}

fn listen(mut commands: Commands) {
    let host = std::env::var("HOST")
        .ok()
        .and_then(|h| h.parse::<IpAddr>().ok())
        .unwrap_or(Ipv4Addr::LOCALHOST.into());
    let port = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(PORT);
    let addr = SocketAddr::new(host, port);
    let config = ServerConfig::builder()
        .with_bind_address(addr)
        .with_no_encryption();
    let server = commands
        .spawn((
            Name::new("Server"),
            Server::default(),
            RawServer,
            LocalAddr(addr),
            WebSocketServerIo { config },
        ))
        .id();
    commands.trigger(Start { entity: server });
    info!("protocol {PROTOCOL}, listening on ws://{addr}");
}

/// What the server spawns of `C` goes to everyone, smoothed between its
/// states if `smooth`.
fn share<C: Component>(smooth: bool) -> impl Fn(On<Add, C>, Commands) + Send + Sync + 'static {
    move |trigger, mut commands| {
        let mut e = commands.entity(trigger.entity);
        e.insert(Replicate::to_clients(NetworkTarget::All));
        if smooth {
            e.insert(InterpolationTarget::to_clients(NetworkTarget::All));
        }
    }
}

/// Somebody has played this bank since it opened.
#[derive(Resource, Default)]
struct Visited(bool);

/// A client says which protocol it speaks; of the same, the game is sent to
/// him from now on, and he gets a robber of his own at the bank's door.
#[allow(clippy::type_complexity)]
fn greet(
    mut links: Query<
        (
            Entity,
            &RemoteId,
            &mut MessageReceiver<Hello>,
            &mut MessageSender<Welcome>,
        ),
        With<ClientOf>,
    >,
    robbers: Query<&ControlledBy, With<Player>>,
    bank: Option<Res<Bank>>,
    mut visited: ResMut<Visited>,
    mut commands: Commands,
) {
    let Some(bank) = bank else {
        return;
    };
    for (link, id, mut hello, mut welcome) in &mut links {
        for Hello(theirs) in hello.receive() {
            welcome.send::<Handshake>(Welcome(PROTOCOL));
            if theirs != PROTOCOL {
                info!("{:?} speaks protocol {theirs}, not {PROTOCOL}", id.0);
                continue;
            }
            if robbers.iter().any(|c| c.owner == link) {
                continue;
            }
            commands.entity(link).insert(ReplicationSender);
            let robber = spawn_robber(&mut commands, bank.0.spawn);
            commands.entity(robber).insert((
                Taken::default(),
                Replicate::to_clients(NetworkTarget::All),
                PredictionTarget::to_clients(NetworkTarget::Single(id.0)),
                InterpolationTarget::to_clients(NetworkTarget::AllExceptSingle(id.0)),
                ControlledBy {
                    owner: link,
                    lifetime: Lifetime::SessionBased,
                },
            ));
            visited.0 = true;
            info!("{:?} joined", id.0);
        }
    }
}

/// Changes a player asks of his things go to his robber, to be made there.
fn orders(
    mut links: Query<(Entity, &mut MessageReceiver<Op>), With<ClientOf>>,
    mut robbers: Query<(&ControlledBy, &mut Ops)>,
) {
    for (link, mut ops) in &mut links {
        let asked: Vec<Op> = ops.receive().collect();
        if let Some((_, mut theirs)) = robbers.iter_mut().find(|(c, _)| c.owner == link) {
            theirs.0.extend(asked);
        }
    }
}

/// The bank's state for everyone, spawned with the bank.
pub fn share_bank(commands: &mut Commands, seed: u64) {
    commands.spawn((
        crate::WorldPart,
        BankState {
            seed,
            smashed: Vec::new(),
        },
        Replicate::to_clients(NetworkTarget::All),
    ));
}

fn smashed(bank: Res<Bank>, mut state: Query<&mut BankState>) {
    let map = &bank.0;
    let smashed: Vec<_> = (0..map.h)
        .flat_map(|y| (0..map.w).map(move |x| (x, y)))
        .filter(|&(x, y)| map.at(x, y).deco & deco::SHARDS != 0)
        .collect();
    for mut s in &mut state {
        if s.smashed != smashed {
            s.smashed = smashed.clone();
        }
    }
}

/// Noises and shots go to every client, to be heard and drawn there.
fn relay(
    mut noises: MessageReader<Noise>,
    mut shots: MessageReader<Shot>,
    mut sender: ServerMultiMessageSender,
    server: Single<&Server>,
) {
    for n in noises.read() {
        let _ = sender.send::<_, Events>(n, *server, &NetworkTarget::All);
    }
    for s in shots.read() {
        let _ = sender.send::<_, Events>(s, *server, &NetworkTarget::All);
    }
}

/// Everybody gone, the next to come finds a new bank.
fn reopen(
    robbers: Query<(), With<Player>>,
    mut visited: ResMut<Visited>,
    mut new_map: ResMut<crate::NewMap>,
) {
    if visited.0 && robbers.is_empty() {
        visited.0 = false;
        new_map.0 = Some(crate::clock_seed());
        info!("everybody left: a new bank");
    }
}
