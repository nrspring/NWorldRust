//! The labels around the unit that gets the orders in a battle: how much movement it has left, how
//! often it can shoot, and what it can do instead of moving. They look like those on the map of the
//! world (`radial.rs`).

use bevy::prelude::*;
use world_view_bevy::{
    Step,
    camera::Viewpoint,
    map::WorldMap,
    models::{Model, Shape},
    widgets::{BRASS, LINE, MUTED, PAPER, bold, text},
};

use crate::{
    battle_turns::{Order, Turns, Warrior, press},
    people,
    radial::{self, Fan, Labels, outline_of, single_line, spawn_label, spawn_ring},
};

pub struct BattleMenuPlugin;

impl Plugin for BattleMenuPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (spawn_labels, place_labels)
                .chain()
                .before(people::Signs)
                .in_set(Step::Show)
                .run_if(resource_exists::<Turns>)
                .run_if(resource_exists::<Viewpoint>)
                .run_if(resource_exists::<WorldMap>),
        );
    }
}

/// What the labels say is about this unit, with so much movement and so many people left.
pub type Said = (Entity, f32, Option<u32>);

pub fn spawn_labels(
    turns: Res<Turns>,
    warriors: Query<&Warrior>,
    fan: Single<(Entity, &mut Fan)>,
    mut said: Local<Option<Said>>,
    mut commands: Commands,
) {
    let selected = turns.selected;
    let selected = selected.and_then(|it| Some((it, warriors.get(it).ok()?)));
    let now = selected.map(|(figure, warrior)| (figure, warrior.left, warrior.members));
    if *said == now {
        return;
    }
    let (layer, mut fan) = fan.into_inner();
    if said.map(|it| it.0) != now.map(|it| it.0) {
        fan.age = 0.0;
    }
    *said = now;
    let mut layer = commands.entity(layer);
    layer.despawn_children();
    if let Some((_, warrior)) = selected {
        layer.with_children(|layer| fill_layer(layer, warrior));
    }
}

fn fill_layer(layer: &mut ChildSpawnerCommands, warrior: &Warrior) {
    let hold = warrior.hold.as_ref();
    let walls = hold.map(|it| match it.state.walls() {
        0 => ("Walls", "Breached".into()),
        walls => ("Walls", format!("{walls}%")),
    });
    let rounds = ("Rounds", format!("{} of {}", warrior.volleys, warrior.most));
    let rounds = match hold {
        Some(hold) => hold.rounds.map(|it| ("Rounds", it.to_string())),
        None => warrior.shot.map(|_| rounds),
    };
    let movement = ("Movement", format!("{} of {}", warrior.left, warrior.all));
    let craft = warrior.craft.as_ref();
    let guns = craft.map(|it| it.cannons.count()).filter(|it| *it > 0);
    let cannons = warrior.cannons.or(guns);
    let cannons = cannons.map(|it| ("Cannons", it.to_string()));
    let hull = craft.map(|it| {
        let left = warrior.members.unwrap_or(0);
        ("Hull", format!("{left} of {}", it.kind.hull()))
    });
    // The wider one is further up, where there is nothing right next to it.
    let facts: Vec<_> = walls
        .into_iter()
        .chain(hull)
        .chain(rounds)
        .chain(cannons)
        .chain(hold.is_none().then_some(movement))
        .collect();
    let fight = match craft.is_some() || warrior.is_on_shore() {
        true => warrior.shot.map(|_| (Order::Fight, "Fire")),
        false => warrior.can_fight.then_some((Order::Fight, "Fight")),
    };
    let turns = [
        (Order::TurnLeft, "Turn left"),
        (Order::TurnRight, "Turn right"),
    ];
    let turns = turns.into_iter().filter(|_| craft.is_some());
    let entrench = warrior
        .can_entrench
        .then_some((Order::Entrench, "Entrench"));
    let can_split = warrior.can_fight && hold.is_none() && craft.is_none();
    let split = can_split.then_some((Order::Split, "Split"));
    let can_surrender = warrior.can_fight && craft.is_none() && !warrior.is_on_shore();
    let surrender = can_surrender.then_some((Order::Surrender, "Surrender"));
    let orders = fight
        .into_iter()
        .chain(turns)
        .chain(entrench)
        .chain(split)
        .chain(surrender);
    let orders: Vec<_> = orders.collect();

    spawn_ring(layer, 1 + facts.len() + orders.len());
    spawn_label(layer, 0, BRASS, |label| {
        label.spawn((bold(warrior.name.clone(), 15.0, PAPER), single_line()));
    });
    let mut numbers = 1..;
    // `battle_turns.rs` locks those that aren't possible.
    for ((order, words), number) in orders.into_iter().zip(&mut numbers) {
        radial::spawn_button(layer, number, words)
            .insert(order)
            .observe(press);
    }
    for ((what, value), number) in facts.into_iter().zip(numbers) {
        spawn_label(layer, number, LINE, |label| {
            label.spawn((text(what, 12.0, MUTED), single_line()));
            label.spawn((bold(value, 13.0, PAPER), single_line()));
        });
    }
}

