//! What the player does before the first day can go on: they found a country, introduce the person
//! who leads it, found its first city, and put the leader on the map. A game that was interrupted
//! goes on with whatever is still missing.
//!
//! This has the cards that ask for names. `site.rs` is for choosing the place of the city, and
//! `placing.rs` for that of the leader. Everything that the player builds later goes the same way:
//! `build_dialog.rs` begins with it, and `roads.rs` and `buildings.rs` are for what isn't there at
//! the beginning. `destroying.rs` is for the opposite, `roadblocks.rs` for closing roads,
//! `region_naming.rs` for giving names to regions, `labeling.rs` for writing on the map,
//! and `army_drop.rs` and `fleet_drop.rs` for cheats.
//! Another country that the player founds later only needs a name and a color.

use bevy::{
    ecs::system::SystemParam,
    input::{ButtonState, keyboard::KeyboardInput},
    input_focus::{FocusCause, FocusedInput, InputFocus},
    prelude::*,
    text::EditableText,
    ui_widgets::Activate,
};
use world_view_bevy::{
    Step as Phase,
    camera::Viewpoint,
    controls::Keys,
    road_building::RoadTools,
    roads::RoadKind,
    widgets::{BRASS, INK, Look, MUTED, PAPER, bold, button, shadow, text},
};

use crate::{
    aim::{AimPlugin, Aiming},
    army_drop::ArmyDropPlugin,
    buildings::BuildingsPlugin,
    cards::{
        CardsPlugin, Form, Notice, column, spawn_card, spawn_end, spawn_field, spawn_low_card,
        spawn_low_title, spawn_title,
    },
    colors::CountryColor,
    day::{BuildingKind, Country, Day, Missing},
    destroying::DestroyingPlugin,
    dialogs::DialogKeys,
    flag::{Cloth, spawn_large_flag},
    fleet_drop::FleetDropPlugin,
    game::Game,
    ids::{self, PersonId},
    labeling::LabelingPlugin,
    names::{LONG, SHORT, initials},
    palette::{Palette, spawn_palette},
    placing::PlacingPlugin,
    region_naming::RegionNamingPlugin,
    roadblocks::RoadblocksPlugin,
    roads::RoadsPlugin,
    site::{Draft, SitePlugin},
    towns::{NameSign, Town},
};

pub struct FoundingPlugin;

impl Plugin for FoundingPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((CardsPlugin, AimPlugin))
            .add_plugins((SitePlugin, PlacingPlugin, RoadsPlugin, BuildingsPlugin))
            .add_plugins((RoadblocksPlugin, DestroyingPlugin))
            .add_plugins((RegionNamingPlugin, LabelingPlugin))
            .add_plugins((ArmyDropPlugin, FleetDropPlugin))
            .init_resource::<Founding>()
            .add_systems(
                Update,
                (
                    use_key_on_map.before(Phase::Navigate).before(DialogKeys),
                    begin.run_if(resource_added::<Game>),
                    give_up.run_if(resource_exists::<Game>),
                    show_step
                        .run_if(resource_exists::<Game>)
                        .run_if(resource_changed::<Founding>),
                    (show_color, show_initials, name_draft),
                )
                    .chain()
                    .before(Aiming::Ask),
            )
            .add_observer(submit)
            .add_observer(go_back);
    }
}

/// What the player has to do now, if anything.
#[derive(Resource, Default)]
pub struct Founding {
    pub step: Option<Step>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Country,
    /// Introducing somebody. The first one leads the country.
    Person,
    /// Clicking on the map where a city should be.
    Site,
    /// The city is on the map, but it still needs a name.
    CityName,
    /// Clicking on the map where somebody should be.
    Place(PersonId),
    /// Clicking on the map where roads of this kind should go. This one and the next go on until
    /// the player has built enough.
    Road(RoadKind),
    Bridge,
    /// Clicking on the map where a building should be that takes something from the land.
    Building(BuildingKind),
    /// Clicking on the map where a whole army should appear. That is a cheat.
    DropArmy,
    /// The same for a whole fleet.
    DropFleet,
    /// Clicking on roads that should have a roadblock, or none anymore. This goes on until the
    /// player has had enough.
    Roadblock,
    /// The same for what should be gone.
    Destroy,
    /// Clicking on regions that should have a name. This goes on as well.
    Names,
    /// Clicking wherever there should be a label. This also goes on.
    Labels,
}

