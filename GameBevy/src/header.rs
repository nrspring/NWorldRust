//! The bar along the top of the window. It has the player's country on the left, the day in the
//! middle, and the newsreel on the right. If there is something wrong, it says so next to that. A
//! click on the country says more about it, and about the others. During a battle, there is
//! something else in it (`battle.rs`).

use bevy::{prelude::*, text::LineBreak};
use world_view_bevy::widgets::{PAPER, WARNING, bold, header, text};

use crate::{
    battle::NotInBattle,
    colors::CountryColor,
    country_dialog::{CountryDialogPlugin, spawn_opener},
    day_menu::{DayMenuPlugin, spawn_day_menu},
    flag::{Cloth, small_flag},
    game::Game,
    newsreel::{NewsreelPlugin, spawn_newsreel},
    towns::Homeless,
    trade_dialog::TradeDialogPlugin,
};

/// How high it is, in window pixels. That is the same as for the footer.
pub const HEIGHT: f32 = 36.0;

pub struct HeaderPlugin;

impl Plugin for HeaderPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((CountryDialogPlugin, TradeDialogPlugin))
            .add_plugins((DayMenuPlugin, NewsreelPlugin))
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
struct Warning;

fn spawn_header(mut commands: Commands) {
    // What doesn't fit next to the day is cut off. What hangs below the pills isn't, so this is
    // only about the texts.
    let cut = Node {
        min_width: px(0),
        overflow: Overflow::clip_x(),
        ..default()
    };
    let nation = Node {
        display: Display::None,
        max_width: percent(35),
        height: percent(100),
        align_items: AlignItems::Center,
        column_gap: px(8),
        ..default()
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
    let end = Node {
        max_width: percent(40),
        height: percent(100),
        margin: UiRect::left(auto()),
        align_items: AlignItems::Center,
        column_gap: px(8),
        ..default()
    };
    let line = || {
        let whole = Node {
            flex_shrink: 0.0,
            ..default()
        };
        (whole, TextLayout::linebreak(LineBreak::NoWrap))
    };
    commands.spawn(header(HEIGHT)).with_children(|header| {
        let nation = (Nation, NotInBattle, nation);
        header.spawn(nation).with_children(|nation| {
            spawn_opener(nation, |pill| {
                pill.spawn((NationFlag, small_flag(CountryColor::numbered(0), 13.0)));
                let name = (NationName, bold("", 13.0, PAPER), line());
                pill.spawn(cut.clone()).with_child(name);
            });
        });
        // In a narrow window, the calendar is in front of the news.
        header
            .spawn((NotInBattle, middle, Pickable::IGNORE, ZIndex(1)))
            .with_children(spawn_day_menu);
        header.spawn((NotInBattle, end)).with_children(|end| {
            end.spawn(cut)
                .with_child((Warning, text("", 13.0, WARNING), line()));
            spawn_newsreel(end);
        });
    });
}

fn show_country(
    game: Res<Game>,
    mut nation: Single<&mut Node, With<Nation>>,
    mut flag: Single<&mut Cloth, With<NationFlag>>,
    mut name: Single<&mut Text, With<NationName>>,
) {
    let Some(country) = game.day().country() else {
        nation.display = Display::None;
        return;
    };
    nation.display = Display::Flex;
    flag.set_if_neq(Cloth(country.color));
    name.0.clone_from(&country.name);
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
            let mut name = world.query_filtered::<&Text, With<NationName>>();
            is_shown.then_some(name.single(world).unwrap().0.clone())
        };
        app.insert_resource(Game::open(&folder.0).unwrap());
        app.update();
        assert_eq!(shown(&mut app), None);

        app.insert_resource(founded_game(&folder));
        app.update();
        assert_eq!(shown(&mut app).as_deref(), Some("Aldoria"));

        app.insert_resource(Homeless(vec!["Port Aldor".into()]));
        app.update();
        let world = app.world_mut();
        let mut warning = world.query_filtered::<&Text, With<Warning>>();
        let warning = &warning.single(world).unwrap().0;
        assert!(warning.contains("Port Aldor"), "{warning}");
    }
}
