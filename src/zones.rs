//! Where the robber may not be: Z tints the floors by zone, and off limits a
//! frame round the screen and a banner say so, flashing as he steps in.

use crate::dev::Script;
use crate::guard::ROBBER;
use crate::map::{Zone, tile_of};
use crate::player::{Me, Player};
use crate::render::ShowZones;
use crate::smash::Bank;
use bevy::prelude::*;

/// The banner shows this long after he steps in, flashing for the first second.
const BANNER: f32 = 3.0;

#[derive(Component)]
struct Frame;

#[derive(Component)]
struct Banner;

pub struct ZonesPlugin;

impl Plugin for ZonesPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn)
            .add_systems(Update, (toggle, warn.run_if(resource_exists::<Bank>)));
    }
}

/// As world.wgsl's ZONE_STAFF and ZONE_SECURE.
fn colour(zone: Zone) -> Color {
    match zone {
        Zone::Secure => Color::srgb(0.85, 0.3, 1.0),
        _ => Color::srgb(1.0, 0.78, 0.25),
    }
}

fn spawn(mut commands: Commands) {
    commands.spawn((
        Frame,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            border: UiRect::all(Val::Px(5.0)),
            ..default()
        },
        Visibility::Hidden,
    ));
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            top: Val::Percent(14.0),
            justify_content: JustifyContent::Center,
            ..default()
        })
        .with_child((
            Banner,
            Text::new(""),
            TextFont {
                font_size: FontSize::Px(22.0),
                ..default()
            },
            TextColor(Color::srgb(0.05, 0.04, 0.06)),
            Node {
                padding: UiRect::axes(Val::Px(14.0), Val::Px(6.0)),
                ..default()
            },
            Visibility::Hidden,
        ));
}

fn toggle(keys: Res<ButtonInput<KeyCode>>, script: Res<Script>, mut zones: ResMut<ShowZones>) {
    if keys.just_pressed(KeyCode::KeyZ) || script.pressed("Zones") {
        zones.0 = !zones.0;
    }
}

#[allow(clippy::type_complexity)]
fn warn(
    time: Res<Time>,
    player: Single<&Player, With<Me>>,
    bank: Res<Bank>,
    mut was: Local<Option<Zone>>,
    mut since: Local<f32>,
    mut frame: Query<(&mut BorderColor, &mut Visibility), With<Frame>>,
    mut banner: Query<
        (&mut Text, &mut BackgroundColor, &mut Visibility),
        (With<Banner>, Without<Frame>),
    >,
) {
    let (x, y) = tile_of(player.body.pos);
    let zone = bank.0.zone(x, y);
    let off = !ROBBER.allowed(zone);
    if *was != Some(zone) {
        *was = Some(zone);
        *since = 0.0;
    }
    *since += time.delta_secs();
    let flash = if *since < 1.0 && (*since * 6.0).fract() > 0.5 {
        0.35
    } else {
        1.0
    };
    let c = colour(zone);
    if let Ok((mut border, mut vis)) = frame.single_mut() {
        *border = BorderColor::all(c.with_alpha(0.7 * flash));
        *vis = if off {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
    if let Ok((mut text, mut back, mut vis)) = banner.single_mut() {
        text.0 = match zone {
            Zone::Secure => "SECURE AREA  -  any guard who sees you gives chase",
            _ => "STAFF ONLY  -  any guard who sees you gives chase",
        }
        .into();
        back.0 = c.with_alpha(0.9 * flash);
        *vis = if off && *since < BANNER {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
}