impl Step {
    /// Whether the player does this on the map. Otherwise, there is a card with buttons for it.
    pub fn is_on_map(self) -> bool {
        match self {
            Self::Country | Self::Person | Self::CityName => false,
            Self::Site
            | Self::Place(_)
            | Self::Road(_)
            | Self::Bridge
            | Self::Building(_)
            | Self::DropArmy
            | Self::DropFleet
            | Self::Roadblock
            | Self::Destroy
            | Self::Names
            | Self::Labels => true,
        }
    }

    /// Whether something is going to be right where the player clicks. The next click shows on the
    /// map then, or why nothing can be there.
    pub fn has_aim(self) -> bool {
        matches!(
            self,
            Self::Site | Self::Place(_) | Self::Building(_) | Self::DropArmy | Self::DropFleet
        )
    }

    /// What the player has to do next to begin with everything.
    pub fn after(day: &Day) -> Option<Self> {
        Some(match day.missing()? {
            Missing::Country => Self::Country,
            Missing::Person => Self::Person,
            Missing::City => Self::Site,
            Missing::Place(id) => Self::Place(id),
        })
    }
}

/// Marks what is only there for a single step.
#[derive(Component)]
pub struct ForStep;

/// What a field is for, in the order in which they get filled in.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Field {
    CountryName,
    PersonName,
    Title,
    TitleType,
    CityName,
}

/// What the player has typed.
#[derive(SystemParam)]
struct Answers<'w, 's> {
    fields: Query<'w, 's, (Entity, &'static Field, &'static EditableText)>,
}

impl Answers<'_, '_> {
    fn get(&self, field: Field) -> String {
        let mut fields = self.fields.iter();
        let found = fields.find(|(_, it, _)| **it == field);
        found.map_or(String::new(), |(.., text)| text.value().to_string())
    }

    /// The first field without anything in it.
    fn first_empty(&self) -> Option<Entity> {
        let is_empty = |text: &EditableText| text.value().to_string().trim().is_empty();
        let fields = self.fields.iter().filter(|(.., text)| is_empty(text));
        fields.min_by_key(|(_, field, _)| **field).map(|it| it.0)
    }
}

/// The player has filled in a form.
#[derive(Event)]
struct Submit;

/// The player wants another place for the city, or nothing new after all.
#[derive(Event)]
pub struct GoBack;

fn begin(game: Res<Game>, mut founding: ResMut<Founding>) {
    founding.step = Step::after(game.day());
}

/// In a replay, there is nothing to do.
fn give_up(game: Res<Game>, mut founding: ResMut<Founding>) {
    if game.is_picture() && founding.step.is_some() {
        founding.step = None;
    }
}

fn show_step(
    founding: Res<Founding>,
    game: Res<Game>,
    before: Query<Entity, With<ForStep>>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    for entity in &before {
        commands.entity(entity).despawn();
        focus.clear();
    }
    let country = game.day().country();
    let form = match (founding.step, country) {
        (Some(Step::Country), _) => {
            let colors = game.day().free_colors();
            let color = colors[ids::random() as usize % colors.len()];
            spawn_country_card(&mut commands, color, country.is_none())
        }
        (Some(Step::Person), Some(country)) => {
            let is_leader = game.day().leader().is_none();
            spawn_person_card(&mut commands, country, is_leader)
        }
        (Some(Step::CityName), _) => {
            let is_first = game.day().missing().is_some();
            spawn_city_card(&mut commands, is_first)
        }
        _ => return,
    };
    commands.entity(form).observe(use_keys);
}

/// The Enter key goes on to the next field, and from the last one to what comes next.
fn use_keys(
    input: On<FocusedInput<KeyboardInput>>,
    answers: Answers,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    let key = &input.input;
    if key.state != ButtonState::Pressed || key.repeat {
        return;
    }
    match key.key_code {
        KeyCode::Enter | KeyCode::NumpadEnter => match answers.first_empty() {
            Some(field) if focus.get() != Some(field) => focus.set(field, FocusCause::Navigated),
            _ => commands.trigger(Submit),
        },
        KeyCode::Escape => commands.trigger(GoBack),
        _ => {}
    }
}

