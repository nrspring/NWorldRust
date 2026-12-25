//! Finds places for deposits: stone, iron, oil and sulphur.
//!
//! Each of them is where it would be in nature. Stone lies open in the hills and at the feet of
//! mountains, and so does iron, but that comes in belts. Sulphur is near mountains as well, most
//! of all where it is dry. Oil is below flat land far from any mountains, often in deserts and
//! in the far north, and below the sea near the coast.
//!
//! All of them can be reached: none is on mountains, or on a meadow in the middle of them.

use bevy::math::Vec2;
use serde::{Deserialize, Serialize};
use world_view_bevy::{
    grid::{Grid, pixel_size, smooth_step},
    map::{Amount, Deposit, EXTREME, FRESH_PER_PIXEL, Landform, Mineral, SHORE, WorldMap},
    noise::{Noise, Rng},
};

use crate::waterways::BANKS;

/// Everything that decides which deposits there are. Unless noted, a setting runs from 0 to 1.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DepositSettings {
    /// The same seed and settings always lead to the same deposits on the same map.
    pub seed: u32,
    /// How many there are on the map.
    pub stone: u32,
    pub iron: u32,
    pub oil: u32,
    pub sulphur: u32,
    /// How evenly they are spread over the land. Otherwise, they are close together in the best
    /// places.
    pub spread: Each,
    /// How many of them are large.
    pub richness: Each,
    /// The share of the oil that is below the sea.
    pub at_sea: f32,
}

/// A setting that has its own value for each mineral.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "OneOrEach")]
pub struct Each {
    pub stone: f32,
    pub iron: f32,
    pub oil: f32,
    pub sulphur: f32,
}

/// In older files, there is one value for all minerals.
#[derive(Deserialize)]
#[serde(untagged)]
enum OneOrEach {
    One(f32),
    Each {
        stone: f32,
        iron: f32,
        oil: f32,
        sulphur: f32,
    },
}

impl From<OneOrEach> for Each {
    fn from(stored: OneOrEach) -> Self {
        match stored {
            OneOrEach::One(value) => Self::all(value),
            OneOrEach::Each {
                stone,
                iron,
                oil,
                sulphur,
            } => Self {
                stone,
                iron,
                oil,
                sulphur,
            },
        }
    }
}

impl Each {
    pub fn all(value: f32) -> Self {
        Self {
            stone: value,
            iron: value,
            oil: value,
            sulphur: value,
        }
    }

    fn of(&self, mineral: Mineral) -> f32 {
        match mineral {
            Mineral::Stone => self.stone,
            Mineral::Iron => self.iron,
            Mineral::Oil => self.oil,
            Mineral::Sulphur => self.sulphur,
        }
    }
}

impl Default for DepositSettings {
    fn default() -> Self {
        Self {
            seed: 1,
            stone: 40,
            iron: 30,
            oil: 20,
            sulphur: 15,
            spread: Each::all(0.5),
            richness: Each::all(0.3),
            at_sea: 0.2,
        }
    }
}

impl DepositSettings {
    pub fn number_of(&self, mineral: Mineral) -> u32 {
        match mineral {
            Mineral::Stone => self.stone,
            Mineral::Iron => self.iron,
            Mineral::Oil => self.oil,
            Mineral::Sulphur => self.sulphur,
        }
    }
}

/// The scarcest ones choose first. The others make room for them.
const ORDER: [Mineral; 4] = [
    Mineral::Sulphur,
    Mineral::Oil,
    Mineral::Iron,
    Mineral::Stone,
];

/// There is at most one deposit in a cell of about this size, in units. Smaller ones take longer.
const CELL: f32 = 6.0;

/// How far deposits are apart at least, in units and in map pixels. The larger one counts, so that
/// there is always enough space between them to move around and to build something.
const APART: (f32, f32) = (16.0, 12.0);

/// How many of the deposits that would fit on the land there are at most.
const FULL: f32 = 0.7;

/// If they are spread as evenly as possible, those of a kind are this far apart, in units, as long
/// as there are such places.
const FAR_APART: f32 = 220.0;

/// How much that counts at most, compared to how good a place is.
const SPREADING: f32 = 3.0;

