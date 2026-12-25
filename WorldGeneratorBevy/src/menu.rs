//! The menus at the top of the window. The first creates, opens and saves maps, and the others
//! are for the land on the map, the mountains and rivers on it, the climate with its forests, the
//! resources in the ground, the depth of the sea, and the way to look at all of that. Most of them
//! have a page for what the program generates, and one for painting or placing things by hand.
//!
//! A menu opens below its button, and only one is open at a time. The buttons to undo and redo
//! are next to them.

use std::{
    hash::{BuildHasher, RandomState},
    marker::PhantomData,
};

use bevy::{
    ecs::{component::Mutable, system::SystemParam},
    input::{ButtonState, keyboard::KeyboardInput},
    input_focus::{
        AutoFocus, FocusedInput, InputFocus,
        tab_navigation::{TabGroup, TabNavigationPlugin},
    },
    prelude::*,
    text::{EditableText, TextEdit, TextEditChange},
    ui::InteractionDisabled,
    ui_widgets::{Activate, ScrollArea, SliderRange, SliderThumb, SliderValue, ValueChange},
};

use crate::{
    brush::{Brush, Coating, Shape},
    camera::{Outlook, Viewpoint},
    climate::{Climate, Shares},
    continents::ContinentSettings,
    deposit_tools::{DepositTool, DepositTools},
    deposits::Deposits,
    division::{RegionKind, RegionSettings},
    files::{FileAction, MapFile},
    generation::{Continents, EditContinents, Work},
    ground::{EditGround, GroundWork},
    history::{self, Direction, History},
    landscape::MountainSettings,
    map::{
        Amount, Biome, CreateMap, Depth, Form, Layer, MAP_SIDE, MapChanged, MapOpened, Mineral,
        Surface, Terrain, WorldMap,
    },
    markers::Markers,
    mountains::Mountains,
    paint::ClearPaint,
    picture::{self, color, color_of_coating, color_of_mineral, color_of_region},
    prospect::DepositSettings,
    region_view::RegionView,
    regions::{EditRegions, RegionWork, Regions},
    river_tools::{RiverTools, Tool},
    rivers::Rivers,
    water::{EditWater, Water},
    waterways::RiverSettings,
    weather::{ClimateSettings, Cold, Wind},
    widgets::{
        CoversMap, Fill, GAP, INK, LINE, Lit, Look, MUTED, PAPER, WARNING, bold, button, chevron,
        number_field, number_in, options, shadow, slider, swatch, text,
    },
};

/// The size that a new map has if the user doesn't choose another.
const SUGGESTED_SIZE: UVec2 = UVec2::new(1024, 768);

/// Seeds chosen by the program are below this, which keeps them easy to write down.
const SEEDS: u64 = 1_000_000;

pub struct MenuPlugin;

impl Plugin for MenuPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(TabNavigationPlugin)
            .insert_resource(Menus {
                open: Some(Menu::Map),
                page: Page::Generate,
            })
            .add_systems(Startup, spawn_menus)
            .add_systems(
                Update,
                (
                    (show_parts, choose_what_clicks_do).run_if(resource_changed::<Menus>),
                    light_choices,
                    check_size,
                    check_directions,
                    (
                        check_clear.run_if(resource_exists::<WorldMap>),
                        check_clear_by_hand::<Rivers>,
                        check_clear_by_hand::<Deposits>,
                        check_remove_regions,
                    ),
                    check_file_actions,
                    show_file_status,
                    show_file_problem.run_if(resource_changed::<MapFile>),
                    show_settings::<Continents>.run_if(resource_changed::<Continents>),
                    show_settings::<Mountains>.run_if(resource_changed::<Mountains>),
                    show_settings::<Rivers>.run_if(resource_changed::<Rivers>),
                    (
                        show_settings::<Climate>.run_if(resource_changed::<Climate>),
                        show_settings::<Deposits>.run_if(resource_changed::<Deposits>),
                        show_settings::<Water>.run_if(resource_changed::<Water>),
                        show_settings::<Regions>.run_if(resource_changed::<Regions>),
                    ),
                    (
                        show_settings::<Brush>.run_if(resource_changed::<Brush>),
                        show_settings::<RiverTools>.run_if(resource_changed::<RiverTools>),
                    ),
                    show_add_captions,
                    show_seed,
                    (
                        show_status,
                        show_mountain_status,
                        show_river_status,
                        show_climate_status.run_if(resource_exists::<WorldMap>),
                        show_deposit_status.run_if(resource_exists::<WorldMap>),
                        (show_region_counts, show_region_status),
                    ),
                ),
            )
            .add_observer(on_choice)
            .add_observer(on_map_opened)
            .add_observer(on_seed_typed)
            .add_observer(on_continents_slider_moved)
            .add_observer(on_mountains_slider_moved)
            .add_observer(on_rivers_slider_moved)
            .add_observer(on_climate_slider_moved)
            .add_observer(on_deposits_slider_moved)
            .add_observer(on_water_slider_moved)
            .add_observer(on_regions_slider_moved)
            .add_observer(on_tool_slider_moved::<Brush>)
            .add_observer(on_tool_slider_moved::<RiverTools>);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    Map,
    Land,
    Mountains,
    Rivers,
    Climate,
    Resources,
    Water,
    Regions,
    View,
}

/// The pages of a menu. All menus that have them show the same one, so the user can go on
/// painting in another.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Generate,
    /// Painting, or placing things.
    ByHand,
}

#[derive(Resource)]
struct Menus {
    open: Option<Menu>,
    page: Page,
}

/// What a button chooses. It is lit for as long as that is the case.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Choice {
    /// Choosing an open menu closes it.
    Menu(Menu),
    Page(Page),
    Surface(Surface),
    Depth(Depth),
    Form(Form),
    Coating(Coating),
    Shape(Shape),
    Tool(Tool),
    DepositTool(DepositTool),
    Amount(Amount),
    /// Whether deposits have markers.
    Markers(bool),
    /// Whether there are lines between regions while their menu is closed.
    Borders(bool),
    /// Where on the map it is cold.
    Cold(Cold),
    /// Where the wind comes from.
    Wind(Wind),
    /// Whether the view tilts when it gets closer.
    Tilts(bool),
}

/// Everything that can be chosen with buttons.
#[derive(SystemParam)]
struct Chosen<'w> {
    menus: Res<'w, Menus>,
    brush: Res<'w, Brush>,
    river_tools: Res<'w, RiverTools>,
    deposit_tools: Res<'w, DepositTools>,
    markers: Res<'w, Markers>,
    region_view: Res<'w, RegionView>,
    climate: Res<'w, Climate>,
    outlook: Res<'w, Outlook>,
}

impl Chosen<'_> {
    fn has(&self, choice: Choice) -> bool {
        match choice {
            Choice::Menu(menu) => self.menus.open == Some(menu),
            Choice::Page(page) => self.menus.page == page,
            Choice::Surface(surface) => self.brush.surface == surface,
            Choice::Depth(depth) => self.brush.depth == depth,
            Choice::Form(form) => self.brush.form == form,
            Choice::Coating(coating) => self.brush.coating == coating,
            Choice::Tool(tool) => self.river_tools.tool == tool,
            Choice::DepositTool(tool) => self.deposit_tools.tool == tool,
            Choice::Amount(amount) => self.deposit_tools.amount == amount,
            Choice::Markers(are_shown) => self.markers.are_shown == are_shown,
            Choice::Borders(are_shown) => self.region_view.has_borders == are_shown,
            Choice::Shape(shape) => self.brush.shape == shape,
            Choice::Cold(cold) => self.climate.settings.cold == cold,
            Choice::Wind(wind) => self.climate.settings.wind == wind,
            Choice::Tilts(tilts) => self.outlook.tilts == tilts,
        }
    }
}

/// Marks a part of the menus that is hidden unless this menu or page is open.
#[derive(Component)]
struct ShownFor(Choice);

/// A button that removes all paint in a layer.
#[derive(Component)]
struct ClearButton(Layer);

/// A button that removes everything that the user did by hand to what `R` is about.
#[derive(Component)]
struct ClearByHand<R>(PhantomData<R>);

/// Something that the user can also do by hand, with clicks.
trait DoneByHand: Resource {
    fn has_any(&self) -> bool;
}

impl DoneByHand for Rivers {
    fn has_any(&self) -> bool {
        !self.by_hand.is_empty()
    }
}

impl DoneByHand for Deposits {
    fn has_any(&self) -> bool {
        !self.by_hand.is_empty()
    }
}

/// A button that is disabled while there is nothing to save.
#[derive(Component)]
struct Performs(FileAction);

/// The line that says whether the map is saved.
#[derive(Component)]
struct FileStatus;

#[derive(Component)]
struct WidthField;

#[derive(Component)]
struct HeightField;

#[derive(Component)]
struct SeedField;

#[derive(Component)]
struct CreateButton;

/// The text on the button that creates the map.
#[derive(Component)]
struct CreateCaption;

/// The line that says which sizes are possible.
#[derive(Component)]
struct SizeHint;

/// The text on the button that adds continents.
#[derive(Component)]
struct AddCaption;

/// The text on the button that adds mountains.
#[derive(Component)]
struct AddMountainsCaption;

