//! Giving names to regions, on land and at sea. The region under the cursor stands out, and a click
//! opens a card that asks what it should be called. This goes on until the player ends it.
//! `build_dialog.rs` begins with that, and so does the R key. `region_labels.rs` shows the names on
//! the map.

use bevy::{
    input::{ButtonState, keyboard::KeyboardInput},
    input_focus::{FocusedInput, InputFocus},
    prelude::*,
    text::EditableText,
    ui_widgets::Activate,
};
use world_view_bevy::{
    Step as Phase,
    camera::Viewpoint,
    controls::{Clicks, Keys, Pointer},
    map::WorldMap,
    region::{RegionId, RegionKind},
    region_view::RegionView,
    sight::meet,
    widgets::{BRASS, INK, Look, PAPER, bold, button, text},
};

use crate::{
    aim::Aiming,
    cards::{Form, Notice, spawn_end, spawn_filled_field, spawn_low_card, spawn_low_title},
    dialogs::DialogKeys,
    founding::{Founding, GoBack, Step},
    game::{Game, can_change},
    ground,
    names::SHORT,
};

pub struct RegionNamingPlugin;

impl Plugin for RegionNamingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Naming>().add_systems(
            Update,
            (
                use_key
                    .before(Phase::Navigate)
                    .before(DialogKeys)
                    .run_if(can_change),
                point.in_set(Aiming::Aim),
                use_click.in_set(Aiming::Click),
                (show_card.run_if(resource_exists::<Game>), mark)
                    .chain()
                    .in_set(Aiming::Show)
                    .before(Phase::Draw),
            ),
        );
    }
}

/// What the player does with the names of regions.
#[derive(Resource, Default, PartialEq)]
pub struct Naming {
    /// The region under the cursor.
    aimed: Option<RegionId>,
    /// The one that the card is about.
    chosen: Option<RegionId>,
    /// What a click would do, in words.
    pub note: Option<String>,
}

/// The card, with the region that it asks about.
#[derive(Component)]
struct Card(RegionId);

#[derive(Component)]
struct NameField;

/// The R key begins with this, and also ends it.
fn use_key(keys: Keys, game: Res<Game>, mut founding: ResMut<Founding>, mut commands: Commands) {
    if !keys.just_pressed(KeyCode::KeyR) || game.day().missing().is_some() {
        return;
    }
    match founding.step {
        None => founding.step = Some(Step::Names),
        Some(Step::Names) => commands.trigger(GoBack),
        Some(_) => {}
    }
}

/// Finds out which region the cursor is on.
fn point(
    founding: Res<Founding>,
    game: Option<Res<Game>>,
    pointer: Pointer,
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    mut naming: ResMut<Naming>,
) {
    let game = game.filter(|_| founding.step == Some(Step::Names));
    let Some(game) = game else {
        naming.set_if_neq(Naming::default());
        return;
    };
    let cursor = pointer.position().filter(|_| pointer.is_on_map());
    let place = cursor.and_then(|it| meet(&map, viewpoint.sight(it)));
    let place = place.map(Vec3::xz);
    let place = place.filter(|it| ground::is_in_sight(&map, *it));
    let aimed = place.and_then(|it| ground::any_region_at(&map, it));
    let note = match aimed {
        _ if naming.chosen.is_some() => None,
        None => Some("Click on the region that should have a name".into()),
        Some(region) => Some(match game.day().region_name(region.raw()) {
            Some(name) => format!("Gives {name} another name"),
            None => "Gives this region a name".into(),
        }),
    };
    let chosen = naming.chosen;
    naming.set_if_neq(Naming {
        aimed,
        chosen,
        note,
    });
}

/// While there is a card, a click on another region goes on with that one.
fn use_click(founding: Res<Founding>, mut clicks: Clicks, mut naming: ResMut<Naming>) {
    let is_wanted = founding.step == Some(Step::Names);
    if clicks.next(is_wanted).is_some() && naming.aimed.is_some() {
        naming.chosen = naming.aimed;
    }
}

/// Makes the region stand out. Nobody else does that at the same time (`claims.rs`).
fn mark(founding: Res<Founding>, naming: Res<Naming>, mut view: ResMut<RegionView>) {
    if founding.step != Some(Step::Names) {
        return;
    }
    let marked = naming.chosen.or(naming.aimed).map(|it| (it, BRASS));
    if view.offered != marked {
        view.offered = marked;
    }
}

fn show_card(
    naming: Res<Naming>,
    game: Res<Game>,
    cards: Query<(Entity, &Card)>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    let mut is_there = false;
    for (entity, card) in &cards {
        if Some(card.0) == naming.chosen {
            is_there = true;
        } else {
            commands.entity(entity).despawn();
            focus.clear();
        }
    }
    if let Some(region) = naming.chosen.filter(|_| !is_there) {
        spawn_naming_card(&mut commands, region, game.day().region_name(region.raw()));
    }
}

