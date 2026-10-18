//! Playing together over WebSockets: `--server` runs the bank and the
//! guards; `--connect <url>` joins one (behind nginx at
//! `wss://bank.buggly.de`, so the server itself listens unencrypted on
//! loopback). A client steps only its own robber, ahead of the server, and
//! is rolled back where the server disagrees; everything else (guards,
//! doors, the other robbers, noises, shots) is shown as the server sends it.

use crate::doors::Leaf;
use crate::guard::{Guard, Spotted};
use crate::guns::{Gunplay, Shot};
use crate::inventory::Inventory;
use crate::map::{Wall, deco};
use crate::movement::{Body, STEP};
use crate::player::{Controls, Me, Player, Terrain, spawn_robber};
use crate::smash::Bank;
use crate::sound::Noise;
use bevy::ecs::entity::MapEntities;
use bevy::prelude::*;
use core::net::{IpAddr, Ipv4Addr, SocketAddr};
use core::time::Duration;
use lightyear::prelude::client::*;
use lightyear::prelude::input::native::*;
use lightyear::prelude::server::*;
use lightyear::prelude::*;
use lightyear::websocket::client::WebSocketTarget;
use serde::{Deserialize, Serialize};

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

/// One tick of what a robber's player does: `Controls` as they travel.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Reflect)]
pub struct Input {
    walk: Option<f32>,
    aim: f32,
    sprint: bool,
    crouch: bool,
    torch: bool,
    pointer: Option<Vec2>,
    roll: bool,
    act: bool,
    fire: bool,
    reload: bool,
    slot: Option<u8>,
}

impl MapEntities for Input {
    fn map_entities<M: EntityMapper>(&mut self, _: &mut M) {}
}

struct Events;

fn tick() -> Duration {
    Duration::from_secs_f32(STEP)
}

/// What both ends agree on: what is replicated, the input, the messages.
struct ProtocolPlugin;

impl Plugin for ProtocolPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(InputPlugin::<Input>::default());
        app.component::<Player>()
            .replicate()
            .predict()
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
        app.component::<Leaf>().replicate();
        app.component::<BankState>().replicate();
        app.add_channel::<Events>(ChannelSettings {
            mode: ChannelMode::OrderedReliable(ReliableSettings::default()),
            ..default()
        })
        .add_direction(NetworkDirection::ServerToClient);
        app.register_message::<Noise>()
            .add_direction(NetworkDirection::ServerToClient);
        app.register_message::<Shot>()
            .add_direction(NetworkDirection::ServerToClient);
        app.add_systems(FixedUpdate, take_input.before(crate::player::step));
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

