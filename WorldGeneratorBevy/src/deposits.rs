//! The deposits of stone, iron, oil and sulphur that the user wants, and the ones that are on
//! the map.
//!
//! They are found on the ground with everything that is on it, so new ground gets new ones. They
//! stay as they are when the user paints. What the user has placed or removed by hand comes on
//! top of that, and stays whatever happens to the others.

use std::sync::Arc;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use world_view_bevy::{
    Step,
    deeds::{self, Deed, is_near},
    map::{Deposit, MapChanged, WorldMap},
};

use crate::{
    generation::{Continents, Work},
    ground::{GroundWork, shape_ground},
    prospect::{DepositSettings, prospect},
};

pub struct DepositsPlugin;

impl Plugin for DepositsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Deposits>().add_systems(
            Update,
            place_deposits
                .after(shape_ground)
                .before(Step::Draw)
                .run_if(resource_exists::<WorldMap>),
        );
    }
}

/// The deposits that the user wants. Any change to this reaches the map by itself. The user makes
/// changes with `EditGround`.
#[derive(Resource, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Deposits {
    pub settings: DepositSettings,
    /// Whether there should be any that follow from the settings.
    pub added: bool,
    /// What the user has done by hand, in that order.
    pub by_hand: Vec<Deed>,
}

impl Deposits {
    /// Lets the user remove a deposit. `found` are those that nobody has placed by hand.
    pub fn remove(&mut self, deposit: &Deposit, found: &[Deposit]) {
        let Deposit { x, y, .. } = *deposit;
        self.by_hand.retain(|deed| *deed != Deed::Place(*deposit));
        // There can be one below it that it has taken the place of.
        let is_left = |other: &Deposit| is_near(other, x, y);
        if deeds::follow(&self.by_hand, found).iter().any(is_left) {
            self.by_hand.push(Deed::Remove { x, y });
        }
    }
}

/// The deposits that were found on the ground as it is now.
#[derive(Clone, Serialize, Deserialize)]
pub struct Placed {
    pub settings: DepositSettings,
    #[serde(with = "crate::shared")]
    pub deposits: Arc<Vec<Deposit>>,
}

