//! Shows which regions belong to which country, in the colors of the countries. `day.rs` says what
//! belongs to whom. While the player looks for a place for a city, the region there looks like
//! theirs already.

use bevy::prelude::*;
use world_view_bevy::{
    Step,
    region::RegionId,
    region_view::{Owner, RegionView},
};

use crate::{
    game::Game,
    site::{Aim, Draft},
};

pub struct CountryAreasPlugin;

impl Plugin for CountryAreasPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            show_areas
                .after(Step::Navigate)
                .before(Step::Draw)
                .run_if(resource_exists::<Game>),
        );
    }
}

fn show_areas(game: Res<Game>, aim: Res<Aim>, drafts: Query<&Draft>, mut view: ResMut<RegionView>) {
    let day = game.day();
    let mut planned = drafts.iter().map(|it| it.ground.region);
    let planned = planned.next().unwrap_or(aim.region);
    let planned = planned.filter(|it| day.owner_of(*it).is_none());
    let owners = day.countries.iter().map(|country| {
        let is_player = day.player == Some(country.id);
        let regions = day.regions_of(country.id);
        let regions = regions.chain(planned.filter(|_| is_player));
        Owner {
            color: country.color.into(),
            regions: regions.filter_map(RegionId::from_raw).collect(),
        }
    });
    let owners: Vec<_> = owners.filter(|it| !it.regions.is_empty()).collect();
    if view.owners != owners {
        view.owners = owners;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        colors::CountryColor,
        data_folder::tests::Folder,
        day::{Day, Ground, tests::founded},
        founding::tests::{app, click_at, map},
    };

    fn owners(app: &App) -> &[Owner] {
        &app.world().resource::<RegionView>().owners
    }

    fn saved(folder: &Folder, change: impl FnOnce(&mut Day)) {
        let mut game = Game::open(&folder.0).unwrap();
        game.change(|day| {
            *day = founded();
            change(day);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn regions_have_the_colors_of_their_countries() {
        let folder = Folder::new("areas");
        let ground = |region| Ground {
            region: Some(region),
            place: Vec2::new(50.0, 70.0),
            seed: 1,
        };
        let [red, blue] = [0, 5].map(CountryColor::numbered);
        saved(&folder, |day| {
            day.found_city("Aldhaven", ground(9)).unwrap();
            day.found_country("Borduria", red).unwrap();
            // They have no region yet.
            day.found_country("Syldavia", red).unwrap();
        });
        let mut app = app(&folder);
        let of = |color: CountryColor, regions: &[u16]| Owner {
            color: color.into(),
            regions: regions
                .iter()
                .filter_map(|it| RegionId::from_raw(*it))
                .collect(),
        };
        assert_eq!(owners(&app), [of(blue, &[49153, 9])]);

        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(|day| day.found_city("Klow", ground(3)))
            .unwrap();
        app.update();
        assert_eq!(owners(&app), [of(blue, &[49153, 9]), of(red, &[3])]);
    }

    #[test]
    fn shows_what_a_new_city_would_bring() {
        let folder = Folder::new("planned-area");
        saved(&folder, |day| day.cities.clear());
        let mut app = app(&folder);
        assert!(owners(&app).is_empty());
        // In the sea, there can't be any city.
        click_at(&mut app, Vec2::new(170.0, 70.0));
        assert!(owners(&app).is_empty());
        let land = map().region_at(0).unwrap();
        click_at(&mut app, Vec2::new(50.0, 70.0));
        assert_eq!(owners(&app).len(), 1);
        assert_eq!(owners(&app)[0].regions, [land]);
    }
}