/// Land between mountains that is smaller than this, in square units, has none, unless it is on
/// the coast.
const POCKET: f32 = 1500.0;

/// How far from the coast there can be oil below the sea, in units.
const OFFSHORE: (f32, f32) = (7.0, 45.0);

/// A place that could have a deposit.
#[derive(Clone, Copy)]
struct Spot {
    x: u32,
    y: u32,
    /// The same in units.
    place: Vec2,
    is_land: bool,
    /// How good it is for each mineral, in the order of `Mineral::ALL`.
    favor: [f32; Mineral::ALL.len()],
    /// A random number from 0 to 1 that decides how much there is.
    luck: f32,
    /// The largest deposit that there is enough space for.
    room: Amount,
}

/// Has to be fast, because it happens again whenever the user moves a slider.
pub fn prospect(settings: &DepositSettings, map: &WorldMap) -> Vec<Deposit> {
    let mut survey = survey(settings.seed, map);
    let apart = APART.0.max(APART.1 * pixel_size(map.area().size()));
    let at_sea = ORDER.map(|mineral| match mineral {
        Mineral::Oil => (settings.at_sea.clamp(0.0, 1.0) * settings.oil as f32).round() as u32,
        Mineral::Stone | Mineral::Iron | Mineral::Sulphur => 0,
    });
    let mut on_land = ORDER.map(|mineral| settings.number_of(mineral));
    for (on_land, at_sea) in on_land.iter_mut().zip(at_sea) {
        *on_land -= at_sea;
    }
    let on_land = share_out(on_land, FULL * survey.room(apart) as f32);

    let mut found = Vec::new();
    for ((mineral, on_land), at_sea) in ORDER.into_iter().zip(on_land).zip(at_sea) {
        let (spread, richness) = (settings.spread.of(mineral), settings.richness.of(mineral));
        for (is_land, number) in [(true, on_land), (false, at_sea)] {
            for spot in survey.choose(mineral, is_land, number, spread, apart) {
                found.push(Deposit {
                    mineral,
                    amount: amount(spot.luck, richness).min(spot.room),
                    x: spot.x,
                    y: spot.y,
                });
            }
        }
    }
    found
}

/// Decides how many deposits there are of each mineral if there is only room for this many.
///
/// Everyone has a right to the same small part of the room. What is left goes to those that want
/// more than that, and the more they want, the more they get. So a few of one mineral all find a
/// place, no matter how many there should be of another.
fn share_out(wanted: [u32; ORDER.len()], room: f32) -> [u32; ORDER.len()] {
    let wanted = wanted.map(|number| number as f32);
    let certain = wanted.map(|number| number.min(0.5 * room / wanted.len() as f32));
    let left = room - certain.iter().sum::<f32>();
    let missing = wanted.iter().sum::<f32>() - certain.iter().sum::<f32>();
    let share = (left / missing.max(1.0)).min(1.0);
    std::array::from_fn(|index| {
        let (wanted, certain) = (wanted[index], certain[index]);
        (certain + share * (wanted - certain)).round() as u32
    })
}

fn amount(luck: f32, richness: f32) -> Amount {
    let large = 0.7 * richness;
    if luck < large {
        Amount::Large
    } else if luck < large + 0.3 {
        Amount::Medium
    } else {
        Amount::Small
    }
}

/// All places that could have a deposit.
struct Survey {
    grid: Grid,
    /// One for each cell, or none if there can't be any.
    spots: Vec<Option<Spot>>,
}

impl Survey {
    /// How many deposits fit on the land, one next to the other.
    fn room(&self, apart: f32) -> usize {
        let mut is_free = vec![true; self.spots.len()];
        let mut number = 0;
        for (cell, spot) in self.spots.iter().enumerate() {
            if let Some(spot) = spot.filter(|spot| spot.is_land && is_free[cell]) {
                self.near(spot.place, apart, |cell| is_free[cell] = false);
                number += 1;
            }
        }
        number
    }

