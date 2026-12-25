//! The brush for painting on the map, and which pixels it touches.

use bevy::prelude::*;
use world_view_bevy::{
    map::{Biome, Depth, Form, Landform, Layer, Paint, Surface, Terrain, WorldMap},
    mark::Shape,
    noise::Noise,
    picture::{self, DESERT, FOREST, SNOW},
};

/// How far a fully ragged edge can reach into the brush, as a share of half its width.
const DEEPEST_BITE: f32 = 0.65;

/// Edges of narrower brushes can't be ragged without tearing them apart, and from the wider
/// one on they can be as ragged as they like.
const RAGGED_WIDTHS: (f32, f32) = (3.0, 16.0);

const NOISE: Noise = Noise::new(20_260);

/// What the brush covers land with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coating {
    Biome(Biome),
    Forest,
    /// A clearing in a forest.
    Open,
    /// Not painted. It is what was generated there.
    Generated,
}

impl Coating {
    /// Its color on the map, unless that is different everywhere.
    pub fn color(self) -> Option<picture::Color> {
        let color = match self {
            Self::Biome(Biome::Grassland) | Self::Open => {
                return Some(picture::color(Terrain::Lowland));
            }
            Self::Biome(Biome::Desert) => DESERT,
            Self::Biome(Biome::Snow) => SNOW,
            Self::Forest => FOREST,
            Self::Generated => return None,
        };
        let [red, green, blue] = color.to_array().map(|part| part as u8);
        Some([red, green, blue, 255])
    }
}

#[derive(Resource)]
pub struct Brush {
    /// Whether the left mouse button paints on the map. Otherwise it moves the map.
    pub active: bool,
    /// What the brush paints: land and water, how deep the water is, what the land is like, or
    /// what covers it.
    pub layer: Layer,
    /// What it paints in each of these cases.
    pub surface: Surface,
    pub depth: Depth,
    pub form: Form,
    pub coating: Coating,
    pub shape: Shape,
    /// In map pixels.
    pub width: u32,
    /// From 0 for a clean edge to 1 for one like a wild coast.
    pub raggedness: f32,
}

impl Default for Brush {
    fn default() -> Self {
        Self {
            active: false,
            layer: Layer::Surface,
            surface: Surface::Land,
            depth: Depth::Shallow,
            form: Form::Mountains,
            coating: Coating::Forest,
            shape: Shape::Round,
            width: 40,
            raggedness: 0.5,
        }
    }
}

impl Brush {
    /// What a pixel looks like after the brush has been there.
    pub fn over(&self, paint: Paint) -> Paint {
        match self.layer {
            Layer::Surface => Paint {
                surface: self.surface,
                ..paint
            },
            Layer::Depth => Paint {
                depth: self.depth,
                ..paint
            },
            Layer::Form => Paint {
                form: self.form,
                ..paint
            },
            Layer::Cover => match self.coating {
                // A new desert is empty, but the user can still paint forests on it.
                Coating::Biome(Biome::Desert) => Paint {
                    biome: Some(Biome::Desert),
                    woods: paint.woods.filter(|is_there| !is_there),
                    ..paint
                },
                Coating::Biome(biome) => Paint {
                    biome: Some(biome),
                    ..paint
                },
                Coating::Forest => Paint {
                    woods: Some(true),
                    ..paint
                },
                Coating::Open => Paint {
                    woods: Some(false),
                    ..paint
                },
                Coating::Generated => paint.without(Layer::Cover),
            },
        }
    }

    /// Whether there is anything on a pixel for the brush to change. Nobody would see it
    /// otherwise, and wonder about it later.
    pub fn works_on(&self, map: &WorldMap, index: usize) -> bool {
        match self.layer {
            Layer::Surface => true,
            Layer::Depth => !map.is_land(index),
            // A pass has to go through something.
            Layer::Form if self.form == Form::Pass => {
                map.is_land(index) && map.landform(index) == Landform::Mountains
            }
            Layer::Form | Layer::Cover => map.is_land(index),
        }
    }

    /// Moves a map position to the nearest one that the brush can be centered on. That is
    /// the middle of a pixel for an odd width and a corner for an even one, so that the
    /// brush always covers whole pixels.
    pub fn snap(&self, position: Vec2) -> Vec2 {
        if self.width % 2 == 1 {
            position.floor() + 0.5
        } else {
            position.round()
        }
    }