/// Runs after the ground has changed, so that the map gets both at once.
fn place_deposits(
    wanted: Res<Deposits>,
    (continents, continent_work): (Res<Continents>, Res<Work>),
    mut work: ResMut<GroundWork>,
    mut map: ResMut<WorldMap>,
    mut changes: MessageWriter<MapChanged>,
) {
    let placed = work.ground().placed.as_ref();
    let settings = wanted.added.then_some(&wanted.settings);
    let is_outdated = placed.map(|placed| &placed.settings) != settings;
    // There is no point in looking while the ground is about to change. Until then, the ones from
    // before stay.
    if is_outdated && !work.is_busy() && !continent_work.is_behind(&continents) {
        let placed = settings.map(|settings| Placed {
            settings: settings.clone(),
            deposits: Arc::new(prospect(settings, &map)),
        });
        work.set_placed(placed);
    } else if !(wanted.is_changed() || work.is_changed() || map.is_changed()) {
        return;
    }

    let found = if wanted.added { work.found() } else { &[] };
    let deposits = deeds::follow(&wanted.by_hand, found);
    if !map.has_deposits(&deposits) {
        for area in map.set_deposits(deposits) {
            changes.write(MapChanged { area });
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use world_view_bevy::map::{Amount, Mineral, Surface};

    use super::*;
    use crate::{
        climate::Climate,
        ground::EditGround,
        history::Direction,
        testing::{
            app, create_map, deposits, edit_climate, edit_continents, edit_deposits as edit,
            edit_mountains, edit_rivers, paint, step,
        },
    };

    const SIZE: UVec2 = UVec2::new(256, 192);

    fn app_with_ground() -> App {
        let mut app = app();
        create_map(&mut app, SIZE);
        edit_continents(&mut app, |continents| continents.added = true);
        edit_mountains(&mut app, None, |mountains| mountains.added = true);
        app
    }

    fn stone(x: u32, y: u32) -> Deposit {
        Deposit {
            mineral: Mineral::Stone,
            amount: Amount::Large,
            x,
            y,
        }
    }

    #[test]
    fn deposits_can_be_added_changed_and_undone() {
        let mut app = app_with_ground();
        // Before there are any, sliders are no change to the map.
        edit(&mut app, None, |it| it.settings.stone = 10);
        assert!(deposits(&app).is_empty());

        edit(&mut app, None, |it| it.added = true);
        let first = deposits(&app);
        // There isn't quite enough space for the 75 that are wanted.
        assert!((65..=75).contains(&first.len()));
        edit(&mut app, Entity::from_raw_u32(1), |it| {
            it.settings.stone = 0
        });
        let second = deposits(&app);
        assert!(second.iter().all(|it| it.mineral != Mineral::Stone));

        step(&mut app, Direction::Undo);
        assert_eq!(deposits(&app), first);
        step(&mut app, Direction::Undo);
        assert!(deposits(&app).is_empty() && !app.world().resource::<Deposits>().added);
        step(&mut app, Direction::Redo);
        step(&mut app, Direction::Redo);
        assert_eq!(deposits(&app), second);

        create_map(&mut app, SIZE);
        assert!(deposits(&app).is_empty());
        let wanted = app.world().resource::<Deposits>();
        assert!(!wanted.added && wanted.settings.stone == 0);
    }

    #[test]
    fn new_ground_gets_new_deposits_and_undoing_brings_back_the_old_ones() {
        let mut app = app_with_ground();
        edit(&mut app, None, |it| it.added = true);
        let mut before = vec![deposits(&app)];
        edit_mountains(&mut app, None, |mountains| mountains.settings.seed = 999);
        before.push(deposits(&app));
        edit_rivers(&mut app, None, |rivers| rivers.added = true);
        before.push(deposits(&app));
        edit_climate(&mut app, None, |climate: &mut Climate| climate.added = true);
        before.push(deposits(&app));
        edit_continents(&mut app, |continents| continents.settings.seed = 999);
        before.push(deposits(&app));
        assert!(before.windows(2).all(|pair| pair[0] != pair[1]));
        assert!(before.iter().all(|deposits| deposits.len() > 40));

        for expected in before.iter().rev().skip(1) {
            step(&mut app, Direction::Undo);
            assert_eq!(deposits(&app), *expected);
        }
        for expected in &before[1..] {
            step(&mut app, Direction::Redo);
            assert_eq!(deposits(&app), *expected);
        }
    }

    #[test]
    fn the_old_ones_stay_until_there_are_new_ones() {
        let mut app = app_with_ground();
        edit(&mut app, None, |it| it.added = true);
        let before = deposits(&app);
        app.world_mut()
            .run_system_once(|mut edit: EditGround| {
                edit.mountains(None, |mountains| mountains.settings.seed = 999);
            })
            .unwrap();
        app.update();
        let mut waited = 0;
        while app.world().resource::<GroundWork>().is_busy() {
            assert_eq!(deposits(&app), before);
            waited += 1;
            std::thread::sleep(std::time::Duration::from_millis(1));
            app.update();
        }
        assert!(waited > 0 && deposits(&app) != before);
    }

    #[test]
    fn painting_land_and_water_leaves_the_others_alone() {
        let mut app = app_with_ground();
        edit(&mut app, None, |it| it.added = true);
        let before = deposits(&app);
        let row = SIZE.x as usize;
        paint(&mut app, row * 80..row * 110, Surface::Water);
        let is_gone =
            |deposit: &Deposit| deposit.mineral != Mineral::Oil && (80..110).contains(&deposit.y);
        let left: Vec<Deposit> = before.iter().filter(|it| !is_gone(it)).copied().collect();
        assert!(left.len() < before.len());
        assert_eq!(deposits(&app), left);
        step(&mut app, Direction::Undo);
        assert_eq!(deposits(&app), before);
    }

    #[test]
    fn what_is_done_by_hand_stays_when_everything_else_changes() {
        let mut app = app_with_ground();
        edit(&mut app, None, |it| it.added = true);
        let found = deposits(&app);
        let (removed, replaced) = (found[3], found[7]);
        let mine = stone(replaced.x, replaced.y);
        paint(&mut app, 0..SIZE.element_product() as usize, Surface::Land);
        edit(&mut app, None, |it| {
            it.remove(&removed, &found);
            it.by_hand.push(Deed::Place(mine));
        });
        let changed = deposits(&app);
        assert_eq!(changed.len(), found.len() - 1);
        assert!(!changed.contains(&removed) && !changed.contains(&replaced));
        assert_eq!(changed.last(), Some(&mine));

        edit(&mut app, None, |it| it.settings.seed = 999);
        edit_mountains(&mut app, None, |mountains| mountains.settings.seed = 999);
        let others = deposits(&app);
        assert!(others != changed && others.contains(&mine));
        let place = removed.center();
        assert!(
            others
                .iter()
                .all(|it| it.center().distance(place) >= deeds::NEAR)
        );

        for _ in 0..3 {
            step(&mut app, Direction::Undo);
        }
        assert_eq!(deposits(&app), found);
    }

    #[test]
    fn removing_something_made_by_hand_leaves_no_trace() {
        let found = [stone(50, 50)];
        let (mine, near) = (stone(90, 90), stone(54, 50));
        let mut deposits = Deposits::default();
        for deposit in [mine, near] {
            deposits.by_hand.push(Deed::Place(deposit));
        }
        // It took the place of the one that was there.
        assert_eq!(deeds::follow(&deposits.by_hand, &found), [mine, near]);
        deposits.remove(&mine, &found);
        assert_eq!(deposits.by_hand, [Deed::Place(near)]);
        // That one doesn't come back when the other one goes.
        deposits.remove(&near, &found);
        assert_eq!(deposits.by_hand, [Deed::Remove { x: 54, y: 50 }]);
        assert!(deeds::follow(&deposits.by_hand, &found).is_empty());
    }
}
