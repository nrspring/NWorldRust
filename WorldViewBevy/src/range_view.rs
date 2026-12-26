//! Shows how far somebody can go from where they are: the ground there is lit up, with a bright
//! line around it. The program says where that is, and `range.wesl` draws it.

use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

use crate::Step;

/// The number that stands for the edge in the picture, and how much higher it is for each map pixel
/// further inside. `range.wesl` has the same numbers.
const EDGE: f32 = 128.0;
const PER_PIXEL: f32 = 48.0;

/// How often the edge is made smoother. It would follow the corners of the cells otherwise.
const SMOOTHER: usize = 4;

/// How many cells the colors go on beyond the edge, so that they are right up to it.
const BEYOND: usize = 3;

pub struct RangeViewPlugin;

impl Plugin for RangeViewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RangeView>()
            .init_resource::<RangePicture>()
            .add_systems(
                Update,
                draw_range
                    .in_set(Step::Draw)
                    .run_if(resource_changed::<RangeView>),
            );
    }
}

/// The part of the map that somebody can get to, divided into small square cells.
#[derive(Clone, Debug, PartialEq)]
pub struct Range {
    /// The north-west corner of the first cell, as a map position.
    pub corner: Vec2,
    /// How wide a cell is, in map pixels.
    pub cell: f32,
    /// How many of them there are in a row.
    pub columns: usize,
    /// How much they have left when they are there, as a share of all that they can have. There is
    /// nothing where they can't go. The cells are row by row, from the north-west corner.
    pub left: Vec<Option<f32>>,
}

/// What is lit up. The program sets it before `Step::Draw`.
#[derive(Resource, Default)]
pub struct RangeView(pub Option<Range>);

/// The same for the graphics card. The first number of a pixel is how much is left there, and the
/// second one is how far it is from the edge.
#[derive(Resource)]
pub struct RangePicture {
    pub image: Handle<Image>,
    /// The part of the map that it is for. It is empty while there is nothing to show.
    pub area: Rect,
}

impl FromWorld for RangePicture {
    fn from_world(world: &mut World) -> Self {
        // In tests, there may be no images.
        let images = world.get_resource_mut::<Assets<Image>>();
        let nothing = || picture(1, vec![[0; 2]]);
        Self {
            image: images.map_or_else(Handle::default, |mut it| it.add(nothing())),
            area: Rect::default(),
        }
    }
}

fn draw_range(
    view: Res<RangeView>,
    mut current: ResMut<RangePicture>,
    mut images: ResMut<Assets<Image>>,
) {
    let Some(range) = &view.0 else {
        // Nobody sees what is left of the picture.
        current.area = Rect::default();
        return;
    };
    let rows = range.left.len() / range.columns;
    let size = range.cell * UVec2::new(range.columns as u32, rows as u32).as_vec2();
    *current = RangePicture {
        image: images.add(picture(range.columns, pixels_of(range))),
        area: Rect::from_corners(range.corner, range.corner + size),
    };
}

fn picture(columns: usize, pixels: Vec<[u8; 2]>) -> Image {
    Image::new(
        Extent3d {
            width: columns as u32,
            height: (pixels.len() / columns) as u32,
            ..default()
        },
        TextureDimension::D2,
        pixels.into_flattened(),
        TextureFormat::Rg8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    )
}

fn pixels_of(range: &Range) -> Vec<[u8; 2]> {
    let depths = depths(range).into_iter();
    let shares = spread(range).into_iter();
    let pixels = shares.zip(depths).map(|(share, depth)| {
        let depth = EDGE + PER_PIXEL * depth * range.cell;
        [255.0 * share, depth].map(|it| it.round().clamp(0.0, 255.0) as u8)
    });
    pixels.collect()
}

/// How much is left in each cell, and also in those next to the edge.
fn spread(range: &Range) -> Vec<f32> {
    let mut shares = range.left.clone();
    for _ in 0..BEYOND {
        let before = shares.clone();
        for (index, share) in shares.iter_mut().enumerate().filter(|it| it.1.is_none()) {
            let near = neighbors(index, range.columns, before.len());
            let near = near.filter_map(|it| before[it]);
            let (sum, count) = near.fold((0.0, 0.0), |(sum, count), it| (sum + it, count + 1.0));
            *share = (count > 0.0).then(|| sum / count);
        }
    }
    shares.into_iter().map(Option::unwrap_or_default).collect()
}

