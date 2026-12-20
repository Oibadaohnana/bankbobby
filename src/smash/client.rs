use super::*;
use crate::render::WorldMaterials;

pub fn add(app: &mut App) {
    if crate::drawn(app) {
        app.add_systems(
            Update,
            redraw
                .after(smash)
                .run_if(resource_exists_and_changed::<Bank>),
        );
    }
}

/// The tiles texture follows the bank.
fn redraw(
    bank: Res<Bank>,
    world_materials: Res<WorldMaterials>,
    mut images: ResMut<Assets<Image>>,
) {
    if let Some(mut image) = images.get_mut(&world_materials.tiles)
        && let Some(data) = image.data.as_mut()
    {
        for (i, t) in bank.0.tiles.iter().enumerate() {
            data[i * 4 + 1] = t.wall as u8;
            data[i * 4 + 3] = t.deco;
        }
    }
}
