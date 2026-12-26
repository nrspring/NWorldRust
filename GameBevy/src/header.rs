//! The bar along the top of the window. It has the player's country and who leads it on the left,
//! and the day in the middle. If there is something wrong, it says so on the right.

use bevy::{prelude::*, text::LineBreak};
use world_view_bevy::widgets::{PAPER, WARNING, bold, header, text};

use crate::{
    colors::CountryColor,
    day_menu::{DayMenuPlugin, spawn_day_menu},
    flag::{Cloth, small_flag},
    game::Game,
    towns::Homeless,
};

/// How high it is, in window pixels. That is the same as for the footer.
const HEIGHT: f32 = 36.0;

pub struct HeaderPlugin;

impl Plugin for HeaderPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(DayMenuPlugin)
            .add_systems(Startup, spawn_header)
            .add_systems(
                Update,
                (
                    show_country.run_if(resource_exists_and_changed::<Game>),
                    show_warning.run_if(resource_exists_and_changed::<Homeless>),
                ),
            );
    }
}

/// What says something about the player's country. It is hidden until there is one.
#[derive(Component)]
struct Nation;

#[derive(Component)]
struct NationFlag;

#[derive(Component)]
struct NationName;

#[derive(Component)]
struct Leader;

#[derive(Component)]
struct Warning;

fn spawn_header(mut commands: Commands) {
    // What doesn't fit next to the day is cut off.
    let side = Node {
        max_width: percent(38),
        overflow: Overflow::clip_x(),
        ..default()
    };
    let nation = Node {
        display: Display::None,
        align_items: AlignItems::Center,
        column_gap: px(8),
        padding: UiRect::horizontal(px(8)),
        ..side.clone()
    };
    // As wide as the bar, so that the day is in the middle of it.
    let middle = Node {
        position_type: PositionType::Absolute,
        left: px(0),
        right: px(0),
        height: percent(100),
        justify_content: JustifyContent::Center,
        ..default()
    };
    let warning = Node {
        margin: UiRect::left(auto()),
        padding: UiRect::horizontal(px(8)),
        ..side
    };
    let line = || {
        let whole = Node {
            flex_shrink: 0.0,
            ..default()
        };
        (whole, TextLayout::linebreak(LineBreak::NoWrap))
    };
    commands.spawn(header(HEIGHT)).with_children(|header| {
        header.spawn((Nation, nation)).with_children(|nation| {
            nation.spawn((NationFlag, small_flag(CountryColor::numbered(0), 14.0)));
            nation.spawn((NationName, bold("", 13.0, PAPER), line()));
            nation.spawn((Leader, text("", 13.0, PAPER.with_alpha(0.65)), line()));
        });
        header
            .spawn((middle, Pickable::IGNORE))
            .with_children(spawn_day_menu);
        header
            .spawn(warning)
            .with_child((Warning, text("", 13.0, WARNING), line()));
    });
}

fn show_country(
    game: Res<Game>,
    mut nation: Single<&mut Node, With<Nation>>,
    mut flag: Single<&mut Cloth, With<NationFlag>>,
    mut name: Single<&mut Text, With<NationName>>,
    mut leader: Single<&mut Text, (With<Leader>, Without<NationName>)>,
) {
    let Some(country) = game.day().country() else {
        nation.display = Display::None;
        return;
    };
    nation.display = Display::Flex;
    flag.set_if_neq(Cloth(country.color));
    name.0.clone_from(&country.name);
    leader.0 = match game.day().leader() {
        Some(person) => format!("{}, {}", person.name, person.title),
        None => String::new(),
    };
}

fn show_warning(homeless: Res<Homeless>, mut warning: Single<&mut Text, With<Warning>>) {
    warning.0 = match &homeless.0[..] {
        [] => String::new(),
        [name] => format!("There is no room for {name} on this map"),
        names => format!("There is no room for {} cities on this map", names.len()),
    };
}

#[cfg(test)]
mod tests {
    use bevy::input_focus::InputFocus;

    use super::*;
    use crate::{data_folder::tests::Folder, game::tests::founded_game};

    #[test]
    fn says_who_the_player_is() {
        let folder = Folder::new("header");
        let mut app = App::new();
        app.init_resource::<InputFocus>()
            .init_resource::<Homeless>()
            .add_plugins(HeaderPlugin);
        app.update();
        let shown = |app: &mut App| {
            let world = app.world_mut();
            let mut nation = world.query_filtered::<&Node, With<Nation>>();
            let is_shown = nation.single(world).unwrap().display != Display::None;
            let mut names = world.query_filtered::<&Text, Or<(With<NationName>, With<Leader>)>>();
            let names: Vec<_> = names.iter(world).map(|it| it.0.clone()).collect();
            is_shown.then_some(names)
        };
        app.insert_resource(Game::open(&folder.0).unwrap());
        app.update();
        assert_eq!(shown(&mut app), None);

        app.insert_resource(founded_game(&folder));
        app.update();
        let mut names = shown(&mut app).unwrap();
        names.sort();
        assert_eq!(names, ["Aldoria", "Mara Voss, Queen"]);

        app.insert_resource(Homeless(vec!["Port Aldor".into()]));
        app.update();
        let world = app.world_mut();
        let mut warning = world.query_filtered::<&Text, With<Warning>>();
        let warning = &warning.single(world).unwrap().0;
        assert!(warning.contains("Port Aldor"), "{warning}");
    }
}