/// The text on the button that adds rivers.
#[derive(Component)]
struct AddRiversCaption;

/// The text on the button that adds a climate.
#[derive(Component)]
struct AddClimateCaption;

/// The text on the button that adds deposits.
#[derive(Component)]
struct AddDepositsCaption;

/// The text on the button that adds regions.
#[derive(Component)]
struct AddRegionsCaption;

/// The button that removes all regions.
#[derive(Component)]
struct RemoveRegions;

/// The text that says how many regions there are of a kind.
#[derive(Component)]
struct RegionCount(RegionKind);

/// The line that says whether there are any regions.
#[derive(Component)]
struct RegionStatus;

/// The line that says what came of the settings for the continents.
#[derive(Component)]
struct Status;

/// The lines that say what came of the settings for the mountains.
#[derive(Component)]
struct MountainStatus;

/// The lines that say what came of the settings for the lakes and rivers.
#[derive(Component)]
struct RiverStatus;

/// The lines that say what all land is covered with.
#[derive(Component)]
struct ClimateStatus;

/// The lines that say which deposits there are.
#[derive(Component)]
struct DepositStatus;

/// The text that shows the value of a setting.
#[derive(Component)]
struct Readout;

/// Marks everything that shows the value of a setting.
#[derive(Component)]
struct For<R: Resource>(&'static Setting<R>);

impl<R: Resource> Clone for For<R> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<R: Resource> Copy for For<R> {}

/// Something in the resource `R` that is set with a slider.
struct Setting<R> {
    label: &'static str,
    unit: Unit,
    min: f32,
    max: f32,
    get: fn(&R) -> f32,
    /// Takes the place of the slider, as in `Unit::place_of`.
    set: fn(&mut R, f32),
}

#[derive(Clone, Copy)]
enum Unit {
    /// A whole number.
    Count,
    /// A whole number of map pixels.
    Pixels,
    /// Shown as a percentage, where 1 is 100%.
    Share,
    /// The same, for how wide something is. Small widths get more room on the slider, because
    /// little changes make a big difference there.
    Width,
}

use Unit::{Count, Pixels, Share, Width};

impl Unit {
    /// Where a value is on a slider. For most units, that is the value itself.
    fn place_of(self, value: f32) -> f32 {
        match self {
            Count | Pixels | Share => value,
            Width => value.sqrt(),
        }
    }

    /// The opposite of `place_of`.
    fn value_at(self, place: f32) -> f32 {
        match self {
            Count | Pixels | Share => place,
            Width => place * place,
        }
    }
}

/// The short way to write a `Setting` for a field of a resource.
macro_rules! setting {
    ($label:literal, $($field:ident).+, $unit:ident, $min:literal to $max:literal) => {
        Setting {
            label: $label,
            unit: $unit,
            min: $min,
            max: $max,
            get: |resource| resource.$($field).+ as f32,
            set: |resource, place| resource.$($field).+ = $unit.value_at(place) as _,
        }
    };
}

/// Everything about the continents except for the seed, in groups.
static CONTINENT_SETTINGS: [(&str, &[Setting<Continents>]); 3] = [
    (
        "PLACEMENT",
        &[
            setting!("Continents", settings.count, Count, 1.0 to 12.0),
            // With more than half, straits and margins would have no room left.
            setting!("Land", settings.land, Share, 0.05 to 0.5),
            setting!("Size variety", settings.size_variety, Share, 0.0 to 1.0),
            setting!("Ocean between", settings.spacing, Share, 0.0 to 0.15),
            setting!("Ocean at edges", settings.margin, Share, 0.0 to 0.15),
        ],
    ),
    (
        "SHAPE",
        &[
            setting!("Elongation", settings.elongation, Share, 0.0 to 1.0),
            setting!("Irregularity", settings.irregularity, Share, 0.0 to 1.0),
            setting!("Peninsulas", settings.peninsulas, Count, 0.0 to 12.0),
            setting!("Peninsula length", settings.peninsula_length, Share, 0.0 to 1.0),
            setting!("Inlets", settings.inlets, Count, 0.0 to 12.0),
            setting!("Inlet depth", settings.inlet_depth, Share, 0.0 to 1.0),
        ],
    ),
    (
        "COAST",
        &[
            setting!("Roughness", settings.roughness, Share, 0.0 to 1.0),
            setting!("Islands", settings.islands, Share, 0.0 to 1.0),
        ],
    ),
];

/// Everything about the mountains except for the seed, in groups. What decides how much room
/// there is to move comes first.
static MOUNTAIN_SETTINGS: [(&str, &[Setting<Mountains>]); 4] = [
    (
        "SHARE OF THE LAND",
        &[
            setting!("Mountains", settings.mountains, Share, 0.0 to 0.5),
            setting!("Hills", settings.hills, Share, 0.0 to 0.5),
        ],
    ),
    (
        "LOOKS",
        &[
            setting!("Height", settings.height, Share, 0.3 to 2.0),
            setting!("Ruggedness", settings.ruggedness, Share, 0.0 to 1.0),
        ],
    ),
    (
        "RANGES",
        &[
            setting!("Room between", settings.spacing, Share, 0.0 to 0.25),
            setting!("Room at coasts", settings.coasts, Share, 0.0 to 0.1),
            setting!("Length", settings.length, Share, 0.0 to 1.0),
            setting!("Width", settings.width, Share, 0.02 to 0.12),
        ],
    ),
    (
        "PASSES",
        &[
            setting!("Per range", settings.passes, Count, 0.0 to 8.0),
            setting!("Pass width", settings.pass_width, Pixels, 2.0 to 60.0),
        ],
    ),
];

/// If there are fewer mountains than asked for by at least this share of the land, the user gets
/// to know why. Passes always take up some.
const MISSING_MOUNTAINS: f32 = 0.04;

/// Everything about the lakes and rivers except for the seed, in groups.
static RIVER_SETTINGS: [(&str, &[Setting<Rivers>]); 2] = [
    (
        "RIVERS",
        &[
            setting!("Amount", settings.rivers, Share, 0.0 to 1.0),
            setting!("Width", settings.width, Share, 0.0 to 1.0),
            setting!("Winding", settings.winding, Share, 0.0 to 1.0),
        ],
    ),
    (
        "LAKES",
        &[
            setting!("Number", settings.lakes, Count, 0.0 to 60.0),
            setting!("Size", settings.lake_size, Share, 0.0 to 1.0),
            setting!("In highlands", settings.highland_lakes, Share, 0.0 to 1.0),
        ],
    ),
];

/// The shares that the climate and the forests have of the land.
static COVER_SETTINGS: [(&str, &[Setting<Climate>]); 2] = [
    (
        "SHARE OF THE LAND",
        &[
            setting!("Forests", settings.forests, Share, 0.0 to 0.8),
            setting!("Deserts", settings.deserts, Share, 0.0 to 0.6),
            setting!("Snow", settings.snow, Share, 0.0 to 0.6),
        ],
    ),
    (
        "FORESTS",
        &[
            setting!("Size", settings.wood_size, Share, 0.0 to 1.0),
            setting!("Keep to hills", settings.on_hills, Share, 0.0 to 1.0),
        ],
    ),
];

static WEATHER_VARIETY: Setting<Climate> = setting!("Variety", settings.variety, Share, 0.0 to 1.0);

/// Everything about the deposits except for the seed, for each mineral.
static DEPOSIT_SETTINGS: [(Mineral, &[Setting<Deposits>]); 4] = [
    (
        Mineral::Stone,
        &[
            setting!("Deposits", settings.stone, Count, 0.0 to 150.0),
            setting!("Richness", settings.richness.stone, Share, 0.0 to 1.0),
            setting!("Spread evenly", settings.spread.stone, Share, 0.0 to 1.0),
        ],
    ),
    (
        Mineral::Iron,
        &[
            setting!("Deposits", settings.iron, Count, 0.0 to 150.0),
            setting!("Richness", settings.richness.iron, Share, 0.0 to 1.0),
            setting!("Spread evenly", settings.spread.iron, Share, 0.0 to 1.0),
        ],
    ),
    (
        Mineral::Oil,
        &[
            setting!("Deposits", settings.oil, Count, 0.0 to 150.0),
            setting!("Richness", settings.richness.oil, Share, 0.0 to 1.0),
            setting!("Spread evenly", settings.spread.oil, Share, 0.0 to 1.0),
            setting!("At sea", settings.at_sea, Share, 0.0 to 1.0),
        ],
    ),
    (
        Mineral::Sulphur,
        &[
            setting!("Deposits", settings.sulphur, Count, 0.0 to 150.0),
            setting!("Richness", settings.richness.sulphur, Share, 0.0 to 1.0),
            setting!("Spread evenly", settings.spread.sulphur, Share, 0.0 to 1.0),
        ],
    ),
];

static WATER_SETTINGS: [Setting<Water>; 2] = [
    setting!("Distance", shallow_reach, Pixels, 0.0 to 200.0),
    setting!("Variability", shallow_variability, Share, 0.0 to 1.0),
];

/// Everything about the regions except for the seed, in groups.
static REGION_SETTINGS: [(&str, &[Setting<Regions>]); 2] = [
    (
        "TYPICAL WIDTH",
        &[
            // If they were even smaller, there could be more of them than a map can have.
            setting!("Land", settings.land, Width, 0.01 to 0.4),
            setting!("Mountains", settings.mountains, Width, 0.01 to 0.4),
            setting!("Water", settings.water, Width, 0.01 to 0.4),
        ],
    ),
    (
        "SHAPE",
        &[
            setting!("Size variety", settings.variety, Share, 0.0 to 1.0),
            setting!("Winding borders", settings.winding, Share, 0.0 to 1.0),
            setting!("Follow rivers", settings.along_rivers, Share, 0.0 to 1.0),
        ],
    ),
];

static LAKE_WIDTH: Setting<RiverTools> = setting!("Lake width", lake_width, Pixels, 10.0 to 300.0);

static BRUSH_SETTINGS: [Setting<Brush>; 2] = [
    setting!("Width", width, Pixels, 1.0 to 300.0),
    setting!("Ragged edge", raggedness, Share, 0.0 to 1.0),
];

fn spawn_menus(
    mut commands: Commands,
    mut continents: ResMut<Continents>,
    mut mountains: ResMut<Mountains>,
    mut rivers: ResMut<Rivers>,
    mut climate: ResMut<Climate>,
    mut deposits: ResMut<Deposits>,
    mut regions: ResMut<Regions>,
) {
    regions.settings.seed = random_seed();
    deposits.settings.seed = random_seed();
    climate.settings.seed = random_seed();
    rivers.settings.seed = random_seed();
    mountains.settings.seed = random_seed();
    continents.settings.seed = random_seed();
    let seed = continents.settings.seed;

    let column = Node {
        position_type: PositionType::Absolute,
        top: px(GAP),
        left: px(GAP),
        right: px(GAP),
        bottom: px(GAP),
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Start,
        row_gap: px(8),
        ..default()
    };
    let bar = Node {
        flex_shrink: 0.0,
        // There may not be enough room for all buttons next to each other.
        flex_wrap: FlexWrap::Wrap,
        column_gap: px(8),
        row_gap: px(8),
        ..default()
    };
    commands
        .spawn((Name::new("Menus"), column, Pickable::IGNORE))
        .with_children(|column| {
            column
                .spawn((CoversMap, TabGroup::new(0), bar))
                .with_children(|bar| {
                    spawn_menu_button(bar, "Map", Menu::Map);
                    spawn_menu_button(bar, "Land", Menu::Land).insert(InteractionDisabled);
                    spawn_menu_button(bar, "Mountains", Menu::Mountains)
                        .insert(InteractionDisabled);
                    spawn_menu_button(bar, "Rivers", Menu::Rivers).insert(InteractionDisabled);
                    spawn_menu_button(bar, "Climate", Menu::Climate).insert(InteractionDisabled);
                    spawn_menu_button(bar, "Resources", Menu::Resources)
                        .insert(InteractionDisabled);
                    spawn_menu_button(bar, "Water", Menu::Water).insert(InteractionDisabled);
                    spawn_menu_button(bar, "Regions", Menu::Regions).insert(InteractionDisabled);
                    spawn_menu_button(bar, "View", Menu::View).insert(InteractionDisabled);
                    let group = Node {
                        margin: UiRect::left(px(8)),
                        column_gap: px(8),
                        ..default()
                    };
                    bar.spawn(group).with_children(|group| {
                        spawn_direction_button(group, "Undo", Direction::Undo);
                        spawn_direction_button(group, "Redo", Direction::Redo);
                    });
                });
            column
                .spawn(panel(Menu::Map, 270.0))
                .with_children(fill_map_panel);
            column
                .spawn(panel(Menu::Land, 330.0))
                .with_children(|panel| fill_land_panel(panel, seed));
            column
                .spawn(panel(Menu::Mountains, 330.0))
                .with_children(fill_mountains_panel);
            column
                .spawn(panel(Menu::Rivers, 330.0))
                .with_children(fill_rivers_panel);
            column
                .spawn(panel(Menu::Climate, 330.0))
                .with_children(fill_climate_panel);
            column
                .spawn(panel(Menu::Resources, 330.0))
                .with_children(fill_resources_panel);
            column
                .spawn(panel(Menu::Water, 330.0))
                .with_children(fill_water_panel);
            column
                .spawn(panel(Menu::Regions, 330.0))
                .with_children(fill_regions_panel);
            column
                .spawn(panel(Menu::View, 330.0))
                .with_children(fill_view_panel);
        });
}

fn spawn_menu_button<'a>(
    bar: &'a mut ChildSpawnerCommands,
    caption: &str,
    menu: Menu,
) -> EntityCommands<'a> {
    let mut entity = bar.spawn((button(Look::Menu), Choice::Menu(menu), shadow()));
    entity.with_children(|button| {
        button.spawn(bold(caption, 14.0, PAPER));
        button.spawn(chevron());
    });
    entity
}