/// While the player does something on the map, the Escape key goes back.
fn use_key_on_map(
    keys: Keys,
    founding: Res<Founding>,
    roads: Res<RoadTools>,
    mut commands: Commands,
) {
    // The first time, it only lets go of the place where a road begins.
    let is_on_map = founding.step.is_some_and(Step::is_on_map);
    if is_on_map && roads.first.is_none() && keys.just_pressed(KeyCode::Escape) {
        commands.trigger(GoBack);
    }
}

/// Keeps the answers in the saved game and goes on to the next step, unless something is wrong
/// with them.
fn submit(
    _: On<Submit>,
    mut founding: ResMut<Founding>,
    mut game: ResMut<Game>,
    answers: Answers,
    color: Option<Single<&Palette>>,
    draft: Option<Single<(Entity, &Draft)>>,
    mut notices: Query<&mut Text, With<Notice>>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    // What to do next if there is nothing that is missing.
    let mut then = None;
    let result = match (founding.step, color, draft) {
        (Some(Step::Country), Some(color), _) => {
            let name = answers.get(Field::CountryName);
            game.change(|day| day.found_country(&name, color.0))
        }
        (Some(Step::Person), ..) => {
            let fields = [Field::PersonName, Field::Title, Field::TitleType];
            let [name, title, title_type] = fields.map(|field| answers.get(field));
            let result = game.change(|day| day.add_person(&name, &title, &title_type));
            result.map(|id| then = Some(Step::Place(id)))
        }
        (Some(Step::CityName), _, Some(draft)) => {
            let (city, Draft { ground, .. }) = *draft;
            let name = answers.get(Field::CityName);
            game.change(|day| day.found_city(&name, *ground)).map(|id| {
                commands.entity(city).remove::<Draft>().insert(Town(id));
            })
        }
        _ => return,
    };
    match result {
        Ok(()) => founding.step = Step::after(game.day()).or(then),
        Err(why) => {
            for mut notice in &mut notices {
                notice.0.clone_from(&why);
            }
            if let Some(field) = answers.first_empty() {
                focus.set(field, FocusCause::Navigated);
            }
        }
    }
}

/// Lets the player choose another place for the city, or do something else than what they are
/// doing. Only what a game begins with has to be there.
fn go_back(
    _: On<GoBack>,
    draft: Option<Single<(Entity, &Draft)>>,
    game: Res<Game>,
    mut founding: ResMut<Founding>,
    mut viewpoint: ResMut<Viewpoint>,
    mut commands: Commands,
) {
    if let Some(draft) = draft {
        let (city, draft) = *draft;
        commands.entity(city).despawn();
        viewpoint.fly_to(draft.before);
        founding.step = Some(Step::Site);
    } else if game.day().missing().is_none() {
        founding.step = None;
    }
}

/// The flag on the card for a country. Its color is the one that the player has chosen.
#[derive(Component)]
struct CardFlag;

/// Something that shines in the color of the country, behind a picture.
#[derive(Component)]
struct Glow;

fn glow(color: CountryColor) -> BackgroundGradient {
    let color = Color::from(color);
    let stops = [0.34, 0.12, 0.0].map(|alpha| ColorStop::auto(color.with_alpha(alpha)));
    RadialGradient {
        stops: stops.into(),
        shape: RadialGradientShape::FarthestSide,
        ..default()
    }
    .into()
}

fn spawn_glow(picture: &mut ChildSpawnerCommands, color: CountryColor) {
    let node = Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        height: percent(100),
        ..default()
    };
    picture.spawn((Glow, node, glow(color)));
}

