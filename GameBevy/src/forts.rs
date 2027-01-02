//! Forts. The troops and individuals of the country that has a fort can go into it from anywhere
//! in its region, as long as there is room. They aren't on the map then, and stay inside until the
//! player lets them come out again. For the rest of that day, they can't go anywhere.
//!
//! Nobody gets to those who are inside. The player can only say of the fort itself that it can't
//! be resupplied, and then they live
//! on its supplies: each of them needs one a day. When nothing is left, the troops inside lose
//! members like any others without supplies, beginning on the next day. As soon as it can be resupplied,
//! the fort has all of its supplies again.

use bevy::math::Vec2;
use serde::{Deserialize, Serialize};

use crate::{
    day::{Building, BuildingKind, BuildingSize, Day},
    dialogs::grouped,
    ids::BuildingId,
    news::{Event, News, counted},
    units::{Info, Unit},
};

/// A fort that can't be resupplied.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shortage {
    /// How much those inside have needed since it began.
    pub eaten: u32,
}

/// How many people there is room for in a fort.
pub fn room(size: BuildingSize) -> u32 {
    match size {
        BuildingSize::Small => 200,
        BuildingSize::Medium => 1_000,
        BuildingSize::Large => 2_000,
    }
}

/// How much there is in it for such a time. If there is no room left, a medium fort lasts for 8 days,
/// and a large one for 10.
fn supplies(size: BuildingSize) -> u32 {
    match size {
        BuildingSize::Small => 1_000,
        BuildingSize::Medium => 8_000,
        BuildingSize::Large => 20_000,
    }
}

impl Building {
    /// How much is left in a fort for those inside.
    fn supplies_left(&self) -> u32 {
        let eaten = self.shortage.map_or(0, |it| it.eaten);
        supplies(self.size).saturating_sub(eaten)
    }

    /// Whether those inside get nothing anymore.
    pub fn is_starved(&self) -> bool {
        self.shortage.is_some() && self.supplies_left() == 0
    }
}

