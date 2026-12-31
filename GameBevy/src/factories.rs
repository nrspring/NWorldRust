//! Powder mills and ironworks. They make what an army needs out of what the country has: a powder
//! mill makes gunpowder of sulphur and wood, and an ironworks makes cannons, bullets and cannon
//! balls of iron. The player chooses what an ironworks makes.
//!
//! They work whenever a day ends, right after the mines and sawmills have delivered. What they make
//! goes to the country that owns the region. As it is for mines, there has to be a way from there
//! to one of its cities (`supply.rs`). `ammunition.rs` is for how it gets to the units.

use serde::{Deserialize, Serialize};

use crate::{
    day::{Building, BuildingKind, BuildingSize, Day},
    ids::BuildingId,
    news::{Event, News},
    stock::Stock,
    supply,
};

/// What sulphur and wood give together. For each unit of sulphur, so much wood is needed.
const WOOD: u64 = 2;
const GUNPOWDER: u64 = 40;

/// How much iron a cannon of each size takes, and how many bullets or cannon balls a unit of iron gives.
const LIGHT_CANNON: u64 = 10;
const CANNON: u64 = 20;
const HEAVY_CANNON: u64 = 40;
const BULLETS: u64 = 40;
const CANNON_BALLS: u64 = 4;

/// What an ironworks makes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Making {
    /// A third of the iron each is for medium cannons, bullets and cannon balls.
    #[default]
    Everything,
    LightCannons,
    /// The medium ones.
    Cannons,
    HeavyCannons,
    Bullets,
    CannonBalls,
}

impl Making {
    pub const ALL: [Self; 6] = [
        Self::Everything,
        Self::LightCannons,
        Self::Cannons,
        Self::HeavyCannons,
        Self::Bullets,
        Self::CannonBalls,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Everything => "A mix",
            Self::LightCannons => "Light cannons",
            Self::Cannons => "Medium cannons",
            Self::HeavyCannons => "Heavy cannons",
            Self::Bullets => "Bullets",
            Self::CannonBalls => "Cannon balls",
        }
    }

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// What a factory does in a day.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Batch {
    pub used: Stock,
    pub made: Stock,
}

impl Batch {
    const NOTHING: Self = Self {
        used: Stock::NOTHING,
        made: Stock::NOTHING,
    };

    fn plus(self, other: &Self) -> Self {
        Self {
            used: self.used.plus(&other.used),
            made: self.made.plus(&other.made),
        }
    }
}

/// What a factory makes in a day if a country has this much. Other buildings make nothing.
pub fn batch(kind: BuildingKind, size: BuildingSize, making: Making, stock: &Stock) -> Batch {
    let is_large = size == BuildingSize::Large;
    match kind {
        BuildingKind::PowderMill => {
            let most = if is_large { 150 } else { 50 };
            let sulphur = most.min(stock.sulphur).min(stock.wood / WOOD);
            Batch {
                used: Stock {
                    sulphur,
                    wood: WOOD * sulphur,
                    ..Stock::NOTHING
                },
                made: Stock {
                    gunpowder: GUNPOWDER * sulphur,
                    ..Stock::NOTHING
                },
            }
        }
        BuildingKind::Ironworks => {
            let most = if is_large { 180 } else { 60 };
            let iron = most.min(stock.iron);
            let third = iron / 3;
            let (light, medium, heavy, for_bullets, for_balls) = match making {
                Making::Everything => (0, third / CANNON, 0, third, third),
                Making::LightCannons => (iron / LIGHT_CANNON, 0, 0, 0, 0),
                Making::Cannons => (0, iron / CANNON, 0, 0, 0),
                Making::HeavyCannons => (0, 0, iron / HEAVY_CANNON, 0, 0),
                Making::Bullets => (0, 0, 0, iron, 0),
                Making::CannonBalls => (0, 0, 0, 0, iron),
            };
            let for_cannons = LIGHT_CANNON * light + CANNON * medium + HEAVY_CANNON * heavy;
            Batch {
                used: Stock {
                    iron: for_cannons + for_bullets + for_balls,
                    ..Stock::NOTHING
                },
                made: Stock {
                    light_cannons: light,
                    cannons: medium,
                    heavy_cannons: heavy,
                    bullets: BULLETS * for_bullets,
                    cannon_balls: CANNON_BALLS * for_balls,
                    ..Stock::NOTHING
                },
            }
        }
        _ => Batch::NOTHING,
    }
}

/// The same if there is enough of everything.
pub fn full_batch(kind: BuildingKind, size: BuildingSize, making: Making) -> Batch {
    batch(kind, size, making, &Stock::filled(u64::from(u32::MAX)))
}

impl Building {
    /// What it makes in a day if a country has this much.
    pub fn batch(&self, stock: &Stock) -> Batch {
        batch(self.kind, self.size, self.making, stock)
    }
}

impl Day {
    /// Chooses what an ironworks makes from now on.
    pub fn choose_making(&mut self, id: BuildingId, making: Making) -> Result<(), String> {
        let building = self.building(id).ok_or("There is no such building.")?;
        self.check_region(Some(building.region))?;
        if building.kind != BuildingKind::Ironworks {
            return Err("Only an ironworks can make that.".into());
        }
        for building in self.buildings.iter_mut().filter(|it| it.id == id) {
            building.making = making;
        }
        Ok(())
    }

