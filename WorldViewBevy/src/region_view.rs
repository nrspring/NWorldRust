//! Decides how the regions show on the map. `regions.wesl` draws them.

use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

use crate::{
    Step,
    camera::Viewpoint,
    controls::{Keys, Pointer},
    map::WorldMap,
    region::RegionId,
};

/// How many pixels the picture of the owners has along each side. There is one for each number that
/// a region can have. `regions.wesl` has the same number.
const SIDE: usize = 128;

pub struct RegionViewPlugin;

impl Plugin for RegionViewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RegionView>()
            .init_resource::<OwnerPicture>()
            .add_systems(
                Update,
                (
                    (use_key, mark_region)
                        .after(Step::Navigate)
                        .before(Step::Show),
                    draw_owners.in_set(Step::Draw),
                )
                    .run_if(resource_exists::<WorldMap>),
            );
    }
}

/// Somebody who regions belong to.
#[derive(Clone, Debug, PartialEq)]
pub struct Owner {
    pub color: Color,
    pub regions: Vec<RegionId>,
}

/// How the user wants to see regions.
#[derive(Resource)]
pub struct RegionView {
    /// Whether there are lines between them. With colors, there always are.
    pub has_borders: bool,
    /// Whether each has the color of its kind as well. That is only for the time in which the
    /// user is busy with them, because it hides what the land looks like.
    pub has_colors: bool,
    /// The one under the cursor, which stands out as long as there are colors.
    pub marked: Option<RegionId>,
    /// Those who have regions. No region has more than one owner.
    pub owners: Vec<Owner>,
    /// Whether their regions are in their colors, with a line around them.
    pub shows_owners: bool,
    /// One that somebody could get now, with their color. It stands out whatever else is shown.
    pub offered: Option<(RegionId, Color)>,
    /// Whether the B key turns the lines on and off. A program can have another use for it.
    pub has_key: bool,
    /// The only region that shows, if the map is about a single one. There is nothing but mist
    /// around it then, and no minimap.
    pub only: Option<RegionId>,
}

impl Default for RegionView {
    fn default() -> Self {
        Self {
            has_borders: true,
            has_colors: false,
            marked: None,
            owners: Vec::new(),
            shows_owners: true,
            offered: None,
            has_key: true,
            only: None,
        }
    }
}

fn use_key(keys: Keys, mut view: ResMut<RegionView>) {
    if view.has_key && keys.just_pressed(KeyCode::KeyB) {
        view.has_borders = !view.has_borders;
    }
}

fn mark_region(
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    pointer: Pointer,
    mut view: ResMut<RegionView>,
) {
    let is_wanted = view.has_colors && !map.regions().is_empty() && pointer.is_on_map();
    let place = is_wanted.then(|| pointer.place(&viewpoint, &map)).flatten();
    let is_on_map = |place: &Vec2| Rect::from_corners(Vec2::ZERO, map.size()).contains(*place);
    let marked = place.map(Vec3::xz).filter(is_on_map).and_then(|place| {
        let pixel = place.as_uvec2().min(map.area().max - 1);
        map.region_at(map.index(pixel.x, pixel.y))
    });
    if view.marked != marked {
        view.marked = marked;
    }
}

/// Says who owns which region, for the graphics card.
#[derive(Resource)]
pub struct OwnerPicture {
    pub image: Handle<Image>,
    /// The owners that are on it.
    drawn: Vec<Owner>,
}

impl FromWorld for OwnerPicture {
    fn from_world(world: &mut World) -> Self {
        // In tests, there may be no images.
        let images = world.get_resource_mut::<Assets<Image>>();
        Self {
            image: images.map_or_else(Handle::default, |mut it| it.add(picture_of(&[]))),
            drawn: Vec::new(),
        }
    }
}

fn draw_owners(
    view: Res<RegionView>,
    mut picture: ResMut<OwnerPicture>,
    mut images: ResMut<Assets<Image>>,
) {
    if picture.drawn != view.owners {
        *picture = OwnerPicture {
            image: images.add(picture_of(&view.owners)),
            drawn: view.owners.clone(),
        };
    }
}

/// Every region has the pixel with its number, in the color of its owner. Instead of how much
/// shines through, there is the number of the owner, or 0 for nobody.
fn picture_of(owners: &[Owner]) -> Image {
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    for (index, owner) in owners.iter().enumerate() {
        let [red, green, blue, _] = Srgba::from(owner.color).to_u8_array();
        // Only neighbors have to have different numbers, so it does no harm to use them again.
        let number = (index % usize::from(u8::MAX) + 1) as u8;
        for region in &owner.regions {
            pixels[region.number()] = [red, green, blue, number];
        }
    }
    Image::new(
        Extent3d {
            width: SIDE as u32,
            height: SIDE as u32,
            ..default()
        },
        TextureDimension::D2,
        pixels.into_flattened(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::region::RegionKind;

    #[test]
    fn every_region_has_the_color_of_its_owner() {
        let region = |number| RegionId::new(RegionKind::Land, number);
        let owner = |color, numbers: &[usize]| Owner {
            color,
            regions: numbers.iter().copied().map(region).collect(),
        };
        let red = owner(Color::srgb_u8(200, 10, 20), &[1, 300]);
        let blue = owner(Color::srgb_u8(0, 30, 250), &[RegionId::MOST]);
        let picture = picture_of(&[red, blue]);
        let pixels = picture.data.unwrap();
        let pixel = |number: usize| &pixels[4 * number..4 * number + 4];
        assert_eq!(pixel(1), [200, 10, 20, 1]);
        assert_eq!(pixel(300), [200, 10, 20, 1]);
        assert_eq!(pixel(RegionId::MOST), [0, 30, 250, 2]);
        assert_eq!(pixel(2), [0; 4]);
        assert_eq!(pixels.len(), 4 * (RegionId::MOST + 1));
    }
}
