//! What the user does to lakes and rivers by hand.
//!
//! The user only says where. A river that starts somewhere finds its own way to the sea, and a
//! lake gets its shape from the valley that it is in. So all of this stays true when the ground
//! changes, even though it may look different then.

use bevy::math::{UVec2, Vec2};
use serde::{Deserialize, Serialize};
use world_view_bevy::grid::{NOWHERE, pixel_size};

use crate::{courses::mark_rivers, lakes::Plan, waterways::Site};

/// Something that the user did with one click.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ByHand {
    /// The map pixel.
    pub x: u32,
    pub y: u32,
    pub what: What,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum What {
    /// A river starts here.
    Spring,
    /// The valley here is flooded.
    Lake {
        /// About how large the lake is, in map pixels.
        width: u32,
    },
    /// What was here until then is gone: a lake, or a river with everything that flows into it.
    Dry,
}

/// How much water comes out of a spring that the user made, as the area in square units that
/// would have as much of it.
const SPRING: f32 = 700.0;

/// How far from a river the user can click to mean it, in units and in map pixels. The larger
/// one counts.
const NEAR: (f32, f32) = (5.0, 7.0);

/// The same in map pixels, for a map of some size.
pub fn reach(map: UVec2) -> f32 {
    (NEAR.0 / pixel_size(map)).max(NEAR.1)
}

/// Where there are lakes and rivers that don't follow from the size of a stream.
#[derive(Default)]
pub struct Wishes {
    pub lakes: Vec<Plan>,
    /// The streams that are rivers from there on down to the sea.
    pub springs: Vec<u32>,
}

impl Site<'_> {
    /// Does everything that the user did, in the same order. The lakes are the generated ones.
    pub fn follow(&mut self, by_hand: &[ByHand], lakes: Vec<Plan>) -> Wishes {
        let mut wishes = Wishes {
            lakes,
            springs: Vec::new(),
        };
        let mut made = 0;
        for deed in by_hand {
            let place = (UVec2::new(deed.x, deed.y).as_vec2() + 0.5) * self.pixels.cell;
            match deed.what {
                What::Spring => {
                    let stream = self.numbers[self.grid.index_at(place)];
                    if stream != NOWHERE {
                        wishes.springs.push(stream);
                    }
                }
                What::Lake { width } => {
                    let width = width as f32 * self.pixels.cell;
                    let seed = deed.x.wrapping_mul(0x9E37_79B1) ^ deed.y;
                    if let Some(plan) = Plan::around(self, place, width, seed) {
                        // It takes the place of generated ones. Those are at the end.
                        let mut number = 0;
                        wishes.lakes.retain(|other| {
                            number += 1;
                            number <= made || !other.is_near(self, &plan)
                        });
                        let same = wishes.lakes.iter_mut().find(|it| it.outlet == plan.outlet);
                        match same {
                            Some(other) => *other = plan,
                            None => {
                                wishes.lakes.insert(made, plan);
                                made += 1;
                            }
                        }
                    }
                }
                What::Dry => made -= self.dry_up(&mut wishes, place, made),
            }
        }
        for &spring in &wishes.springs {
            self.add_water(spring, SPRING);
        }
        wishes
    }

    /// Changes how much water flows through a stream, and through all that it flows into.
    fn add_water(&mut self, stream: u32, water: f32) {
        let mut next = stream;
        while next != NOWHERE {
            self.water[next as usize] += water;
            next = self.flow.streams[next as usize].into;
        }
    }

    /// Removes the lake or river at a place. The first lakes are the ones that the user made.
    /// Returns how many of those are gone.
    fn dry_up(&mut self, wishes: &mut Wishes, place: Vec2, made: usize) -> usize {
        let near = NEAR.0.max(NEAR.1 * self.pixels.cell);
        let lakes = wishes.lakes.iter().enumerate();
        let lake = lakes
            .map(|(number, plan)| (number, plan.farness(self, place)))
            .filter(|(_, farness)| *farness < 1.1)
            .min_by(|(_, a), (_, b)| a.total_cmp(b));
        if let Some((number, _)) = lake {
            wishes.lakes.remove(number);
            return usize::from(number < made);
        }

        let is_river = mark_rivers(self, wishes);
        let rivers = (0..is_river.len() as u32).filter(|&stream| is_river[stream as usize]);
        let nearest = rivers
            .map(|stream| {
                let distance = self.place(stream).distance(place);
                (stream, distance / (near + self.farthest_off(stream)))
            })
            .filter(|(_, farness)| *farness < 1.0)
            .min_by(|(_, a), (_, b)| a.total_cmp(b));
        let Some((river, _)) = nearest else {
            return 0;
        };
        self.add_water(river, -self.water[river as usize]);
        // Streams come after the ones that they flow into.
        let mut is_dry = vec![false; is_river.len()];
        for stream in river as usize..is_dry.len() {
            let into = self.flow.streams[stream].into;
            is_dry[stream] = stream == river as usize || into != NOWHERE && is_dry[into as usize];
            if is_dry[stream] {
                self.water[stream] = 0.0;
            }
        }
        wishes.springs.retain(|&spring| !is_dry[spring as usize]);
        let is_gone = |lake: &Plan| is_dry[lake.outlet as usize];
        let gone = wishes.lakes.iter().take(made).filter(|it| is_gone(it));
        let gone = gone.count();
        wishes.lakes.retain(|lake| !is_gone(lake));
        gone
    }
}