fn spawn_country_card(commands: &mut Commands, color: CountryColor, is_first: bool) -> Entity {
    let row = Node {
        margin: UiRect::top(px(16)),
        ..default()
    };
    spawn_card(
        commands,
        ForStep,
        |picture| {
            spawn_glow(picture, color);
            spawn_large_flag(picture, color, CardFlag);
        },
        |card| {
            let title = match is_first {
                true => "Found your nation",
                false => "Found another nation",
            };
            spawn_title(card, is_first.then_some(1), title);
            card.spawn(row.clone()).with_children(|row| {
                spawn_field(row, "Name", "Aldoria", SHORT, Field::CountryName);
            });
            card.spawn(row).with_children(|row| {
                spawn_palette(row, "Color of its flag", color, ());
            });
            spawn_end(card, |row| {
                if !is_first {
                    spawn_go_back(row, "Cancel");
                }
                spawn_submit(row, "Found nation");
            });
        },
    )
}

/// Shows the color that the player has chosen.
fn show_color(
    palette: Query<&Palette, Changed<Palette>>,
    mut flag: Query<&mut Cloth, With<CardFlag>>,
    mut glows: Query<&mut BackgroundGradient, With<Glow>>,
) {
    let (Ok(Palette(color)), Ok(mut cloth)) = (palette.single(), flag.single_mut()) else {
        return;
    };
    cloth.set_if_neq(Cloth(*color));
    for mut gradient in &mut glows {
        *gradient = glow(*color);
    }
}

/// The first letters of the person's name.
#[derive(Component)]
struct Initials;

/// The figure that is there instead as long as the person has no name.
#[derive(Component)]
struct Stranger;

fn spawn_person_card(commands: &mut Commands, country: &Country, is_leader: bool) -> Entity {
    let Country { name, color, .. } = country;
    let row = |space: f32| Node {
        margin: UiRect::top(px(space)),
        column_gap: px(12),
        ..default()
    };
    spawn_card(
        commands,
        ForStep,
        |picture| {
            spawn_glow(picture, *color);
            spawn_medallion(picture, *color);
        },
        |card| {
            let (step, title, question, examples) = if is_leader {
                (
                    Some(2),
                    "Introduce your leader",
                    format!("Who will lead {name}?"),
                    ["Mara Voss", "President", "Head of State"],
                )
            } else {
                (
                    None,
                    "Introduce somebody",
                    format!("Who else is there in {name}?"),
                    ["Tom Hale", "General", "Commander"],
                )
            };
            spawn_title(card, step, title);
            card.spawn((text(question, 14.0, MUTED), row(4.0)));
            card.spawn(row(14.0)).with_children(|row| {
                spawn_field(row, "Name", examples[0], LONG, Field::PersonName);
            });
            card.spawn(row(12.0)).with_children(|row| {
                spawn_field(row, "Title", examples[1], SHORT, Field::Title);
                spawn_field(row, "Type of title", examples[2], SHORT, Field::TitleType);
            });
            spawn_end(card, |row| {
                if !is_leader {
                    spawn_go_back(row, "Cancel");
                }
                spawn_submit(row, "Continue");
            });
        },
    )
}

/// A round portrait without a face.
fn spawn_medallion(picture: &mut ChildSpawnerCommands, color: CountryColor) {
    let rim = Node {
        width: px(118),
        height: px(118),
        padding: UiRect::all(px(5)),
        border: UiRect::all(px(2)),
        border_radius: BorderRadius::MAX,
        ..default()
    };
    let field = Node {
        width: percent(100),
        height: percent(100),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        border_radius: BorderRadius::MAX,
        ..default()
    };
    let figure = Node {
        align_items: AlignItems::Center,
        ..column(5.0)
    };
    let head = Node {
        width: px(26),
        height: px(26),
        border_radius: BorderRadius::MAX,
        ..default()
    };
    let shoulders = Node {
        width: px(54),
        height: px(26),
        border_radius: BorderRadius {
            bottom_left: px(8).into(),
            bottom_right: px(8).into(),
            ..BorderRadius::all(px(26))
        },
        ..default()
    };
    let color = Color::from(color);
    let shades = [color.lighter(0.05), color.darker(0.18)].map(ColorStop::auto);
    let shades = BackgroundGradient::from(LinearGradient::to_bottom(shades.into()));
    let faint = BackgroundColor(Color::WHITE.with_alpha(0.55));
    picture
        .spawn((rim, BorderColor::all(BRASS), BackgroundColor(INK), shadow()))
        .with_children(|rim| {
            rim.spawn((field, shades)).with_children(|field| {
                field.spawn((Stranger, figure)).with_children(|figure| {
                    figure.spawn((head, faint));
                    figure.spawn((shoulders, faint));
                });
                field.spawn((Initials, bold("", 40.0, Color::WHITE)));
            });
        });
}

