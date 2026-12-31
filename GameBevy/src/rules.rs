//! A switch for trying the game out: nothing costs anything then, and nobody has to wait. What
//! things really cost and how long they take is still where it belongs, such as in `troops.rs`,
//! `ships.rs` and `daily.rs`.

use crate::stock::Stock;

/// While this is on, raising, training and building are free and done at once, and troops and ships
/// don't have to be paid. Ammunition still comes from the stock of a country, because it would make
/// no difference otherwise. Turn it off to have the real rules back.
const TESTING: bool = true;

/// What it says instead of costs and times.
pub const FREE: &str = "Free, and done at once";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rules {
    Real,
    Testing,
}

impl Default for Rules {
    fn default() -> Self {
        // The automated tests are about the real ones, except for those that choose the others.
        match TESTING && !cfg!(test) {
            true => Self::Testing,
            false => Self::Real,
        }
    }
}

impl Rules {
    pub fn is_testing(self) -> bool {
        self == Self::Testing
    }

    /// What has to be paid for something that costs this much.
    pub fn cost(self, cost: Stock) -> Stock {
        match self {
            Self::Real => cost,
            Self::Testing => Stock::NOTHING,
        }
    }

    /// How many coins units get in a day that should get this many.
    pub fn pay(self, coins: u64) -> u64 {
        match self {
            Self::Real => coins,
            Self::Testing => 0,
        }
    }

    /// How many days it takes to do something that needs this many. Without any, it is done at
    /// once.
    pub fn days(self, days: u32) -> u32 {
        match self {
            Self::Real => days,
            Self::Testing => 0,
        }
    }
}
