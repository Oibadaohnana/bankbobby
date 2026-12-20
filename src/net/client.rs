use super::*;
use crate::map::Wall;
use crate::player::{Me, Terrain};
use lightyear::prelude::client::*;
use lightyear::websocket::client::WebSocketTarget;

/// After a lost connection, the next try comes this many seconds on; a try
/// unanswered this long is given up.
const REDIAL: f32 = 2.0;
const TIMEOUT: f32 = 5.0;

/// `--connect <url>`.
pub struct ClientPlugin {
    pub url: String,
}

/// The server: where, how the connection stands (shown till a robber is
/// ours), when it was last tried, and when to try it next (never, once it
/// turned this build away).
#[derive(Resource)]
struct Line {
    url: String,
    status: String,
    dialed: f32,
    redial: Option<f32>,
}

#[derive(Component)]
struct Status;

impl Plugin for ClientPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(ClientPlugins {
            tick_duration: tick(),
        })
        .add_plugins(ProtocolPlugin)
        .insert_resource(Online)
        .insert_resource(Line {
            url: self.url.clone(),
            status: format!("connecting to {}", self.url),
            dialed: 0.0,
            redial: Some(0.0),
        })
        .init_resource::<Pending>()
        .add_systems(Startup, spawn_status)
        .add_systems(PreUpdate, pend.after(crate::player::client::read_controls))
        .add_systems(
            FixedPreUpdate,
            buffer.in_set(lightyear::prelude::client::input::InputSystems::WriteClientInputs),
        )
        .add_systems(
            Update,
            (redial, welcome, arrive, hear, send_ops, show_status),
        )
        .add_observer(hello)
        .add_observer(mine);
    }
}

fn spawn_status(mut commands: Commands) {
    commands.spawn((
        Status,
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(18.0),
            ..default()
        },
        TextColor(Color::srgba(0.85, 0.85, 0.8, 0.9)),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Percent(35.0),
            top: Val::Percent(45.0),
            ..default()
        },
    ));
}

/// Not connected, the server is tried every `REDIAL` seconds; lost, or
/// silent for `TIMEOUT`, all it sent goes, and a new try follows, which
/// brings a new robber and the bank as it now is.
#[allow(clippy::type_complexity)]
fn redial(
    time: Res<Time>,
    clients: Query<(Entity, Has<Connected>, Option<&Disconnected>), With<Client>>,
    sent: Sent,
    mut line: ResMut<Line>,
    mut commands: Commands,
) {
    let now = time.elapsed_secs();
    let Ok((client, connected, gone)) = clients.single() else {
        if line.redial.is_some_and(|at| now >= at) {
            (line.redial, line.dialed) = (None, now);
            connect(&mut commands, &line.url);
        }
        return;
    };
    let gone = gone.filter(|d| d.reason != DisconnectedReason::Unknown);
    if connected || (gone.is_none() && now - line.dialed < TIMEOUT) {
        return;
    }
    forget(&mut commands, client, &sent);
    line.status = match gone {
        Some(d) => format!("lost the server ({}): trying again", d.reason),
        None => format!("no answer from {}: trying again", line.url),
    };
    line.redial = Some(now + REDIAL);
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

/// Connected, the client says which protocol it speaks.
fn hello(
    trigger: On<Add, Connected>,
    mut clients: Query<&mut MessageSender<Hello>, With<Client>>,
    mut line: ResMut<Line>,
) {
    if let Ok(mut sender) = clients.get_mut(trigger.entity) {
        sender.send::<Handshake>(Hello(PROTOCOL));
        line.status = "joining the bank".into();
    }
}

/// What the server sent: the bank, its robbers, guards, doors and coins.
type Sent<'w, 's> = Query<'w, 's, Entity, Or<(With<ReplicatedFrom>, With<crate::WorldPart>)>>;

/// Off the server, and all it sent gone with it.
fn forget(commands: &mut Commands, client: Entity, sent: &Sent) {
    commands.entity(client).despawn();
    for e in sent {
        commands.entity(e).despawn();
    }
    commands.remove_resource::<Bank>();
}

/// The server's protocol: another is the end of it, till this game is updated.
fn welcome(
    mut clients: Query<(Entity, &mut MessageReceiver<Welcome>), With<Client>>,
    sent: Sent,
    mut line: ResMut<Line>,
    mut commands: Commands,
) {
    for (client, mut welcome) in &mut clients {
        for Welcome(theirs) in welcome.receive() {
            if theirs != PROTOCOL {
                line.status = format!(
                    "The server is another version (protocol {theirs}, this game {PROTOCOL}):\nupdate the game."
                );
                forget(&mut commands, client, &sent);
            }
        }
    }
}

/// The robber the server gives this player is his.
fn mine(
    trigger: On<Add, Controlled>,
    robbers: Query<(), With<Player>>,
    mut pending: ResMut<Pending>,
    mut commands: Commands,
) {
    if robbers.contains(trigger.entity) {
        pending.0 = Input::default();
        commands.entity(trigger.entity).insert((
            Me,
            Taken::default(),
            InputMarker::<Input>::default(),
            ActionState::<Input>::default(),
        ));
    }
}

fn show_status(
    line: Res<Line>,
    me: Query<(), With<Me>>,
    mut text: Single<&mut Text, With<Status>>,
) {
    let shown = if me.is_empty() {
        line.status.as_str()
    } else {
        ""
    };
    if text.0 != shown {
        text.0 = shown.to_string();
    }
}

/// The presses so far, counted, sent with every tick.
#[derive(Resource, Default)]
struct Pending(Input);

fn pend(me: Single<&Controls, With<Me>>, mut pending: ResMut<Pending>) {
    let (c, p) = (*me, &mut pending.0);
    let count = |n: &mut u8, pressed: bool| *n = n.wrapping_add(pressed as u8);
    count(&mut p.act, c.act);
    count(&mut p.fire, c.fire);
    count(&mut p.reload, c.reload);
    if let Some(key) = c.slot {
        count(&mut p.slot, true);
        p.key = key as u8;
    }
}

fn buffer(me: Single<(&Controls, &mut ActionState<Input>), With<Me>>, pending: Res<Pending>) {
    let (c, mut state) = me.into_inner();
    state.0 = Input {
        walk: c.walk,
        aim: c.aim,
        sprint: c.sprint,
        crouch: c.crouch,
        torch: c.torch,
        pointer: c.pointer,
        roll: c.roll,
        ..pending.0.clone()
    };
}

/// The server's bank: built here from its seed (again, if the server opened
/// another), and its windows broken as the server's are.
fn arrive(
    states: Query<&BankState>,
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
    if bank.1 != state.seed {
        if new_map.0.is_none() {
            new_map.0 = Some(state.seed);
        }
        return;
    }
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

/// What he asks of his things goes to the server, and is shown done at once:
/// the server's answer is the inventory it sends back.
fn send_ops(
    me: Single<(&Player, &mut Inventory, &mut Ops), With<Me>>,
    mut guards: Query<(Entity, &mut Guard)>,
    mut client: Single<&mut MessageSender<Op>, With<Client>>,
) {
    let (player, mut inventory, mut ops) = me.into_inner();
    for op in ops.0.drain(..) {
        let near = crate::guard::knocked_near(player.body.pos, guards.iter());
        let mut guard = near.and_then(|e| guards.get_mut(e).ok());
        inventory.apply(&op, guard.as_mut().map(|(_, g)| &mut g.pockets));
        client.send::<Orders>(op);
    }
}