fn spawn_naming_card(commands: &mut Commands, region: RegionId, name: Option<&str>) {
    let row = Node {
        margin: UiRect::top(px(12)),
        ..default()
    };
    let (title, example) = match region.kind() {
        RegionKind::Land => ("Name this region", "Green Valley"),
        RegionKind::Mountains => ("Name these mountains", "Grey Peaks"),
        RegionKind::ShallowWater | RegionKind::DeepWater => {
            ("Name this part of the sea", "Bay of Storms")
        }
    };
    let card = spawn_low_card(commands, Card(region), Form, |card| {
        spawn_low_title(card, None, title);
        card.spawn(row).with_children(|row| {
            let content = name.unwrap_or_default();
            spawn_filled_field(row, "Name", content, example, SHORT, NameField);
        });
        spawn_end(card, |row| {
            row.spawn(button(Look::Quiet))
                .with_child(text("Cancel", 14.0, PAPER))
                .observe(|_: On<Activate>, mut naming: ResMut<Naming>| naming.chosen = None);
            if name.is_some() {
                row.spawn(button(Look::Quiet))
                    .with_child(text("Remove the name", 14.0, PAPER))
                    .observe(|_: On<Activate>, mut commands: Commands| {
                        commands.run_system_cached_with(give_name, Some(String::new()));
                    });
            }
            row.spawn(button(Look::Primary))
                .with_child(bold("Save", 14.0, INK))
                .observe(|_: On<Activate>, mut commands: Commands| {
                    commands.run_system_cached_with(give_name, None);
                });
        });
    });
    commands.entity(card).observe(use_card_keys);
}

/// The Enter key does the same as the button, and the Escape key goes back to the map.
fn use_card_keys(
    input: On<FocusedInput<KeyboardInput>>,
    mut naming: ResMut<Naming>,
    mut commands: Commands,
) {
    let key = &input.input;
    if key.state != ButtonState::Pressed || key.repeat {
        return;
    }
    match key.key_code {
        KeyCode::Enter | KeyCode::NumpadEnter => {
            commands.run_system_cached_with(give_name, None);
        }
        // The card is still there in this frame, so the key does nothing else.
        KeyCode::Escape => naming.chosen = None,
        _ => {}
    }
}

/// Gives the region this name, or otherwise the one that is in the field.
fn give_name(
    In(name): In<Option<String>>,
    field: Single<&EditableText, With<NameField>>,
    mut naming: ResMut<Naming>,
    mut game: ResMut<Game>,
    mut notices: Query<&mut Text, With<Notice>>,
) {
    let Some(region) = naming.chosen else {
        return;
    };
    let name = name.unwrap_or_else(|| field.value().to_string());
    match game.change(|day| day.name_region(region.raw(), &name)) {
        Ok(()) => naming.chosen = None,
        Err(why) => notices.iter_mut().for_each(|mut it| it.0.clone_from(&why)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        data_folder::tests::Folder,
        dialogs::tests::{click, find},
        founding::tests::{app, click_at, day, map, move_to, press_on_map, step},
        game::tests::founded_game,
        news::Event,
    };

    fn cards(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query::<&Card>().iter(world).count()
    }

    fn press_button(app: &mut App, look: Look, caption: &str) {
        let world = app.world_mut();
        let mut buttons = world.query::<(Entity, &Look, &Children)>();
        let buttons: Vec<_> = buttons.iter(world).filter(|it| *it.1 == look).collect();
        let says = |children: &Children| {
            let mut words = children.iter().filter_map(|it| world.get::<Text>(it));
            words.any(|it| it.0 == caption)
        };
        let button = buttons.into_iter().find(|it| says(it.2)).unwrap().0;
        click(app, button);
        app.update();
    }

    /// Types a name for the region at a place and saves it.
    fn name(app: &mut App, place: Vec2, name: &str) {
        click_at(app, place);
        let field = find::<NameField>(app);
        let world = app.world_mut();
        world.entity_mut(field).insert(EditableText::new(name));
        press_button(app, Look::Primary, "Save");
    }

    #[test]
    fn regions_get_names_on_the_map() {
        let folder = Folder::new("region-names");
        drop(founded_game(&folder));
        let mut app = app(&folder);
        let mut game = app.world_mut().resource_mut::<Game>();
        game.survey(&map()).unwrap();
        let [land, sea] = [Vec2::new(80.0, 20.0), Vec2::new(170.0, 70.0)];
        // Without this, a click is for something else.
        click_at(&mut app, land);
        assert_eq!(cards(&mut app), 0);

        press_on_map(&mut app, KeyCode::KeyR);
        assert_eq!(step(&app), Some(Step::Names));
        move_to(&mut app, land);
        let region = ground::any_region_at(app.world().resource::<WorldMap>(), land).unwrap();
        let marked = |app: &App| app.world().resource::<RegionView>().offered;
        assert_eq!(marked(&app), Some((region, BRASS)));
        name(&mut app, land, " Tux  Valley ");
        assert_eq!(cards(&mut app), 0);
        assert_eq!(day(&app).region_name(region.raw()), Some("Tux Valley"));
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));
        let news = day(&app).newsreel.last().unwrap();
        assert_eq!(news.place.as_deref(), Some("near Port Aldor"));
        assert!(matches!(news.event, Event::RegionNamed { .. }));

        // It goes on with the next one. No two have the same name.
        name(&mut app, sea, "tux valley");
        assert_eq!(cards(&mut app), 1);
        assert_eq!(day(&app).region_names.len(), 1);
        press_button(&mut app, Look::Quiet, "Cancel");
        assert_eq!(cards(&mut app), 0);
        name(&mut app, sea, "Bay of Storms");
        assert_eq!(day(&app).region_names.len(), 2);

        // The name can also go away again.
        click_at(&mut app, land);
        let field = find::<NameField>(&mut app);
        let typed = app.world().get::<EditableText>(field).unwrap().value();
        assert_eq!(typed.to_string(), "Tux Valley");
        press_button(&mut app, Look::Quiet, "Remove the name");
        assert_eq!(day(&app).region_name(region.raw()), None);

        press_on_map(&mut app, KeyCode::Escape);
        assert_eq!((step(&app), marked(&app)), (None, None));
    }
}