fn show_initials(
    answers: Answers,
    words: Option<Single<&mut Text, With<Initials>>>,
    stranger: Option<Single<&mut Node, With<Stranger>>>,
) {
    let (Some(mut words), Some(mut stranger)) = (words, stranger) else {
        return;
    };
    let letters = initials(&answers.get(Field::PersonName));
    let display = match letters.is_empty() {
        true => Display::Flex,
        false => Display::None,
    };
    if stranger.display != display {
        stranger.display = display;
    }
    words.set_if_neq(Text(letters));
}

fn spawn_city_card(commands: &mut Commands, is_first: bool) -> Entity {
    let row = Node {
        margin: UiRect::top(px(12)),
        ..default()
    };
    spawn_low_card(commands, ForStep, Form, |card| {
        spawn_low_title(card, is_first.then_some(3), "Name your city");
        card.spawn(row).with_children(|row| {
            spawn_field(row, "Name", "Port Aldor", SHORT, Field::CityName);
        });
        spawn_end(card, |row| {
            spawn_go_back(row, "Another place");
            spawn_submit(row, "Found city");
        });
    })
}

/// The button that goes on to the next step.
fn spawn_submit(row: &mut ChildSpawnerCommands, caption: &str) {
    row.spawn(button(Look::Primary))
        .with_child(bold(caption, 14.0, INK))
        .observe(|_: On<Activate>, mut commands: Commands| commands.trigger(Submit));
}

/// The one that goes back, or leaves everything as it is.
fn spawn_go_back(row: &mut ChildSpawnerCommands, caption: &str) {
    row.spawn(button(Look::Quiet))
        .with_child(text(caption, 14.0, PAPER))
        .observe(|_: On<Activate>, mut commands: Commands| commands.trigger(GoBack));
}

/// Shows the name over the city while the player types it.
fn name_draft(answers: Answers, mut signs: Query<&mut NameSign, With<Draft>>) {
    for mut sign in &mut signs {
        let typed = answers.get(Field::CityName);
        let name = match typed.trim() {
            "" => "New city",
            name => name,
        };
        if sign.name != name {
            sign.name = name.into();
        }
    }
}

#[cfg(test)]
pub mod tests {
    use std::sync::Arc;

    use bevy::{
        input_focus::InputFocusVisible, time::Real, ui::RelativeCursorPosition,
        window::PrimaryWindow,
    };
    use world_view_bevy::{
        controls::LeftButton,
        map::{self, Landform, MapPlugin, Relief, WorldMap},
        mark::{FiringRange, Mark},
        minimap::Minimap,
        range_view::RangeView,
        region::{RegionId, RegionKind, RegionMap},
        region_view::RegionView,
        roads::RoadPlans,
        widgets::CoversMap,
    };

    use super::*;
    use crate::{
        battle::BattlePlugin,
        building_signs::BuildingSignsPlugin,
        claims::ClaimsPlugin,
        country_areas::CountryAreasPlugin,
        data_folder::tests::Folder,
        day::tests::founded,
        dialogs::DialogsPlugin,
        dragging::DraggingPlugin,
        palette::{PalettePlugin, tests::click_color},
        people::PeoplePlugin,
        radial::RadialPlugin,
        towns::TownsPlugin,
    };

    pub const SIZE: UVec2 = UVec2::new(200, 150);

    /// Land in the west, then mountains, and the sea in the east.
    pub fn map() -> WorldMap {
        let mut map = WorldMap::new(SIZE.x, SIZE.y);
        let pixels = SIZE.element_product() as usize;
        let kind = |index: usize| match index % SIZE.x as usize {
            0..100 => RegionKind::Land,
            100..150 => RegionKind::Mountains,
            _ => RegionKind::DeepWater,
        };
        let land = (0..pixels).map(|index| kind(index) != RegionKind::DeepWater);
        let mut relief = Relief::flat(pixels);
        for (index, landform) in relief.landforms.iter_mut().enumerate() {
            if kind(index) == RegionKind::Mountains {
                *landform = Landform::Mountains;
            }
        }
        map.set_land(land.collect(), relief);
        let regions = (0..pixels).map(|index| RegionId::new(kind(index), 1 + kind(index) as usize));
        map.set_regions(Arc::new(RegionMap::new(regions.collect())));
        map
    }

