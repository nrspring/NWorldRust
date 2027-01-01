//! The list of everybody in a fort, next to the battlefield while the fort is selected. Nobody else
//! shows who they are, because there are no figures for them. Only the country whose turn it is can
//! select its fort, so the others only know how many are inside.
//!
//! The troops can march out from here. `battle_turns.rs` knows how that works.

use bevy::{input_focus::InputFocus, prelude::*, ui::InteractionDisabled, ui_widgets::Activate};
use world_view_bevy::{
    Step,
    widgets::{Look, MUTED, PAPER, bold, button, panel, text},
};

use crate::{
    battle::ForBattle,
    battle_combat::Weapon,
    battle_forts::GATE,
    battle_replay::Film,
    battle_turns::{Turns, Warrior, march_out},
    dialogs::{grouped, spawn_unit_row},
    footer, header,
    news::counted,
};

/// How wide the list is, and how much space there is around it, in window pixels.
const WIDTH: f32 = 360.0;
const SPACE: f32 = 14.0;

pub struct BattleGarrisonPlugin;

impl Plugin for BattleGarrisonPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            show_garrison
                .in_set(Step::Show)
                .run_if(resource_exists::<Turns>)
                .run_if(not(resource_exists::<Film>)),
        );
    }
}

/// What the list says.
#[derive(Component, Clone, Debug, PartialEq)]
#[require(ForBattle)]
struct Garrison {
    fort: String,
    /// The figures of all troops, with their names and what else there is to know about them.
    troops: Vec<(Entity, String, String)>,
    guests: Vec<String>,
    /// How many of them can still march out in this turn. Nobody can if the battle is at sea.
    gate: Option<u32>,
}

impl Garrison {
    fn new(fort: &Warrior, warriors: &Query<(Entity, &Warrior)>) -> Option<Self> {
        let hold = fort.hold.as_ref()?;
        let inside = warriors
            .iter()
            .filter(|(_, it)| it.is_inside && it.country == fort.country && !it.is_out());
        let mut inside: Vec<_> = inside.collect();
        inside.sort_by_key(|it| it.1.number);
        let troops = inside.into_iter().map(|(figure, it)| {
            // The artillery can't use its own cannons in there.
            let rounds = it.shot.map(|_| match it.weapon() {
                Some(Weapon::Cannon) => "serves the fort's cannons".into(),
                _ => counted(it.volleys as usize, "round"),
            });
            let what = [Some(it.name.clone()), rounds].into_iter().flatten();
            let what: Vec<_> = what.collect();
            (figure, it.title.clone(), what.join("  \u{b7}  "))
        });
        Some(Self {
            fort: fort.name.clone(),
            troops: troops.collect(),
            guests: hold.guests.clone(),
            gate: (!hold.is_on_shore).then(|| GATE.saturating_sub(hold.state.marched)),
        })
    }
}

/// Lets the troop with this figure march out.
#[derive(Component)]
struct MarchOut(Entity);

fn show_garrison(
    turns: Res<Turns>,
    warriors: Query<(Entity, &Warrior)>,
    lists: Query<(Entity, &Garrison)>,
    mut commands: Commands,
) {
    let selected = turns.selected.and_then(|it| warriors.get(it).ok());
    let wanted = selected.and_then(|it| Garrison::new(it.1, &warriors));
    let mut is_there = false;
    for (list, garrison) in &lists {
        if Some(garrison) == wanted.as_ref() {
            is_there = true;
        } else {
            commands.entity(list).despawn();
        }
    }
    if let Some(garrison) = wanted.filter(|_| !is_there) {
        spawn_list(&mut commands, garrison);
    }
}

fn spawn_list(commands: &mut Commands, garrison: Garrison) {
    // It scrolls as soon as it would be higher than this.
    let place = Node {
        position_type: PositionType::Absolute,
        left: px(SPACE),
        top: px(header::HEIGHT + SPACE),
        bottom: px(footer::HEIGHT + SPACE),
        flex_direction: FlexDirection::Column,
        ..default()
    };
    let said = garrison.clone();
    let list = commands.spawn((garrison, place, Pickable::IGNORE)).id();
    commands.entity(list).with_children(|list| {
        list.spawn(panel(WIDTH)).with_children(|panel| {
            panel.spawn(bold(said.fort, 17.0, PAPER));
            let count: usize = said.troops.len() + said.guests.len();
            let gate = match said.gate {
                _ if said.troops.is_empty() => String::new(),
                None => String::new(),
                Some(0) => "  \u{b7}  Nobody else can march out in this turn".into(),
                Some(gate) => format!("  \u{b7}  {} can march out", grouped(gate.into())),
            };
            let words = format!("{} inside{gate}", counted(count, "unit"));
            let below = Node {
                margin: UiRect::bottom(px(6)),
                flex_shrink: 0.0,
                ..default()
            };
            panel.spawn((text(words, 13.0, MUTED), below));
            for (figure, title, what) in said.troops {
                spawn_unit_row(panel, &title, &what, |row| {
                    if said.gate.is_none() {
                        return;
                    }
                    let mut out = row.spawn((MarchOut(figure), button(Look::Quiet)));
                    out.with_child(text("March out", 13.0, PAPER));
                    out.entry::<Node>()
                        .and_modify(|mut node| node.flex_shrink = 0.0);
                    if said.gate == Some(0) {
                        out.insert(InteractionDisabled);
                    }
                    out.observe(press);
                });
            }
            for guest in said.guests {
                spawn_unit_row(panel, &guest, "Stays inside", |_| {});
            }
        });
    });
}

fn press(
    activate: On<Activate>,
    buttons: Query<&MarchOut>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    if let Ok(MarchOut(figure)) = buttons.get(activate.event_target()) {
        commands.run_system_cached_with(march_out, *figure);
        focus.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        battle_turns::tests::{begun_on, besieged, find, select},
        data_folder::tests::Folder,
        dialogs::tests::{click, words_in},
    };

    fn words(app: &mut App) -> Option<String> {
        let world = app.world_mut();
        let mut lists = world.query_filtered::<Entity, With<Garrison>>();
        let list = lists.iter(world).next()?;
        Some(words_in(app, list).join(" "))
    }

    #[test]
    fn it_says_who_is_inside() {
        let folder = Folder::new("battle-garrison");
        let mut app = begun_on(&folder, besieged());
        assert_eq!(words(&mut app), None);
        select(&mut app, "Medium fort");
        app.update();
        let expected = "Medium fort 4 units inside  \u{b7}  2 can march out \
                        Gunners 500 light artillery  \u{b7}  serves the fort's cannons March out \
                        Guards 800 troops  \u{b7}  10 rounds March out \
                        Watch 100 militia  \u{b7}  10 rounds March out \
                        Otto Stays inside";
        assert_eq!(words(&mut app).as_deref(), Some(expected));

        let guards = find(&mut app, "800 troops").0;
        let world = app.world_mut();
        let mut buttons = world.query::<(Entity, &MarchOut)>();
        let button = buttons.iter(world).find(|it| it.1.0 == guards).unwrap().0;
        click(&mut app, button);
        app.update();
        app.update();
        let words = words(&mut app).unwrap();
        assert!(words.starts_with("Medium fort 3 units inside  \u{b7}  1 can march out Gunners"));
        assert!(!words.contains("Guards"));
        assert!(!find(&mut app, "800 troops").1.is_inside);
    }
}