fn spawn_direction_button(row: &mut ChildSpawnerCommands, caption: &str, direction: Direction) {
    row.spawn((button(Look::Menu), direction, shadow()))
        .with_child(bold(caption, 14.0, PAPER))
        .observe(move |_: On<Activate>, mut commands: Commands| {
            commands.queue(move |world: &mut World| history::go(world, direction));
        });
}

/// Makes one of the buttons in a row of `options`.
fn spawn_option(row: &mut ChildSpawnerCommands, caption: &str, dot: Option<Color>, choice: Choice) {
    row.spawn((button(Look::Option), choice))
        .with_children(|button| {
            if let Some(color) = dot {
                button.spawn(swatch(color));
            }
            button.spawn(text(caption, 13.0, PAPER));
        });
}

/// The box around the contents of a menu. It scrolls when the window is too low for it.
fn panel(menu: Menu, width: f32) -> impl Bundle {
    (
        ShownFor(Choice::Menu(menu)),
        CoversMap,
        TabGroup::new(1),
        ScrollArea,
        Node {
            display: Display::None,
            width: px(width),
            min_height: px(0),
            flex_direction: FlexDirection::Column,
            row_gap: px(4),
            padding: UiRect::all(px(16)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(11)),
            overflow: Overflow::scroll_y(),
            ..default()
        },
        BackgroundColor(INK),
        BorderColor::all(LINE),
        shadow(),
    )
}

/// A row with a label on the left and something else next to it.
fn row(height: f32) -> Node {
    Node {
        height: px(height),
        flex_shrink: 0.0,
        align_items: AlignItems::Center,
        justify_content: JustifyContent::SpaceBetween,
        column_gap: px(10),
        ..default()
    }
}

/// A line of text or buttons with some space above it.
fn below(space: f32) -> Node {
    Node {
        flex_shrink: 0.0,
        margin: UiRect::top(px(space)),
        column_gap: px(8),
        ..default()
    }
}

fn fill_map_panel(panel: &mut ChildSpawnerCommands) {
    panel.spawn(row(34.0)).with_children(|row| {
        row.spawn(text("Width", 14.0, PAPER));
        row.spawn((
            WidthField,
            number_field(SUGGESTED_SIZE.x, 4, 96.0),
            AutoFocus,
        ))
        .observe(create_map_on_enter);
    });
    panel.spawn(row(34.0)).with_children(|row| {
        row.spawn(text("Height", 14.0, PAPER));
        row.spawn((HeightField, number_field(SUGGESTED_SIZE.y, 4, 96.0)))
            .observe(create_map_on_enter);
    });
    let hint = format!("{} to {} pixels each", MAP_SIDE.start(), MAP_SIDE.end());
    panel.spawn((SizeHint, text(hint, 12.0, MUTED), below(2.0)));
    panel.spawn(below(10.0)).with_children(|row| {
        row.spawn((CreateButton, button(Look::Primary)))
            .with_child((CreateCaption, bold("Create map", 14.0, INK)))
            .observe(
                |_: On<Activate>, fields: SizeFields, mut commands: Commands| {
                    if let Some(size) = fields.size() {
                        commands.trigger(CreateMap { size });
                    }
                },
            );
    });
    panel.spawn((bold("FILE", 10.5, MUTED), below(12.0)));
    panel.spawn(below(2.0)).with_children(|row| {
        for (caption, action) in [
            ("Open", FileAction::Open),
            ("Save", FileAction::Save),
            ("Save as", FileAction::SaveAs),
        ] {
            row.spawn((button(Look::Quiet), Performs(action)))
                .with_child(text(caption, 14.0, PAPER))
                .observe(
                    move |_: On<Activate>, mut actions: MessageWriter<FileAction>| {
                        actions.write(action);
                    },
                );
        }
    });
    panel.spawn((
        FileStatus,
        text("", 12.0, MUTED),
        // File names can be long.
        TextLayout::linebreak(LineBreak::WordOrCharacter),
        below(6.0),
    ));
}

fn fill_land_panel(panel: &mut ChildSpawnerCommands, seed: u32) {
    spawn_page_options(panel, "Paint");
    panel
        .spawn(page(Page::Generate))
        .with_children(|page| fill_continents_page(page, seed));
    panel
        .spawn(page(Page::ByHand))
        .with_children(|page| fill_paint_page(page, Layer::Surface));
}

fn fill_water_panel(panel: &mut ChildSpawnerCommands) {
    spawn_page_options(panel, "Paint");
    panel
        .spawn(page(Page::Generate))
        .with_children(fill_shallows_page);
    panel
        .spawn(page(Page::ByHand))
        .with_children(|page| fill_paint_page(page, Layer::Depth));
}

