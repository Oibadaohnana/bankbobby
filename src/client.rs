//! The game as a player sees it: the window, the camera, the HUD, and the
//! bank built to be drawn, offline or `--connect`ed to a server.

use bevy::camera::Hdr;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::window::{PresentMode, WindowMode, WindowResolution};

use crate::player::{Me, Player, Terrain, spawn_robber};
use crate::render::{Lamps, RenderPlugin, WorldMaterial, WorldMaterials};
use crate::{NewMap, WorldPart, dev, guard, guns, hearing, inventory, map, net, player, smash};

#[derive(Resource)]
struct Current {
    seed: u64,
    rooms: usize,
    props: usize,
    lamps: usize,
}

#[derive(Component)]
struct Hud;

pub fn run(seed: u64, args: &[String]) {
    // `--connect` alone joins the bank at bank.buggly.de.
    let url = args.iter().position(|a| a == "--connect").map(|i| {
        args.get(i + 1)
            .filter(|u| !u.starts_with("--"))
            .map_or(net::DEFAULT_URL.to_string(), |u| u.clone())
    });
    let (w, h) = dev::window_size();
    let smoke = dev::smoke_frames().is_some();
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "Bank Bobbery".into(),
            resolution: WindowResolution::new(w, h),
            present_mode: if smoke {
                PresentMode::AutoNoVsync
            } else {
                PresentMode::AutoVsync
            },
            ..default()
        }),
        ..default()
    }))
    .add_plugins(FrameTimeDiagnosticsPlugin::default())
    .add_plugins(crate::game())
    .add_plugins((
        RenderPlugin,
        hearing::client::HearingPlugin,
        crate::inventory_ui::InventoryUiPlugin,
        crate::prompt::PromptPlugin,
        crate::zones::ZonesPlugin,
        dev::DevPlugin,
    ))
    .insert_resource(ClearColor(Color::srgb(0.01, 0.012, 0.02)))
    .insert_resource(NewMap(None))
    .init_resource::<WorldMaterials>()
    .init_resource::<Lamps>()
    .add_systems(Startup, setup)
    .add_systems(Update, (keys, build_map, hud).chain());
    match url {
        Some(url) => app.add_plugins(net::client::ClientPlugin { url }),
        None => app.insert_resource(NewMap(Some(seed))),
    };
    app.run();
}

fn setup(mut commands: Commands) {
    let scale = dev::env("BB_ZOOM")
        .and_then(|z| z.parse().ok())
        .unwrap_or(0.7f32);
    commands.spawn((
        Camera2d,
        Hdr,
        Tonemapping::None,
        Bloom {
            intensity: 0.12,
            ..Bloom::NATURAL
        },
        Projection::Orthographic(OrthographicProjection {
            scale,
            ..OrthographicProjection::default_2d()
        }),
    ));
    commands.spawn((
        Hud,
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(14.0),
            ..default()
        },
        TextColor(Color::srgba(0.85, 0.85, 0.8, 0.85)),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(8.0),
            top: Val::Px(8.0),
            padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.02, 0.6)),
    ));
}

fn keys(
    input: Res<ButtonInput<KeyCode>>,
    current: Option<Res<Current>>,
    mut new_map: ResMut<NewMap>,
    mut window: Query<&mut Window>,
    online: Option<Res<net::Online>>,
) {
    if input.just_pressed(KeyCode::F5) && online.is_none() {
        let next = current.map_or(1, |c| {
            c.seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407)
                % 100_000
        });
        new_map.0 = Some(next);
    }
    if input.just_pressed(KeyCode::F11)
        && let Ok(mut w) = window.single_mut()
    {
        w.mode = match w.mode {
            WindowMode::Windowed => WindowMode::BorderlessFullscreen(MonitorSelection::Current),
            _ => WindowMode::Windowed,
        };
    }
}