    /// Chooses the best spots, and removes all that are too close to those.
    ///
    /// First, it finds the best ones that are far apart, wherever that may be. Then it finds more
    /// in between, that are half as far apart, and so on. The closer they are, the better a spot
    /// has to be to end up among the ones that are chosen. A change to the map therefore only
    /// matters around it, and a higher number only adds some.
    fn choose(
        &mut self,
        mineral: Mineral,
        is_land: bool,
        number: u32,
        spread: f32,
        apart: f32,
    ) -> Vec<Spot> {
        if number == 0 {
            return Vec::new();
        }
        let favor = |spot: &Spot| spot.favor[mineral as usize];
        let spots = self.spots.iter().enumerate();
        let mut best_first: Vec<(usize, Spot)> = spots
            .filter_map(|(cell, spot)| Some((cell, (*spot)?)))
            .filter(|(_, spot)| spot.is_land == is_land)
            .collect();
        best_first.sort_by(|(_, a), (_, b)| favor(b).total_cmp(&favor(a)));

        let far = apart.max(FAR_APART * spread);
        let mut distance = far;
        let mut found: Vec<(f32, Spot)> = Vec::new();
        loop {
            let mut is_free = vec![true; self.spots.len()];
            for (_, spot) in &found {
                self.near(spot.place, distance, |cell| is_free[cell] = false);
            }
            let bonus = SPREADING * spread * distance / far;
            for (cell, spot) in &best_first {
                if is_free[*cell] {
                    found.push((favor(spot) + bonus, *spot));
                    self.near(spot.place, distance, |cell| is_free[cell] = false);
                }
            }
            if distance <= apart {
                break;
            }
            distance = apart.max(distance / 2.0);
        }
        found.sort_by(|(a, _), (b, _)| b.total_cmp(a));
        found.truncate(number as usize);

        let mut taken = Vec::new();
        for (_, spot) in &found {
            self.near(spot.place, apart, |cell| taken.push(cell));
        }
        for cell in taken {
            self.spots[cell] = None;
        }
        found.into_iter().map(|(_, spot)| spot).collect()
    }

    /// Finds the cells with all spots that are closer to a place than this.
    fn near(&self, place: Vec2, distance: f32, mut found: impl FnMut(usize)) {
        let last = Vec2::new((self.grid.width - 1) as f32, (self.grid.height - 1) as f32);
        let cell = |place: Vec2| (place / self.grid.cell).clamp(Vec2::ZERO, last).as_uvec2();
        let (from, to) = (cell(place - distance), cell(place + distance));
        for (x, y) in (from.y..=to.y).flat_map(|y| (from.x..=to.x).map(move |x| (x, y))) {
            let index = y as usize * self.grid.width + x as usize;
            if self.spots[index].is_some_and(|spot| spot.place.distance(place) < distance) {
                found(index);
            }
        }
    }
}

/// What the map is like in a cell.
#[derive(Clone, Copy, Default)]
struct Sample {
    x: u32,
    y: u32,
    is_land: bool,
    landform: Landform,
    /// From 0 to 1, where that is a desert.
    dryness: f32,
    /// From 0 to 1, where there is always snow.
    coldness: f32,
    /// The largest deposit that fits there, with nothing but sea around it, or nothing but dry
    /// land without mountains.
    room: Option<Amount>,
}