fn fill_mountains_panel(panel: &mut ChildSpawnerCommands) {
    spawn_page_options(panel, "Paint");
    panel
        .spawn(page(Page::Generate))
        .with_children(fill_ranges_page);
    panel
        .spawn(page(Page::ByHand))
        .with_children(|page| fill_paint_page(page, Layer::Form));
    panel.spawn((MountainStatus, text("", 12.0, PAPER), below(6.0)));
}

fn fill_ranges_page(page: &mut ChildSpawnerCommands) {
    spawn_settings(page, &MOUNTAIN_SETTINGS);
    page.spawn(below(10.0)).with_children(|row| {
        row.spawn(button(Look::Primary))
            .with_child((AddMountainsCaption, bold("Add mountains", 14.0, INK)))
            .observe(|_: On<Activate>, mut edit: EditGround| {
                edit.mountains(None, |mountains| {
                    if mountains.added {
                        mountains.settings.seed = random_seed();
                    }
                    mountains.added = true;
                });
            });
        row.spawn(button(Look::Quiet))
            .with_child(text("Reset sliders", 14.0, PAPER))
            .observe(|_: On<Activate>, mut edit: EditGround| {
                edit.mountains(None, |mountains| {
                    mountains.settings = MountainSettings {
                        seed: mountains.settings.seed,
                        ..default()
                    };
                });
            });
    });
    let hint = "Nothing can cross mountains except through passes, and every large area can be \
        reached. New land is flat until you change something here.";
    page.spawn((text(hint, 12.0, MUTED), below(6.0)));
}

fn fill_rivers_panel(panel: &mut ChildSpawnerCommands) {
    spawn_page_options(panel, "By hand");
    panel
        .spawn(page(Page::Generate))
        .with_children(fill_waterways_page);
    panel
        .spawn(page(Page::ByHand))
        .with_children(fill_river_tools_page);
    panel.spawn((RiverStatus, text("", 12.0, PAPER), below(6.0)));
}

fn fill_waterways_page(page: &mut ChildSpawnerCommands) {
    spawn_settings(page, &RIVER_SETTINGS);
    page.spawn(below(10.0)).with_children(|row| {
        row.spawn(button(Look::Primary))
            .with_child((AddRiversCaption, bold("Add rivers", 14.0, INK)))
            .observe(|_: On<Activate>, mut edit: EditGround| {
                edit.rivers(None, |rivers| {
                    if rivers.added {
                        rivers.settings.seed = random_seed();
                    }
                    rivers.added = true;
                });
            });
        row.spawn(button(Look::Quiet))
            .with_child(text("Reset sliders", 14.0, PAPER))
            .observe(|_: On<Activate>, mut edit: EditGround| {
                edit.rivers(None, |rivers| {
                    rivers.settings = RiverSettings {
                        seed: rivers.settings.seed,
                        ..default()
                    };
                });
            });
    });
    let hint = "Rivers follow the valleys down to the sea, so add mountains first. New rivers \
        also make new lakes. Land that you paint over a river covers it.";
    page.spawn((text(hint, 12.0, MUTED), below(6.0)));
}

fn fill_river_tools_page(page: &mut ChildSpawnerCommands) {
    page.spawn((bold("CLICK ON LAND FOR", 10.5, MUTED), below(2.0)));
    page.spawn(options()).with_children(|row| {
        let water = dot(Terrain::FreshWater);
        spawn_option(row, "River", water, Choice::Tool(Tool::Spring));
        spawn_option(row, "Lake", water, Choice::Tool(Tool::Lake));
        spawn_option(row, "Remove", None, Choice::Tool(Tool::Remove));
    });
    page.spawn(row(27.0))
        .with_children(|row| spawn_setting(row, &LAKE_WIDTH));
    page.spawn(below(8.0)).with_children(|row| {
        row.spawn((button(Look::Quiet), ClearByHand::<Rivers>(PhantomData)))
            .with_child(text("Undo all by hand", 14.0, PAPER))
            .observe(|_: On<Activate>, mut edit: EditGround| {
                edit.rivers(None, |rivers| rivers.by_hand.clear());
            });
    });
    let hint = "A river starts where you click and finds its own way to the sea. A lake fills \
        the valley that it is in. Removing a river also removes everything that flows into it. \
        Drag to move the map.";
    page.spawn((text(hint, 12.0, MUTED), below(6.0)));
}

fn fill_climate_panel(panel: &mut ChildSpawnerCommands) {
    spawn_page_options(panel, "Paint");
    panel
        .spawn(page(Page::Generate))
        .with_children(fill_weather_page);
    panel
        .spawn(page(Page::ByHand))
        .with_children(|page| fill_paint_page(page, Layer::Cover));
    panel.spawn((ClimateStatus, text("", 12.0, PAPER), below(6.0)));
}

fn fill_weather_page(page: &mut ChildSpawnerCommands) {
    spawn_settings(page, &COVER_SETTINGS);
    page.spawn((bold("WEATHER", 10.5, MUTED), below(7.0)));
    page.spawn(row(23.0))
        .with_children(|row| spawn_setting(row, &WEATHER_VARIETY));
    page.spawn((text("Cold in the", 13.0, PAPER), below(3.0)));
    page.spawn(options()).with_children(|row| {
        spawn_option(row, "North", None, Choice::Cold(Cold::North));
        spawn_option(row, "South", None, Choice::Cold(Cold::South));
        spawn_option(row, "Both", None, Choice::Cold(Cold::Both));
    });
    page.spawn((text("Wind and rain from the", 13.0, PAPER), below(3.0)));
    page.spawn(options()).with_children(|row| {
        spawn_option(row, "West", None, Choice::Wind(Wind::West));
        spawn_option(row, "North", None, Choice::Wind(Wind::North));
        spawn_option(row, "East", None, Choice::Wind(Wind::East));
        spawn_option(row, "South", None, Choice::Wind(Wind::South));
    });
    page.spawn(below(10.0)).with_children(|row| {
        row.spawn(button(Look::Primary))
            .with_child((AddClimateCaption, bold("Add climate", 14.0, INK)))
            .observe(|_: On<Activate>, mut edit: EditGround| {
                edit.climate(None, |climate| {
                    if climate.added {
                        climate.settings.seed = random_seed();
                    }
                    climate.added = true;
                });
            });
        row.spawn(button(Look::Quiet))
            .with_child(text("Reset sliders", 14.0, PAPER))
            .observe(|_: On<Activate>, mut edit: EditGround| {
                edit.climate(None, |climate| {
                    climate.settings = ClimateSettings {
                        seed: climate.settings.seed,
                        ..default()
                    };
                });
            });
    });
    let hint = "It is dry behind mountains and far from the sea, and green along rivers. So add \
        mountains and rivers first.";
    page.spawn((text(hint, 12.0, MUTED), below(6.0)));
}

fn fill_resources_panel(panel: &mut ChildSpawnerCommands) {
    spawn_page_options(panel, "By hand");
    panel
        .spawn(page(Page::Generate))
        .with_children(fill_deposits_page);
    panel
        .spawn(page(Page::ByHand))
        .with_children(fill_deposit_tools_page);
    panel.spawn((DepositStatus, text("", 12.0, PAPER), below(6.0)));
    panel.spawn((bold("MARKERS", 10.5, MUTED), below(8.0)));
    panel.spawn(options()).with_children(|row| {
        spawn_option(row, "Shown", None, Choice::Markers(true));
        spawn_option(row, "Hidden", None, Choice::Markers(false));
    });
}

fn fill_deposits_page(page: &mut ChildSpawnerCommands) {
    for (mineral, settings) in &DEPOSIT_SETTINGS {
        let heading = Node {
            align_items: AlignItems::Center,
            ..below(3.0)
        };
        page.spawn(heading).with_children(|heading| {
            heading.spawn(swatch(from_picture(color_of_mineral(*mineral))));
            heading.spawn(bold(name_of(*mineral).to_uppercase(), 10.5, MUTED));
        });
        // Closer together than elsewhere, because there are so many.
        let group = Node {
            flex_shrink: 0.0,
            flex_direction: FlexDirection::Column,
            ..default()
        };
        page.spawn(group).with_children(|group| {
            for setting in *settings {
                group
                    .spawn(row(23.0))
                    .with_children(|row| spawn_setting(row, setting));
            }
        });
    }
    page.spawn(below(10.0)).with_children(|row| {
        row.spawn(button(Look::Primary))
            .with_child((AddDepositsCaption, bold("Add resources", 14.0, INK)))
            .observe(|_: On<Activate>, mut edit: EditGround| {
                edit.deposits(None, |deposits| {
                    if deposits.added {
                        deposits.settings.seed = random_seed();
                    }
                    deposits.added = true;
                });
            });
        row.spawn(button(Look::Quiet))
            .with_child(text("Reset sliders", 14.0, PAPER))
            .observe(|_: On<Activate>, mut edit: EditGround| {
                edit.deposits(None, |deposits| {
                    deposits.settings = DepositSettings {
                        seed: deposits.settings.seed,
                        ..default()
                    };
                });
            });
    });
    let hint = "Richness makes deposits larger. Mountains and climate decide where they are, so \
        add those first.";
    page.spawn((text(hint, 12.0, MUTED), below(6.0)));
}