/// Keeps them around the figure, even while it is on its way.
fn place_labels(
    turns: Res<Turns>,
    figures: Query<(&Model, &Shape), With<Warrior>>,
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    mut labels: Labels,
) {
    let figure = turns.selected.and_then(|it| figures.get(it).ok());
    let outline = figure.and_then(|(model, shape)| outline_of(model, shape, &viewpoint, &map));
    // The ground that they can go to has to stay sharp.
    labels.place(outline, true);
}

#[cfg(test)]
mod tests {
    use bevy::ui::InteractionDisabled;

    use super::*;
    use crate::{
        battle_turns::tests::{begun, find, select},
        data_folder::tests::Folder,
        dialogs::tests::{click, words_in},
        founding::tests::press_on_map,
    };

    fn layer(app: &mut App) -> Entity {
        crate::dialogs::tests::find::<Fan>(app)
    }

    fn button(app: &mut App, order: Order) -> Option<Entity> {
        let layer = layer(app);
        let world = app.world_mut();
        let mut buttons = world.query::<(Entity, &Order, &ChildOf)>();
        let mut found = buttons.iter(world);
        let found = found.find(|it| *it.1 == order && it.2.parent() == layer);
        found.map(|it| it.0)
    }

    #[test]
    fn it_has_what_the_unit_can_do() {
        let folder = Folder::new("battle-menu");
        let mut app = begun(&folder);
        let words = |app: &mut App| {
            let layer = layer(app);
            words_in(app, layer).join(" ")
        };
        assert_eq!(words(&mut app), "");
        select(&mut app, "1,000 militia");
        let expected = "1,000 militia Fight Entrench Split Surrender Rounds 10 of 10 \
                        Movement 10 of 10";
        assert_eq!(words(&mut app), expected);
        let entrench = button(&mut app, Order::Entrench).unwrap();
        click(&mut app, entrench);
        app.update();
        assert!(words(&mut app).contains("Movement 0 of 10"));
        assert_eq!(find(&mut app, "1,000 militia").1.left, 0.0);
        app.update();
        let entrench = button(&mut app, Order::Entrench).unwrap();
        assert!(app.world().get::<InteractionDisabled>(entrench).is_some());

        // Cavalry can't entrench.
        select(&mut app, "100 light cavalry");
        assert!(button(&mut app, Order::Fight).is_some());
        assert!(button(&mut app, Order::Entrench).is_none());
        // Individuals only move.
        select(&mut app, "Mara Voss");
        assert_eq!(words(&mut app), "Mara Voss Movement 10 of 10");
        press_on_map(&mut app, KeyCode::Enter);
        assert_eq!(words(&mut app), "");
        select(&mut app, "500 light artillery");
        assert!(words(&mut app).ends_with("Rounds 6 of 6 Movement 15 of 15"));
        press_on_map(&mut app, KeyCode::Escape);
        press_on_map(&mut app, KeyCode::Escape);
        assert!(!app.world().contains_resource::<Turns>());
        assert_eq!(words(&mut app), "");
    }
}