/// A tick's input becomes the robber's controls, wherever he is stepped.
fn take_input(mut robbers: Query<(&ActionState<Input>, &mut Controls)>) {
    for (input, mut c) in &mut robbers {
        let i = &input.0;
        (c.walk, c.aim, c.sprint, c.crouch) = (i.walk, i.aim, i.sprint, i.crouch);
        (c.torch, c.pointer) = (i.torch, i.pointer);
        c.roll |= i.roll;
        c.act |= i.act;
        c.fire |= i.fire;
        c.reload |= i.reload;
        c.slot = c.slot.or(i.slot.map(usize::from));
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
        .add_systems(Startup, listen)
        .add_systems(
            Update,
            (smashed.run_if(resource_exists_and_changed::<Bank>), relay),
        )
        .add_observer(linked)
        .add_observer(joined)
        .add_observer(share_guard)
        .add_observer(share_leaf);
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
    info!("listening on ws://{addr}");
}

fn linked(trigger: On<Add, LinkOf>, mut commands: Commands) {
    commands.entity(trigger.entity).insert(ReplicationSender);
}

/// A player in: a robber of his own at the bank's door.
fn joined(
    trigger: On<Add, Connected>,
    links: Query<&RemoteId, With<ClientOf>>,
    bank: Option<Res<Bank>>,
    mut commands: Commands,
) {
    let (Ok(id), Some(bank)) = (links.get(trigger.entity), bank) else {
        return;
    };
    let robber = spawn_robber(&mut commands, bank.0.spawn);
    commands.entity(robber).insert((
        Replicate::to_clients(NetworkTarget::All),
        PredictionTarget::to_clients(NetworkTarget::Single(id.0)),
        InterpolationTarget::to_clients(NetworkTarget::AllExceptSingle(id.0)),
        ControlledBy {
            owner: trigger.entity,
            lifetime: Lifetime::SessionBased,
        },
    ));
    info!("{:?} joined", id.0);
}

/// Guards go to everyone, smoothed between the server's states.
fn share_guard(trigger: On<Add, Guard>, mut commands: Commands) {
    commands.entity(trigger.entity).insert((
        Replicate::to_clients(NetworkTarget::All),
        InterpolationTarget::to_clients(NetworkTarget::All),
    ));
}

fn share_leaf(trigger: On<Add, Leaf>, mut commands: Commands) {
    commands
        .entity(trigger.entity)
        .insert(Replicate::to_clients(NetworkTarget::All));
}

/// The bank's state for everyone, spawned with the bank.
pub fn share_bank(commands: &mut Commands, seed: u64) {
    commands.spawn((
        crate::render::WorldPart,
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

/// `--connect <url>`.
pub struct ClientPlugin {
    pub url: String,
}

impl Plugin for ClientPlugin {
    fn build(&self, app: &mut App) {
        let url = self.url.clone();
        app.add_plugins(ClientPlugins {
            tick_duration: tick(),
        })
        .add_plugins(ProtocolPlugin)
        .insert_resource(Online)
        .init_resource::<Pending>()
        .add_systems(Startup, move |mut commands: Commands| {
            connect(&mut commands, &url)
        })
        .add_systems(PreUpdate, pend.after(crate::player::read_controls))
        .add_systems(
            FixedPreUpdate,
            buffer.in_set(lightyear::prelude::client::input::InputSystems::WriteClientInputs),
        )
        .add_systems(Update, (arrive, hear))
        .add_observer(mine);
    }
}

fn connect(commands: &mut Commands, url: &str) {
    let config = if url.starts_with("wss:") {
        ClientConfig::builder().with_native_certs()
    } else {
        ClientConfig::builder().with_no_encryption()
    };
    commands.insert_resource(PredictionManager::default());
    let client = commands
        .spawn((
            Name::new("Client"),
            Client,
            RawClient,
            LocalAddr(SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), 0)),
            ReplicationReceiver,
            WebSocketClientIo {
                config,
                target: WebSocketTarget::Url(url.to_string()),
            },
        ))
        .id();
    commands.trigger(Connect { entity: client });
    info!("connecting to {url}");
}

/// The robber the server gives this player is his.
fn mine(trigger: On<Add, Controlled>, robbers: Query<(), With<Player>>, mut commands: Commands) {
    if robbers.contains(trigger.entity) {
        commands.entity(trigger.entity).insert((
            Me,
            InputMarker::<Input>::default(),
            ActionState::<Input>::default(),
        ));
    }
}

/// Presses between ticks, sent with the next one.
#[derive(Resource, Default)]
struct Pending(Input);

fn pend(me: Single<&mut Controls, With<Me>>, mut pending: ResMut<Pending>) {
    let mut c = me.into_inner();
    let p = &mut pending.0;
    p.roll |= std::mem::take(&mut c.roll);
    p.act |= std::mem::take(&mut c.act);
    p.fire |= std::mem::take(&mut c.fire);
    p.reload |= std::mem::take(&mut c.reload);
    p.slot = p.slot.or(c.slot.take().map(|s| s as u8));
}

fn buffer(
    me: Single<(&Controls, &mut ActionState<Input>), With<Me>>,
    mut pending: ResMut<Pending>,
) {
    let (c, mut state) = me.into_inner();
    state.0 = Input {
        walk: c.walk,
        aim: c.aim,
        sprint: c.sprint,
        crouch: c.crouch,
        torch: c.torch,
        pointer: c.pointer,
        ..std::mem::take(&mut pending.0)
    };
}

/// The server's bank: built here from its seed, and its windows broken as
/// the server's are.
fn arrive(
    states: Query<&BankState, Changed<BankState>>,
    mut new_map: ResMut<crate::NewMap>,
    bank: Option<ResMut<Bank>>,
    terrain: Option<ResMut<Terrain>>,
    mut commands: Commands,
) {
    let Some(state) = states.iter().next() else {
        return;
    };
    let (Some(mut bank), Some(mut terrain)) = (bank, terrain) else {
        new_map.0 = Some(state.seed);
        return;
    };
    let map = &mut bank.0;
    let fresh: Vec<_> = state
        .smashed
        .iter()
        .filter(|&&(x, y)| map.at(x, y).wall == Wall::Glass)
        .collect();
    if fresh.is_empty() {
        return;
    }
    for &&(x, y) in &fresh {
        map.smash(x, y);
    }
    crate::smash::rebuild(map, &mut terrain, &mut commands);
}

/// The server's noises and shots, as if made here.
fn hear(
    mut heard: Query<&mut MessageReceiver<Noise>>,
    mut seen: Query<&mut MessageReceiver<Shot>>,
    mut noises: MessageWriter<Noise>,
    mut shots: MessageWriter<Shot>,
) {
    for mut n in &mut heard {
        noises.write_batch(n.receive());
    }
    for mut s in &mut seen {
        shots.write_batch(s.receive());
    }
}