fn fill_deposit_tools_page(page: &mut ChildSpawnerCommands) {
    let place = |row: &mut ChildSpawnerCommands, mineral| {
        let color = from_picture(color_of_mineral(mineral));
        let tool = DepositTool::Place(mineral);
        spawn_option(
            row,
            name_of(mineral),
            Some(color),
            Choice::DepositTool(tool),
        );
    };
    page.spawn((bold("CLICK ON THE MAP FOR", 10.5, MUTED), below(2.0)));
    page.spawn(options()).with_children(|row| {
        place(row, Mineral::Stone);
        place(row, Mineral::Iron);
        place(row, Mineral::Oil);
    });
    page.spawn(options()).with_children(|row| {
        place(row, Mineral::Sulphur);
        spawn_option(
            row,
            "Remove",
            None,
            Choice::DepositTool(DepositTool::Remove),
        );
    });
    page.spawn((bold("HOW MUCH", 10.5, MUTED), below(7.0)));
    page.spawn(options()).with_children(|row| {
        spawn_option(row, "Small", None, Choice::Amount(Amount::Small));
        spawn_option(row, "Medium", None, Choice::Amount(Amount::Medium));
        spawn_option(row, "Large", None, Choice::Amount(Amount::Large));
    });
    page.spawn(below(8.0)).with_children(|row| {
        row.spawn((button(Look::Quiet), ClearByHand::<Deposits>(PhantomData)))
            .with_child(text("Undo all by hand", 14.0, PAPER))
            .observe(|_: On<Activate>, mut edit: EditGround| {
                edit.deposits(None, |deposits| deposits.by_hand.clear());
            });
    });
    let hint = "What you place stays there when you change the sliders. Oil can also be at sea, and \
        the others only on land. Drag to move the map.";
    page.spawn((text(hint, 12.0, MUTED), below(6.0)));
}

fn name_of(mineral: Mineral) -> &'static str {
    match mineral {
        Mineral::Stone => "Stone",
        Mineral::Iron => "Iron",
        Mineral::Oil => "Oil",
        Mineral::Sulphur => "Sulphur",
    }
}

fn fill_regions_panel(panel: &mut ChildSpawnerCommands) {
    spawn_settings(panel, &REGION_SETTINGS);
    panel.spawn(below(10.0)).with_children(|row| {
        row.spawn(button(Look::Primary))
            .with_child((AddRegionsCaption, bold("Add regions", 14.0, INK)))
            .observe(|_: On<Activate>, mut edit: EditRegions| {
                edit.apply(None, |regions| {
                    if regions.added {
                        regions.settings.seed = random_seed();
                    }
                    regions.added = true;
                });
            });
        row.spawn(button(Look::Quiet))
            .with_child(text("Reset sliders", 14.0, PAPER))
            .observe(|_: On<Activate>, mut edit: EditRegions| {
                edit.apply(None, |regions| {
                    regions.settings = RegionSettings {
                        seed: regions.settings.seed,
                        ..default()
                    };
                });
            });
    });
    let hint = "Every region has one kind of ground. Lakes and rivers are a part of the land. When \
        you change the map, the regions there change with it.";
    panel.spawn((text(hint, 12.0, MUTED), below(6.0)));
    panel.spawn((RegionStatus, bold("", 10.5, MUTED), below(8.0)));
    for kinds in [
        [RegionKind::Land, RegionKind::ShallowWater],
        [RegionKind::Mountains, RegionKind::DeepWater],
    ] {
        panel.spawn(row(20.0)).with_children(|row| {
            for kind in kinds {
                let half = Node {
                    width: percent(50),
                    align_items: AlignItems::Center,
                    column_gap: px(8),
                    ..default()
                };
                row.spawn(half).with_children(|half| {
                    half.spawn(swatch(from_picture(color_of_region(kind))));
                    half.spawn((RegionCount(kind), text("", 13.0, PAPER)));
                });
            }
        });
    }
    panel.spawn((
        bold("BORDERS WITH THIS MENU CLOSED", 10.5, MUTED),
        below(8.0),
    ));
    panel.spawn(options()).with_children(|row| {
        spawn_option(row, "Shown", None, Choice::Borders(true));
        spawn_option(row, "Hidden", None, Choice::Borders(false));
    });
    panel.spawn(below(8.0)).with_children(|row| {
        row.spawn((button(Look::Quiet), RemoveRegions))
            .with_child(text("Remove regions", 14.0, PAPER))
            .observe(|_: On<Activate>, mut edit: EditRegions| {
                edit.apply(None, |regions| regions.added = false);
            });
    });
}

/// What the keys and the mouse do to the view.
const CONTROLS: [(&str, &str); 9] = [
    ("W A S D, arrows", "Fly, faster with Shift"),
    ("Q  E", "Turn left and right"),
    ("Mouse wheel", "Zoom"),
    ("Drag", "Move the map"),
    ("Drag with wheel", "Look around"),
    ("T", "Tilted or from above"),
    ("N", "Face north again"),
    ("M", "Show or hide markers"),
    ("B", "Show or hide region borders"),
];

fn fill_view_panel(panel: &mut ChildSpawnerCommands) {
    panel.spawn((bold("ZOOMED IN", 10.5, MUTED), below(2.0)));
    panel.spawn(options()).with_children(|row| {
        spawn_option(row, "Tilted", None, Choice::Tilts(true));
        spawn_option(row, "From above", None, Choice::Tilts(false));
    });
    let hint = "Zoom in to fly over the land. Zooming all the way out shows the whole map again.";
    panel.spawn((text(hint, 12.0, MUTED), below(6.0)));
    panel.spawn((bold("CONTROLS", 10.5, MUTED), below(9.0)));
    for (input, effect) in CONTROLS {
        panel.spawn(row(21.0)).with_children(|row| {
            row.spawn(text(input, 13.0, PAPER));
            row.spawn(text(effect, 13.0, MUTED));
        });
    }
    panel.spawn(below(8.0)).with_children(|row| {
        row.spawn(button(Look::Quiet))
            .with_child(text("Face north", 14.0, PAPER))
            .observe(|_: On<Activate>, mut viewpoint: ResMut<Viewpoint>| viewpoint.settle());
    });
}

/// Makes a slider for each setting, with headings above the groups.
fn spawn_settings<R: Resource>(
    panel: &mut ChildSpawnerCommands,
    groups: &'static [(&str, &[Setting<R>])],
) {
    for (heading, settings) in groups {
        panel.spawn((bold(*heading, 10.5, MUTED), below(7.0)));
        for setting in *settings {
            panel
                .spawn(row(23.0))
                .with_children(|row| spawn_setting(row, setting));
        }
    }
}

fn spawn_page_options(panel: &mut ChildSpawnerCommands, by_hand: &str) {
    panel.spawn(options()).with_children(|row| {
        spawn_option(row, "Generate", None, Choice::Page(Page::Generate));
        spawn_option(row, by_hand, None, Choice::Page(Page::ByHand));
    });
}

/// The box around the contents of a page.
fn page(page: Page) -> impl Bundle {
    let node = Node {
        display: Display::None,
        flex_shrink: 0.0,
        flex_direction: FlexDirection::Column,
        row_gap: px(4),
        margin: UiRect::top(px(6)),
        ..default()
    };
    (ShownFor(Choice::Page(page)), node)
}

fn fill_continents_page(page: &mut ChildSpawnerCommands, seed: u32) {
    page.spawn(row(32.0)).with_children(|row| {
        row.spawn(text("Seed", 14.0, PAPER));
        row.spawn((SeedField, number_field(seed, 9, 110.0)));
    });
    spawn_settings(page, &CONTINENT_SETTINGS);
    page.spawn(below(10.0)).with_children(|row| {
        row.spawn(button(Look::Primary))
            .with_child((AddCaption, bold("Add continents", 14.0, INK)))
            .observe(|_: On<Activate>, mut edit: EditContinents| {
                edit.apply(None, |continents| {
                    // The first ones follow the seed that is shown.
                    if continents.added {
                        continents.settings.seed = random_seed();
                    }
                    continents.added = true;
                });
            });
        row.spawn(button(Look::Quiet))
            .with_child(text("Reset sliders", 14.0, PAPER))
            .observe(|_: On<Activate>, mut edit: EditContinents| {
                edit.apply(None, |continents| {
                    continents.settings = ContinentSettings {
                        seed: continents.settings.seed,
                        ..default()
                    };
                });
            });
    });
    page.spawn((Status, text("", 12.0, MUTED), below(6.0)));
}

fn fill_shallows_page(page: &mut ChildSpawnerCommands) {
    page.spawn((bold("SHALLOW WATER", 10.5, MUTED), below(2.0)));
    for setting in &WATER_SETTINGS {
        page.spawn(row(23.0))
            .with_children(|row| spawn_setting(row, setting));
    }
    let hint = "Water up to about this far from land is shallow, unless you paint it. \
        More variability makes the band wider in some places and narrower in others.";
    page.spawn((text(hint, 12.0, MUTED), below(6.0)));
}