/// Finds all places that could have a deposit.
fn survey(seed: u32, map: &WorldMap) -> Survey {
    let random = Rng::new(seed.into());
    let size = map.area().size();
    let grid = Grid::over(size, (CELL / pixel_size(size)).round().max(1.0) as u32);
    let samples = grid.fill(|index| {
        // Somewhere in the cell, because rows of deposits would look planted.
        let mut random = random.fork(index);
        let corner = grid.center(index) - grid.cell / 2.0;
        let place = corner + Vec2::new(random.range(0.0, 1.0), random.range(0.0, 1.0)) * grid.cell;
        // At the edge of the map, a part of the cell can be outside.
        let pixel = (place / pixel_size(size)).as_uvec2().min(size - 1);
        sample(map, pixel.x, pixel.y)
    });

    let in_units = |distances: Vec<u16>| -> Vec<f32> {
        let distances = distances.into_iter();
        distances.map(|it| f32::from(it) * grid.cell).collect()
    };
    let to_what_is = |is: fn(&Sample) -> bool| {
        let marked: Vec<bool> = samples.iter().map(is).collect();
        // They only say how far it is if there are any.
        match marked.contains(&true) {
            true => in_units(grid.distances(&marked)),
            false => vec![f32::INFINITY; marked.len()],
        }
    };
    let to_sea = to_what_is(|sample| !sample.is_land);
    let to_land = to_what_is(|sample| sample.is_land);
    let to_mountains = to_what_is(|it| it.is_land && it.landform == Landform::Mountains);
    let to_heights = to_what_is(|it| it.is_land && it.landform != Landform::Lowland);

    let is_open =
        |index: usize| samples[index].is_land && samples[index].landform != Landform::Mountains;
    let meadows = grid.areas(is_open, false);
    let mut is_on_coast = vec![false; meadows.sizes.len()];
    for index in (0..grid.len()).filter(|&index| is_open(index)) {
        is_on_coast[meadows.of[index] as usize] |= to_sea[index] < 1.5 * grid.cell;
    }
    let is_reachable = |index: usize| {
        let size = meadows.size_at(index) as f32 * grid.cell * grid.cell;
        size >= POCKET || is_on_coast[meadows.of[index] as usize]
    };

    let noises =
        [0, 1, 2, 3, 4].map(|purpose| Noise::new(random.fork(grid.len() + purpose).seed()));
    let rate = |index: usize, room: Amount| {
        let sample = samples[index];
        let place = grid.center(index);
        let near = |distance: f32| 1.0 - smooth_step(0.2 * distance, distance, to_mountains[index]);
        let [stones, belts, basins, vents, whims] = noises;
        // Belts are where the noise is close to 0.
        let belt = 1.0 - (3.0 * belts.layered(place / 260.0, 3, 0.5)).abs().min(1.0);
        let whim = 0.45 * whims.layered(place / 24.0, 3, 0.6);
        let Sample {
            dryness, coldness, ..
        } = sample;
        // Around the hills, it takes a bit until the land counts as flat.
        let flat = smooth_step(0.0, 16.0, to_heights[index]);
        let high = 1.0 - flat;
        let coast = 1.0 - smooth_step(10.0, 60.0, to_sea[index]);
        let in_order_of_minerals = [
            0.9 * high + 0.6 * near(30.0) + 0.3 * stones.layered(place / 70.0, 3, 0.5),
            0.8 * high + 0.4 * near(45.0) + 1.0 * belt,
            1.1 * flat - 0.8 * near(70.0)
                + 0.8 * dryness
                + 0.5 * coldness
                + 0.2 * coast
                + 0.9 * basins.layered(place / 140.0, 3, 0.5),
            0.8 * near(40.0) + 0.3 * high + 0.7 * dryness - 0.3 * coldness
                + 0.7 * vents.layered(place / 110.0, 3, 0.5),
        ];
        // A large deposit needs space.
        let space = 0.25 * room as u8 as f32;
        in_order_of_minerals.map(|favor| favor + whim + space)
    };
    let spots = grid.fill(|index| {
        let sample = samples[index];
        // Where there is any, it is land without mountains, or the sea.
        let room = sample.room?;
        let is_possible = match sample.is_land {
            true => is_reachable(index),
            false => (OFFSHORE.0..OFFSHORE.1).contains(&to_land[index]),
        };
        is_possible.then(|| Spot {
            x: sample.x,
            y: sample.y,
            place: (Vec2::new(sample.x as f32, sample.y as f32) + 0.5) * pixel_size(size),
            is_land: sample.is_land,
            favor: rate(index, room),
            luck: random.fork(index).fork(1).range(0.0, 1.0),
            room,
        })
    });
    Survey { grid, spots }
}

