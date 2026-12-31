//! The earthworks around entrenched troops in a battle: a bank of earth with sharp stakes in front
//! of them and at their sides, and dug up ground inside. They are there for as long as the troops
//! stay entrenched.

use bevy::prelude::*;
use world_view_bevy::{
    Step,
    camera::Viewpoint,
    figures::Pose,
    map::{Clearing, WorldMap},
    model_files::ModelFiles,
    models::{Model, Shape},
    room::Room,
};

use crate::{
    battle_turns::{Turns, Warrior},
    walks::{Walk, Walks},
};

/// The model for all of them, which the game brings along. It is made for a figure of the usual
/// size, and its open side is behind that.
const MODEL: &str = "earthworks";

/// How far around the middle no trees grow, compared to the size of the figure, in map pixels.
const CLEAR: f32 = 1.2;

pub struct BattleEarthworksPlugin;

impl Plugin for BattleEarthworksPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, bring_model.run_if(resource_exists::<ModelFiles>))
            .add_systems(
                Update,
                (dig, fit)
                    .chain()
                    .after(Walks)
                    .after(Step::Navigate)
                    .before(Step::Draw)
                    .run_if(resource_exists::<Turns>)
                    .run_if(resource_exists::<Viewpoint>)
                    .run_if(resource_exists::<WorldMap>),
            );
    }
}

fn bring_model(mut files: ResMut<ModelFiles>) {
    files.bring(MODEL, include_bytes!("../assets/models/earthworks.glb"));
}

/// Earthworks on the map, with the figure of the troops who are in them.
#[derive(Component)]
struct Earthworks(Entity);

/// Puts them around everybody who is entrenched, and takes the others away.
fn dig(
    mut warriors: Query<(Entity, &Warrior, &mut Model, &Visibility, Has<Walk>)>,
    earthworks: Query<(Entity, &Earthworks)>,
    mut commands: Commands,
) {
    let mut done = Vec::new();
    for (works, Earthworks(figure)) in &earthworks {
        let warrior = warriors.get(*figure);
        // Those who only come later in a replay are hidden until then.
        if warrior.is_ok_and(|it| it.1.is_entrenched && *it.3 != Visibility::Hidden) {
            done.push(*figure);
        } else {
            commands.entity(works).despawn();
        }
    }
    let shown = warriors.iter().filter(|it| *it.3 != Visibility::Hidden);
    let everybody: Vec<_> = shown.map(|it| (it.1.country, it.1.place)).collect();
    for (figure, warrior, mut model, visibility, is_walking) in &mut warriors {
        let is_there = *visibility != Visibility::Hidden && !is_walking;
        if !warrior.is_entrenched || !is_there || done.contains(&figure) {
            continue;
        }
        // They dig on the side where the closest enemy is, and look there.
        let enemies = everybody.iter().filter(|it| it.0 != warrior.country);
        let ways = enemies.map(|it| it.1 - warrior.place);
        let closest = ways.min_by(|a, b| a.length_squared().total_cmp(&b.length_squared()));
        if let Some(way) = closest {
            model.heading = way.x.atan2(-way.y);
        }
        let works = Model {
            name: MODEL.into(),
            ..model.clone()
        };
        let clearing = Clearing {
            center: model.place,
            reach: CLEAR * model.size,
        };
        commands.spawn((Earthworks(figure), works, Room(vec![clearing])));
    }
}

/// Seen from far away, figures are larger, and what is around them has to be larger too.
fn fit(
    map: Res<WorldMap>,
    viewpoint: Res<Viewpoint>,
    figures: Query<(&Model, &Shape), With<Warrior>>,
    mut earthworks: Query<(&Earthworks, &mut Model), Without<Warrior>>,
) {
    for (Earthworks(figure), mut works) in &mut earthworks {
        let Ok((model, shape)) = figures.get(*figure) else {
            continue;
        };
        let size = model.size * Pose::new(model, shape, &viewpoint, &map).growth;
        if works.size != size {
            works.size = size;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;
    use crate::{
        battle_turns::{
            Order,
            tests::{begun, find, go, press_button, select},
        },
        data_folder::tests::Folder,
        founding::tests::press_on_map,
    };

    fn works(app: &mut App) -> Vec<(Entity, Model)> {
        let world = app.world_mut();
        let mut works = world.query::<(&Earthworks, &Model)>();
        let works = works.iter(world).map(|it| (it.0.0, it.1.clone()));
        works.collect()
    }

    #[test]
    fn they_are_there_as_long_as_somebody_is_entrenched() {
        let folder = Folder::new("battle-earthworks");
        let mut app = begun(&folder);
        select(&mut app, "1,000 militia");
        press_button(&mut app, Order::Entrench);
        app.update();
        let (figure, militia) = find(&mut app, "1,000 militia");
        let found = works(&mut app);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].0, found[0].1.place), (figure, militia.place));
        // Their front is on the side of the enemy.
        let enemy = find(&mut app, "500 light artillery").1.place;
        let ahead = Vec2::from_angle(found[0].1.heading - PI / 2.0);
        assert!(ahead.dot((enemy - militia.place).normalize()) > 0.99);
        assert_eq!(
            app.world().get::<Model>(figure).unwrap().heading,
            found[0].1.heading
        );

        // They are still there in the next round, until the troops leave them.
        press_on_map(&mut app, KeyCode::Enter);
        press_on_map(&mut app, KeyCode::Enter);
        assert_eq!(works(&mut app).len(), 1);
        select(&mut app, "1,000 militia");
        go(&mut app, Vec2::X, 3.0);
        app.update();
        assert!(works(&mut app).is_empty());

        // Nothing of them stays when the player leaves the battle.
        press_button(&mut app, Order::EndTurn);
        select(&mut app, "500 light artillery");
        press_button(&mut app, Order::Entrench);
        app.update();
        assert_eq!(works(&mut app).len(), 1);
        press_on_map(&mut app, KeyCode::Escape);
        press_on_map(&mut app, KeyCode::Escape);
        assert!(!app.world().contains_resource::<Turns>());
        assert!(works(&mut app).is_empty());
    }
}