/// The color of something on the map, for a `swatch`.
fn dot(terrain: Terrain) -> Option<Color> {
    Some(from_picture(color(terrain)))
}

fn from_picture([red, green, blue, _]: picture::Color) -> Color {
    Color::srgb_u8(red, green, blue)
}

fn fill_paint_page(page: &mut ChildSpawnerCommands, layer: Layer) {
    page.spawn((bold("PAINT", 10.5, MUTED), below(2.0)));
    let surface = |caption, terrain: Option<_>, surface| {
        (caption, terrain.map(color), Choice::Surface(surface))
    };
    let depth =
        |caption, terrain: Option<_>, depth| (caption, terrain.map(color), Choice::Depth(depth));
    let form =
        |caption, terrain: Option<_>, form| (caption, terrain.map(color), Choice::Form(form));
    let coating = |caption, coating| {
        let color = color_of_coating(coating);
        (caption, color, Choice::Coating(coating))
    };
    let rows = match layer {
        Layer::Surface => vec![vec![
            surface("Land", Some(Terrain::Lowland), Surface::Land),
            surface("Water", Some(Terrain::DeepWater), Surface::Water),
            surface("Restore", None, Surface::Generated),
        ]],
        Layer::Depth => vec![vec![
            depth("Shallow", Some(Terrain::ShallowWater), Depth::Shallow),
            depth("Deep", Some(Terrain::DeepWater), Depth::Deep),
            depth("Restore", None, Depth::ByDistance),
        ]],
        Layer::Form => vec![
            vec![
                form("Lowland", Some(Terrain::Lowland), Form::Lowland),
                form("Hills", Some(Terrain::Hills), Form::Hills),
                form("Mountains", Some(Terrain::Mountains), Form::Mountains),
            ],
            vec![
                form("Pass", None, Form::Pass),
                form("Restore", None, Form::Generated),
            ],
        ],
        Layer::Cover => vec![
            vec![
                coating("Grassland", Coating::Biome(Biome::Grassland)),
                coating("Desert", Coating::Biome(Biome::Desert)),
                coating("Snow", Coating::Biome(Biome::Snow)),
            ],
            vec![
                coating("Forest", Coating::Forest),
                coating("Clearing", Coating::Open),
                coating("Restore", Coating::Generated),
            ],
        ],
    };
    for choices in rows {
        page.spawn(options()).with_children(|row| {
            for (caption, color, choice) in choices {
                spawn_option(row, caption, color.map(from_picture), choice);
            }
        });
    }
    page.spawn((bold("BRUSH", 10.5, MUTED), below(7.0)));
    page.spawn(options()).with_children(|row| {
        spawn_option(row, "Round", None, Choice::Shape(Shape::Round));
        spawn_option(row, "Square", None, Choice::Shape(Shape::Square));
    });
    for setting in &BRUSH_SETTINGS {
        page.spawn(row(23.0))
            .with_children(|row| spawn_setting(row, setting));
    }
    page.spawn(below(8.0)).with_children(|row| {
        row.spawn((button(Look::Quiet), ClearButton(layer)))
            .with_child(text("Clear all", 14.0, PAPER))
            .observe(move |_: On<Activate>, mut commands: Commands| {
                commands.trigger(ClearPaint(layer));
            });
    });
    let hint = match layer {
        Layer::Surface => {
            "Drag to paint, right-drag to move the map. \
            Restore brings back what was generated there."
        }
        Layer::Depth => {
            "Drag to paint, right-drag to move the map. Land stays as it is. \
            Restore brings back the depth that comes from the distance."
        }
        Layer::Form => {
            "Drag to paint on land, right-drag to move the map. The ground takes shape when you \
            let go. Passes only cut through mountains. Restore brings back what was generated."
        }
        Layer::Cover => {
            "Drag to paint on land, right-drag to move the map. Forests stay when you paint \
            grassland or snow below them. Restore brings back what was generated."
        }
    };
    page.spawn((text(hint, 12.0, MUTED), below(6.0)));
}

fn spawn_setting<R: Resource>(row: &mut ChildSpawnerCommands, setting: &'static Setting<R>) {
    let wide = |width: f32| Node {
        width: px(width),
        flex_shrink: 0.0,
        ..default()
    };
    let (step, decimals) = match setting.unit {
        Count | Pixels => (1.0, 0),
        Share | Width => (0.01, 2),
    };
    let place = |value| setting.unit.place_of(value);
    let range = SliderRange::new(place(setting.min), place(setting.max));
    row.spawn((text(setting.label, 13.0, PAPER), wide(106.0)));
    row.spawn(slider(range, step, decimals, For(setting)));
    row.spawn((
        Readout,
        For(setting),
        text("", 13.0, MUTED),
        TextLayout::justify(Justify::Right),
        wide(42.0),
    ));
}

fn random_seed() -> u32 {
    // Every `RandomState` hashes differently, even when there is nothing to hash.
    (RandomState::new().hash_one(()) % SEEDS) as u32
}

fn on_choice(
    activate: On<Activate>,
    buttons: Query<&Choice>,
    mut menus: ResMut<Menus>,
    mut brush: ResMut<Brush>,
    (mut river_tools, mut deposit_tools): (ResMut<RiverTools>, ResMut<DepositTools>),
    (mut outlook, mut markers, mut region_view): (
        ResMut<Outlook>,
        ResMut<Markers>,
        ResMut<RegionView>,
    ),
    mut edit: EditGround,
) {
    let Ok(choice) = buttons.get(activate.event_target()) else {
        return;
    };
    match *choice {
        Choice::Menu(menu) => menus.open = (menus.open != Some(menu)).then_some(menu),
        Choice::Page(page) => menus.page = page,
        Choice::Surface(surface) => brush.surface = surface,
        Choice::Depth(depth) => brush.depth = depth,
        Choice::Form(form) => brush.form = form,
        Choice::Coating(coating) => brush.coating = coating,
        Choice::Cold(cold) => edit.climate(None, |climate| climate.settings.cold = cold),
        Choice::Wind(wind) => edit.climate(None, |climate| climate.settings.wind = wind),
        Choice::Tool(tool) => river_tools.tool = tool,
        Choice::DepositTool(tool) => deposit_tools.tool = tool,
        Choice::Amount(amount) => deposit_tools.amount = amount,
        Choice::Markers(are_shown) => markers.are_shown = are_shown,
        Choice::Borders(are_shown) => region_view.has_borders = are_shown,
        Choice::Shape(shape) => brush.shape = shape,
        Choice::Tilts(tilts) => outlook.tilts = tilts,
    }
}

fn light_choices(
    chosen: Chosen,
    buttons: Query<(Entity, &Choice, Has<Lit>)>,
    mut commands: Commands,
) {
    for (button, choice, lit) in &buttons {
        match (chosen.has(*choice), lit) {
            (true, false) => _ = commands.entity(button).insert(Lit),
            (false, true) => _ = commands.entity(button).remove::<Lit>(),
            _ => {}
        }
    }
}

/// Shows the menu and the page that are open, and hides the others.
fn show_parts(
    chosen: Chosen,
    mut parts: Query<(Entity, &ShownFor, &mut Node, &mut Visibility)>,
    parents: Query<&ChildOf>,
    mut focus: ResMut<InputFocus>,
) {
    for (part, ShownFor(choice), mut node, mut visibility) in &mut parts {
        if chosen.has(*choice) {
            node.display = Display::Flex;
            *visibility = Visibility::Inherited;
        } else {
            node.display = Display::None;
            // The Tab key only skips what is invisible.
            *visibility = Visibility::Hidden;
            // The keyboard would still act on a widget that has just disappeared.
            let is_inside = |widget| parents.iter_ancestors(widget).any(|parent| parent == part);
            if focus.get().is_some_and(is_inside) {
                focus.clear();
            }
        }
    }
}

/// The mouse paints for as long as the options for painting are on the screen, and the same goes
/// for the tools for rivers and deposits. Regions only have colors while their menu is open.
fn choose_what_clicks_do(
    menus: Res<Menus>,
    mut brush: ResMut<Brush>,
    mut river_tools: ResMut<RiverTools>,
    mut deposit_tools: ResMut<DepositTools>,
    mut region_view: ResMut<RegionView>,
) {
    region_view.has_colors = menus.open == Some(Menu::Regions);
    let is_by_hand = menus.page == Page::ByHand;
    let layer = match menus.open {
        Some(Menu::Land) => Some(Layer::Surface),
        Some(Menu::Mountains) => Some(Layer::Form),
        Some(Menu::Climate) => Some(Layer::Cover),
        Some(Menu::Water) => Some(Layer::Depth),
        Some(Menu::Map | Menu::Rivers | Menu::Resources | Menu::Regions | Menu::View) | None => {
            None
        }
    };
    brush.active = layer.is_some() && is_by_hand;
    if let Some(layer) = layer {
        brush.layer = layer;
    }
    river_tools.active = menus.open == Some(Menu::Rivers) && is_by_hand;
    deposit_tools.active = menus.open == Some(Menu::Resources) && is_by_hand;
}

/// The fields for the size of a new map.
#[derive(SystemParam)]
struct SizeFields<'w, 's> {
    width: Single<'w, 's, &'static EditableText, With<WidthField>>,
    height: Single<'w, 's, &'static EditableText, With<HeightField>>,
}