fn sample(map: &WorldMap, x: u32, y: u32) -> Sample {
    /// How many places around it are looked at, and how far outside of the deposit they are, in
    /// map pixels.
    const AROUND: u32 = 12;
    const OUTSIDE: f32 = 0.6;

    let index = map.index(x, y);
    let is_land = map.is_land(index);
    // How far it is to lakes and rivers, in map pixels. All of this is dry if they are further away
    // than the banks reach.
    let banks = 0.9 * BANKS / pixel_size(map.area().size());
    let is_dry = |index: usize, distance: f32| {
        let to_shore = f32::from(SHORE) - f32::from(map.fresh_at(index));
        to_shore >= FRESH_PER_PIXEL * distance.min(banks)
    };
    let is_same = |place: Vec2| {
        let is_inside = place.cmpge(Vec2::ZERO).all() && place.cmplt(map.size()).all();
        is_inside && {
            let index = map.index(place.x as u32, place.y as u32);
            map.is_land(index) == is_land
                && (!is_land
                    || map.landform(index) != Landform::Mountains && is_dry(index, OUTSIDE))
        }
    };
    let center = Vec2::new(x as f32, y as f32) + 0.5;
    let fits = |amount: &Amount| {
        let mut around = (0..AROUND).map(|number| {
            let angle = number as f32 / AROUND as f32 * std::f32::consts::TAU;
            center + Vec2::from_angle(angle) * (amount.reach() + OUTSIDE)
        });
        (!is_land || is_dry(index, amount.reach())) && around.all(is_same)
    };
    let is_possible = is_same(center);
    let sizes = Amount::ALL.into_iter().take_while(fits);
    let room = sizes.last().filter(|_| is_possible);
    let cover = map.cover_without_deposits(index);
    let share = |byte: u8| (f32::from(byte) / f32::from(EXTREME)).min(1.0);
    Sample {
        x,
        y,
        is_land,
        landform: map.landform(index),
        dryness: share(cover.dryness),
        coldness: share(cover.coldness),
        room,
    }
}

#[cfg(test)]
mod tests {
    use bevy::math::UVec2;

    use world_view_bevy::map::Relief;

    use super::*;
    use crate::testing::{
        app, create_map, edit_climate, edit_continents, edit_mountains, edit_rivers,
    };

    /// A map with everything that matters to deposits.
    fn world(size: UVec2) -> WorldMap {
        let mut app = app();
        create_map(&mut app, size);
        edit_continents(&mut app, |continents| continents.added = true);
        edit_mountains(&mut app, None, |mountains| mountains.added = true);
        edit_rivers(&mut app, None, |rivers| rivers.added = true);
        edit_climate(&mut app, None, |climate| climate.added = true);
        app.world_mut().remove_resource().unwrap()
    }

    fn number_of(deposits: &[Deposit], mineral: Mineral) -> usize {
        let is_same = |deposit: &&Deposit| deposit.mineral == mineral;
        deposits.iter().filter(is_same).count()
    }

    #[test]
    fn deposits_are_where_they_can_be_reached() {
        for size in [UVec2::new(512, 384), UVec2::new(150, 300)] {
            let map = world(size);
            let settings = DepositSettings::default();
            let found = prospect(&settings, &map);
            // There is only space for all of them on the larger one.
            let share = if size.x > 200 { 1.0 } else { 0.3 };
            for mineral in Mineral::ALL {
                let wanted = settings.number_of(mineral) as f32;
                let found = number_of(&found, mineral) as f32;
                assert!(found >= (share * wanted).floor() && found <= wanted);
            }
            let is_at_sea = |deposit: &Deposit| !map.is_land(map.index(deposit.x, deposit.y));
            let at_sea: Vec<_> = found.iter().filter(|it| is_at_sea(it)).collect();
            assert_eq!(at_sea.len(), 4);
            assert!(at_sea.iter().all(|it| it.mineral == Mineral::Oil));

            for (number, deposit) in found.iter().enumerate() {
                let center = deposit.center();
                // Nothing else is below any part of them.
                let reach = deposit.amount.reach();
                assert!(center.cmpgt(Vec2::splat(reach)).all());
                assert!((center + reach).cmplt(map.size()).all());
                for y in (center.y - reach) as u32..=(center.y + reach) as u32 {
                    for x in (center.x - reach) as u32..=(center.x + reach) as u32 {
                        let place = Vec2::new(x as f32, y as f32) + 0.5;
                        if place.distance(center) > reach - 1.0 {
                            continue;
                        }
                        let index = map.index(x, y);
                        assert!(map.can_hold(deposit.mineral, index), "{deposit:?}");
                        let is_steep = map.landform(index) == Landform::Mountains;
                        assert!(is_at_sea(deposit) || !is_steep, "{deposit:?}");
                    }
                }
                for other in &found[..number] {
                    assert!(other.center().distance(center) >= APART.1);
                }
            }
        }
    }