#[cfg(test)]
mod tests {
    use world_view_bevy::{
        grid::Grid,
        map::{Landform, Relief, SHORE},
    };

    use super::*;
    use crate::{
        continents::{self, ContinentSettings},
        landscape::{self, MountainSettings, Progress},
        waterways::{self, Facts, RiverSettings, Waterways},
    };

    const MAP: UVec2 = UVec2::new(512, 384);

    struct World {
        land: Vec<bool>,
        settings: RiverSettings,
    }

    impl World {
        fn new(seed: u32) -> Self {
            let settings = ContinentSettings {
                seed,
                ..Default::default()
            };
            Self {
                land: continents::generate(&settings, MAP.x, MAP.y).pixels,
                settings: RiverSettings {
                    seed,
                    ..Default::default()
                },
            }
        }

        /// Only has what is made by hand.
        fn without_rivers(seed: u32) -> Self {
            let mut world = Self::new(seed);
            (world.settings.rivers, world.settings.lakes) = (0.0, 0);
            world
        }

        fn ground(&self) -> Relief {
            let settings = MountainSettings {
                seed: self.settings.seed,
                ..Default::default()
            };
            let made = landscape::generate(&settings, MAP, &self.land, &Progress::default());
            made.unwrap().relief
        }

        fn lay(&self, by_hand: &[ByHand]) -> Waterways {
            let (settings, land) = (&self.settings, &self.land);
            let progress = Progress::default();
            waterways::generate(settings, by_hand, MAP, land, self.ground(), &progress).unwrap()
        }

        /// The places on land that are far from the sea and from each other.
        fn inland(&self) -> Vec<usize> {
            let pixels = Grid::over(MAP, 1);
            let sea: Vec<bool> = self.land.iter().map(|land| !land).collect();
            let distances = pixels.distances(&sea);
            let mut places: Vec<usize> = Vec::new();
            for index in (0..pixels.len()).filter(|&index| distances[index] > 25) {
                let is_far = |&other: &usize| {
                    pixels.center(index).distance(pixels.center(other)) > 60.0 * pixels.cell
                };
                if places.iter().all(is_far) {
                    places.push(index);
                }
            }
            assert!(places.len() > 3);
            places
        }
    }

    fn click(index: usize, what: What) -> ByHand {
        ByHand {
            x: index as u32 % MAP.x,
            y: index as u32 / MAP.x,
            what,
        }
    }

    fn is_water(made: &Waterways, index: usize) -> bool {
        made.relief.fresh[index] >= SHORE
    }

    /// Whether there is water close to a place that leads to the sea.
    fn reaches_sea(world: &World, made: &Waterways, index: usize) -> bool {
        let pixels = Grid::over(MAP, 1);
        let waters = pixels.areas(|index| world.land[index] && is_water(made, index), true);
        let near = |&other: &usize| pixels.center(index).distance(pixels.center(other)) < 12.0;
        let found = (0..pixels.len()).filter(near).map(|index| waters.of[index]);
        let found: Vec<u32> = found.filter(|&water| water != NOWHERE).collect();
        (0..pixels.len()).any(|index| {
            let is_at_sea = || pixels.around(index).any(|(other, _)| !world.land[other]);
            found.contains(&waters.of[index]) && is_at_sea()
        })
    }

    #[test]
    fn every_spring_starts_a_river_to_the_sea() {
        for seed in 0..3 {
            let world = World::without_rivers(seed);
            for place in world.inland() {
                let made = world.lay(&[click(place, What::Spring)]);
                let Facts { rivers, lakes, .. } = made.facts;
                assert_eq!((rivers, lakes), (1, 0));
                assert!(reaches_sea(&world, &made, place), "seed {seed}, {place}");
            }
        }
    }

    #[test]
    fn lakes_are_where_they_should_be_and_about_as_large() {
        for seed in 0..3 {
            let world = World::without_rivers(seed);
            let ground = world.ground();
            for place in world.inland() {
                let made = world.lay(&[click(place, What::Lake { width: 30 })]);
                assert_eq!(made.facts.lakes, 1);
                // On a mountain, it is in a valley next to it.
                if ground.landforms[place] == Landform::Mountains {
                    continue;
                }
                assert!(is_water(&made, place), "seed {seed}, {place}");
                let level = made.relief.elevations[place];
                let pixels = 0..world.land.len();
                let is_lake = |&index: &usize| {
                    is_water(&made, index) && made.relief.elevations[index] == level
                };
                let size = pixels.filter(is_lake).count();
                // A round lake would have about 700 pixels.
                assert!((170..800).contains(&size), "seed {seed}, {place}: {size}");
                assert!(reaches_sea(&world, &made, place));
            }
        }
    }