    /// What the brush covers while it moves in a straight line between two map positions.
    pub fn sweep(&self, from: Vec2, to: Vec2) -> Sweep {
        let width = self.width as f32;
        let (none, full) = RAGGED_WIDTHS;
        let fade = ((width - none) / (full - none)).clamp(0.0, 1.0);
        Sweep {
            shape: self.shape,
            from,
            way: to - from,
            reach: width / 2.0,
            bite: DEEPEST_BITE * self.raggedness * fade,
            feature: (0.9 * width).max(10.0),
        }
    }
}

pub struct Sweep {
    shape: Shape,
    from: Vec2,
    way: Vec2,
    /// Half the width of the brush.
    reach: f32,
    /// How much of the reach the ragged edge can take away, from 0 to 1.
    bite: f32,
    /// The size of the largest bumps in a ragged edge, in map pixels.
    feature: f32,
}

impl Sweep {
    /// The part of the map that has all the pixels in it. It can be empty.
    pub fn area(&self, map: URect) -> URect {
        let to = self.from + self.way;
        let min = (self.from.min(to) - self.reach).floor();
        let max = (self.from.max(to) + self.reach).ceil();
        URect {
            min: min.max(Vec2::ZERO).as_uvec2(),
            max: max.max(Vec2::ZERO).as_uvec2(),
        }
        .intersect(map)
    }

    /// Whether the brush touches a pixel.
    ///
    /// The ragged edge depends on where the pixel is and not on where the brush came from.
    /// That way it stays the same however often the brush passes by.
    pub fn touches(&self, x: u32, y: u32) -> bool {
        let pixel = Vec2::new(x as f32, y as f32) + 0.5;
        if !self.comes_within(self.reach, pixel) {
            return false;
        }
        if self.bite == 0.0 || self.comes_within(self.reach * (1.0 - self.bite), pixel) {
            return true;
        }
        let height = NOISE.layered(pixel / self.feature, 6, 0.56);
        let bite = self.bite * (0.5 + 1.1 * height).clamp(0.0, 1.0);
        self.comes_within(self.reach * (1.0 - bite), pixel)
    }