    #[test]
    fn each_mineral_is_where_one_would_look_for_it() {
        let map = world(UVec2::new(512, 384));
        let settings = DepositSettings {
            spread: Each::all(0.0),
            ..DepositSettings::default()
        };
        let found = prospect(&settings, &map);
        let share_of = |mineral: Mineral, is: &dyn Fn(usize) -> bool| {
            let places = found.iter().filter(|deposit| deposit.mineral == mineral);
            let places: Vec<usize> = places.map(|it| map.index(it.x, it.y)).collect();
            places.iter().filter(|&&index| is(index)).count() as f32 / places.len() as f32
        };
        let is_flat = |index: usize| map.landform(index) == Landform::Lowland;
        let is_dry = |index: usize| map.cover_at(index).dryness > EXTREME / 2;
        assert!(share_of(Mineral::Oil, &is_flat) > 0.9);
        assert!(share_of(Mineral::Stone, &is_flat) < 0.6);
        assert!(share_of(Mineral::Iron, &is_flat) < 0.6);
        assert!(share_of(Mineral::Sulphur, &is_dry) > 0.6);
    }

    #[test]
    fn more_deposits_leave_the_others_where_they_are() {
        let map = world(UVec2::new(512, 384));
        let with = |iron: u32| {
            let settings = DepositSettings {
                stone: 0,
                oil: 0,
                sulphur: 0,
                iron,
                ..DepositSettings::default()
            };
            prospect(&settings, &map)
        };
        let most = with(60);
        assert_eq!(most.len(), 60);
        for number in [0, 1, 7, 30, 59] {
            assert_eq!(with(number), most[..number as usize]);
        }
    }

    #[test]
    fn settings_do_what_they_say() {
        let map = world(UVec2::new(512, 384));
        let usual = DepositSettings::default();
        let with = |change: fn(&mut DepositSettings)| {
            let mut settings = usual.clone();
            change(&mut settings);
            prospect(&settings, &map)
        };
        assert_eq!(prospect(&usual, &map), prospect(&usual, &map));
        assert_ne!(prospect(&usual, &map), with(|it| it.seed += 1));

        let large = |found: Vec<Deposit>| {
            let is_large = |deposit: &&Deposit| deposit.amount == Amount::Large;
            found.iter().filter(is_large).count()
        };
        assert_eq!(large(with(|it| it.richness = Each::all(0.0))), 0);
        assert!(large(with(|it| it.richness = Each::all(1.0))) > 25);

        // How far it is from one to the next one of the same kind.
        let room = |found: Vec<Deposit>| {
            let stones = found.iter().filter(|it| it.mineral == Mineral::Stone);
            let stones: Vec<Vec2> = stones.map(Deposit::center).collect();
            let nearest = |stone: &Vec2| {
                let others = stones.iter().filter(|other| *other != stone);
                others.fold(f32::INFINITY, |least, it| least.min(it.distance(*stone)))
            };
            stones.iter().map(nearest).sum::<f32>() / stones.len() as f32
        };
        let (close, wide) = (
            room(with(|it| it.spread.stone = 0.0)),
            room(with(|it| it.spread.stone = 1.0)),
        );
        assert!(wide > 1.25 * close, "{close} {wide}");

        let at_sea = |found: Vec<Deposit>| {
            let is_at_sea = |it: &&Deposit| !map.is_land(map.index(it.x, it.y));
            found.iter().filter(is_at_sea).count()
        };
        assert_eq!(at_sea(with(|it| it.at_sea = 0.0)), 0);
        assert_eq!(at_sea(with(|it| it.at_sea = 1.0)), 20);
    }