impl Day {
    /// Everybody in a fort.
    pub fn garrison(&self, fort: BuildingId) -> impl Iterator<Item = Info<'_>> {
        // Only what there is to know about those inside has to be found out, not about everybody.
        let people = self.people.iter().filter(move |it| it.fort == Some(fort));
        let troops = self.troops.iter().filter(move |it| it.fort == Some(fort));
        people
            .map(Info::from)
            .chain(troops.map(|it| self.info_of(it)))
    }

    /// How many people that is. Troops have a lot of them.
    pub fn count_garrison(&self, fort: BuildingId) -> u32 {
        self.garrison(fort).map(|it| it.people).sum()
    }

    /// How many people are in a fort, and how many can be, for example "450 of 1,000".
    pub fn garrison_in_words(&self, fort: &Building) -> String {
        let counts = [self.count_garrison(fort.id), room(fort.size)];
        let [inside, room] = counts.map(|it| grouped(it.into()));
        format!("{inside} of {room}")
    }

    /// How much there is for them, for example "94%, 17 days".
    pub fn supplies_in_words(&self, fort: &Building) -> String {
        let (left, all) = (fort.supplies_left(), supplies(fort.size));
        if left == 0 {
            return "None left".into();
        }
        let share = (100 * left).div_ceil(all);
        match self.count_garrison(fort.id) {
            0 => format!("{share}%"),
            inside => {
                let days = left.div_ceil(inside) as usize;
                format!("{share}%, {}", counted(days, "day"))
            }
        }
    }

    /// Says why a unit can't go into a fort, if that is so. `region` is where the unit is.
    pub fn check_entering(
        &self,
        unit: Unit,
        fort: BuildingId,
        region: Option<u16>,
    ) -> Result<(), String> {
        let fort = self.fort(fort)?;
        let info = self.unit(unit).filter(|it| it.place.is_some());
        let info = info.ok_or("There is nobody to send anywhere.")?;
        let name = info.name;
        match unit {
            Unit::Ship(_) => return Err(format!("{name} can't get into a fort.")),
            Unit::Army(_) => {
                return Err(format!(
                    "Only single units go into a fort. Take them out of {name} first."
                ));
            }
            Unit::Person(_) | Unit::Troop(_) => {}
        }
        self.check_leads(&info)?;
        self.check_free(fort)?;
        if region != Some(fort.region) {
            return Err(format!("{name} has to be in the region of this fort."));
        }
        let room = room(fort.size).saturating_sub(self.count_garrison(fort.id));
        if room == 0 {
            return Err("This fort is full.".into());
        }
        if info.people > room {
            let room = grouped(room.into());
            return Err(format!("There is only room for {room} more in this fort."));
        }
        Ok(())
    }

    /// Lets a unit go into a fort. That takes none of its moves.
    pub fn enter_fort(
        &mut self,
        unit: Unit,
        fort: BuildingId,
        region: Option<u16>,
    ) -> Result<(), String> {
        self.check_entering(unit, fort, region)?;
        let info = self.unit(unit).ok_or("There is no such unit.")?;
        let event = Event::FortEntered {
            name: info.name.to_owned(),
            what: match unit {
                Unit::Troop(_) => format!("with {}", info.what),
                _ => info.what.clone(),
            },
        };
        let news = News::new(Some(info.country), event);
        self.newsreel.push(news.about(unit).in_region(region));
        self.set_fort(unit, Some(fort));
        Ok(())
    }

    /// Lets a unit come out of the fort that it is in. It stands at `place` then, or where it has
    /// gone in if there is no such place. It can't go any further today.
    pub fn leave_fort(&mut self, unit: Unit, place: Option<Vec2>) -> Result<(), String> {
        let info = self.unit(unit).ok_or("There is no such unit.")?;
        let fort = info.fort.ok_or("They aren't in a fort.")?;
        self.check_leads(&info)?;
        let name = info.name.to_owned();
        let news = News::new(Some(info.country), Event::FortLeft { name });
        let region = self.building(fort).map(|it| it.region);
        self.newsreel.push(news.about(unit).in_region(region));
        self.come_out(unit, place);
        Ok(())
    }

    pub fn come_out(&mut self, unit: Unit, place: Option<Vec2>) {
        self.set_fort(unit, None);
        for person in &mut self.people {
            if Unit::Person(person.id) == unit {
                person.place = place.map(Into::into).or(person.place);
                person.moves = 0.0;
            }
        }
        for troop in &mut self.troops {
            if Unit::Troop(troop.id) == unit {
                troop.place = place.map_or(troop.place, Into::into);
                troop.moves = 0.0;
            }
        }
    }

    fn set_fort(&mut self, unit: Unit, fort: Option<BuildingId>) {
        let people = self.people.iter_mut();
        let people = people.map(|it| (Unit::Person(it.id), &mut it.fort));
        let troops = self.troops.iter_mut();
        let troops = troops.map(|it| (Unit::Troop(it.id), &mut it.fort));
        for (_, now) in people.chain(troops).filter(|it| it.0 == unit) {
            *now = fort;
        }
    }

    fn fort(&self, id: BuildingId) -> Result<&Building, String> {
        let fort = self.building(id);
        let fort = fort.filter(|it| it.kind == BuildingKind::Fort);
        fort.ok_or_else(|| "There is no such fort.".into())
    }

    /// Says whether a fort is cut off from new supplies.
    pub fn set_fort_cut_off(&mut self, id: BuildingId, cut_off: bool) -> Result<(), String> {
        let Building {
            size,
            region,
            shortage,
            ..
        } = *self.fort(id)?;
        let owner = self.owner_of_building(self.fort(id)?).map(|it| it.id);
        self.check_peace(id)?;
        if shortage.is_some() == cut_off {
            return Ok(());
        }
        for fort in self.buildings.iter_mut().filter(|it| it.id == id) {
            fort.shortage = cut_off.then(Shortage::default);
        }
        let event = match cut_off {
            true => Event::FortCutOff { size },
            false => Event::FortResupplied { size },
        };
        let news = News::new(owner, event).about(id);
        self.newsreel.push(news.in_region(Some(region)));
        Ok(())
    }

    /// Everybody in a fort that is cut off needs something from its supplies. This comes after what
    /// a shortage takes from the troops, so they still get through the day when it runs out.
    pub fn use_supplies(&mut self) {
        for index in 0..self.buildings.len() {
            let fort = self.buildings[index];
            let Some(Shortage { eaten }) = fort.shortage else {
                continue;
            };
            let (left, inside) = (fort.supplies_left(), self.count_garrison(fort.id));
            let eaten = eaten + inside.min(left);
            self.buildings[index].shortage = Some(Shortage { eaten });
            if left > 0 && inside >= left {
                let owner = self.owner_of_building(&fort).map(|it| it.id);
                let event = Event::FortStarved { size: fort.size };
                let news = News::new(owner, event).about(fort.id);
                self.newsreel.push(news.in_region(Some(fort.region)));
            }
        }
    }
}