/// The cells around another one.
fn neighbors(index: usize, columns: usize, count: usize) -> impl Iterator<Item = usize> {
    let place = IVec2::new((index % columns) as i32, (index / columns) as i32);
    let size = IVec2::new(columns as i32, (count / columns) as i32);
    let ways = (-1..=1).flat_map(|y| (-1..=1).map(move |x| IVec2::new(x, y)));
    ways.filter(|way| *way != IVec2::ZERO)
        .filter_map(move |way| {
            let near = place + way;
            let is_there = near.cmpge(IVec2::ZERO).all() && near.cmplt(size).all();
            is_there.then(|| near.y as usize * columns + near.x as usize)
        })
}

/// How far inside each cell is, in cells. Outside, that is below 0.
fn depths(range: &Range) -> Vec<f32> {
    let columns = range.columns;
    let to_outside = distances(range.left.iter().map(Option::is_none), columns);
    let to_inside = distances(range.left.iter().map(Option::is_some), columns);
    let depths = to_outside.into_iter().zip(to_inside);
    let depth = |(out, back): (f32, f32)| if out > 0.0 { out - 0.5 } else { 0.5 - back };
    let mut depths: Vec<f32> = depths.map(depth).collect();
    for _ in 0..SMOOTHER {
        for step in [1, columns] {
            depths = smoothed(&depths, step);
        }
    }
    depths
}

/// Mixes every number with the ones that many places before and after it.
fn smoothed(numbers: &[f32], step: usize) -> Vec<f32> {
    let at = |index: usize| numbers[index];
    let mixed = (0..numbers.len()).map(|index| {
        let before = index.checked_sub(step).map_or(at(index), at);
        let after = numbers.get(index + step).copied().unwrap_or(at(index));
        (before + 2.0 * at(index) + after) / 4.0
    });
    mixed.collect()
}

/// About how far the nearest cell is that something is true for, in cells.
fn distances(is_there: impl Iterator<Item = bool>, columns: usize) -> Vec<f32> {
    // More than there can be.
    let far = 1e4;
    let mut distances: Vec<f32> = is_there.map(|it| if it { 0.0 } else { far }).collect();
    let count = distances.len();
    let straight = |one: usize, other: usize| {
        one % columns == other % columns || one / columns == other / columns
    };
    let mut visit = |index: usize| {
        for near in neighbors(index, columns, count) {
            let way = if straight(index, near) { 1.0 } else { 1.4 };
            distances[index] = distances[index].min(distances[near] + way);
        }
    };
    (0..count).for_each(&mut visit);
    (0..count).rev().for_each(&mut visit);
    distances
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A disc in the middle with a radius of a bit more than 10 cells.
    fn disc() -> Range {
        let columns = 31;
        let left = (0..columns * columns).map(|index| {
            let place = UVec2::new((index % columns) as u32, (index / columns) as u32);
            let distance = place.as_vec2().distance(Vec2::splat(15.0));
            (distance <= 10.4).then(|| 1.0 - distance / 10.4)
        });
        Range {
            corner: Vec2::new(5.0, 7.0),
            cell: 0.25,
            columns,
            left: left.collect(),
        }
    }

    #[test]
    fn the_picture_says_how_far_it_is_to_the_edge() {
        let range = disc();
        let pixels = pixels_of(&range);
        let row = |column: usize| pixels[15 * 31 + column];
        let depth = |column: usize| (f32::from(row(column)[1]) - EDGE) / PER_PIXEL;
        assert_eq!(row(15)[0], 255);
        assert_eq!(row(20)[0], 132);
        // It goes down evenly, and the edge is where it should be.
        for column in 17..29 {
            assert!(depth(column) > depth(column + 1), "{column}");
        }
        let expected = |column: f32| 0.25 * (25.4 - column);
        for column in [22, 25, 26, 28] {
            let difference = depth(column) - expected(column as f32);
            assert!(difference.abs() < 0.13, "{column}: {difference}");
        }
        // The colors go on for a bit.
        assert!(row(26)[0] < 30 && row(5 + 15)[0] > row(24)[0]);
        assert_eq!(row(30)[0], 0);
    }

    #[test]
    fn it_is_only_there_as_long_as_it_is_needed() {
        let mut app = App::new();
        app.init_resource::<Assets<Image>>()
            .add_plugins(RangeViewPlugin);
        app.update();
        let area = |app: &App| app.world().resource::<RangePicture>().area;
        assert!(area(&app).is_empty());
        app.insert_resource(RangeView(Some(disc())));
        app.update();
        assert_eq!(area(&app), Rect::new(5.0, 7.0, 12.75, 14.75));
        app.insert_resource(RangeView(None));
        app.update();
        assert!(area(&app).is_empty());
    }
}