    /// Whether the center of the brush gets closer than `reach` to a map position. For a
    /// square brush, that is measured along the sides of the map.
    fn comes_within(&self, reach: f32, position: Vec2) -> bool {
        let offset = position - self.from;
        match self.shape {
            Shape::Round => {
                let length_squared = self.way.length_squared();
                let nearest = if length_squared == 0.0 {
                    0.0
                } else {
                    (offset.dot(self.way) / length_squared).clamp(0.0, 1.0)
                };
                offset.distance_squared(nearest * self.way) < reach * reach
            }
            Shape::Square => {
                // The part of the way on which the position is close enough, where the way
                // runs from 0 to 1. It is narrowed down by one direction at a time.
                let (mut start, mut end) = (f32::NEG_INFINITY, f32::INFINITY);
                for (offset, way) in [(offset.x, self.way.x), (offset.y, self.way.y)] {
                    if way == 0.0 {
                        if offset.abs() >= reach {
                            return false;
                        }
                    } else {
                        let (a, b) = ((offset - reach) / way, (offset + reach) / way);
                        start = start.max(a.min(b));
                        end = end.min(a.max(b));
                    }
                }
                start < end && start < 1.0 && end > 0.0
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: URect = URect {
        min: UVec2::ZERO,
        max: UVec2::splat(100),
    };

    fn brush(shape: Shape, width: u32, raggedness: f32) -> Brush {
        Brush {
            shape,
            width,
            raggedness,
            ..default()
        }
    }

    #[test]
    fn a_new_desert_is_empty() {
        let mut brush = Brush {
            layer: Layer::Cover,
            ..default()
        };
        let wooded = brush.over(Paint::default());
        assert_eq!((wooded.biome, wooded.woods), (None, Some(true)));
        brush.coating = Coating::Biome(Biome::Snow);
        let snowy = brush.over(wooded);
        assert_eq!(
            (snowy.biome, snowy.woods),
            (brush_biome(&brush), Some(true))
        );
        brush.coating = Coating::Biome(Biome::Desert);
        let desert = brush.over(snowy);
        assert_eq!((desert.biome, desert.woods), (brush_biome(&brush), None));
        brush.coating = Coating::Open;
        assert_eq!(brush.over(desert).woods, Some(false));
        brush.coating = Coating::Generated;
        assert_eq!(brush.over(desert), Paint::default());
    }

    fn brush_biome(brush: &Brush) -> Option<Biome> {
        match brush.coating {
            Coating::Biome(biome) => Some(biome),
            _ => None,
        }
    }

    /// The pixels that a brush touches on its way between two positions.
    fn touched(brush: &Brush, from: Vec2, to: Vec2) -> Vec<UVec2> {
        let sweep = brush.sweep(brush.snap(from), brush.snap(to));
        let area = sweep.area(MAP);
        (area.min.y..area.max.y)
            .flat_map(|y| (area.min.x..area.max.x).map(move |x| UVec2::new(x, y)))
            .filter(|pixel| sweep.touches(pixel.x, pixel.y))
            .collect()
    }

    #[test]
    fn a_brush_is_exactly_as_wide_as_it_says() {
        let at = Vec2::new(50.3, 40.8);
        for shape in [Shape::Round, Shape::Square] {
            for width in [1, 2, 3, 10, 31] {
                let pixels = touched(&brush(shape, width, 0.0), at, at);
                let columns = pixels.iter().map(|pixel| pixel.x);
                let rows = pixels.iter().map(|pixel| pixel.y);
                assert_eq!(
                    columns.clone().max().unwrap() - columns.min().unwrap() + 1,
                    width
                );
                assert_eq!(rows.clone().max().unwrap() - rows.min().unwrap() + 1, width);
                if shape == Shape::Square {
                    assert_eq!(pixels.len() as u32, width * width);
                }
            }
        }
        // The narrowest one touches the pixel under the cursor.
        let single = touched(&brush(Shape::Round, 1, 1.0), at, at);
        assert_eq!(single, [UVec2::new(50, 40)]);
    }

    #[test]
    fn fast_strokes_have_no_gaps() {
        for shape in [Shape::Round, Shape::Square] {
            for to in [
                Vec2::new(90.0, 33.0),
                Vec2::new(22.0, 95.0),
                Vec2::new(5.0, 5.0),
            ] {
                let from = Vec2::splat(20.0);
                let pixels = touched(&brush(shape, 1, 0.0), from, to);
                // Walk from pixel to pixel for as long as there is a new neighbor.
                let mut reached = vec![from.as_uvec2()];
                let mut next = 0;
                while let Some(&pixel) = reached.get(next) {
                    for &other in &pixels {
                        if other.chebyshev_distance(pixel) == 1 && !reached.contains(&other) {
                            reached.push(other);
                        }
                    }
                    next += 1;
                }
                assert_eq!(reached.len(), pixels.len());
                assert!(reached.contains(&to.as_uvec2()));
            }
        }
    }

    #[test]
    fn a_ragged_edge_stays_inside_the_brush_and_leaves_its_middle_alone() {
        let at = Vec2::splat(50.0);
        for shape in [Shape::Round, Shape::Square] {
            let clean = touched(&brush(shape, 60, 0.0), at, at);
            let ragged = touched(&brush(shape, 60, 1.0), at, at);
            assert!(ragged.len() < clean.len());
            assert!(ragged.iter().all(|pixel| clean.contains(pixel)));

            let middle = touched(&brush(shape, 20, 0.0), at, at);
            assert!(middle.iter().all(|pixel| ragged.contains(pixel)));
        }
    }

    #[test]
    fn a_ragged_edge_does_not_depend_on_how_the_stroke_was_split_up() {
        let brush = brush(Shape::Round, 30, 0.8);
        let (from, middle, to) = (
            Vec2::new(20.0, 50.0),
            Vec2::new(50.0, 50.0),
            Vec2::new(80.0, 50.0),
        );
        let whole = touched(&brush, from, to);
        let mut parts = touched(&brush, from, middle);
        parts.extend(touched(&brush, middle, to));
        assert!(whole.iter().all(|pixel| parts.contains(pixel)));
        assert!(parts.iter().all(|pixel| whole.contains(pixel)));
    }

    #[test]
    fn only_pixels_on_the_map_are_touched() {
        let brush = brush(Shape::Square, 10, 0.0);
        let corner = touched(&brush, Vec2::ZERO, Vec2::ZERO);
        assert_eq!(corner.len(), 25);
        let outside = Vec2::new(-50.0, 300.0);
        assert!(touched(&brush, outside, outside).is_empty());
    }
}