    /// The game right after it was opened.
    pub fn app(folder: &Folder) -> App {
        app_on(folder, map)
    }

    /// The same on another map.
    pub fn app_on(folder: &Folder, map: impl Fn() -> WorldMap) -> App {
        let mut app = App::new();
        app.init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<InputFocus>()
            .init_resource::<InputFocusVisible>()
            .init_resource::<LeftButton>()
            .init_resource::<Mark>()
            .init_resource::<FiringRange>()
            .init_resource::<RegionView>()
            .init_resource::<RangeView>()
            .init_resource::<Time<Real>>()
            .insert_resource(Viewpoint::new(SIZE.as_vec2(), SIZE.as_vec2()))
            .insert_resource(RoadPlans::on(&map()))
            .add_plugins((MapPlugin, TownsPlugin, CountryAreasPlugin))
            .add_plugins((PeoplePlugin, ClaimsPlugin, BuildingSignsPlugin))
            .add_plugins((FoundingPlugin, DialogsPlugin, PalettePlugin))
            .add_plugins((RadialPlugin, DraggingPlugin, BattlePlugin));
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        app.world_mut()
            .spawn((Minimap, RelativeCursorPosition::default(), Node::default()));
        app.world_mut().spawn((CoversMap, Node::default()));
        app.update();
        app.insert_resource(Game::open(&folder.0).unwrap());
        map::open(app.world_mut(), map());
        settle(&mut app);
        app
    }

    /// Lets everything show up. The cards come first, and then what goes on in them.
    fn settle(app: &mut App) {
        for _ in 0..3 {
            app.update();
        }
    }

    pub fn step(app: &App) -> Option<Step> {
        app.world().resource::<Founding>().step
    }

    pub fn day(app: &App) -> &Day {
        app.world().resource::<Game>().day()
    }

    /// Moves the cursor to a map position.
    pub fn move_to(app: &mut App, place: Vec2) {
        let viewpoint = app.world().resource::<Viewpoint>();
        let cursor = viewpoint.cursor_at(Vec3::new(place.x, 0.0, place.y));
        let world = app.world_mut();
        let mut window = world.query::<&mut Window>().single_mut(world).unwrap();
        window.set_cursor_position(Some(cursor));
        app.update();
    }

    /// Clicks on the map.
    pub fn click_at(app: &mut App, place: Vec2) {
        move_to(app, place);
        for is_down in [true, false] {
            let world = app.world_mut();
            let mut buttons = world.resource_mut::<ButtonInput<MouseButton>>();
            match is_down {
                true => buttons.press(MouseButton::Left),
                false => buttons.release(MouseButton::Left),
            }
            app.update();
            let world = app.world_mut();
            world.resource_mut::<ButtonInput<MouseButton>>().clear();
        }
        settle(app);
    }

    /// Presses a key while no field has the focus.
    pub fn press_on_map(app: &mut App, key: KeyCode) {
        let world = app.world_mut();
        world.resource_mut::<ButtonInput<KeyCode>>().press(key);
        app.update();
        let world = app.world_mut();
        world.resource_mut::<ButtonInput<KeyCode>>().reset_all();
        settle(app);
    }

    fn field(app: &mut App, field: Field) -> Entity {
        let world = app.world_mut();
        let mut fields = world.query::<(Entity, &Field)>();
        let found = fields.iter(world).find(|(_, it)| **it == field);
        found.unwrap().0
    }

    fn fill_in(app: &mut App, name: Field, content: &str) {
        let field = field(app, name);
        app.world_mut()
            .entity_mut(field)
            .insert(EditableText::new(content));
        app.update();
    }

    fn press(app: &mut App, key_code: KeyCode) {
        type_key(app, key_code);
        settle(app);
    }