    #[test]
    fn each_mineral_has_its_own_settings() {
        let map = world(UVec2::new(512, 384));
        let usual = DepositSettings::default();
        let much_iron = DepositSettings {
            iron: 100,
            sulphur: 3,
            richness: Each {
                iron: 1.0,
                ..usual.richness
            },
            spread: Each {
                iron: 0.0,
                ..usual.spread
            },
            ..usual.clone()
        };
        let (before, after) = (prospect(&usual, &map), prospect(&much_iron, &map));
        assert_eq!(number_of(&after, Mineral::Iron), 100);
        assert_eq!(number_of(&after, Mineral::Sulphur), 3);
        let only = |deposits: &[Deposit], mineral: Mineral| -> Vec<Deposit> {
            let is_same = |deposit: &&Deposit| deposit.mineral == mineral;
            deposits.iter().filter(is_same).copied().collect()
        };
        // The best places for sulphur are still the same.
        let sulphur = only(&before, Mineral::Sulphur);
        assert_eq!(only(&after, Mineral::Sulphur), sulphur[..3]);
        // Only iron is richer, and it still is where it was.
        let poor = DepositSettings {
            richness: usual.richness,
            ..much_iron
        };
        let poor = prospect(&poor, &map);
        for (rich, poor) in after.iter().zip(&poor) {
            assert_eq!((rich.x, rich.y), (poor.x, poor.y));
            assert!(rich.amount == poor.amount || rich.mineral == Mineral::Iron);
        }
        let large = |deposits: &[Deposit]| {
            let iron = only(deposits, Mineral::Iron).into_iter();
            iron.filter(|it| it.amount == Amount::Large).count()
        };
        assert!(large(&after) > large(&poor) + 15);
    }

    #[test]
    fn a_few_deposits_are_not_lost_among_many_others() {
        // There is room for all.
        assert_eq!(share_out([3, 20, 150, 40], 213.0), [3, 20, 150, 40]);
        assert_eq!(share_out([0, 0, 150, 0], 400.0), [0, 0, 150, 0]);
        // There isn't.
        let [sulphur, oil, iron, stone] = share_out([3, 20, 150, 40], 60.0);
        assert_eq!(sulphur, 3);
        assert!(
            iron > stone && stone > oil && oil > 7,
            "{iron} {stone} {oil}"
        );
        assert!((59..=61).contains(&(sulphur + oil + iron + stone)));
        assert_eq!(share_out([15, 16, 30, 40], 0.0), [0; 4]);
    }

    #[test]
    fn older_settings_are_the_same_for_all_minerals() {
        let older = r#"{ "seed": 5, "iron": 70, "spread": 0.8, "richness": 1 }"#;
        let settings: DepositSettings = serde_json::from_str(older).unwrap();
        let expected = DepositSettings {
            seed: 5,
            iron: 70,
            spread: Each::all(0.8),
            richness: Each::all(1.0),
            ..DepositSettings::default()
        };
        assert_eq!(settings, expected);

        let mut newer = expected;
        (newer.spread.oil, newer.richness.sulphur) = (0.1, 0.7);
        let json = serde_json::to_string(&newer).unwrap();
        let settings: DepositSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(settings, newer);
    }

    #[test]
    fn there_are_fewer_if_there_is_no_space() {
        // Nobody looks for oil in the middle of an ocean.
        assert!(prospect(&DepositSettings::default(), &WorldMap::new(200, 200)).is_empty());

        // A small meadow and a large one between mountains.
        let mut map = WorldMap::new(200, 200);
        let mut relief = Relief::flat(200 * 200);
        let meadows = [(20..28, 20..28), (100..130, 100..130)];
        for y in 0..200 {
            for x in 0..200 {
                let is_in = |(columns, rows): &(std::ops::Range<u32>, std::ops::Range<u32>)| {
                    columns.contains(&x) && rows.contains(&y)
                };
                if !meadows.iter().any(is_in) {
                    relief.landforms[(y * 200 + x) as usize] = Landform::Mountains;
                }
            }
        }
        map.set_land(vec![true; 200 * 200], relief);
        let found = prospect(&DepositSettings::default(), &map);
        assert!((1..=6).contains(&found.len()), "{found:?}");
        assert!(found.iter().all(|deposit| deposit.x >= 100));
    }
}