#[allow(clippy::too_many_arguments)]
fn build_map(
    mut commands: Commands,
    mut new_map: ResMut<NewMap>,
    old: Query<Entity, With<WorldPart>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<WorldMaterial>>,
    mut world_materials: ResMut<WorldMaterials>,
    mut lamps: ResMut<Lamps>,
    online: Option<Res<net::Online>>,
) {
    let Some(seed) = new_map.0.take() else {
        return;
    };
    let map = crate::open_bank(&mut commands, &old, seed, online.is_none());
    crate::render::spawn_map(
        &mut commands,
        &map,
        &mut meshes,
        &mut images,
        &mut materials,
        &mut world_materials,
        &mut lamps,
    );
    if online.is_none() {
        let spawn = dev::tile("BB_SPAWN").unwrap_or(map.spawn);
        let me = spawn_robber(&mut commands, spawn);
        commands.entity(me).insert(Me);
    }
    commands.insert_resource(Current {
        seed,
        rooms: map.rooms.len(),
        props: map.props.len(),
        lamps: map.lights.len(),
    });
    commands.insert_resource(smash::Bank(map, seed));
}

#[allow(clippy::too_many_arguments)]
fn hud(
    current: Option<Res<Current>>,
    me: Single<
        (
            &Player,
            &player::Controls,
            &guard::Spotted,
            &guns::Gunplay,
            &inventory::Inventory,
        ),
        With<Me>,
    >,
    terrain: Option<Res<Terrain>>,
    bank: Option<Res<smash::Bank>>,
    order: Res<guard::client::Order>,
    heard: Res<guard::Heard>,
    diagnostics: Res<DiagnosticsStore>,
    mut text: Query<&mut Text, With<Hud>>,
) {
    let (Some(current), Some(terrain), Some(bank), Ok(mut text)) =
        (current, terrain, bank, text.single_mut())
    else {
        return;
    };
    let (player, controls, spotted, gun, inventory) = *me;
    let fps = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|d| d.smoothed())
        .unwrap_or(0.0);
    let b = &player.body;
    let state = if b.is_rolling() {
        "rolling"
    } else if player.hideout(&terrain).is_some() {
        "hidden in the plants"
    } else if player.in_cover(&terrain) {
        "crouching, in cover"
    } else if b.is_crouching() {
        "crouching"
    } else if b.is_sprinting() {
        "sprinting"
    } else if b.speed > 1.0 {
        "walking"
    } else {
        "standing"
    };
    let (x, y) = map::tile_of(b.pos);
    let zone = bank.0.zone(x, y);
    let off_limits = if guard::ROBBER.allowed(zone) {
        ""
    } else {
        ", off limits"
    };
    let zone = format!("zone {} {zone:?}{off_limits}", zone as u8).to_lowercase();
    let torch = if controls.torch { "on" } else { "off" };
    let roll = if b.roll_cooling() > 0.0 {
        "cooling"
    } else {
        "ready"
    };
    let guard = match (order.0, spotted.0) {
        (true, _) => "   click where the guard goes",
        (_, true) => "   THE GUARD SEES YOU",
        _ if heard.0 => "   the guard heard something",
        _ => "",
    };
    let pistol = match inventory.held().map(|i| &inventory.items[i]) {
        Some(p) if p.kind == inventory::Kind::Pistol => {
            let spare: u32 = inventory
                .items
                .iter()
                .filter(|i| i.kind == inventory::Kind::Rounds)
                .map(|i| i.count)
                .sum();
            let state = if gun.reload > 0.0 { "  reloading" } else { "" };
            format!("   pistol {} | {spare}{state}", p.count)
        }
        _ => String::new(),
    };
    text.0 = format!(
        "BANK BOBBERY   bank #{}  ({} rooms, {} props, {} lamps)   {:.0} fps\n\
         WASD walk | mouse aim | Shift sprint | C crouch | Space/Alt roll | F flashlight | Tab inventory | 1-4 quick slots\n\
         E knock out from behind | T then click send the guard | R reload | Z zones | wheel zoom | F5 new bank | F11 full screen\n\
         health {}/3   {zone}   {state}   roll {roll}   flashlight {torch}{pistol}{guard}",
        current.seed, current.rooms, current.props, current.lamps, fps, gun.health
    );
}