impl SizeFields<'_, '_> {
    /// The size in the fields, if a map can have it.
    fn size(&self) -> Option<UVec2> {
        let side = |field| number_in(field).filter(|side| MAP_SIDE.contains(side));
        Some(UVec2::new(side(&self.width)?, side(&self.height)?))
    }
}

fn create_map_on_enter(
    key: On<FocusedInput<KeyboardInput>>,
    fields: SizeFields,
    mut commands: Commands,
) {
    let is_enter = matches!(key.input.key_code, KeyCode::Enter | KeyCode::NumpadEnter);
    if is_enter
        && key.input.state == ButtonState::Pressed
        && !key.input.repeat
        && let Some(size) = fields.size()
    {
        commands.trigger(CreateMap { size });
    }
}

/// Only lets the user create maps of a possible size.
fn check_size(
    fields: SizeFields,
    button: Single<(Entity, Has<InteractionDisabled>), With<CreateButton>>,
    mut hint: Single<&mut TextColor, With<SizeHint>>,
    mut commands: Commands,
) {
    let possible = fields.size().is_some();
    enable(&mut commands, *button, possible);
    hint.set_if_neq(TextColor(if possible { MUTED } else { WARNING }));
}

fn check_directions(
    history: Res<History>,
    buttons: Query<(Entity, &Direction, Has<InteractionDisabled>)>,
    mut commands: Commands,
) {
    for (button, direction, disabled) in &buttons {
        let possible = history.can_go(*direction);
        enable(&mut commands, (button, disabled), possible);
    }
}

fn check_clear(
    map: Res<WorldMap>,
    buttons: Query<(Entity, &ClearButton, Has<InteractionDisabled>)>,
    mut commands: Commands,
) {
    for (button, ClearButton(layer), disabled) in &buttons {
        enable(&mut commands, (button, disabled), map.is_painted(*layer));
    }
}

fn check_clear_by_hand<R: DoneByHand>(
    done: Res<R>,
    button: Single<(Entity, Has<InteractionDisabled>), With<ClearByHand<R>>>,
    mut commands: Commands,
) {
    enable(&mut commands, *button, done.has_any());
}

fn check_remove_regions(
    regions: Res<Regions>,
    button: Single<(Entity, Has<InteractionDisabled>), With<RemoveRegions>>,
    mut commands: Commands,
) {
    enable(&mut commands, *button, regions.added);
}

fn check_file_actions(
    map: Option<Res<WorldMap>>,
    file: Res<MapFile>,
    history: Res<History>,
    buttons: Query<(Entity, &Performs, Has<InteractionDisabled>)>,
    mut commands: Commands,
) {
    for (button, Performs(action), disabled) in &buttons {
        let possible = match action {
            FileAction::Open => true,
            FileAction::Save => map.is_some() && !file.is_up_to_date(&history),
            FileAction::SaveAs => map.is_some(),
        };
        enable(&mut commands, (button, disabled), possible);
    }
}

fn show_file_status(
    map: Option<Res<WorldMap>>,
    file: Res<MapFile>,
    history: Res<History>,
    mut status: Single<(&mut Text, &mut TextColor), With<FileStatus>>,
) {
    let message = match (file.problem(), map, file.name()) {
        (Some(problem), ..) => problem.into(),
        (None, None, _) => "Create a map, or open one that you saved.".into(),
        (None, Some(_), Some(name)) if file.is_up_to_date(&history) => {
            format!("Saved as {name}.")
        }
        (None, Some(_), _) => file.whats_unsaved(),
    };
    let color = if file.problem().is_some() {
        WARNING
    } else {
        MUTED
    };
    status.0.set_if_neq(Text(message));
    status.1.set_if_neq(TextColor(color));
}

/// Opens the menu that says what went wrong, because the shortcuts work without it.
fn show_file_problem(file: Res<MapFile>, mut menus: ResMut<Menus>) {
    if file.problem().is_some() && menus.open != Some(Menu::Map) {
        menus.open = Some(Menu::Map);
    }
}

/// Enables or disables a button, given together with whether it is disabled now.
fn enable(commands: &mut Commands, (button, disabled): (Entity, bool), enabled: bool) {
    if enabled && disabled {
        commands.entity(button).remove::<InteractionDisabled>();
    } else if !enabled && !disabled {
        commands.entity(button).insert(InteractionDisabled);
    }
}

fn on_map_opened(
    opened: On<MapOpened>,
    mut fields: Query<(&mut EditableText, Has<WidthField>), SizeField>,
    buttons: Query<Entity, (With<Choice>, With<InteractionDisabled>)>,
    mut caption: Single<&mut Text, With<CreateCaption>>,
    mut menus: ResMut<Menus>,
    mut commands: Commands,
) {
    for button in &buttons {
        commands.entity(button).remove::<InteractionDisabled>();
    }
    // An opened map can have another size than the one in the fields.
    for (mut field, is_width) in &mut fields {
        let side = if is_width {
            opened.size.x
        } else {
            opened.size.y
        };
        show_number(&mut field, side);
    }
    caption.0 = "Replace map".into();
    menus.open = None;
}

type SizeField = Or<(With<WidthField>, With<HeightField>)>;

/// Puts a number in a field, unless it is already there.
fn show_number(field: &mut EditableText, number: u32) {
    if number_in(field) != Some(number) {
        field.clear();
        field.queue_edit(TextEdit::Insert(number.to_string().into()));
    }
}

fn on_seed_typed(
    change: On<TextEditChange>,
    fields: Query<&EditableText, With<SeedField>>,
    focus: Res<InputFocus>,
    mut edit: EditContinents,
) {
    let field = change.event_target();
    // `show_seed` changes the text as well, but only while nobody is typing there.
    if focus.get() == Some(field)
        && let Ok(text) = fields.get(field)
        && let Some(seed) = number_in(text)
    {
        edit.apply(Some(field), |continents| continents.settings.seed = seed);
    }
}

/// Keeps the seed up to date in its field, except while the user is typing there.
fn show_seed(
    continents: Res<Continents>,
    focus: Res<InputFocus>,
    field: Single<(Entity, &mut EditableText), With<SeedField>>,
) {
    let (entity, mut field) = field.into_inner();
    if focus.get() != Some(entity) {
        show_number(&mut field, continents.settings.seed);
    }
}

fn on_continents_slider_moved(
    change: On<ValueChange<f32>>,
    sliders: Query<&For<Continents>>,
    mut edit: EditContinents,
) {
    if let Ok(For(setting)) = sliders.get(change.source) {
        edit.apply(Some(change.source), |continents| {
            (setting.set)(continents, change.value);
        });
    }
}

fn on_mountains_slider_moved(
    change: On<ValueChange<f32>>,
    sliders: Query<&For<Mountains>>,
    mut edit: EditGround,
) {
    if let Ok(For(setting)) = sliders.get(change.source) {
        edit.mountains(Some(change.source), |mountains| {
            (setting.set)(mountains, change.value);
        });
    }
}

fn on_rivers_slider_moved(
    change: On<ValueChange<f32>>,
    sliders: Query<&For<Rivers>>,
    mut edit: EditGround,
) {
    if let Ok(For(setting)) = sliders.get(change.source) {
        edit.rivers(Some(change.source), |rivers| {
            (setting.set)(rivers, change.value);
        });
    }
}

fn on_climate_slider_moved(
    change: On<ValueChange<f32>>,
    sliders: Query<&For<Climate>>,
    mut edit: EditGround,
) {
    if let Ok(For(setting)) = sliders.get(change.source) {
        edit.climate(Some(change.source), |climate| {
            (setting.set)(climate, change.value);
        });
    }
}

fn on_deposits_slider_moved(
    change: On<ValueChange<f32>>,
    sliders: Query<&For<Deposits>>,
    mut edit: EditGround,
) {
    if let Ok(For(setting)) = sliders.get(change.source) {
        edit.deposits(Some(change.source), |deposits| {
            (setting.set)(deposits, change.value);
        });
    }
}

fn on_water_slider_moved(
    change: On<ValueChange<f32>>,
    sliders: Query<&For<Water>>,
    mut edit: EditWater,
) {
    if let Ok(For(setting)) = sliders.get(change.source) {
        edit.apply(change.source, |water| (setting.set)(water, change.value));
    }
}

fn on_regions_slider_moved(
    change: On<ValueChange<f32>>,
    sliders: Query<&For<Regions>>,
    mut edit: EditRegions,
) {
    if let Ok(For(setting)) = sliders.get(change.source) {
        edit.apply(Some(change.source), |regions| {
            (setting.set)(regions, change.value);
        });
    }
}

/// What a tool is like isn't part of the map, so there is nothing to undo.
fn on_tool_slider_moved<R: Resource<Mutability = Mutable>>(
    change: On<ValueChange<f32>>,
    sliders: Query<&For<R>>,
    mut tool: ResMut<R>,
) {
    if let Ok(For(setting)) = sliders.get(change.source)
        && change.value != setting.unit.place_of((setting.get)(&tool))
    {
        (setting.set)(&mut tool, change.value);
    }
}