    /// Does what the field with the focus does with a key.
    fn type_key(app: &mut App, key_code: KeyCode) {
        let world = app.world_mut();
        let window = world.query_filtered::<Entity, With<Window>>();
        let window = { window }.single(world).unwrap();
        let input = KeyboardInput {
            key_code,
            logical_key: bevy::input::keyboard::Key::Enter,
            state: ButtonState::Pressed,
            text: None,
            repeat: false,
            window,
        };
        let focus = world.resource::<InputFocus>().get().unwrap();
        world.trigger(FocusedInput::new(focus, input, window));
    }

    fn notice(app: &mut App) -> String {
        let world = app.world_mut();
        let mut notices = world.query_filtered::<&Text, With<Notice>>();
        notices.single(world).unwrap().0.clone()
    }

    fn drafts(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query::<&Draft>().iter(world).count()
    }

    /// Fills in the card for a person. The Enter key goes from field to field.
    fn introduce(app: &mut App, answers: [&str; 3]) {
        let fields = [Field::PersonName, Field::Title, Field::TitleType];
        for (name, content) in fields.into_iter().zip(answers) {
            let field = field(app, name);
            let focus = app.world().resource::<InputFocus>().get();
            assert_eq!(focus, Some(field), "{name:?}");
            fill_in(app, name, content);
            press(app, KeyCode::Enter);
        }
    }

    #[test]
    fn a_new_game_asks_for_everything() {
        let folder = Folder::new("founding");
        let mut app = app(&folder);
        assert_eq!(step(&app), Some(Step::Country));
        press(&mut app, KeyCode::Enter);
        assert_eq!(notice(&mut app), "Enter a name for your country.");
        assert_eq!(step(&app), Some(Step::Country));
        fill_in(&mut app, Field::CountryName, " Aldoria");
        // They also like another color better.
        let red = CountryColor::numbered(0);
        click_color(&mut app, red);
        press(&mut app, KeyCode::Enter);
        let country = day(&app).country().unwrap();
        assert_eq!((country.name.as_str(), country.color), ("Aldoria", red));

        assert_eq!(step(&app), Some(Step::Person));
        press(&mut app, KeyCode::Escape);
        assert_eq!(step(&app), Some(Step::Person));
        introduce(&mut app, ["Mara Voss", "President", "Head of State"]);
        let leader = day(&app).leader().unwrap();
        assert_eq!((&*leader.name, &*leader.title), ("Mara Voss", "President"));
        assert_eq!(day(&app).title_types[0].name, "Head of State");

        assert_eq!(step(&app), Some(Step::Site));
        click_at(&mut app, Vec2::new(30.5, 40.5));
        assert_eq!(step(&app), Some(Step::CityName));
        assert!(day(&app).cities.is_empty());
        fill_in(&mut app, Field::CityName, "Port Aldor");
        press(&mut app, KeyCode::Enter);
        let leader = day(&app).leader().unwrap().id;
        assert_eq!(step(&app), Some(Step::Place(leader)));
        click_at(&mut app, Vec2::new(33.5, 40.5));
        assert_eq!(step(&app), None);
        assert_eq!(day(&app).missing(), None);
        let city = &day(&app).cities[0];
        assert_eq!(city.name, "Port Aldor");
        assert!(city.place().distance(Vec2::new(30.5, 40.5)) < 6.0);
        assert_eq!(city.region, Some(RegionId::new(RegionKind::Land, 4).raw()));
        // It is the same one as before, and not another one in the same place.
        let id = city.id;
        app.update();
        let world = app.world_mut();
        let mut towns = world.query::<(&Town, Has<Draft>)>();
        let towns: Vec<_> = towns.iter(world).map(|it| (it.0.0, it.1)).collect();
        assert_eq!(towns, [(id, false)]);
        let mut cards = world.query::<&ForStep>();
        assert_eq!(cards.iter(world).count(), 0);
    }

