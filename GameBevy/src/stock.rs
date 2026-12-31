//! The resources that a country has, and what things cost.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};

use crate::dialogs::grouped;

/// An amount of each resource, in whole units.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stock {
    pub coin: u64,
    /// From the forests.
    pub wood: u64,
    pub stone: u64,
    pub iron: u64,
    pub oil: u64,
    pub sulphur: u64,
    /// These come from powder mills and ironworks.
    pub gunpowder: u64,
    pub bullets: u64,
    pub cannon_balls: u64,
    pub cannons: u64,
}

impl Stock {
    pub const NOTHING: Self = Self::filled(0);

    /// What a new country has. Like the number of settlers, this is large while the game is being
    /// made.
    pub const START: Self = Self {
        cannon_balls: 10_000,
        cannons: 200,
        ..Self::filled(100_000)
    };

    /// The same amount of everything.
    pub const fn filled(amount: u64) -> Self {
        Self {
            coin: amount,
            wood: amount,
            stone: amount,
            iron: amount,
            oil: amount,
            sulphur: amount,
            gunpowder: amount,
            bullets: amount,
            cannon_balls: amount,
            cannons: amount,
        }
    }

    /// All of them, with what they are called.
    pub fn amounts(&self) -> [(&'static str, u64); 10] {
        [
            ("Coin", self.coin),
            ("Wood", self.wood),
            ("Stone", self.stone),
            ("Iron", self.iron),
            ("Oil", self.oil),
            ("Sulphur", self.sulphur),
            ("Gunpowder", self.gunpowder),
            ("Bullets", self.bullets),
            ("Cannon balls", self.cannon_balls),
            ("Cannons", self.cannons),
        ]
    }

    /// What it is for this many of what costs that much.
    pub fn times(self, count: u32) -> Self {
        self.with(&Self::filled(count.into()), |each, count| each * count)
    }

    /// Both of them together.
    pub fn plus(self, other: &Self) -> Self {
        self.with(other, u64::saturating_add)
    }

    /// Takes away what something costs. If there isn't enough of a resource, everything stays, and
    /// the error says what is missing. `owner` is the country that pays.
    pub fn pay(&mut self, cost: &Self, owner: &str) -> Result<(), String> {
        let amounts = self.amounts().into_iter().zip(cost.amounts());
        for ((what, has), (_, needed)) in amounts {
            if has < needed {
                let what = if what == "Coin" { "coins" } else { what };
                let what = what.to_lowercase();
                let [needed, has] = [needed, has].map(grouped);
                return Err(format!(
                    "{owner} doesn't have enough {what}. This takes {needed}, and there are {has}."
                ));
            }
        }
        *self = self.with(cost, |has, needed| has - needed);
        Ok(())
    }

    /// Reads what a country has. Files from before there was gunpowder don't say how much of the
    /// new things there is, so the country has as much of them as a new one.
    pub fn read<'de, D: Deserializer<'de>>(file: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Saved {
            gunpowder: Option<u64>,
            #[serde(flatten)]
            rest: BTreeMap<String, u64>,
        }
        let Saved { gunpowder, rest } = Saved::deserialize(file)?;
        let of = |name: &str| rest.get(name).copied().unwrap_or(0);
        let stock = Self {
            coin: of("coin"),
            wood: of("wood"),
            stone: of("stone"),
            iron: of("iron"),
            oil: of("oil"),
            sulphur: of("sulphur"),
            ..Self::START
        };
        Ok(match gunpowder {
            None => stock,
            Some(gunpowder) => Self {
                gunpowder,
                bullets: of("bullets"),
                cannon_balls: of("cannon_balls"),
                cannons: of("cannons"),
                ..stock
            },
        })
    }

    fn with(self, other: &Self, mix: impl Fn(u64, u64) -> u64) -> Self {
        Self {
            coin: mix(self.coin, other.coin),
            wood: mix(self.wood, other.wood),
            stone: mix(self.stone, other.stone),
            iron: mix(self.iron, other.iron),
            oil: mix(self.oil, other.oil),
            sulphur: mix(self.sulphur, other.sulphur),
            gunpowder: mix(self.gunpowder, other.gunpowder),
            bullets: mix(self.bullets, other.bullets),
            cannon_balls: mix(self.cannon_balls, other.cannon_balls),
            cannons: mix(self.cannons, other.cannons),
        }
    }

    /// What there is of it, for example "2,000 coins, 400 wood".
    pub fn in_words(&self) -> String {
        let amounts = self.amounts().into_iter().filter(|it| it.1 > 0);
        let words = amounts.map(|(what, amount)| match what {
            "Coin" if amount == 1 => "1 coin".into(),
            "Cannons" if amount == 1 => "1 cannon".into(),
            "Coin" => format!("{} coins", grouped(amount)),
            _ => format!("{} {}", grouped(amount), what.to_lowercase()),
        });
        words.collect::<Vec<_>>().join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_paid_unless_there_is_enough_of_everything() {
        let cost = Stock {
            coin: 20,
            iron: 1,
            ..Stock::NOTHING
        };
        let mut stock = Stock {
            coin: 50_000,
            iron: 1_200,
            ..Stock::filled(7)
        };
        let before = stock;
        let error = stock.pay(&cost.times(1_500), "Aldoria").unwrap_err();
        assert_eq!(
            error,
            "Aldoria doesn't have enough iron. This takes 1,500, and there are 1,200."
        );
        let error = stock.pay(&cost.times(2_501), "Aldoria").unwrap_err();
        assert!(error.contains("enough coins"), "{error}");
        assert_eq!(stock, before);
        stock.pay(&cost.times(1_200), "Aldoria").unwrap();
        assert_eq!((stock.coin, stock.iron, stock.wood), (26_000, 0, 7));
    }

    #[test]
    fn costs_can_be_read() {
        let cost = Stock {
            coin: 2_000,
            wood: 400,
            sulphur: 50,
            ..Stock::NOTHING
        };
        assert_eq!(cost.in_words(), "2,000 coins, 400 wood, 50 sulphur");
        let coin = Stock {
            coin: 1,
            ..Stock::NOTHING
        };
        assert_eq!(coin.in_words(), "1 coin");
        assert_eq!(coin.times(10).in_words(), "10 coins");
    }
}