/// Moves the sliders to where the settings are.
fn show_settings<R: Resource>(
    resource: Res<R>,
    sliders: Query<(Entity, &For<R>), With<SliderValue>>,
    mut fills: Query<(&For<R>, &mut Node), (With<Fill>, Without<SliderThumb>)>,
    mut thumbs: Query<(&For<R>, &mut Node), With<SliderThumb>>,
    mut readouts: Query<(&For<R>, &mut Text), With<Readout>>,
    mut commands: Commands,
) {
    let value = |setting: &Setting<R>| (setting.get)(&resource);
    let place = |setting: &Setting<R>| setting.unit.place_of(value(setting));
    let position = |setting: &Setting<R>| {
        let [first, last] = [setting.min, setting.max].map(|end| setting.unit.place_of(end));
        percent(100.0 * (place(setting) - first) / (last - first))
    };
    for (slider, For(setting)) in &sliders {
        commands.entity(slider).insert(SliderValue(place(setting)));
    }
    for (For(setting), mut fill) in &mut fills {
        fill.width = position(setting);
    }
    for (For(setting), mut thumb) in &mut thumbs {
        thumb.left = position(setting);
    }
    for (For(setting), mut readout) in &mut readouts {
        readout.0 = match setting.unit {
            Count => format!("{:.0}", value(setting)),
            Pixels => format!("{:.0} px", value(setting)),
            Width if value(setting) < 0.0995 => format!("{:.1}%", 100.0 * value(setting)),
            Share | Width => format!("{:.0}%", 100.0 * value(setting)),
        };
    }
}

/// The buttons first add something, and then replace it.
fn show_add_captions(
    continents: Res<Continents>,
    mountains: Res<Mountains>,
    rivers: Res<Rivers>,
    climate: Res<Climate>,
    deposits: Res<Deposits>,
    regions: Res<Regions>,
    mut captions: ParamSet<(
        Single<&mut Text, With<AddCaption>>,
        Single<&mut Text, With<AddMountainsCaption>>,
        Single<&mut Text, With<AddRiversCaption>>,
        Single<&mut Text, With<AddClimateCaption>>,
        Single<&mut Text, With<AddDepositsCaption>>,
        Single<&mut Text, With<AddRegionsCaption>>,
    )>,
) {
    let verb = |added| if added { "New" } else { "Add" };
    let caption = |added, what| Text(format!("{} {what}", verb(added)));
    let for_continents = caption(continents.added, "continents");
    captions.p0().set_if_neq(for_continents);
    let for_mountains = caption(mountains.added, "mountains");
    captions.p1().set_if_neq(for_mountains);
    let for_rivers = caption(rivers.added, "rivers");
    captions.p2().set_if_neq(for_rivers);
    let for_climate = caption(climate.added, "climate");
    captions.p3().set_if_neq(for_climate);
    let for_deposits = caption(deposits.added, "resources");
    captions.p4().set_if_neq(for_deposits);
    let for_regions = caption(regions.added, "regions");
    captions.p5().set_if_neq(for_regions);
}

fn show_status(
    work: Res<Work>,
    ground: Res<GroundWork>,
    mut status: Single<&mut Text, With<Status>>,
) {
    let message = if work.is_slow() {
        "Working...".into()
    } else if let Some(progress) = ground.raising() {
        raising(progress)
    } else if let Some(facts) = work.facts() {
        let islands = count(facts.islands, "island", "islands");
        format!(
            "The continents cover {:.0}% of the map, with {islands}",
            100.0 * facts.land
        )
    } else {
        "The map has no continents yet".into()
    };
    status.set_if_neq(Text(message));
}

/// A number of things in words.
fn count(number: usize, one: &str, several: &str) -> String {
    match number {
        0 => format!("no {several}"),
        1 => format!("1 {one}"),
        _ => format!("{number} {several}"),
    }
}

fn raising(progress: f32) -> String {
    format!("Raising mountains... {:.0}%", 100.0 * progress)
}

fn show_mountain_status(
    mountains: Res<Mountains>,
    work: Res<GroundWork>,
    mut status: Single<&mut Text, With<MountainStatus>>,
) {
    let raised = work.ground().raised.as_ref();
    let message = match (work.raising(), work.land_facts()) {
        (Some(progress), _) => raising(progress),
        (None, None) if mountains.added => raising(0.0),
        (None, None) => "All land is flat so far.".into(),
        (None, Some(facts)) => {
            let percent = |share: f32| (100.0 * share).round();
            let (open, hills) = (percent(facts.lowlands + facts.hills), percent(facts.hills));
            if open + percent(facts.mountains) == 0.0 {
                "There is no land yet.".into()
            } else {
                let mut message = format!(
                    "Open land: {open}% ({}% lowland, {hills}% hills)\nMountains: {}%",
                    open - hills,
                    percent(facts.mountains),
                );
                if let Some(raised) = raised {
                    // Nobody has counted them again after the user painted.
                    if work.ground().molded.is_none() {
                        message += &format!(", with {}", count(facts.passes, "pass", "passes"));
                    }
                    let wanted = raised.settings.mountains;
                    if wanted - raised.facts.mountains > MISSING_MOUNTAINS {
                        message += "\nThere is no room for more with these settings.";
                    }
                }
                message
            }
        }
    };
    status.set_if_neq(Text(message));
}

fn show_river_status(
    rivers: Res<Rivers>,
    work: Res<GroundWork>,
    mut status: Single<&mut Text, With<RiverStatus>>,
) {
    let laying = |progress: f32| format!("Laying rivers... {:.0}%", 100.0 * progress);
    let message = match (work.laying(), work.river_facts()) {
        (Some(progress), _) => laying(progress),
        (None, None) if rivers.are_wanted() => laying(0.0),
        (None, None) => "The map has no lakes or rivers yet.".into(),
        (None, Some(facts)) => {
            let mut message = format!(
                "To the sea: {}, with {}\nOn their way: {}",
                count(facts.rivers, "river", "rivers"),
                count(facts.tributaries, "tributary", "tributaries"),
                count(facts.lakes, "lake", "lakes"),
            );
            if facts.missing_lakes > 0 {
                message += "\nThere is no room for more lakes.";
            }
            message
        }
    };
    status.set_if_neq(Text(message));
}

/// Painting changes this right away, and so do new mountains and rivers.
fn show_climate_status(
    map: Res<WorldMap>,
    work: Res<GroundWork>,
    mut changes: MessageReader<MapChanged>,
    mut shares: Local<Option<Shares>>,
    mut status: Single<&mut Text, With<ClimateStatus>>,
) {
    if changes.read().count() > 0 {
        *shares = Shares::of(&map);
    }
    let percent = |share: f32| (100.0 * share).round();
    let message = match (work.growing(), *shares) {
        (Some(progress), _) => format!("Growing forests... {:.0}%", percent(progress)),
        (None, None) => "There is no land yet.".into(),
        (None, Some(shares)) => {
            let (deserts, snow) = (percent(shares.deserts), percent(shares.snow));
            format!(
                "Grassland: {}%, deserts: {deserts}%, snow: {snow}%\nForests: {}%",
                100.0 - deserts - snow,
                percent(shares.forests),
            )
        }
    };
    status.set_if_neq(Text(message));
}

/// Counts what is on the map now, with everything that was done by hand.
fn show_deposit_status(
    map: Res<WorldMap>,
    deposits: Res<Deposits>,
    work: Res<GroundWork>,
    mut status: Single<&mut Text, With<DepositStatus>>,
) {
    let mut counts = Mineral::ALL.map(|_| 0);
    for deposit in map.deposits() {
        counts[deposit.mineral as usize] += 1;
    }
    let message = if counts == [0; Mineral::ALL.len()] {
        "The map has no resources yet.".into()
    } else {
        let count = |mineral| format!("{}: {}", name_of(mineral), counts[mineral as usize]);
        let mut message = Mineral::ALL.map(count).join(", ");
        // There can only be too few of those that nobody has placed by hand.
        let is_missing = |mineral: &Mineral| {
            let found = work.found().iter();
            let found = found.filter(|deposit| deposit.mineral == *mineral).count();
            found < deposits.settings.number_of(*mineral) as usize
        };
        if deposits.added && !work.is_busy() && Mineral::ALL.iter().any(is_missing) {
            message += "\nThere is no room for more.";
        }
        message
    };
    status.set_if_neq(Text(message));
}

fn show_region_status(
    regions: Res<Regions>,
    work: Res<RegionWork>,
    mut status: Single<&mut Text, With<RegionStatus>>,
) {
    let all: usize = RegionKind::ALL.map(|kind| work.count(kind)).iter().sum();
    let message = match work.progress() {
        Some(progress) => format!("DIVIDING THE MAP... {:.0}%", 100.0 * progress),
        None if regions.added => count(all, "REGION", "REGIONS"),
        None => "NO REGIONS YET".into(),
    };
    status.set_if_neq(Text(message));
}

fn show_region_counts(work: Res<RegionWork>, mut texts: Query<(&RegionCount, &mut Text)>) {
    for (&RegionCount(kind), mut text) in &mut texts {
        let name = match kind {
            RegionKind::DeepWater => "Deep water",
            RegionKind::ShallowWater => "Shallow water",
            RegionKind::Mountains => "Mountains",
            RegionKind::Land => "Land",
        };
        text.set_if_neq(Text(format!("{name}: {}", work.count(kind))));
    }
}