    /// All factories make something for their countries, the oldest ones first.
    pub fn run_factories(&mut self) {
        let offline = supply::cut_off(self);
        for index in 0..self.countries.len() {
            let id = self.countries[index].id;
            let mut stock = self.countries[index].stock;
            let mut all = Batch::NOTHING;
            for building in self.buildings.iter().filter(|it| it.kind.is_factory()) {
                let owner = self.owner_of(building.region).map(|it| it.id);
                if owner != Some(id) || offline.contains(&building.id) {
                    continue;
                }
                let batch = building.batch(&stock);
                // There is always enough, because it only uses what is there.
                if stock.pay(&batch.used, "").is_ok() {
                    stock = stock.plus(&batch.made);
                    all = all.plus(&batch);
                }
            }
            if all == Batch::NOTHING {
                continue;
            }
            self.countries[index].stock = stock;
            let Batch { used, made } = all;
            let news = News::new(Some(id), Event::FactoriesWorked { used, made });
            self.newsreel.push(news.about(id));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::day::tests::{GROUND, SPOT, founded};

    #[test]
    fn a_powder_mill_needs_sulphur_and_wood() {
        let mill =
            |size, stock: Stock| batch(BuildingKind::PowderMill, size, Making::default(), &stock);
        let much = Stock::filled(100_000);
        let Batch { used, made } = mill(BuildingSize::Medium, much);
        assert_eq!(used.in_words(), "100 wood, 50 sulphur");
        assert_eq!(made.in_words(), "2,000 gunpowder");
        let large = mill(BuildingSize::Large, much);
        assert_eq!(large.made.gunpowder, 6_000);
        // It makes less if one of them is short.
        let little_wood = Stock { wood: 21, ..much };
        assert_eq!(mill(BuildingSize::Large, little_wood).made.gunpowder, 400);
        let no_sulphur = Stock { sulphur: 0, ..much };
        assert_eq!(mill(BuildingSize::Large, no_sulphur), Batch::NOTHING);
    }

    #[test]
    fn an_ironworks_makes_what_the_player_wants() {
        let words = |making| {
            let batch = full_batch(BuildingKind::Ironworks, BuildingSize::Medium, making);
            assert_eq!(batch.used.in_words(), "60 iron");
            batch.made.in_words()
        };
        assert_eq!(words(Making::Cannons), "3 medium cannons");
        assert_eq!(words(Making::LightCannons), "6 light cannons");
        assert_eq!(words(Making::Bullets), "2,400 bullets");
        assert_eq!(words(Making::CannonBalls), "240 cannon balls");
        assert_eq!(
            words(Making::Everything),
            "800 bullets, 80 cannon balls, 1 medium cannon"
        );
        let works = |size| full_batch(BuildingKind::Ironworks, size, Making::HeavyCannons);
        let made = [BuildingSize::Medium, BuildingSize::Large].map(|it| works(it).made);
        assert_eq!(made.map(|it| it.heavy_cannons), [1, 4]);
        // Nothing is lost if there isn't enough for a whole cannon.
        let little = Stock {
            iron: 39,
            ..Stock::NOTHING
        };
        let size = BuildingSize::Large;
        let Batch { used, made } = batch(BuildingKind::Ironworks, size, Making::Cannons, &little);
        assert_eq!((used.iron, made.cannons), (20, 1));
    }

    #[test]
    fn factories_work_when_a_day_ends() {
        let mut day = founded();
        let region = GROUND.region.unwrap();
        day.build(BuildingKind::PowderMill, SPOT, 0.0, region)
            .unwrap();
        let works = day.build(BuildingKind::Ironworks, SPOT, 0.0, region);
        let works = works.unwrap();
        day.choose_making(works, Making::Cannons).unwrap();
        let before = day.countries[0].stock;
        let next = day.next();
        let after = next.countries[0].stock;
        assert_eq!(after.cannons, before.cannons + 3);
        assert_eq!(after.gunpowder, before.gunpowder + 2_000);
        assert_eq!(after.iron, before.iron - 60);
        assert_eq!(after.sulphur, before.sulphur - 50);
        let news: Vec<_> = next.newsreel.iter().map(|it| it.headline(&next)).collect();
        let expected =
            "Aldoria turns 100 wood, 60 iron, 50 sulphur into 2,000 gunpowder, 3 medium cannons";
        assert!(news.contains(&expected.into()), "{news:?}");
        assert_eq!(next.building(works).unwrap().making, Making::Cannons);

        // Without a way to a city, nothing happens there.
        let mut far = day.clone();
        far.claim_region(5).unwrap();
        for building in &mut far.buildings {
            building.region = 5;
        }
        assert_eq!(far.next().countries[0].stock.cannons, before.cannons);
        let mill = day.buildings[0].id;
        assert!(day.choose_making(mill, Making::Cannons).is_err());
        // Older files don't say what is made.
        let json = serde_json::to_value(&day.buildings[0]).unwrap();
        assert!(json.get("making").is_none());
    }
}