    #[test]
    fn the_player_can_choose_another_place() {
        let folder = Folder::new("another-place");
        let mut game = Game::open(&folder.0).unwrap();
        game.change(|day| {
            *day = founded();
            day.cities.clear();
            Ok(())
        })
        .unwrap();
        // A game that was interrupted goes on where it was.
        let mut app = app(&folder);
        assert_eq!(step(&app), Some(Step::Site));
        for x in [30.5, 60.5] {
            click_at(&mut app, Vec2::new(x, 40.5));
            assert_eq!((step(&app), drafts(&mut app)), (Some(Step::CityName), 1));
            press(&mut app, KeyCode::Escape);
            assert_eq!((step(&app), drafts(&mut app)), (Some(Step::Site), 0));
        }
        assert!(day(&app).cities.is_empty());
        assert_eq!(app.world().resource::<InputFocus>().get(), None);
    }

    #[test]
    fn there_can_be_more_cities_later() {
        let folder = Folder::new("more-cities");
        drop(crate::game::tests::founded_game(&folder));
        let mut app = app(&folder);
        let begin = |app: &mut App| {
            app.world_mut().resource_mut::<Founding>().step = Some(Step::Site);
            settle(app);
        };
        begin(&mut app);
        press_on_map(&mut app, KeyCode::Escape);
        assert_eq!(step(&app), None);

        begin(&mut app);
        click_at(&mut app, Vec2::new(30.5, 40.5));
        assert_eq!(step(&app), Some(Step::CityName));
        // The key that goes back from the card doesn't go back from the map as well.
        type_key(&mut app, KeyCode::Escape);
        press_on_map(&mut app, KeyCode::Escape);
        assert_eq!((step(&app), drafts(&mut app)), (Some(Step::Site), 0));

        click_at(&mut app, Vec2::new(30.5, 40.5));
        fill_in(&mut app, Field::CityName, "Aldhaven");
        press(&mut app, KeyCode::Enter);
        assert_eq!(step(&app), None);
        let names = day(&app).cities.iter().map(|it| it.name.as_str());
        assert_eq!(names.collect::<Vec<_>>(), ["Port Aldor", "Aldhaven"]);
    }

    #[test]
    fn nothing_is_missing_later_on() {
        let folder = Folder::new("later");
        let game = crate::game::tests::founded_game(&folder);
        let app = app(&folder);
        assert_eq!(step(&app), None);
        assert_eq!(day(&app), game.day());
    }

    #[test]
    fn another_country_only_needs_a_name_and_a_color() {
        let folder = Folder::new("second-country");
        drop(crate::game::tests::founded_game(&folder));
        let mut app = app(&folder);
        let begin = |app: &mut App| {
            app.world_mut().resource_mut::<Founding>().step = Some(Step::Country);
            settle(app);
        };
        begin(&mut app);
        press(&mut app, KeyCode::Escape);
        assert_eq!(step(&app), None);
        assert_eq!(day(&app).countries.len(), 1);

        begin(&mut app);
        fill_in(&mut app, Field::CountryName, "Aldoria");
        press(&mut app, KeyCode::Enter);
        assert!(notice(&mut app).contains("already"));
        fill_in(&mut app, Field::CountryName, "Borduria");
        press(&mut app, KeyCode::Enter);
        assert_eq!(step(&app), None);
        assert_eq!(day(&app).country().unwrap().name, "Borduria");
        let countries = &day(&app).countries;
        assert_ne!(countries[0].color, countries[1].color);
        assert_eq!((day(&app).people.len(), day(&app).cities.len()), (1, 1));
    }

    #[test]
    fn others_can_join_later() {
        let folder = Folder::new("join");
        drop(crate::game::tests::founded_game(&folder));
        let mut app = app(&folder);
        let begin = |app: &mut App| {
            app.world_mut().resource_mut::<Founding>().step = Some(Step::Person);
            settle(app);
        };
        begin(&mut app);
        press(&mut app, KeyCode::Escape);
        assert_eq!(step(&app), None);
        assert_eq!(day(&app).people.len(), 1);

        begin(&mut app);
        introduce(&mut app, ["Tom Hale", "General", "Commander"]);
        let new = &day(&app).people[1];
        assert_eq!(new.name, "Tom Hale");
        assert_eq!(step(&app), Some(Step::Place(new.id)));
        click_at(&mut app, Vec2::new(60.5, 40.5));
        assert_eq!(step(&app), None);
        assert!(day(&app).people[1].place.is_some());
    }
}