    #[test]
    fn what_is_made_by_hand_leaves_the_other_rivers_alone() {
        let world = World::new(3);
        let before = world.lay(&[]);
        let grid = Grid::over(MAP, 1);
        let sea: Vec<bool> = world.land.iter().map(|land| !land).collect();
        let coast = grid.distances(&sea);
        let water: Vec<bool> = (0..grid.len()).map(|it| is_water(&before, it)).collect();
        let away = grid.distances(&water);
        let inland = (0..grid.len()).filter(|&index| coast[index] > 10);
        let place = inland.max_by_key(|&index| away[index]).unwrap();
        let after = world.lay(&[click(place, What::Spring)]);
        assert!(
            after.facts.rivers + after.facts.tributaries
                > before.facts.rivers + before.facts.tributaries
        );
        assert_eq!(after.facts.lakes, before.facts.lakes);
        // Some get wider, because there is more water in them.
        let water = (0..world.land.len()).filter(|&it| world.land[it] && is_water(&before, it));
        let water: Vec<usize> = water.collect();
        let kept = water.iter().filter(|&&index| is_water(&after, index));
        assert!(kept.count() > water.len() * 95 / 100);
    }

    #[test]
    fn whatever_there_is_can_be_removed() {
        let world = World::without_rivers(1);
        let places = world.inland();
        let mut by_hand = vec![
            click(places[0], What::Spring),
            click(places[1], What::Lake { width: 30 }),
            click(places[2], What::Spring),
        ];
        let before = world.lay(&by_hand).facts;
        assert_eq!(before.lakes, 1);
        for (gone, &place) in (1..).zip(&places[..3]) {
            by_hand.push(click(place, What::Dry));
            let after = world.lay(&by_hand);
            assert!(!is_water(&after, place));
            assert_eq!(after.facts.lakes, usize::from(gone < 2));
        }
        // The river that left the lake went with it, and nothing else is there.
        let none = world.lay(&by_hand);
        assert_eq!((none.facts.rivers, none.facts.lakes), (0, 0));
        assert!(none.relief.elevations == world.ground().elevations);

        // It can have a river again.
        by_hand.push(click(places[0], What::Spring));
        assert_eq!(world.lay(&by_hand).facts.rivers, 1);
    }

    #[test]
    fn generated_lakes_and_rivers_can_be_removed_too() {
        let world = World::new(2);
        let before = world.lay(&[]);
        let pixels = 0..world.land.len();
        let deepest = pixels.filter(|&index| world.land[index]);
        let deepest = deepest.max_by_key(|&index| before.relief.fresh[index]);
        let after = world.lay(&[click(deepest.unwrap(), What::Dry)]);
        assert_eq!(after.facts.lakes + 1, before.facts.lakes);
        assert_eq!(after.facts.missing_lakes, before.facts.missing_lakes);

        // Where a river reaches the sea, all of it goes away.
        let grid = Grid::over(MAP, 1);
        let mouth = (0..grid.len()).find(|&index| {
            let is_at_sea = || grid.around(index).any(|(other, _)| !world.land[other]);
            world.land[index] && is_water(&after, index) && is_at_sea()
        });
        let mouth = mouth.unwrap();
        let without = world.lay(&[click(mouth, What::Dry)]);
        assert!(!is_water(&without, mouth));
        assert_eq!(without.facts.rivers + 1, before.facts.rivers);
    }

    #[test]
    fn clicks_that_make_no_sense_do_nothing() {
        let world = World::new(4);
        let before = world.lay(&[]);
        let sea = world.land.iter().position(|land| !land).unwrap();
        let far = ByHand {
            x: 5000,
            y: 5000,
            what: What::Spring,
        };
        let clicks = [
            click(sea, What::Spring),
            click(sea, What::Dry),
            click(sea, What::Lake { width: 0 }),
            far,
        ];
        let after = world.lay(&clicks);
        assert_eq!(after.facts.rivers, before.facts.rivers);
        assert_eq!(after.facts.lakes, before.facts.lakes);
    }

    #[test]
    fn a_lot_can_be_done_by_hand() {
        let world = World::new(5);
        let kinds = [
            What::Lake { width: 300 },
            What::Spring,
            What::Lake { width: 10 },
            What::Dry,
            What::Spring,
            What::Lake { width: 40 },
        ];
        let by_hand: Vec<ByHand> = (0..120_usize)
            .map(|number| {
                click(
                    number * 7919 % world.land.len(),
                    kinds[number % kinds.len()],
                )
            })
            .collect();
        let made = world.lay(&by_hand);
        for (&land, &elevation) in world.land.iter().zip(&made.relief.elevations) {
            assert_eq!(land, elevation > 0);
        }
    }
}
