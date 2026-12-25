//! What somebody did by hand to the deposits on a map, step by step.

use bevy::math::UVec2;
use serde::{Deserialize, Serialize};

use crate::map::Deposit;

/// Something that was done with one click.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Deed {
    Place(Deposit),
    /// Whatever is around this map pixel is gone.
    Remove {
        x: u32,
        y: u32,
    },
}

impl Deed {
    /// The map pixel that it is about.
    pub fn pixel(&self) -> UVec2 {
        match *self {
            Self::Place(Deposit { x, y, .. }) | Self::Remove { x, y } => UVec2::new(x, y),
        }
    }
}

/// How far from the middle of a deposit it can be removed, in map pixels.
pub const NEAR: f32 = 6.0;

/// Whether a deposit would be removed at some map pixel.
pub fn is_near(deposit: &Deposit, x: u32, y: u32) -> bool {
    let place = UVec2::new(x, y).as_vec2() + 0.5;
    deposit.center().distance(place) < NEAR
}

/// The deposits that are left after all of these deeds. `found` are those that were there before.
pub fn follow(deeds: &[Deed], found: &[Deposit]) -> Vec<Deposit> {
    let mut deposits = found.to_vec();
    for deed in deeds {
        match deed {
            // It takes the place of all that it touches.
            Deed::Place(new) => {
                deposits.retain(|other| {
                    let reach = new.amount.reach() + other.amount.reach();
                    new.center().distance(other.center()) > reach
                });
                deposits.push(*new);
            }
            Deed::Remove { x, y } => deposits.retain(|deposit| !is_near(deposit, *x, *y)),
        }
    }
    deposits
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::{Amount, Mineral};

    fn iron(x: u32, y: u32) -> Deposit {
        Deposit {
            mineral: Mineral::Iron,
            amount: Amount::Small,
            x,
            y,
        }
    }

    #[test]
    fn deeds_happen_one_after_the_other() {
        let found = [iron(10, 10), iron(50, 50)];
        assert_eq!(follow(&[], &found), found);
        let on_top = Deed::Place(iron(12, 10));
        let removed = Deed::Remove { x: 13, y: 11 };
        assert_eq!(follow(&[on_top], &found), [iron(50, 50), iron(12, 10)]);
        assert_eq!(follow(&[on_top, removed], &found), [iron(50, 50)]);
        let places = [iron(50, 50), iron(12, 10)];
        assert_eq!(follow(&[removed, on_top], &found), places);
    }
}
