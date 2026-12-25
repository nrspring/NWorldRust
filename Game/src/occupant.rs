//! Who can be in a fort or aboard a transport: a militia, or a person. The rules for going in and coming out are the same for
//! both (see [`crate::fort`] and [`crate::transport`]), and this is what those rules need to know of either. A person takes the
//! room of one member of a militia, and eats as one does.

use macroquad::math::{vec2, Vec2};

use crate::day::DaySave;
use crate::ids::{CountryId, Guid, MilitiaId, PersonId, ShipId};
use crate::militia::InFort;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Occupant {
    Militia(MilitiaId),
    Person(PersonId),
}

impl From<MilitiaId> for Occupant {
    fn from(id: MilitiaId) -> Self {
        Self::Militia(id)
    }
}

impl From<PersonId> for Occupant {
    fn from(id: PersonId) -> Self {
        Self::Person(id)
    }
}

impl From<Occupant> for Guid {
    fn from(who: Occupant) -> Self {
        match who {
            Occupant::Militia(id) => id.into(),
            Occupant::Person(id) => id.into(),
        }
    }
}

/// A militia or a person, as far as being in a fort or aboard a ship goes.
#[derive(Clone, Debug, PartialEq)]
pub struct Standing {
    pub who: Occupant,
    pub name: String,
    /// The country they belong to, which a nomad has none of.
    pub country: Option<CountryId>,
    /// The room they take: a militia's members, or 1 for a person.
    pub members: u32,
    /// Where they are, which a person who hasn't been put on the map has none of.
    pub at: Option<Vec2>,
    pub in_fort: Option<InFort>,
    pub aboard: Option<ShipId>,
}

impl Standing {
    /// Whether they are in a fort or aboard a ship.
    pub fn is_inside(&self) -> bool {
        self.in_fort.is_some() || self.aboard.is_some()
    }
}

impl DaySave {
    /// Every militia and then every person.
    pub fn everyone(&self) -> Vec<Standing> {
        let militia = self.militias.iter().map(|m| Standing {
            who: Occupant::Militia(m.id),
            name: m.title().to_owned(),
            country: Some(m.country),
            members: m.members,
            at: Some(vec2(m.x, m.z)),
            in_fort: m.in_fort,
            aboard: m.aboard,
        });
        let people = self.people.iter().map(|p| Standing { who: Occupant::Person(p.id), name: p.name.clone(), country: p.country, members: 1, at: p.position(), in_fort: p.in_fort, aboard: p.aboard });
        militia.chain(people).collect()
    }

    /// The militia or person `who` is, if they are there.
    pub fn standing(&self, who: impl Into<Occupant>) -> Option<Standing> {
        let who = who.into();
        self.everyone().into_iter().find(|s| s.who == who)
    }

    /// Puts `who` at `at`, in the fort or aboard the ship given, or neither. With `stop`, they have no movement points left.
    pub(crate) fn put_occupant(&mut self, who: Occupant, at: Vec2, in_fort: Option<InFort>, aboard: Option<ShipId>, stop: bool) {
        match who {
            Occupant::Militia(id) => {
                if let Some(m) = self.militias.iter_mut().find(|m| m.id == id) {
                    (m.x, m.z, m.in_fort, m.aboard) = (at.x, at.y, in_fort, aboard);
                    // One that goes into a fort or aboard a ship goes alone.
                    if in_fort.is_some() || aboard.is_some() {
                        m.army = None;
                    }
                    if stop {
                        m.points = 0;
                    }
                }
            }
            Occupant::Person(id) => {
                if let Some(p) = self.people.iter_mut().find(|p| p.id == id) {
                    (p.at, p.in_fort, p.aboard) = (Some((at.x, at.y)), in_fort, aboard);
                    // One that goes into a fort or aboard a ship goes alone.
                    if in_fort.is_some() || aboard.is_some() {
                        p.army = None;
                    }
                    if stop {
                        p.points = 0;
                    }
                }
            }
        }
    }
}