/// Nobody stays in a fort that is gone, or that belongs to another country by now. `before` is how
/// everything was until the player changed something.
pub fn turn_out(before: &Day, day: &mut Day) {
    let is_out = |unit: &Info| {
        unit.fort.is_some_and(|fort| {
            let fort = day.building(fort);
            let owner = fort.and_then(|it| day.owner_of_building(it));
            owner.is_none_or(|it| it.id != unit.country)
        })
    };
    let units = day.units().filter(is_out);
    let units: Vec<_> = units
        .map(|it| (it.unit, it.fort, it.country, it.name.to_owned()))
        .collect();
    // On another map, regions have other numbers.
    let before = Some(before).filter(|it| it.division == day.division);
    for (unit, fort, country, name) in units {
        let fort = fort.and_then(|id| {
            let fort = day.building(id);
            fort.or_else(|| before?.building(id))
        });
        let region = fort.map(|it| it.region);
        let news = News::new(Some(country), Event::FortLost { name });
        day.newsreel.push(news.about(unit).in_region(region));
        day.come_out(unit, None);
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{
        colors::CountryColor,
        data_folder::tests::Folder,
        day::tests::{GROUND, SPOT},
        game::{Game, tests::founded_game},
        ids::TroopId,
        production::tests::with_militia,
    };

    /// Where the fort is in these tests. The militia is somewhere else in the region.
    const FORT: Vec2 = Vec2::new(30.0, 70.0);

    /// A day with a fort, and a militia of this size that could go into it.
    pub fn with_fort(members: u32) -> (Day, BuildingId, TroopId) {
        let (mut day, militia) = with_militia(members);
        let region = GROUND.region.unwrap();
        let fort = day.build(BuildingKind::Fort, FORT, 0.0, region).unwrap();
        (day, fort, militia)
    }

    #[test]
    fn the_garrison_holds_out_when_the_city_changes_hands() {
        let (mut day, fort, militia) = with_fort(200);
        let region = GROUND.region;
        day.enter_fort(Unit::Troop(militia), fort, region).unwrap();
        let old = day.player.unwrap();
        day.found_country("Borduria", CountryColor::numbered(0))
            .unwrap();
        let new = day.player.unwrap();
        let city = day.cities[0].id;
        let mut give = |country| {
            let before = day.clone();
            day.assign_city(city, country).unwrap();
            turn_out(&before, &mut day);
            let holder = day.owner_of_building(&day.buildings[0]).unwrap().id;
            (holder, day.buildings[0].holder, day.troops[0].fort)
        };
        assert_eq!(give(new), (old, Some(old), Some(fort)));
        // It is like any other fort again when the city comes back.
        assert_eq!(give(old), (old, None, Some(fort)));
    }

    #[test]
    fn an_empty_fort_goes_with_the_city() {
        let (mut day, ..) = with_fort(200);
        day.found_country("Borduria", CountryColor::numbered(0))
            .unwrap();
        let new = day.player.unwrap();
        day.assign_city(day.cities[0].id, new).unwrap();
        assert_eq!(day.owner_of_building(&day.buildings[0]).unwrap().id, new);
        assert_eq!(day.buildings[0].holder, None);
    }

    fn last(day: &Day, count: usize) -> Vec<String> {
        let news = &day.newsreel[day.newsreel.len() - count..];
        news.iter().map(|it| it.headline(day)).collect()
    }

    #[test]
    fn troops_and_people_go_in_and_come_out() {
        let (mut day, fort, militia) = with_fort(400);
        let region = GROUND.region;
        let leader = Unit::Person(day.people[0].id);
        let militia = Unit::Troop(militia);
        let name = day.troops[0].name.clone();
        for unit in [militia, leader] {
            day.enter_fort(unit, fort, region).unwrap();
            let info = day.unit(unit).unwrap();
            assert_eq!((info.place, info.fort), (None, Some(fort)));
            // They are in there already, and can't go anywhere from there.
            assert!(day.enter_fort(unit, fort, region).is_err());
            assert!(day.move_unit(unit, SPOT, 0.0, region, 1.0).is_err());
        }
        assert_eq!(day.count_garrison(fort), 401);
        let inside: Vec<_> = day.garrison(fort).map(|it| it.unit).collect();
        assert_eq!(inside, [leader, militia]);
        let expected = [
            format!("{name}, with 400 militia, goes into the fort"),
            "Mara Voss, Queen, goes into the fort".into(),
        ];
        assert_eq!(last(&day, 2), expected);
        let building = *day.building(fort).unwrap();
        assert_eq!(day.garrison_in_words(&building), "401 of 1,000");
        assert_eq!(day.supplies_in_words(&building), "100%, 20 days");
        // The leader is still there, so nobody has to place them again.
        assert_eq!(day.missing(), None);
        let saved = serde_json::to_string(&day).unwrap();
        assert_eq!(serde_json::from_str::<Day>(&saved).unwrap(), day);

        // They come out at some place next to it, or where they have gone in.
        let mut day = day.next();
        assert_eq!(day.count_garrison(fort), 401);
        day.leave_fort(militia, Some(FORT + Vec2::X)).unwrap();
        day.leave_fort(leader, None).unwrap();
        assert_eq!(day.unit(militia).unwrap().place, Some(FORT + Vec2::X));
        assert_eq!(day.unit(leader).unwrap().place, Some(SPOT));
        assert!(day.units().all(|it| it.moves == 0.0 && it.fort.is_none()));
        assert_eq!(last(&day, 1), ["Mara Voss comes out of the fort"]);
        assert!(day.leave_fort(militia, None).is_err());
        assert!(day.next().units().all(|it| it.moves == it.all_moves));
        // Files only have this where it means something.
        let saved = serde_json::to_string(&day).unwrap();
        assert!(!saved.contains("\"fort\":") && !saved.contains("\"siege\":"));
    }

    #[test]
    fn there_has_to_be_room() {
        let (mut day, fort, first) = with_fort(700);
        let region = GROUND.region;
        let first = Unit::Troop(first);
        let error = day.enter_fort(first, fort, Some(5)).unwrap_err();
        assert!(error.ends_with("has to be in the region of this fort."));
        day.enter_fort(first, fort, region).unwrap();
        let mut day = day.next();
        let city = day.cities[0].id;
        let second = Unit::Troop(day.raise_militia(city, 301, SPOT).unwrap());
        let error = day.enter_fort(second, fort, region).unwrap_err();
        assert_eq!(error, "There is only room for 300 more in this fort.");
        day.troops[1].members = 300;
        day.enter_fort(second, fort, region).unwrap();
        let leader = Unit::Person(day.people[0].id);
        let error = day.enter_fort(leader, fort, region).unwrap_err();
        assert_eq!(error, "This fort is full.");
        day.upgrade(fort).unwrap();
        day.enter_fort(leader, fort, region).unwrap();
        assert_eq!(day.count_garrison(fort), 1_001);

        // Nobody gets into one that is worn out, but they still come out of it.
        day.buildings[0].worn = 200;
        day.leave_fort(leader, None).unwrap();
        let error = day.enter_fort(leader, fort, region).unwrap_err();
        assert_eq!(error, "This fort is worn out, and has to be repaired.");
        let barracks = day.build(BuildingKind::Barracks, SPOT, 0.0, region.unwrap());
        for other in [BuildingId::new(), barracks.unwrap()] {
            let error = day.enter_fort(leader, other, region).unwrap_err();
            assert_eq!(error, "There is no such fort.");
        }
        // Only their own country can say anything about that.
        day.buildings[0].worn = 0;
        day.found_country("Borduria", CountryColor::ALL[1]).unwrap();
        assert!(day.leave_fort(first, None).is_err());
        assert!(day.enter_fort(leader, fort, region).is_err());
    }

    #[test]
    fn those_inside_live_on_the_supplies() {
        let (mut day, fort, militia) = with_fort(900);
        let unit = Unit::Troop(militia);
        day.enter_fort(unit, fort, GROUND.region).unwrap();
        // It is only about the fort then.
        let error = day.set_troop_cut_off(militia, true).unwrap_err();
        assert!(error.ends_with("is in a fort, so this depends on that."));
        for cut_off in [false, true, true] {
            day.set_fort_cut_off(fort, cut_off).unwrap();
        }
        assert_eq!(
            last(&day, 1),
            ["The medium fort can't be resupplied anymore"]
        );
        let error = day.upgrade(fort).unwrap_err();
        assert_eq!(error, "It can't be upgraded while it can't be resupplied.");

        let words = |day: &Day| day.supplies_in_words(day.building(fort).unwrap());
        assert_eq!(words(&day), "100%, 9 days");
        let mut alone = day.next();
        assert_eq!(words(&alone), "89%, 8 days");
        for _ in 0..7 {
            alone = alone.next();
            assert_eq!(alone.troops[0].members, 900);
        }
        assert_eq!(words(&alone), "10%, 1 day");
        // Now there isn't enough for all of them anymore, but they still get through the day.
        let starved = alone.next();
        assert_eq!(starved.troops[0].members, 900);
        assert_eq!(words(&starved), "None left");
        assert!(starved.unit(unit).unwrap().is_cut_off);
        let out = "The medium fort has no supplies left";
        assert_eq!(last(&starved, 1), [out]);
        // From then on, it is as if they were on the map.
        let mut next = starved.next();
        let left = next.troops[0].members;
        assert!((810..=855).contains(&left), "{left}");
        let gone = 900 - left;
        let expected = format!("without supplies, loses {gone} members and falls to {left}");
        assert!(last(&next, 1)[0].ends_with(&expected));

        // Somebody else can go in for them.
        let leader = Unit::Person(next.people[0].id);
        next.enter_fort(leader, fort, GROUND.region).unwrap();
        next.leave_fort(unit, None).unwrap();
        assert!(!next.unit(unit).unwrap().is_cut_off);
        assert_eq!(next.next().troops[0].members, left);
        next.set_fort_cut_off(fort, false).unwrap();
        assert_eq!(last(&next, 1), ["The medium fort can be resupplied again"]);
        next.leave_fort(leader, None).unwrap();
        assert_eq!(words(&next), "100%");
        next.upgrade(fort).unwrap();

        // Without anybody inside, nothing is used up. It is never about other buildings.
        day.leave_fort(unit, None).unwrap();
        assert_eq!(words(&day.next()), "100%");
        let barracks = day.build(BuildingKind::Barracks, SPOT, 0.0, GROUND.region.unwrap());
        assert!(day.set_fort_cut_off(barracks.unwrap(), true).is_err());
    }

    #[test]
    fn nobody_stays_in_a_fort_that_is_lost() {
        let folder = Folder::new("lost-fort");
        let mut game = founded_game(&folder);
        let (day, fort, militia) = with_fort(100);
        let militia = Unit::Troop(militia);
        let enter = |game: &mut Game| {
            let day = day.clone();
            game.change(|it| {
                *it = day;
                it.enter_fort(militia, fort, GROUND.region)
            })
            .unwrap();
            assert_eq!(game.day().count_garrison(fort), 100);
        };
        let lost = format!("{} has to leave the fort", day.troops[0].name);

        enter(&mut game);
        game.change(|day| day.destroy_building(fort)).unwrap();
        let info = game.day().unit(militia).unwrap();
        assert_eq!((info.fort, info.moves), (None, 0.0));
        assert_eq!(info.place, Some(day.troops[0].place.into()));
        assert_eq!(last(game.day(), 1), [&*lost]);
        assert_eq!(game.day().newsreel.last().unwrap().region, GROUND.region);

        // Those inside hold out when the city changes hands.
        enter(&mut game);
        game.change(|day| {
            let aldoria = day.player.unwrap();
            day.found_country("Borduria", CountryColor::ALL[1])?;
            let borduria = day.player.unwrap();
            day.choose_country(aldoria)?;
            day.assign_city(day.cities[0].id, borduria)
        })
        .unwrap();
        assert_eq!(game.day().count_garrison(fort), 100);
        let holder = game.day().building(fort).unwrap().holder;
        assert_eq!(holder, game.day().player);
    }
}
