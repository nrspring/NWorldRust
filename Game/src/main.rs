//! NWorld, the game. It loads the map and lets you fly over it, and puts countries, people and cities
//! on it. Roads and units will be laid over the map from here too; none of that belongs to
//! `nworld-map`.

mod advance_popup;
mod alerts;
mod army;
mod army_popup;
mod arrival;
mod formation;
mod name_box;
mod idle_units;
mod turns;
mod combat;
mod upkeep;
mod upkeep_popup;
mod autosave;
mod battle;
mod bridge;
mod bridge_tool;
mod claim_prompt;
mod train_prompt;
mod join_prompt;
mod destroy_tool;
mod connection;
mod costs;
mod gatherer;
mod gatherer_popup;
mod gatherer_tool;
mod ship;
mod ship_popup;
mod ship_view;
mod barracks;
mod barracks_popup;
mod barracks_tool;
mod barracks_view;
mod fort;
mod fort_popup;
mod fort_tool;
mod fort_view;
mod shipyard;
mod shipyard_popup;
mod shipyard_tool;
mod shipyard_view;
mod gatherer_view;
mod bridge_view;
mod calendar;
mod camera;
mod city;
mod city_layout;
mod city_mesh;
mod city_popup;
mod city_pick;
mod city_view;
mod color_picker;
mod country;
mod country_dropdown;
mod country_menu;
mod day;
mod failure;
mod format;
mod ground;
mod hud;
mod ids;
mod mend_ui;
mod militia;
mod militia_popup;
mod movement;
mod movement_mesh;
mod movement_view;
mod militia_view;
mod newsreel;
mod occupant;
mod resource_hover;
mod transfer;
mod transport;
mod treasury;
mod options;
mod path;
mod path_tool;
mod path_view;
mod miniatures;
mod model;
mod pieces;
mod overlays;
mod greyscale;
mod people_dropdown;
mod population_view;
mod person;
mod person_popup;
mod person_view;
mod placement;
mod popup;
mod radial_tip;
mod region_bar;
mod region_labels;
mod region_name;
mod lake_name;
mod place;
mod river_name;
mod rules;
mod rgb;
mod saves;
#[cfg(test)]
mod test_support;
mod text;
mod unit_bubbles;
mod unit_icons;
mod unit_regions;
mod walk;
mod title_type;
mod toolbar;

use std::path::{Path, PathBuf};

use macroquad::prelude::*;
use nworld_map::region_map::RegionMap;
use nworld_map::regions::RegionId;
use nworld_map::storage;
use nworld_map::water_bodies::WaterBodies;
use nworld_map::world::{World, CELL_SIZE};
use nworld_view::style::{Style, Weight};
use nworld_view::{mouse_ray, pick_terrain, MapView};

use advance_popup::AdvancePopup;
use alerts::{AlertTarget, AlertsUi};
use idle_units::IdleUnitsUi;
use autosave::Autosave;
use camera::GameCamera;
use city_popup::CityPopup;
use battle::{BattleMap, BattlePanel};
use city_view::CityRenderer;
use day::DaySave;
use country_dropdown::{CountryDropdown, Pick};
use country_menu::CountryMenu;
use treasury::Treasury;
use options::{Options, OptionsUi};
use bridge_tool::BridgeTool;
use claim_prompt::ClaimPrompt;
use train_prompt::TrainPrompt;
use join_prompt::JoinPrompt;
use region_bar::RegionBar;
use destroy_tool::DestroyTool;
use gatherer::GathererKind;
use gatherer_popup::GathererPopup;
use militia_popup::MilitiaPopup;
use army_popup::ArmyPopup;
use name_box::{At, NameBox, Subject};
use movement_view::MovementView;
use people_dropdown::{PeopleDropdown, PeoplePick};
use person_popup::PersonPopup;
use walk::Walks;
use gatherer_tool::GathererTool;
use ship_popup::ShipPopup;
use upkeep_popup::UpkeepPopup;
use barracks_popup::BarracksPopup;
use barracks::BarracksKind;
use barracks_tool::BarracksTool;
use fort_popup::FortPopup;
use fort_tool::FortTool;
use shipyard::ShipyardKind;
use shipyard_popup::ShipyardPopup;
use shipyard_tool::ShipyardTool;
use bridge_view::BridgeRenderer;
use path::Kind;
use path_tool::{PathTool, Scene};
use path_view::PathRenderer;
use overlays::OverlaysUi;
use placement::ClickTracker;
use popup::Popup;
use rgb::Rgb;
use saves::Saves;
use toolbar::{Menu, Toolbar};

/// How far from a new city the camera flies to look at it, in meters.
const NEW_CITY_VIEW_DISTANCE: f32 = 190.0;
/// How far from a region the camera is taken to look at it, in meters.
const REGION_VIEW_DISTANCE: f32 = 350.0;
/// How soon after one click on a region the next makes a double click, in seconds, and how far the mouse may have moved, in pixels.
const DOUBLE_CLICK_SECONDS: f64 = 0.4;
const DOUBLE_CLICK_PIXELS: f32 = 6.0;

/// Where the game keeps its files, outside the repository: the maps under `Assets` and the saved
/// game under `Saves`.
const DATA_DIR: &str = r"C:\Users\nrspring\OneDrive\Secure\Projects\NWorld";

/// The map a new game is played on, made with the world editor, relative to the data folder.
const MAP_FILE: &str = "Assets/map.nworld";

const WINDOW_TITLE: &str = "NWorld";

/// Maximizes the window, which is opened at a size, since the window settings can't ask for it to be maximized. It is
/// found by its title.
#[cfg(windows)]
fn maximize_window() {
    unsafe extern "system" {
        fn FindWindowW(class: *const u16, title: *const u16) -> *mut std::ffi::c_void;
        fn ShowWindow(window: *mut std::ffi::c_void, command: i32) -> i32;
    }
    const SW_MAXIMIZE: i32 = 3;
    let title: Vec<u16> = WINDOW_TITLE.encode_utf16().chain(Some(0)).collect();
    // SAFETY: both are plain Win32 calls, and the title is null-terminated and outlives the call.
    unsafe {
        let window = FindWindowW(std::ptr::null(), title.as_ptr());
        if !window.is_null() {
            ShowWindow(window, SW_MAXIMIZE);
        }
    }
}

#[cfg(not(windows))]
fn maximize_window() {}

fn window_conf() -> macroquad::conf::Conf {
    macroquad::conf::Conf {
        miniquad_conf: macroquad::miniquad::conf::Conf {
            window_title: WINDOW_TITLE.to_owned(),
            window_width: 1600,
            window_height: 900,
            // An ordinary bordered window, so it can be minimized, maximized and resized.
            window_resizable: true,
            sample_count: 4,
            ..Default::default()
        },
        // Batches share u16 indices, so a draw call must stay under 65536 vertices.
        draw_call_vertex_capacity: 65_000,
        draw_call_index_capacity: 240_000,
        ..Default::default()
    }
}

fn load_world(path: &Path) -> Result<World, String> {
    let saved = storage::load(path).map_err(|e| format!("Couldn't load {}: {e}", path.display()))?;
    World::from_saved(saved)
}

/// The game as it is at startup.
struct Started {
    world: World,
    saves: Saves,
    /// The current day.
    day: DaySave,
}

/// Opens the saved game, starting a new one if there isn't one, and loads the map it is played on.
/// A map file can be given as the first argument to look at instead.
fn start() -> Result<Started, String> {
    let root = Path::new(DATA_DIR);
    let saves = Saves::new(root);
    let opened = saves.open(MAP_FILE)?;
    if opened.new_game {
        eprintln!("Started a new game on day {}.", opened.day.date);
    }
    let path = std::env::args_os().nth(1).map(PathBuf::from).unwrap_or_else(|| root.join(&opened.day.map));
    let world = load_world(&path)?;
    Ok(Started { world, saves, day: opened.day })
}

/// Something the game has to ask the player for before play can begin.
enum Asking {
    Country,
    Person,
    /// The name of a newborn.
    Child(ids::PersonId),
}

impl Asking {
    /// What is missing from `day`, if anything: first a country, then a first person to belong to it, and after that the name of
    /// any child born who has none, one at a time.
    fn of(day: &DaySave) -> Option<Self> {
        if day.countries.is_empty() {
            Some(Self::Country)
        } else if day.people.is_empty() && day.title_types.is_empty() {
            // (There are kinds of title once there has been a person, who may since have died.)
            Some(Self::Person)
        } else {
            day.unnamed_child().map(|child| Self::Child(child.id))
        }
    }

    fn popup(&self, day: &DaySave) -> Popup {
        match self {
            Self::Country => Popup::country(),
            // The person belongs to the player's country.
            Self::Person => Popup::person(day.player_country().map_or("your country", |c| c.name.as_str()), day.title_types.iter().map(|t| t.name.clone()).collect()),
            Self::Child(id) => {
                let child = day.person(*id);
                let parent = child.and_then(|c| c.unnamed_child_of.as_deref()).unwrap_or("Someone");
                Popup::child(parent, child.and_then(|c| c.country).map(|country| day.country_name(country)))
            }
        }
    }

    /// Adds what was typed in the popup to `day`.
    fn answer(&self, day: &mut DaySave, typed: &[String]) -> Result<(), String> {
        match self {
            Self::Country => day.found_country(&typed[0]),
            Self::Person => day.found_person(&typed[0], &typed[1], &typed[2]),
            Self::Child(id) => day.name_child(*id, &typed[0]),
        }
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    maximize_window();
    let style = Style::load();
    let Started { world, saves, mut day } = match start() {
        Ok(started) => started,
        Err(message) => {
            eprintln!("{message}");
            show_error(&style, &message).await;
            return;
        }
    };

    // Where the regions are and how they meet, for the paths.
    let region_map = RegionMap::build(&world);
    // The regions with what each kind of gatherer gathers in them, which is where it can go.
    let deposits = gatherer::Deposits::of(&world);
    let water_bodies = WaterBodies::build(&world);
    let mut camera = GameCamera::new(&world);
    let mut view = MapView::new(&world, camera.camera(&world).position);
    let mut time = 0.0f32;
    // The popup for what the game is asking for, while it is.
    let mut asking: Option<(Asking, Popup)> = None;
    let mut cities = CityRenderer::new();
    // The battle map of a contested region, while it is up, those that were left and may be taken up again, and the panel that
    // lists the regions there are to open.
    let mut battle_map: Option<BattleMap> = None;
    let mut battles_left: Vec<BattleMap> = Vec::new();
    let mut battle_panel = BattlePanel::default();
    let mut clicks = ClickTracker::default();
    // The popup for the name of the city being founded, and where it is going.
    let mut naming_city: Option<(Vec2, Popup)> = None;
    // The city that the people for a new city are being taken from, while the player chooses where it goes.
    let mut settling_from: Option<ids::CityId> = None;
    // The person being put on the map by a click, and why the last click couldn't be kept.
    let mut placing_person: Option<ids::PersonId> = None;
    let mut placing_error: Option<String> = None;
    // The popup for the name of the region that was clicked while the region names are showing, and its number.
    let mut naming_region: Option<(u16, RegionBar)> = None;
    // When and where the mouse last clicked a region, to tell a double click.
    let mut region_click: Option<(f64, Vec2)> = None;
    // The popup for a note to add to the newsreel.
    let mut noting: Option<Popup> = None;
    // The popup for another person to introduce to the country played, while it is up.
    let mut introducing: Option<Popup> = None;
    // The treasury of the country played, which is also where it sends money and resources to another.
    let mut treasury = Treasury::default();
    // The question of whether to claim a region that something was just placed in.
    let mut claim_prompt = ClaimPrompt::default();
    let mut train_prompt = TrainPrompt::default();
    let mut join_prompt = JoinPrompt::default();
    // Questions to ask because a unit has come up next to an army or a training building, one at a time as the screen is free.
    let mut arrival_asks: Vec<arrival::Ask> = Vec::new();
    let mut options = Options::default();
    let mut options_ui = OptionsUi::default();
    let mut overlays_ui = OverlaysUi::default();
    // The Travel and Buildings menus of tools.
    let mut toolbar = Toolbar::default();
    let mut alerts_ui = AlertsUi::default();
    let mut idle_units_ui = IdleUnitsUi::default();
    // What failed when the last day ended, which the alerts report. Not saved: a game opened again has none.
    let mut day_failures: Vec<failure::Thing> = Vec::new();
    let mut newsreel_panel = hud::NewsreelPanel::default();
    let mut path_tool = PathTool::new(Kind::Path);
    let mut paths = PathRenderer::new(Kind::Path);
    let mut road_tool = PathTool::new(Kind::Road);
    let mut roads = PathRenderer::new(Kind::Road);
    let mut bridge_tool = BridgeTool::default();
    let mut destroy_tool = DestroyTool::default();
    // The tool for each kind of gatherer, in the order of the kinds.
    let mut gatherer_tools = GathererKind::BUILDABLE.map(GathererTool::new);
    let mut shipyard_tools = ShipyardKind::BUILDABLE.map(ShipyardTool::new);
    let mut barracks_tools = BarracksKind::ALL.map(BarracksTool::new);
    let mut barracks_popup = BarracksPopup::default();
    let mut fort_tool = FortTool::default();
    let mut fort_popup = FortPopup::default();
    let mut bridges = BridgeRenderer::default();
    // The popup that asks whether to end the day.
    let mut advance_popup = AdvancePopup::default();
    let mut country_menu = CountryMenu::default();
    let mut country_dropdown = CountryDropdown::default();
    let mut people_dropdown = PeopleDropdown::default();
    // The popup for the city that was clicked.
    let mut city_popup = CityPopup::default();
    // The popup for the gatherer that was clicked.
    let mut gatherer_popup = GathererPopup::default();
    let mut shipyard_popup = ShipyardPopup::default();
    // The popup for the militia that was clicked.
    let mut militia_popup = MilitiaPopup::default();
    let mut army_popup = ArmyPopup::default();
    // The textbox over the name of whatever is being renamed.
    let mut renaming: Option<NameBox> = None;
    // The popup for a person's name and title, while they are being edited.
    let mut editing_person: Option<(ids::PersonId, Popup)> = None;
    // The militia that was clicked, which shows where it can go, and why the last move couldn't be made.
    let mut selected_militia: Option<ids::MilitiaId> = None;
    // The popup for the ship that was clicked, the popup for a new name for a ship, and the ship that was clicked, which shows where it
    // can go. (Only one militia or ship is selected at a time.)
    let mut ship_popup = ShipPopup::default();
    let mut upkeep_popup = UpkeepPopup::default();
    let mut selected_ship: Option<ids::ShipId> = None;
    let mut selected_person: Option<ids::PersonId> = None;
    let mut person_popup = PersonPopup::default();
    let mut movement_view = MovementView::default();
    let mut move_error: Option<String> = None;
    // The militia that are walking to where they were moved, which is only for showing.
    let mut walks = Walks::default();
    // The owned regions the map is showing, as (region, color), to know when they change.
    let mut shown_owners: Vec<(u16, Rgb)> = Vec::new();
    // The regions glowing now, which is the ones with units in them while the mouse is on Units in the footer (as of the last frame),
    // and which is only uploaded when it changes.
    let mut glowing: Vec<(u16, [u8; 3])> = Vec::new();
    let mut label_hovered: Option<hud::FooterLabel> = None;
    let mut autosave = Autosave::new(&day, get_time());
    // What the routes of the gatherers were last worked out from.
    let mut route_watch = connection::RouteWatch::default();
    // Closing the window is a request, so the game can save before it goes.
    prevent_quit();

    loop {
        if is_quit_requested() {
            break;
        }
        // A battle map takes the whole window and stands outside the days of the game: nothing else happens while it is up.
        if let Some(battle) = battle_map.as_mut() {
            let dt = get_frame_time();
            time += dt;
            match battle.frame(&style, &world, &region_map, &mut view, dt, time) {
                battle::Step::Stay => {}
                battle::Step::Back => {
                    if let Some(battle) = battle_map.take() {
                        battle.close(&world, &mut view);
                        battles_left.push(battle);
                    }
                    camera.skip_frame();
                }
                battle::Step::Apply { take } => {
                    // Only keep what the battle did if it is saved too. A battle that is over is done with.
                    let mut updated = day.clone();
                    match battle.apply(&mut updated, take).and_then(|()| autosave.save_now(&saves, &updated)) {
                        Ok(()) => {
                            day = updated;
                            if let Some(battle) = battle_map.take() {
                                battle.close(&world, &mut view);
                            }
                            camera.skip_frame();
                        }
                        Err(message) => battle.fail(message),
                    }
                }
            }
            // A change made just before it was opened is still saved in its turn.
            autosave.update(&saves, &day, get_time());
            next_frame().await;
            continue;
        }
        if is_key_pressed(KeyCode::Escape) {
            // Esc backs out of the countries menu, or closes the options, or gives up on naming a city, and so on.
            if renaming.is_some() {
                renaming = None;
            } else if claim_prompt.is_open() {
                claim_prompt.escape();
            } else if train_prompt.is_open() {
                train_prompt.escape();
            } else if join_prompt.is_open() {
                join_prompt.escape();
            } else if treasury.is_open() {
                treasury.escape();
            } else if advance_popup.is_open() {
                advance_popup.close();
            } else if city_popup.is_open() {
                city_popup.escape();
            } else if gatherer_popup.is_open() {
                gatherer_popup.escape();
            } else if shipyard_popup.is_open() {
                shipyard_popup.escape();
            } else if barracks_popup.is_open() {
                barracks_popup.escape();
            } else if fort_popup.is_open() {
                fort_popup.escape();
            } else if person_popup.is_open() {
                person_popup.escape();
            } else if militia_popup.is_open() {
                militia_popup.escape();
            } else if army_popup.is_open() {
                army_popup.escape();
            } else if ship_popup.is_open() {
                ship_popup.escape();
            } else if upkeep_popup.is_open() {
                upkeep_popup.close();
            } else if country_menu.is_open() {
                country_menu.escape();
            } else if country_dropdown.is_open() {
                country_dropdown.close();
            } else if people_dropdown.is_open() {
                people_dropdown.close();
            } else if options_ui.is_open() || overlays_ui.is_open() || toolbar.is_open() {
                options_ui.close();
                overlays_ui.close();
                toolbar.close();
            } else if asking.as_mut().is_some_and(|(_, popup)| popup.close_dropdown()) || introducing.as_mut().is_some_and(Popup::close_dropdown) || editing_person.as_mut().is_some_and(|(_, popup)| popup.close_dropdown()) || naming_region.as_mut().is_some_and(|(_, popup)| popup.close_dropdown()) {
                // A drop-down list was open, and is closed.
            } else if matches!(asking, Some((Asking::Child(_), _))) {
                // A newborn has to be named, and Esc does nothing meanwhile.
            } else if naming_city.is_some() {
                naming_city = None;
            } else if naming_region.is_some() {
                naming_region = None;
            } else if placing_person.is_some() {
                placing_person = None;
            } else if settling_from.is_some() {
                settling_from = None;
            } else if selected_militia.is_some() {
                selected_militia = None;
            } else if selected_ship.is_some() {
                selected_ship = None;
            } else if selected_person.is_some() {
                selected_person = None;
            } else if noting.is_some() {
                noting = None;
            } else if introducing.is_some() {
                introducing = None;
            } else if editing_person.is_some() {
                editing_person = None;
            } else if path_tool.is_active() {
                path_tool.escape();
            } else if road_tool.is_active() {
                road_tool.escape();
            } else if bridge_tool.is_active() {
                bridge_tool.escape();
            } else if destroy_tool.is_active() {
                destroy_tool.escape();
            } else if let Some(tool) = gatherer_tools.iter_mut().find(|tool| tool.is_active()) {
                tool.escape();
            } else if let Some(tool) = shipyard_tools.iter_mut().find(|tool| tool.is_active()) {
                tool.escape();
            } else if let Some(tool) = barracks_tools.iter_mut().find(|tool| tool.is_active()) {
                tool.escape();
            } else if fort_tool.is_active() {
                fort_tool.escape();
            }
            // With nothing open for it to close, Esc does nothing: the game is left by closing the window.
        }
        let dt = get_frame_time();
        time += dt;
        // A battle that was left is called off once what is in its region has changed some other way.
        battles_left.retain(|battle| battle.is_current(&world, &day));
        // The regions where a battle is under way, whose units are held there until it is over.
        let under_way: Vec<u16> = battles_left.iter().map(|b| b.region().raw()).collect();
        let held = |day: &day::DaySave, regions: [Option<u16>; 2]| regions.into_iter().flatten().find(|r| under_way.contains(r)).map(|r| format!("A battle is under way in {}: finish it on the battle map first.", day.region_label(r)));
        // A gatherer that has been cut off from a city, or has got a route to one, since last looked at is news. This is
        // not saved at once: the autosave finds the change. The routes are only worked out when something they depend on
        // has changed.
        route_watch.update(&mut day);
        // When another country is played, by whatever way it was switched, nobody is picked any more.
        if people_dropdown.country_changed(&day) {
            selected_person = None;
            placing_person = None;
        }

        if asking.is_none() {
            asking = Asking::of(&day).map(|kind| {
                // (What the game can't go on without has no way to cancel it.)
                let popup = kind.popup(&day).required();
                (kind, popup)
            });
        }

        // While a popup is up, typing is for it and not for the camera.
        let modal = asking.is_some() || naming_city.is_some() || naming_region.is_some() || noting.is_some() || introducing.is_some() || editing_person.is_some() || claim_prompt.is_open() || train_prompt.is_open() || join_prompt.is_open() || treasury.is_open() || country_menu.is_open() || city_popup.is_open() || gatherer_popup.is_open() || shipyard_popup.is_open() || barracks_popup.is_open() || fort_popup.is_open() || person_popup.is_open() || militia_popup.is_open() || army_popup.is_open() || ship_popup.is_open() || upkeep_popup.is_open() || advance_popup.is_open();
        if modal {
            toolbar.close();
        }
        // The mouse is over the interface, and so not for the map, when it is on the header or the
        // options (which has the footer).
        let mouse = Vec2::from(mouse_position());
        let over_interface = hud::header_rect().contains(mouse) || options_ui.has_mouse(mouse) || overlays_ui.has_mouse(mouse) || toolbar.has_mouse(mouse) || alerts_ui.has_mouse(mouse) || idle_units_ui.has_mouse(mouse) || battle_panel.has_mouse(mouse) || country_dropdown.has_mouse(mouse) || people_dropdown.has_mouse(mouse) || newsreel_panel.has_mouse(mouse) || path_tool.has_mouse(mouse) || road_tool.has_mouse(mouse) || bridge_tool.has_mouse(mouse) || destroy_tool.has_mouse(mouse) || gatherer_tools.iter().any(|tool| tool.has_mouse(mouse)) || shipyard_tools.iter().any(|tool| tool.has_mouse(mouse)) || barracks_tools.iter().any(|tool| tool.has_mouse(mouse)) || fort_tool.has_mouse(mouse);
        // While a name is being typed, the keys and the map are not for anything else, though what is on the screen stays.
        let typing = renaming.is_some();
        if modal || typing {
            camera.skip_frame();
        } else {
            camera.update(&world, dt, !over_interface);
        }
        let eye = camera.camera(&world);
        // Where the mouse is on the ground, found the first time something asks this frame and kept for the rest of it:
        // following the ray down to the ground takes many steps, and several things want to know.
        let ground_under_mouse = std::cell::OnceCell::new();
        let ground_at = || *ground_under_mouse.get_or_init(|| pick_terrain(&eye, &world, mouse));
        view.set_show_regions(options.show_regions);
        view.set_show_region_colors(options.show_country_areas);
        // Owned regions are tinted in their owners' colors, which is only uploaded when it changes.
        let owned = day.region_colors();
        if owned != shown_owners {
            let colors: Vec<(RegionId, [u8; 3])> = owned.iter().filter_map(|(region, c)| Some((RegionId::from_raw(*region)?, [c.r, c.g, c.b]))).collect();
            view.set_region_colors(&world, &colors);
            shown_owners = owned;
        }
        let glow: Vec<(RegionId, [u8; 3])> = match label_hovered {
            Some(hud::FooterLabel::Units) => {
                // The regions where a unit still has moves left glow another color from those where all have used theirs.
                let moving = unit_regions::with_units_that_can_move(&world, &day, unit_regions::Whose::Mine);
                let color = |region: &RegionId| if moving.contains(region) { hud::MOVES_GLOW } else { hud::FooterLabel::Units.glow() };
                unit_regions::with_units(&world, &day, unit_regions::Whose::Mine).iter().map(|r| (*r, color(r))).collect()
            }
            Some(label @ hud::FooterLabel::People) => unit_regions::with_people(&world, &day).into_iter().map(|r| (r, label.glow())).collect(),
            Some(label @ hud::FooterLabel::Enemy) => unit_regions::with_units(&world, &day, unit_regions::Whose::Enemy).into_iter().map(|r| (r, label.glow())).collect(),
            Some(label @ hud::FooterLabel::Alerts) => alerts::regions(&day, &day_failures, &region_map, &world).into_iter().map(|r| (r, label.glow())).collect(),
            // Population lights up no region: it has circles over the cities, on a map that is grey all over.
            Some(hud::FooterLabel::Population) | None => Vec::new(),
        };
        let shown: Vec<(u16, [u8; 3])> = glow.iter().map(|(r, c)| (r.raw(), *c)).collect();
        if shown != glowing {
            view.set_glowing_regions(&world, &glow);
            glowing = shown;
        }
        // While a label is hovered, all but the regions it lights up is shown in grey.
        view.set_greyscale(label_hovered.is_some());
        let lit: Vec<RegionId> = glow.iter().map(|(region, _)| *region).collect();
        greyscale::set(label_hovered.map(|_| lit.as_slice()));
        view.draw(&world, &eye, time);

        // Once there is a country and a person, the first city has to be placed.
        // Why no path can be built, which switches the tool off.
        let path_problem = day.path_problem();
        let road_problem = day.road_problem();
        let no_regions = region_map.is_empty();
        if path_problem.is_some() || no_regions {
            path_tool.deactivate();
        }
        if road_problem.is_some() || no_regions {
            road_tool.deactivate();
        }
        let bridge_problem = day.bridge_problem();
        if bridge_problem.is_some() {
            bridge_tool.deactivate();
        }
        for tool in &mut gatherer_tools {
            if day.gatherer_problem(tool.kind()).is_some() {
                tool.deactivate();
            }
        }
        for tool in &mut shipyard_tools {
            if day.shipyard_problem(tool.kind()).is_some() {
                tool.deactivate();
            }
        }
        for tool in &mut barracks_tools {
            if day.barracks_problem(tool.kind()).is_some() {
                tool.deactivate();
            }
        }
        if day.fort_problem().is_some() {
            fort_tool.deactivate();
        }
        // Whether one of the tools is on, and so the map is not for anything else.
        let tool_on = path_tool.is_active() || road_tool.is_active() || bridge_tool.is_active() || destroy_tool.is_active() || gatherer_tools.iter().any(|tool| tool.is_active()) || shipyard_tools.iter().any(|tool| tool.is_active()) || barracks_tools.iter().any(|tool| tool.is_active()) || fort_tool.is_active();
        // A new city that can no longer be paid for, or settled from the city it was to be, is given up.
        if settling_from.is_some_and(|from| day.settle_problem(from).is_some()) {
            settling_from = None;
        }
        // A person being put on the map comes before a city that is to be placed.
        if placing_person.is_some_and(|id| day.person(id).is_none_or(|p| p.at.is_some())) {
            placing_person = None;
        }
        if placing_person.is_none() {
            placing_error = None;
        }
        let person_to_place = placing_person.filter(|_| !modal && !tool_on);
        let placing = !modal && (day.cities.is_empty() || settling_from.is_some()) && !tool_on && placing_person.is_none();
        let site = if placing && !over_interface { ground_at() } else { None };
        // Why the city can't go there: the ground, or the region belonging to another country.
        let problem = site.and_then(|at| {
            city::site_problem(&world, at.x, at.y).map(str::to_owned).or_else(|| {
                let country = day.player_country()?.id;
                day.new_city_region_problem(country, world.region_at(at.x, at.y).map(|r| r.raw()))
            })
            .or_else(|| day.crowding_problem(at.x, at.y))
        });
        // The cities can be taken away to see what is in them.
        if options.show_cities {
            cities.draw(&world, &day.cities, &eye);
        }
        paths.draw(&world, &region_map, &day);
        roads.draw(&world, &region_map, &day);
        bridges.draw(&world, &day);
        gatherer_view::draw(&world, &day, eye.position, time);
        shipyard_view::draw(&world, &day, eye.position, time);
        barracks_view::draw(&world, &day, eye.position, time);
        fort_view::draw(&world, &day, eye.position, time);
        // A unit of the player's that has got where it was going next to an army or a training building is asked about it.
        for id in walks.update(dt) {
            let walking = |id: ids::Guid| walks.is_walking(id);
            let region_of = |x, z| world.region_at(x, z).map(|r| r.raw());
            let asks = arrival::asks(&day, &walking, &region_of, ids::MilitiaId::from(id)).into_iter().chain(arrival::person_asks(&day, &walking, &region_of, ids::PersonId::from(id)));
            for ask in asks {
                if !arrival_asks.contains(&ask) {
                    arrival_asks.push(ask);
                }
            }
        }
        militia_view::draw(&world, &day, &walks, time, eye.position);
        // Where the militia that was clicked can go, tinted over everything else on the map, once it has got where it is going.
        // (One that has gone into a fort or aboard a ship is not selected any more.)
        if selected_militia.is_some_and(|id| day.militia(id).is_none_or(|m| m.is_inside())) {
            selected_militia = None;
        }
        ship_view::draw(&world, &day, &walks, time, eye.position);
        if selected_ship.is_some_and(|id| day.ship(id).is_none()) {
            selected_ship = None;
        }
        person_view::draw(&world, &day, &walks, time, eye.position);
        // (Nor is one who has gone into a fort or aboard a ship.)
        // (Or one who travels with an army, who goes where it does.)
        if selected_person.is_some_and(|id| day.person(id).is_none_or(|p| p.is_inside()) || day.person_army(id).is_some()) {
            selected_person = None;
        }
        // The overlay is for the militia, the ship or the person that is selected, whichever it is, once it has got where it is going.
        if selected_ship.is_some() {
            movement_view.update_ship(&world, &day, selected_ship.filter(|id| !walks.is_walking(*id)));
        } else if selected_person.is_some() {
            movement_view.update_person(&world, &day, &paths, &roads, selected_person.filter(|id| !walks.is_walking(*id)));
        } else {
            let at_rest = selected_militia.filter(|id| !walks.is_walking(*id));
            movement_view.update(&world, &day, &paths, &roads, at_rest);
        }
        movement_view.draw();
        if let Some(at) = site {
            cities.draw_site(&world, at, problem.is_none(), &eye);
        }
        // Where the person being put on the map would go, and why they can't, if they can't. They are shown there in their country's
        // color, or in red where they can't go.
        let person_site = if person_to_place.is_some() && !over_interface { ground_at() } else { None };
        let person_problem = person_site.zip(person_to_place).and_then(|(at, id)| {
            person::ground_problem(&world, at.x, at.y).map(str::to_owned).or_else(|| day.person_spot_problem(id, at, world.region_at(at.x, at.y).map(|r| r.raw())))
        });
        if let Some((at, person)) = person_site.zip(person_to_place.and_then(|id| day.person(id))) {
            // (A nomad is gray.)
            let own = person.country.and_then(|id| day.country(id)).map_or(GRAY, |c| c.color.color());
            let color = if person_problem.is_none() { own } else { RED };
            person_view::draw_ghost(&world, at, color, time, eye.position);
        }
        // The city under the mouse, if there is one, which the tooltip tells about. One that isn't shown is not in the way of what is in it.
        let hovered = if !options.show_cities || modal || naming_city.is_some() || over_interface || tool_on { None } else { cities.city_under(mouse_ray(&eye, mouse), &day.cities) };

        // The person under the mouse, if there is one and no city, militia or ship is, which the tooltip tells about. They come before
        // the buildings, which they are shown in front of.
        let unit_in_the_way = || militia_view::under_ray(mouse_ray(&eye, mouse), &world, &day.militias, &walks).is_some() || ship_view::under_ray(mouse_ray(&eye, mouse), &world, &day.ships, &walks).is_some();
        let person_hover = if modal || over_interface || tool_on || hovered.is_some() { None } else { person_view::under_ray(mouse_ray(&eye, mouse), &world, &day, &walks).filter(|_| !unit_in_the_way()) };

        // The gatherer under the mouse, if there is one and no city or person is in front of it, which the tooltip tells about.
        let gatherer_hover = if modal || over_interface || tool_on || hovered.is_some() || person_hover.is_some() { None } else { gatherer_view::under_ray(mouse_ray(&eye, mouse), &world, &day.gatherers) };

        // The shipyard under the mouse, if there is one and no city or gatherer is in front of it, which the tooltip tells about.
        let shipyard_hover = if modal || over_interface || tool_on || hovered.is_some() || person_hover.is_some() || gatherer_hover.is_some() { None } else { shipyard_view::under_ray(mouse_ray(&eye, mouse), &world, &day.shipyards) };

        // The barracks under the mouse, if there is one and nothing is in front of it, which the tooltip tells about.
        let barracks_hover = if modal || over_interface || tool_on || hovered.is_some() || person_hover.is_some() || gatherer_hover.is_some() || shipyard_hover.is_some() { None } else { barracks_view::under_ray(mouse_ray(&eye, mouse), &world, &day.barracks) };

        // The fort under the mouse, if there is one and nothing is in front of it, which the tooltip tells about.
        let fort_hover = if modal || over_interface || tool_on || hovered.is_some() || person_hover.is_some() || gatherer_hover.is_some() || shipyard_hover.is_some() || barracks_hover.is_some() { None } else { fort_view::under_ray(mouse_ray(&eye, mouse), &world, &day.forts) };

        // The militia under the mouse, if there is one and no city or gatherer is in front of it, which the tooltip tells about.
        let militia_hover = if modal || over_interface || tool_on || hovered.is_some() || gatherer_hover.is_some() || shipyard_hover.is_some() || barracks_hover.is_some() || fort_hover.is_some() { None } else { militia_view::under_ray(mouse_ray(&eye, mouse), &world, &day.militias, &walks) };

        // The ship under the mouse, if there is one and nothing else is in front of it, which the tooltip tells about.
        let ship_hover = if modal || over_interface || tool_on || hovered.is_some() || gatherer_hover.is_some() || shipyard_hover.is_some() || barracks_hover.is_some() || fort_hover.is_some() || militia_hover.is_some() { None } else { ship_view::under_ray(mouse_ray(&eye, mouse), &world, &day.ships, &walks) };

        // The label of a place under the mouse while the named places are showing.
        let place_hover = if options.show_named_places && !modal && !over_interface && hovered.is_none() && gatherer_hover.is_none() && shipyard_hover.is_none() && barracks_hover.is_none() && fort_hover.is_none() && militia_hover.is_none() && ship_hover.is_none() && person_hover.is_none() && !placing && person_to_place.is_none() && !tool_on {
            region_labels::place_under(&style, &day, &world, &eye, mouse)
        } else {
            None
        };
        // The river or lake under the mouse while the named places are showing, with a little give so that a thin river can be
        // hit when the camera is far away.
        let water_hover = if options.show_named_places && place_hover.is_none() && !modal && !over_interface && hovered.is_none() && gatherer_hover.is_none() && shipyard_hover.is_none() && barracks_hover.is_none() && fort_hover.is_none() && militia_hover.is_none() && ship_hover.is_none() && person_hover.is_none() && !placing && person_to_place.is_none() && !tool_on {
            let reach = (camera.distance() * 0.01).clamp(CELL_SIZE * 1.5, 40.0);
            ground_at().and_then(|at| water_bodies.near(at.x, at.y, reach))
        } else {
            None
        };

        // A click on the map (a drag is for the camera) places the first city, and after that opens the
        // popup of the city clicked.
        let clicked = clicks.update(!modal && !typing && !over_interface);
        // A click on the map puts away a menu of tools that was left open.
        if clicked {
            toolbar.close();
        }
        // The next question about a unit that has come up to something, once nothing else is asking and the click isn't one that
        // would be taken for the answer.
        arrival_asks.retain(|ask| !ask.is_stale(&day));
        if !modal && !clicked && !arrival_asks.is_empty() {
            match arrival_asks.remove(0) {
                arrival::Ask::Join { target, joining } => join_prompt.ask(target, joining),
                arrival::Ask::JoinPerson { target, person } => join_prompt.ask(target, person),
                arrival::Ask::Train { yard, unit } => train_prompt.ask(yard, unit),
            }
        }
        // With the path tool or the road tool on, clicks are for choosing the ends of a segment of it.
        if !modal && (path_tool.is_active() || road_tool.is_active()) {
            let tool = if path_tool.is_active() { &mut path_tool } else { &mut road_tool };
            let kind = tool.kind();
            let scene = Scene { world: &world, regions: &region_map, eye: &eye, mouse, over_map: !over_interface, time };
            if let Some(piece) = tool.update(&scene, &day, clicked) {
                // Only keep it if it is saved too.
                let mut updated = day.clone();
                match updated.build_piece(kind, piece).and_then(|()| autosave.save_now(&saves, &updated)) {
                    Ok(()) => {
                        day = updated;
                        tool.built();
                        claim_prompt.placed_in(&day, &[match piece {
                            path::PathPiece::Segment(segment) => segment.region,
                            path::PathPiece::Link(link) => link.region,
                        }]);
                    }
                    Err(message) => tool.fail(message),
                }
            }
        } else if !modal && bridge_tool.is_active() {
            // With the bridge tool on, clicks are for choosing the two ends of a bridge.
            let scene = Scene { world: &world, regions: &region_map, eye: &eye, mouse, over_map: !over_interface, time };
            // A bridge that has failed doesn't count as there, since building it again mends it.
            let standing: Vec<bridge::Bridge> = day.bridges.iter().filter(|b| !day.is_failed(failure::Thing::Bridge(b.id))).copied().collect();
            if let Some((first, second)) = bridge_tool.update(&scene, &standing, clicked) {
                // Only keep the bridge if it is saved too.
                let mut updated = day.clone();
                let ends = [first, second].map(|end| bridge::Spot::from(end));
                let in_regions = ends.map(|end| world.region_at(end.x, end.z).map(|region| region.raw()));
                match updated.build_bridge_in(first.into(), second.into(), in_regions).and_then(|()| autosave.save_now(&saves, &updated)) {
                    Ok(()) => {
                        day = updated;
                        bridge_tool.built();
                        let regions: Vec<u16> = in_regions.into_iter().flatten().collect();
                        claim_prompt.placed_in(&day, &regions);
                    }
                    Err(message) => bridge_tool.fail(message),
                }
            }
        } else if !modal && gatherer_tools.iter().any(|tool| tool.is_active()) {
            // With a gatherer tool on, a click is for building one of its kind where the mouse is.
            let scene = Scene { world: &world, regions: &region_map, eye: &eye, mouse, over_map: !over_interface, time };
            if let Some(tool) = gatherer_tools.iter_mut().find(|tool| tool.is_active()) {
                let kind = tool.kind();
                if let Some((at, region)) = tool.update(&scene, &day, &deposits, clicked) {
                    // Only keep the gatherer if it is saved too.
                    let mut updated = day.clone();
                    match updated.build_gatherer(kind, at.x, at.y, region).and_then(|()| autosave.save_now(&saves, &updated)) {
                        Ok(()) => {
                            day = updated;
                            tool.built();
                        }
                        Err(message) => tool.fail(message),
                    }
                }
            }
        } else if !modal && shipyard_tools.iter().any(|tool| tool.is_active()) {
            // With a shipyard tool on, a click is for building one of its size where the mouse is.
            let scene = Scene { world: &world, regions: &region_map, eye: &eye, mouse, over_map: !over_interface, time };
            if let Some(tool) = shipyard_tools.iter_mut().find(|tool| tool.is_active()) {
                let kind = tool.kind();
                if let Some((at, region)) = tool.update(&scene, &day, clicked) {
                    // Only keep the shipyard if it is saved too.
                    let mut updated = day.clone();
                    match updated.build_shipyard(kind, at.x, at.y, region).and_then(|()| autosave.save_now(&saves, &updated)) {
                        Ok(()) => {
                            day = updated;
                            tool.built();
                        }
                        Err(message) => tool.fail(message),
                    }
                }
            }
        } else if !modal && barracks_tools.iter().any(|tool| tool.is_active()) {
            // With a barracks tool on, a click is for building one of its kind where the mouse is.
            let scene = Scene { world: &world, regions: &region_map, eye: &eye, mouse, over_map: !over_interface, time };
            if let Some(tool) = barracks_tools.iter_mut().find(|tool| tool.is_active()) {
                let kind = tool.kind();
                if let Some((at, region)) = tool.update(&scene, &day, clicked) {
                    // Only keep the barracks if it is saved too.
                    let mut updated = day.clone();
                    match updated.build_barracks(kind, at.x, at.y, region).and_then(|()| autosave.save_now(&saves, &updated)) {
                        Ok(()) => {
                            day = updated;
                            tool.built();
                        }
                        Err(message) => tool.fail(message),
                    }
                }
            }
        } else if !modal && fort_tool.is_active() {
            // With the fort tool on, a click is for building a small fort where the mouse is.
            let scene = Scene { world: &world, regions: &region_map, eye: &eye, mouse, over_map: !over_interface, time };
            if let Some((at, region)) = fort_tool.update(&scene, &day, clicked) {
                // Only keep the fort if it is saved too.
                let mut updated = day.clone();
                match updated.build_fort(at.x, at.y, region).and_then(|()| autosave.save_now(&saves, &updated)) {
                    Ok(()) => {
                        day = updated;
                        fort_tool.built();
                    }
                    Err(message) => fort_tool.fail(message),
                }
            }
        } else if !modal && destroy_tool.is_active() {
            // With the destroy tool on, a click is for destroying the path, road, bridge or gatherer the mouse is on.
            let scene = Scene { world: &world, regions: &region_map, eye: &eye, mouse, over_map: !over_interface, time };
            let reach = (camera.distance() * 0.006).clamp(0.0, 20.0);
            if let Some(target) = destroy_tool.update(&scene, &day, &paths, &roads, reach, clicked) {
                // Only keep it destroyed if that is saved too.
                let mut updated = day.clone();
                match target.apply(&mut updated).and_then(|()| autosave.save_now(&saves, &updated)) {
                    Ok(()) => {
                        day = updated;
                        destroy_tool.destroyed();
                    }
                    Err(message) => destroy_tool.fail(message),
                }
            }
        } else if clicked {
            if let Some(id) = person_to_place {
                if let (Some(at), None) = (person_site, &person_problem) {
                    // Only keep the place if it is saved too.
                    let mut updated = day.clone();
                    let region = world.region_at(at.x, at.y).map(|r| r.raw());
                    match updated.place_person(id, at, region).and_then(|()| autosave.save_now(&saves, &updated)) {
                        Ok(()) => {
                            day = updated;
                            placing_person = None;
                        }
                        Err(message) => placing_error = Some(message),
                    }
                }
            } else if placing {
                if let (Some(at), None) = (site, &problem) {
                    // The city is founded once it has a name.
                    naming_city = Some((at, Popup::city()));
                }
            } else if let Some(id) = hovered {
                options_ui.close();
                overlays_ui.close();
                city_popup.open(id);
            } else if let Some(id) = shipyard_hover {
                options_ui.close();
                overlays_ui.close();
                shipyard_popup.open(id);
            } else if let Some(id) = barracks_hover {
                options_ui.close();
                overlays_ui.close();
                // A militia of the country being played that is picked, and not trained yet, is moved onto a training building of its
                // country by a click on it: if it is next to it, whether to train it there is asked, and it does not move either way.
                let moving_on = selected_militia.and_then(|unit| day.militia(unit)).zip(day.find_barracks(id)).filter(|(unit, yard)| {
                    !unit.trained && !unit.is_inside() && unit.country == yard.country && day.player_country().is_some_and(|c| c.id == unit.country)
                });
                match moving_on {
                    Some((unit, _)) if walks.is_walking(unit.id) => {
                        move_error = Some(format!("{} is still marching.", unit.title()));
                    }
                    Some((unit, yard)) if !yard.is_next_to(unit.x, unit.z) => {
                        move_error = Some(format!("Move {} next to the {} (within {:.0} m) to train it there.", unit.title(), yard.kind.noun(), barracks::TRAIN_REACH));
                    }
                    Some((unit, _)) => {
                        move_error = None;
                        train_prompt.ask(id, unit.id);
                    }
                    None => barracks_popup.open(id),
                }
            } else if let Some(id) = fort_hover {
                options_ui.close();
                overlays_ui.close();
                fort_popup.open(id);
            } else if let Some(id) = gatherer_hover {
                options_ui.close();
                overlays_ui.close();
                gatherer_popup.open(id);
            } else if let Some(id) = militia_hover {
                // A click on a militia shows where it can go, and a second click on it opens its popup.
                options_ui.close();
                overlays_ui.close();
                move_error = None;
                selected_ship = None;
                let picked_person = selected_person.take();
                // A militia of the country being played that is picked is moved onto an army of its country that it stands next to by a
                // click on that one: whether it should join is asked, and the one picked stands where the army does if so. (An army is
                // started from a unit's popup, and the rest of its units move in.)
                // Units stand close enough to be drawn over each other, so whatever the click goes through counts, not only what is in front. It
                // works either way about: the unit picked onto an army, or the army picked onto a unit that is in none.
                let join_pair = selected_militia.and_then(|picked| {
                    let mut hits = militia_view::all_under_ray(mouse_ray(&eye, mouse), &world, &day.militias, &walks);
                    if !hits.contains(&id) {
                        hits.push(id);
                    }
                    hits.into_iter().find_map(|hit| day.join_pair(picked, hit))
                });
                // A person of the country being played who is picked and stands next to an army of it is asked about travelling with it.
                let joining_person = picked_person.filter(|&who| {
                    day.person(who).zip(day.militia(id)).is_some_and(|(p, b)| {
                        b.army.is_some() && p.country == Some(b.country) && day.player_country().is_some_and(|c| Some(c.id) == p.country) && !b.is_inside() && p.position().is_some_and(|at| at.distance(vec2(b.x, b.z)) <= army::JOIN_REACH)
                    })
                });
                if let Some(who) = joining_person.filter(|_| join_pair.is_none()) {
                    if walks.is_walking(who) || walks.is_walking(id) {
                        move_error = Some(format!("{} is still marching.", if walks.is_walking(who) { day.person(who).map_or("They", |p| p.name.as_str()).to_owned() } else { day.marching_title(id) }));
                        selected_person = Some(who);
                    } else {
                        join_prompt.ask(id, who);
                        selected_person = Some(who);
                    }
                } else if let Some((target, joining)) = join_pair {
                    if walks.is_walking(joining) || walks.is_walking(target) {
                        move_error = Some(format!("{} is still marching.", day.marching_title(if walks.is_walking(joining) { joining } else { target })));
                    } else {
                        join_prompt.ask(target, joining);
                    }
                } else if selected_militia == Some(id) {
                    // An army has a popup of its own.
                    match day.army_id_of(id) {
                        Some(army) => army_popup.open(army),
                        None => militia_popup.open(id),
                    }
                } else {
                    selected_militia = Some(id);
                }
            } else if let Some(id) = ship_hover {
                // A click on a ship shows where it can sail, and a second click on it opens its popup.
                options_ui.close();
                overlays_ui.close();
                move_error = None;
                selected_militia = None;
                selected_person = None;
                if selected_ship == Some(id) {
                    ship_popup.open(id);
                } else {
                    selected_ship = Some(id);
                }
            } else if let Some(id) = person_hover {
                // A click on a person shows where they can go, and a second click on them opens their popup.
                options_ui.close();
                overlays_ui.close();
                move_error = None;
                selected_militia = None;
                selected_ship = None;
                if selected_person == Some(id) {
                    person_popup.open(id);
                } else {
                    selected_person = Some(id);
                }
            } else if let Some(id) = selected_person {
                // With a person selected, a click on a tinted spot walks them there, and any other click puts them away. While they
                // are walking there is nothing tinted, and a click is left alone.
                options_ui.close();
                overlays_ui.close();
                let target = ground_at().and_then(|at| {
                    let reach = movement_view.reach()?;
                    Some((reach.snap(at), reach.cost_to(at)?.ceil() as u32, reach.route_to(at)?))
                });
                match target {
                    _ if walks.is_walking(id) => {}
                    Some((to, cost, way)) if cost > 0 => {
                        // Only keep the move if it is saved too.
                        let mut updated = day.clone();
                        let region = world.region_at(to.x, to.y).map(|r| r.raw());
                        match updated.move_person(id, to, cost, region).and_then(|()| autosave.save_now(&saves, &updated)) {
                            Ok(()) => {
                                day = updated;
                                move_error = None;
                                walks.start(id, &way);
                            }
                            Err(message) => move_error = Some(message),
                        }
                    }
                    _ => {
                        selected_person = None;
                        move_error = None;
                    }
                }
            } else if let Some(id) = selected_ship {
                // With a ship selected, a click on a tinted spot of water sails it there, and any other click puts it away. While it
                // is sailing there is nothing tinted, and a click is left alone.
                options_ui.close();
                overlays_ui.close();
                let target = ground_at().and_then(|at| {
                    let reach = movement_view.reach()?;
                    Some((reach.snap(at), reach.cost_to(at)?.ceil() as u32, reach.route_to(at)?))
                });
                match target {
                    _ if walks.is_walking(id) => {}
                    Some((to, cost, way)) if cost > 0 => {
                        // Only keep the move if it is saved too.
                        let mut updated = day.clone();
                        let region = world.region_at(to.x, to.y).map(|r| r.raw());
                        let from = day.ship(id).and_then(|s| world.region_at(s.x, s.z)).map(|r| r.raw());
                        let held = held(&day, [from, region]).map_or(Ok(()), Err);
                        match held.and_then(|()| updated.move_ship(id, to, cost, region)).and_then(|()| autosave.save_now(&saves, &updated)) {
                            Ok(()) => {
                                day = updated;
                                move_error = None;
                                walks.start(id, &way);
                            }
                            Err(message) => move_error = Some(message),
                        }
                    }
                    _ => {
                        selected_ship = None;
                        move_error = None;
                    }
                }
            } else if let Some(id) = selected_militia {
                // With a militia selected, a click on a tinted spot moves it there, and any other click puts it away. While
                // it is walking there is nothing tinted, and a click is left alone.
                options_ui.close();
                overlays_ui.close();
                let target = ground_at().and_then(|at| {
                    let reach = movement_view.reach()?;
                    Some((reach.snap(at), reach.cost_to(at)?.ceil() as u32, reach.route_to(at)?))
                });
                match target {
                    _ if walks.is_walking(id) => {}
                    Some((to, cost, way)) if cost > 0 => {
                        // Only keep the move if it is saved too.
                        let mut updated = day.clone();
                        let region = world.region_at(to.x, to.y).map(|r| r.raw());
                        // Where it was, to know if it goes into another region, and whose it is.
                        let before = day.militia(id).and_then(|m| militia_popup::region_of(&world, m));
                        let country = day.militia(id).map(|m| m.country);
                        let from = day.militia(id).and_then(|m| world.region_at(m.x, m.z)).map(|r| r.raw());
                        let held = held(&day, [from, region]).map_or(Ok(()), Err);
                        match held.and_then(|()| updated.move_militia(id, to, cost, region)).and_then(|()| autosave.save_now(&saves, &updated)) {
                            Ok(()) => {
                                day = updated;
                                move_error = None;
                                // All that march together walk together.
                                for unit in day.army_of(id) {
                                    walks.start(unit.id, &way);
                                }
                                // A unit of the country being played that goes into a region that no country has is asked about:
                                // should the country claim it?
                                if let Some(region) = region.filter(|region| Some(*region) != before && country == day.player_country().map(|c| c.id)) {
                                    claim_prompt.placed_in(&day, &[region]);
                                }
                            }
                            Err(message) => move_error = Some(message),
                        }
                    }
                    _ => {
                        selected_militia = None;
                        move_error = None;
                    }
                }
            } else if let Some(id) = place_hover {
                // With the named places showing, a click on the label of a place is for changing it.
                options_ui.close();
                overlays_ui.close();
                if let Some(at) = day.place(id).map(|p| vec2(p.x, p.z)) {
                    renaming = NameBox::new(&day, Subject::Place(id), At::Map(at));
                }
            } else if let Some(id) = water_hover {
                // With the names of rivers or lakes showing, a click on one is for naming it.
                options_ui.close();
                overlays_ui.close();
                if let Some(body) = water_bodies.body(id) {
                    let subject = if body.lake { Subject::Lake(id.0) } else { Subject::River(id.0) };
                    // A name that is there is changed on its label, and a new one is typed where the click was.
                    let named = subject.name(&day).is_some_and(|name| !name.is_empty());
                    let at = if named { body.label } else { ground_at().unwrap_or(body.label) };
                    renaming = NameBox::new(&day, subject, At::Map(at));
                }
            } else if options.show_region_names || !options.show_named_places {
                // The lowest thing a click can be for, when nothing else has it: a double click on a region. If no country has the
                // region, it asks whether the country being played should; and with the region names showing, one that is held can
                // be named or given to another.
                let now = get_time();
                let double = region_click.is_some_and(|(then, at)| now - then <= DOUBLE_CLICK_SECONDS && at.distance(mouse) <= DOUBLE_CLICK_PIXELS);
                region_click = if double { None } else { Some((now, mouse)) };
                if let Some(region) = ground_at().and_then(|at| world.region_at(at.x, at.y)).filter(|_| double) {
                    options_ui.close();
                    overlays_ui.close();
                    if day.region_owner(region.raw()).is_none() && day.player_country().is_some() {
                        claim_prompt.ask(&day, region.raw());
                    } else if options.show_region_names {
                        let owner = day.region_owner(region.raw()).map_or("", |id| day.country_name(id));
                        let countries = day.countries.iter().map(|c| (c.name.clone(), c.color.color())).collect();
                        naming_region = Some((region.raw(), RegionBar::new(day.region_name(region.raw()).unwrap_or(""), region_name::kind_text(region), owner, countries, day.region_owner_note(region.raw()).as_deref())));
                    }
                }
            } else if options.show_named_places {
                // Anywhere else on the map, with the named places showing, a click is for adding a place there.
                if let Some(at) = ground_at() {
                    options_ui.close();
                    overlays_ui.close();
                    renaming = NameBox::new(&day, Subject::NewPlace(at), At::Map(at));
                }
            }
        }

        // The resource under the mouse, for a note about what it is, when nothing else has the mouse.
        let resource_hover = if water_hover.is_none() && !modal && !over_interface && hovered.is_none() && gatherer_hover.is_none() && shipyard_hover.is_none() && barracks_hover.is_none() && fort_hover.is_none() && militia_hover.is_none() && ship_hover.is_none() && person_hover.is_none() && !placing && person_to_place.is_none() && !tool_on {
            let reach = (camera.distance() * 0.01).clamp(CELL_SIZE * 2.5, 40.0);
            ground_at().and_then(|at| resource_hover::deposit_near(&world, at.x, at.y, reach))
        } else {
            None
        };
        // The region under the mouse, for a label with its name (or "Unnamed Region"), while the region names are not showing (when
        // they are, the names are already on the map), if nothing else has the mouse: it is the last thing to be shown.
        let region_hover = if !options.show_region_names && water_hover.is_none() && resource_hover.is_none() && !modal && !over_interface && hovered.is_none() && gatherer_hover.is_none() && shipyard_hover.is_none() && barracks_hover.is_none() && fort_hover.is_none() && militia_hover.is_none() && ship_hover.is_none() && person_hover.is_none() && !placing && person_to_place.is_none() && !tool_on {
            ground_at().and_then(|at| world.region_at(at.x, at.y))
        } else {
            None
        };

        set_default_camera();
        // The names of the regions and the rivers, over the map and under everything else.
        if options.show_region_names {
            region_labels::draw(&style, &day, &region_map, &world, &eye);
        }
        if options.show_named_places {
            region_labels::draw_rivers(&style, &day, &water_bodies, &world, &eye);
            region_labels::draw_lakes(&style, &day, &water_bodies, &world, &eye);
            region_labels::draw_places(&style, &day, &world, &eye);
        }
        // A bubble over each unit, in its country's color, while the map is seen at an angle.
        unit_bubbles::draw(&world, &day, &walks, &eye, camera.pitch());
        // A flashing red warning over whatever an alert is about, under the interface.
        alerts::draw_marks(&day, &day_failures, &region_map, &world, &eye, time);
        // While "Population" is hovered, a circle over each city for the number of its people.
        if label_hovered == Some(hud::FooterLabel::Population) {
            population_view::draw(&style, &day, &world, &eye);
        }
        // The header and the footer are there behind a popup too, but the keys are only for when it isn't up.
        let header = hud::header(&style, &day, !modal, camera.yaw(), selected_person);
        if !modal && is_mouse_button_pressed(MouseButton::Left) {
            if header.country.is_some_and(|b| b.contains(mouse)) {
                // The country is a drop-down, to switch to another.
                options_ui.close();
                overlays_ui.close();
                country_dropdown.toggle();
            } else if header.person.is_some_and(|b| b.contains(mouse)) {
                // The person beside it is a drop-down of the people of the country.
                options_ui.close();
                overlays_ui.close();
                country_dropdown.close();
                people_dropdown.toggle();
            } else if header.edit.is_some_and(|b| b.contains(mouse)) {
                // The pencil beside it edits the country.
                options_ui.close();
                overlays_ui.close();
                country_dropdown.close();
                country_menu.open_info(&day);
            } else if header.money.is_some_and(|b| b.contains(mouse)) {
                options_ui.close();
                overlays_ui.close();
                treasury.open(&day);
            } else if header.compass.contains(mouse) {
                // Turns the map to look straight down with north at the top.
                camera.reset_view();
            } else if header.day.contains(mouse) {
                // Ending the day is asked about first.
                options_ui.close();
                overlays_ui.close();
                advance_popup.open(day.date);
            }
        }
        // The country in the header is a drop-down to switch to another country, which is not there behind a popup.
        if modal {
            country_dropdown.close();
            people_dropdown.close();
        }
        let footer = hud::footer(&style);
        label_hovered = hud::footer_labels(&style, footer, !modal);
        autosave.update(&saves, &day, get_time());
        if let Some(message) = autosave.error() {
            hud::save_failed(&style, message);
        }
        if !modal {
            let newsreel = newsreel_panel.show(&style, &day);
            if newsreel_panel.take_add_clicked() {
                options_ui.close();
                overlays_ui.close();
                noting = Some(Popup::note());
            }
            // A unit in the list of those with moves left is selected, and the camera goes to it.
            if let Some(unit) = idle_units_ui.show(&style, &day, country_dropdown.has_mouse(mouse) || people_dropdown.has_mouse(mouse)) {
                options_ui.close();
                overlays_ui.close();
                move_error = None;
                placing_person = None;
                match unit {
                    idle_units::Unit::Militia(id) => {
                        if let Some(militia) = day.militia(id) {
                            selected_ship = None;
                            selected_person = None;
                            selected_militia = Some(id);
                            camera.fly_to(walks.position(militia), REGION_VIEW_DISTANCE);
                        }
                    }
                    idle_units::Unit::Ship(id) => {
                        if let Some(ship) = day.ship(id) {
                            selected_militia = None;
                            selected_person = None;
                            selected_ship = Some(id);
                            camera.fly_to(walks.position_of(id, vec2(ship.x, ship.z)), REGION_VIEW_DISTANCE);
                        }
                    }
                    idle_units::Unit::Person(id) => {
                        if let Some(at) = day.person(id).and_then(|p| person_view::position(&walks, p)) {
                            selected_militia = None;
                            selected_ship = None;
                            selected_person = Some(id);
                            camera.fly_to(at, REGION_VIEW_DISTANCE);
                        }
                    }
                }
            }
            // Where units of two or more countries stand face to face, under the units list, each to be opened as a battle map.
            let contests = battle::contests(&world, &day);
            if let Some(region) = battle_panel.show(&style, &day, &contests, &battles_left.iter().map(|b| b.region()).collect::<Vec<_>>(), idle_units_ui.bottom() + 8.0, country_dropdown.has_mouse(mouse) || people_dropdown.has_mouse(mouse)) {
                options_ui.close();
                overlays_ui.close();
                toolbar.close();
                move_error = None;
                placing_person = None;
                selected_militia = None;
                selected_ship = None;
                selected_person = None;
                view.set_glowing_regions(&world, &[]);
                glowing.clear();
                label_hovered = None;
                battle_map = BattleMap::open(&world, &mut view, &day, region, &mut battles_left);
            }
            // The person to start putting on the map, if the player asked to, by an alert or the drop-down of people.
            let mut start_placing = None;
            // An alert shows what it is about: the countries menu at a country, or the region where something failed.
            if let Some(target) = alerts_ui.show(&style, &day, &day_failures, newsreel) {
                match target {
                    AlertTarget::Country(country) => {
                        options_ui.close();
                        overlays_ui.close();
                        country_menu.open_at(&day, Some(country));
                    }
                    AlertTarget::PlacePerson(person) => start_placing = Some(person),
                    AlertTarget::Upkeep(country) => {
                        options_ui.close();
                        overlays_ui.close();
                        upkeep_popup.open(country);
                    }
                    AlertTarget::Gatherer(id) => {
                        if let Some(gatherer) = day.gatherer(id) {
                            camera.fly_to(vec2(gatherer.x, gatherer.z), REGION_VIEW_DISTANCE);
                        }
                    }
                    AlertTarget::City(id) => {
                        if let Some(city) = day.city(id) {
                            camera.fly_to(vec2(city.x, city.z), NEW_CITY_VIEW_DISTANCE);
                        }
                    }
                    AlertTarget::Militia(id) => {
                        if let Some(militia) = day.militia(id) {
                            camera.fly_to(vec2(militia.x, militia.z), REGION_VIEW_DISTANCE);
                        }
                    }
                    AlertTarget::Shipyard(id) => {
                        if let Some(yard) = day.shipyard(id) {
                            camera.fly_to(vec2(yard.x, yard.z), REGION_VIEW_DISTANCE);
                        }
                    }
                    AlertTarget::Barracks(id) => {
                        if let Some(barracks) = day.find_barracks(id) {
                            camera.fly_to(vec2(barracks.x, barracks.z), REGION_VIEW_DISTANCE);
                        }
                    }
                    AlertTarget::Fort(id) => {
                        if let Some(fort) = day.fort(id) {
                            camera.fly_to(vec2(fort.x, fort.z), REGION_VIEW_DISTANCE);
                        }
                    }
                    AlertTarget::Region(number) => {
                        if let Some(center) = RegionId::from_raw(number).and_then(|r| region_map.center(r)) {
                            camera.fly_to(center, REGION_VIEW_DISTANCE);
                        }
                    }
                    AlertTarget::Bridge(id) => {
                        // To the center of the region the bridge stands in, or to the bridge if that isn't known.
                        let bridge = day.bridge(id).map(|b| (b.end(bridge::End::First), b.end(bridge::End::Second)));
                        let center = bridge.and_then(|(a, _)| world.region_at(a.x, a.y)).and_then(|r| region_map.center(r));
                        if let Some(at) = center.or(bridge.map(|(a, b)| (a + b) * 0.5)) {
                            camera.fly_to(at, REGION_VIEW_DISTANCE);
                        }
                    }
                }
            }
            // The drop-down of countries is over the panels at the top left.
            match country_dropdown.show(&style, &day, header.country) {
                Some(Pick::Country(id)) => {
                    // Only keep the change if it is saved too.
                    let mut updated = day.clone();
                    match updated.select_country(id).and_then(|()| autosave.save_now(&saves, &updated)) {
                        Ok(()) => day = updated,
                        Err(message) => {
                            // It is shown in the full list, which is where the player can see why.
                            country_menu.open_at(&day, Some(id));
                            country_menu.fail(message);
                        }
                    }
                }
                Some(Pick::Manage) => country_menu.open_at(&day, day.player_country().map(|c| c.id)),
                None => {}
            }
            // A person picked in the drop-down of people is selected, and the camera goes to them if they are on the map.
            match people_dropdown.show(&style, &day, selected_person, header.person) {
                Some(PeoplePick::Person(id)) => {
                    options_ui.close();
                    overlays_ui.close();
                    move_error = None;
                    selected_militia = None;
                    selected_ship = None;
                    // One who is not on the map yet is put there next, and one who is, is selected where they stand.
                    match day.person(id).and_then(|p| person_view::position(&walks, p)) {
                        Some(at) => {
                            placing_person = None;
                            selected_person = Some(id);
                            camera.fly_to(at, REGION_VIEW_DISTANCE);
                            // One in a fort or aboard a ship can't be picked on the map, so their popup is shown instead.
                            if day.person(id).is_some_and(|p| p.is_inside()) {
                                person_popup.open(id);
                            }
                        }
                        None => start_placing = Some(id),
                    }
                }
                Some(PeoplePick::Introduce) => {
                    options_ui.close();
                    overlays_ui.close();
                    introducing = Some(Asking::Person.popup(&day));
                }
                None => {}
            }
            if let Some(id) = start_placing {
                options_ui.close();
                overlays_ui.close();
                toolbar.close();
                // A tool that is on would keep the clicks on the map for itself.
                path_tool.deactivate();
                road_tool.deactivate();
                bridge_tool.deactivate();
                destroy_tool.deactivate();
                gatherer_tools.iter_mut().for_each(|tool| tool.deactivate());
                shipyard_tools.iter_mut().for_each(|tool| tool.deactivate());
                barracks_tools.iter_mut().for_each(|tool| tool.deactivate());
                fort_tool.deactivate();
                move_error = None;
                selected_militia = None;
                selected_ship = None;
                selected_person = None;
                placing_person = Some(id);
            }
            if let Some(person) = person_to_place.and_then(|id| day.person(id)) {
                hud::person_prompt(&style, &person.name, placing_error.as_deref().or(person_problem.as_deref()));
            }
            if placing {
                hud::placing_prompt(&style, settling_from.and_then(|from| day.city(from)).map(|city| city.name.as_str()), problem.as_deref());
            }
            // Why a unit that is selected can't go where it was sent, if it can't.
            if let Some(message) = move_error.as_deref().filter(|_| selected_militia.is_some() || selected_ship.is_some() || selected_person.is_some()) {
                hud::move_error(&style, message);
            }
            if let Some(city) = hovered.and_then(|id| day.city(id)) {
                hud::city_tooltip(&style, &day, city, &world, &eye);
            } else if let Some(gatherer) = gatherer_hover.and_then(|id| day.gatherer(id)) {
                gatherer_tool::tooltip(&style, &world, &eye, &day, gatherer, gatherer.operating);
            } else if let Some(shipyard) = shipyard_hover.and_then(|id| day.shipyard(id)) {
                shipyard_tool::tooltip(&style, &world, &eye, &day, shipyard);
            } else if let Some(barracks) = barracks_hover.and_then(|id| day.find_barracks(id)) {
                barracks_tool::tooltip(&style, &world, &eye, &day, barracks);
            } else if let Some(fort) = fort_hover.and_then(|id| day.fort(id)) {
                fort_tool::tooltip(&style, &world, &eye, &day, fort);
            } else if let Some(militia) = militia_hover.and_then(|id| day.militia(id)) {
                militia_view::tooltip(&style, &world, &eye, &walks, &day, militia);
            } else if let Some(ship) = ship_hover.and_then(|id| day.ship(id)) {
                ship_view::tooltip(&style, &world, &eye, &walks, &day, ship);
            } else if let Some(person) = person_hover.and_then(|id| day.person(id)) {
                person_view::tooltip(&style, &world, &eye, &walks, &day, person);
            } else if let Some(id) = water_hover {
                if water_bodies.body(id).is_some_and(|b| b.lake) {
                    hud::river_tooltip(&style, &world, &eye, day.lake_name(id.0), "lake");
                } else {
                    hud::river_tooltip(&style, &world, &eye, day.river_name(id.0), "river");
                }
            } else if let Some(deposit) = resource_hover {
                hud::resource_tooltip(&style, &world, &eye, deposit);
            } else if let Some(region) = region_hover {
                hud::region_tooltip(&style, &world, &eye, day.region_name(region.raw()));
            }
            // Only one of the menus is open at a time: the one that was just opened wins.
            let (options_was_open, overlays_was_open, toolbar_was_open) = (options_ui.is_open(), overlays_ui.is_open(), toolbar.is_open());
            options_ui.show(&style, footer, &mut options, view.has_regions());
            overlays_ui.show(&style, footer, &mut options, view.has_regions());
            // Only one of the tools is on at a time: the one that was just turned on wins.
            let mut was_on = vec![path_tool.is_active(), road_tool.is_active(), bridge_tool.is_active(), destroy_tool.is_active()];
            was_on.extend(gatherer_tools.iter().map(|tool| tool.is_active()));
            was_on.extend(shipyard_tools.iter().map(|tool| tool.is_active()));
            was_on.extend(barracks_tools.iter().map(|tool| tool.is_active()));
            was_on.push(fort_tool.is_active());
            let destroy_button = destroy_tool.show_button(&style, footer, overlays_ui.button().x - 8.0);
            // The Travel and Buildings buttons are lit while a tool in them is on, and the open one has its tools in a
            // panel above it.
            let lit = [path_tool.is_active() || road_tool.is_active() || bridge_tool.is_active(), gatherer_tools.iter().any(|tool| tool.is_active()) || shipyard_tools.iter().any(|tool| tool.is_active()) || barracks_tools.iter().any(|tool| tool.is_active()) || fort_tool.is_active()];
            match toolbar.show(&style, footer, destroy_button.x - 8.0, lit) {
                Some((Menu::Travel, panel)) => {
                    path_tool.show_row(&style, toolbar::row_rect(panel, 0), panel, path_problem.as_ref(), no_regions);
                    road_tool.show_row(&style, toolbar::row_rect(panel, 1), panel, road_problem.as_ref(), no_regions);
                    bridge_tool.show_row(&style, toolbar::row_rect(panel, 2), panel, bridge_problem.as_ref());
                }
                Some((Menu::Buildings, panel)) => {
                    for (n, tool) in gatherer_tools.iter_mut().enumerate() {
                        let problem = day.gatherer_problem(tool.kind());
                        tool.show_row(&style, toolbar::row_rect(panel, n), panel, problem.as_deref());
                    }
                    for (n, tool) in shipyard_tools.iter_mut().enumerate() {
                        let problem = day.shipyard_problem(tool.kind());
                        tool.show_row(&style, toolbar::row_rect(panel, GathererKind::BUILDABLE.len() + n), panel, problem.as_deref());
                    }
                    for (n, tool) in barracks_tools.iter_mut().enumerate() {
                        let problem = day.barracks_problem(tool.kind());
                        tool.show_row(&style, toolbar::row_rect(panel, GathererKind::BUILDABLE.len() + ShipyardKind::BUILDABLE.len() + n), panel, problem.as_deref());
                    }
                    let at = GathererKind::BUILDABLE.len() + ShipyardKind::BUILDABLE.len() + BarracksKind::ALL.len();
                    fort_tool.show_row(&style, toolbar::row_rect(panel, at), panel, day.fort_problem().as_deref());
                }
                None => {}
            }
            let mut now_on = vec![path_tool.is_active(), road_tool.is_active(), bridge_tool.is_active(), destroy_tool.is_active()];
            now_on.extend(gatherer_tools.iter().map(|tool| tool.is_active()));
            now_on.extend(shipyard_tools.iter().map(|tool| tool.is_active()));
            now_on.extend(barracks_tools.iter().map(|tool| tool.is_active()));
            now_on.push(fort_tool.is_active());
            // Turning a tool on or off puts the menu away, so that the map is clear for it.
            if now_on != was_on {
                toolbar.close();
            }
            // Turning a tool on takes the focus off any unit, so its movement lines go away.
            if now_on.iter().zip(&was_on).any(|(now, was)| *now && !*was) {
                selected_militia = None;
                selected_ship = None;
                selected_person = None;
            }
            if now_on.iter().filter(|on| **on).count() > 1 {
                // The one that was already on gives way.
                if was_on[0] && now_on[0] {
                    path_tool.deactivate();
                }
                if was_on[1] && now_on[1] {
                    road_tool.deactivate();
                }
                if was_on[2] && now_on[2] {
                    bridge_tool.deactivate();
                }
                if was_on[3] && now_on[3] {
                    destroy_tool.deactivate();
                }
                for (n, tool) in gatherer_tools.iter_mut().enumerate() {
                    if was_on[4 + n] && now_on[4 + n] {
                        tool.deactivate();
                    }
                }
                for (n, tool) in shipyard_tools.iter_mut().enumerate() {
                    let at = 4 + GathererKind::BUILDABLE.len() + n;
                    if was_on[at] && now_on[at] {
                        tool.deactivate();
                    }
                }
                for (n, tool) in barracks_tools.iter_mut().enumerate() {
                    let at = 4 + GathererKind::BUILDABLE.len() + ShipyardKind::BUILDABLE.len() + n;
                    if was_on[at] && now_on[at] {
                        tool.deactivate();
                    }
                }
                let at = 4 + GathererKind::BUILDABLE.len() + ShipyardKind::BUILDABLE.len() + BarracksKind::ALL.len();
                if was_on[at] && now_on[at] {
                    fort_tool.deactivate();
                }
            }
            path_tool.show_prompt(&style, &day);
            road_tool.show_prompt(&style, &day);
            bridge_tool.show_prompt(&style, &day);
            destroy_tool.show_prompt(&style, &day);
            for tool in &mut gatherer_tools {
                tool.show_prompt(&style, &day);
            }
            for tool in &mut shipyard_tools {
                tool.show_prompt(&style, &day);
            }
            for tool in &mut barracks_tools {
                tool.show_prompt(&style, &day);
            }
            fort_tool.show_prompt(&style, &day);
            if overlays_ui.is_open() && !overlays_was_open {
                options_ui.close();
                toolbar.close();
            } else if options_ui.is_open() && !options_was_open {
                overlays_ui.close();
                toolbar.close();
            } else if toolbar.is_open() && !toolbar_was_open {
                options_ui.close();
                overlays_ui.close();
            }
        }

        let mut answered = false;
        if let Some((kind, popup)) = asking.as_mut() {
            if let Some(typed) = popup.show(&style) {
                // Only keep the answer if it is saved too.
                let mut updated = day.clone();
                match kind.answer(&mut updated, &typed).and_then(|()| autosave.save_now(&saves, &updated)) {
                    Ok(()) => {
                        day = updated;
                        answered = true;
                        if matches!(kind, Asking::Person) {
                            placing_person = day.people.last().map(|p| p.id);
                        }
                    }
                    Err(message) => popup.fail(message),
                }
            }
        }
        if answered {
            asking = None;
        }

        if let Some(choice) = country_menu.show(&style, &day) {
            // Only keep the change if it is saved too.
            let mut updated = day.clone();
            match choice.apply(&mut updated).and_then(|()| autosave.save_now(&saves, &updated)) {
                Ok(()) => {
                    day = updated;
                    country_menu.done(&choice, &day);
                }
                Err(message) => country_menu.fail(message),
            }
        }

        if let Some(region) = claim_prompt.show(&style, &day) {
            // Only keep the claim if it is saved too.
            let mut updated = day.clone();
            match updated.claim_region(region).and_then(|()| autosave.save_now(&saves, &updated)) {
                Ok(()) => {
                    day = updated;
                    claim_prompt.claimed();
                }
                Err(message) => claim_prompt.fail(message),
            }
        }

        if let Some(transfer) = treasury.show(&style, &day) {
            // Only keep the transfer if it is saved too.
            let mut updated = day.clone();
            match transfer.apply(&mut updated).and_then(|()| autosave.save_now(&saves, &updated)) {
                Ok(()) => {
                    day = updated;
                    treasury.done();
                }
                Err(message) => treasury.fail(message),
            }
        }

        if advance_popup.show(&style) {
            // The day that ended is saved as it was, and the game goes on to the next, once no battle is left under way.
            let unfinished = under_way.first().map(|r| format!("Finish the battle in {} first: open it from the battle panel.", day.region_label(*r)));
            match unfinished.map_or_else(|| saves.advance(&day), Err) {
                Ok(next) => {
                    // The alerts about the day that ended are cleared, and those about the new day begin.
                    day_failures = alerts::Alert::new_failures(&day, &next);
                    alerts_ui.reset();
                    day = next;
                    autosave.reset(&day, get_time());
                    advance_popup.close();
                }
                Err(message) => advance_popup.fail(message),
            }
        }

        if let Some(change) = city_popup.show(&style, &day, &world) {
            // Only keep the change if it is saved too.
            let mut updated = day.clone();
            match change.apply(&mut updated).and_then(|()| autosave.save_now(&saves, &updated)) {
                Ok(()) => {
                    // A militia just raised is picked and shown, so that it is not hard to find on the map.
                    let raised = updated.militias.iter().find(|m| !day.militias.iter().any(|old| old.id == m.id)).map(|m| (m.id, vec2(m.x, m.z)));
                    day = updated;
                    if let Some((id, at)) = raised {
                        selected_ship = None;
                        selected_person = None;
                        move_error = None;
                        selected_militia = Some(id);
                        camera.fly_to(at, REGION_VIEW_DISTANCE);
                    }
                }
                Err(message) => city_popup.fail(message),
            }
        }
        if let Some(from) = city_popup.take_settle() {
            settling_from = Some(from);
        }

        if let Some(change) = shipyard_popup.show(&style, &day, &world) {
            // Only keep the change if it is saved too.
            let mut updated = day.clone();
            match change.apply(&mut updated).and_then(|()| autosave.save_now(&saves, &updated)) {
                Ok(()) => day = updated,
                Err(message) => shipyard_popup.fail(message),
            }
        }

        if let Some((target, joining, regions)) = join_prompt.show(&style, &day, &world) {
            // Only keep the army if it is saved too.
            let mut updated = day.clone();
            let joined = match joining {
                join_prompt::Joiner::Militia(unit) => updated.join_army(target, unit, regions),
                join_prompt::Joiner::Person(person) => updated.join_person(target, person, regions),
            };
            match joined.and_then(|()| autosave.save_now(&saves, &updated)) {
                Ok(()) => {
                    day = updated;
                    join_prompt.joined();
                    // The one that was picked is now where the other stands, and is shown with it as one army.
                    selected_militia = Some(target);
                }
                Err(message) => join_prompt.fail(message),
            }
        }

        if let Some((barracks, militia, region)) = train_prompt.show(&style, &day, &world) {
            // Only keep the training if it is saved too.
            let mut updated = day.clone();
            match updated.train_militia(barracks, militia, region).and_then(|()| autosave.save_now(&saves, &updated)) {
                Ok(()) => {
                    day = updated;
                    train_prompt.trained();
                }
                Err(message) => train_prompt.fail(message),
            }
        }

        if let Some(change) = barracks_popup.show(&style, &day) {
            // Only keep the change if it is saved too.
            let mut updated = day.clone();
            match change.apply(&mut updated).and_then(|()| autosave.save_now(&saves, &updated)) {
                Ok(()) => day = updated,
                Err(message) => barracks_popup.fail(message),
            }
        }

        fort_popup.typing = renaming.is_some();
        if let Some(change) = fort_popup.show(&style, &day, &world) {
            // Only keep the change if it is saved too. A militia that is still marching can't go into the fort until it has got there.
            let mut updated = day.clone();
            let result = match change.entering().filter(|who| walks.is_walking(*who)) {
                Some(who) => Err(format!("{} is still marching.", day.standing(who).map_or_else(|| "They".to_owned(), |s| s.name))),
                None => change.apply(&mut updated).and_then(|()| autosave.save_now(&saves, &updated)),
            };
            match result {
                Ok(()) => day = updated,
                Err(message) => fort_popup.fail(message),
            }
        }
        // A militia or person picked in a fort's garrison has their own popup.
        match fort_popup.take_details() {
            Some(occupant::Occupant::Militia(id)) => militia_popup.open(id),
            Some(occupant::Occupant::Person(id)) => person_popup.open(id),
            None => {}
        }

        if let Some(change) = gatherer_popup.show(&style, &day) {
            // Only keep the change if it is saved too.
            let mut updated = day.clone();
            match change.apply(&mut updated).and_then(|()| autosave.save_now(&saves, &updated)) {
                Ok(()) => day = updated,
                Err(message) => gatherer_popup.fail(message),
            }
        }

        person_popup.typing = renaming.is_some();
        if let Some(change) = person_popup.show(&style, &day) {
            // Only keep the change if it is saved too.
            let mut updated = day.clone();
            match change.apply(&mut updated).and_then(|()| autosave.save_now(&saves, &updated)) {
                Ok(()) => day = updated,
                Err(message) => person_popup.fail(message),
            }
        }

        // A militia popup that comes up from the army's is drawn from the next frame on.
        army_popup.typing = renaming.is_some();
        let army_change = army_popup.show(&style, &day, &world, militia_popup.is_open());
        militia_popup.typing = renaming.is_some();
        let militia_change = militia_popup.show(&style, &day, &world);
        let from_army = army_change.is_some();
        if let Some(change) = army_change.or(militia_change) {
            // Only keep the change if it is saved too. A militia that is still marching to where it was moved can't be
            // combined or split until it has got there.
            let mut updated = day.clone();
            let marching = change.militia().into_iter().flat_map(|id| day.army_of(id).into_iter().map(|m| m.id).collect::<Vec<_>>()).find(|id| walks.is_walking(*id));
            let result = match marching {
                Some(id) if !matches!(change, militia_popup::Change::Country(..) | militia_popup::Change::Siege(..) | militia_popup::Change::EndMoves(..) | militia_popup::Change::Garrison(..)) => Err(format!("{} is still marching.", day.militia(id).map_or("A militia", |m| m.title()))),
                _ => change.apply(&mut updated).and_then(|()| autosave.save_now(&saves, &updated)),
            };
            match result {
                Ok(()) => {
                    // A militia that has been combined into another is no longer there to be selected.
                    if selected_militia.is_some_and(|id| updated.militia(id).is_none()) {
                        selected_militia = None;
                    }
                    day = updated;
                    // A unit that has just started an army is shown as the army it now is.
                    if let militia_popup::Change::StartArmy(unit) = change {
                        if let Some(army) = day.army_id_of(unit).filter(|_| !from_army) {
                            militia_popup.close();
                            army_popup.open(army);
                        }
                    }
                }
                Err(message) if from_army => army_popup.fail(message),
                Err(message) => militia_popup.fail(message),
            }
        }
        if let Some(army) = militia_popup.take_army() {
            army_popup.open(army);
        }
        if let Some(id) = army_popup.take_details() {
            militia_popup.open(id);
        }

        ship_popup.typing = renaming.is_some();
        if let Some(change) = ship_popup.show(&style, &day, &world) {
            // Only keep the change if it is saved too. A ship that is still sailing to where it was moved can't be scrapped until it
            // has got there.
            let mut updated = day.clone();
            let sailing = walks.is_walking(change.ship()) && !matches!(change, ship_popup::Change::Country(..) | ship_popup::Change::EndMoves(..) | ship_popup::Change::Garrison(..));
            let result = if sailing {
                Err(format!("{} is still sailing.", day.ship(change.ship()).map_or("A ship", |s| s.title())))
            } else if let Some(who) = change.boarding().filter(|who| walks.is_walking(*who)) {
                Err(format!("{} is still marching.", day.standing(who).map_or_else(|| "They".to_owned(), |s| s.name)))
            } else {
                change.apply(&mut updated).and_then(|()| autosave.save_now(&saves, &updated))
            };
            match result {
                Ok(()) => {
                    if selected_ship.is_some_and(|id| updated.ship(id).is_none()) {
                        selected_ship = None;
                    }
                    day = updated;
                }
                Err(message) => ship_popup.fail(message),
            }
        }

        if let Some(change) = upkeep_popup.show(&style, &day) {
            // Only keep the change if it is saved too.
            let mut updated = day.clone();
            match change.apply(&mut updated).and_then(|()| autosave.save_now(&saves, &updated)) {
                Ok(()) => day = updated,
                Err(message) => upkeep_popup.fail(message),
            }
        }

        // A militia or person picked in a transport's list has their own popup.
        match ship_popup.take_details() {
            Some(occupant::Occupant::Militia(id)) => militia_popup.open(id),
            Some(occupant::Occupant::Person(id)) => person_popup.open(id),
            None => {}
        }
        // A name clicked in a popup is changed where it is.
        let clicked_name = army_popup.take_rename().map(|(id, at)| (Subject::Army(id), at))
            .or_else(|| militia_popup.take_rename().map(|(id, at)| (Subject::Militia(id), at)))
            .or_else(|| ship_popup.take_rename().map(|(id, at)| (Subject::Ship(id), at)))
            .or_else(|| fort_popup.take_rename().map(|(id, at)| (Subject::Fort(id), at)))
            .or_else(|| person_popup.take_rename().map(|id| (Subject::Person(id), At::Title)));
        if let Some((subject, at)) = clicked_name {
            renaming = NameBox::new(&day, subject, at);
        }
        // The textbox goes over the name, wherever that is, once what it is on has been drawn.
        let mut renamed = false;
        if let Some(name_box) = renaming.as_mut() {
            let subject = name_box.subject;
            // Where it goes, and the size of its letters, unless what it was on is gone.
            let place = match name_box.at {
                at @ (At::Title | At::Row) => {
                    let rect = match subject {
                        Subject::Army(id) => (army_popup.showing() == Some(id)).then(|| army_popup.name_rect(at)),
                        Subject::Militia(id) => (militia_popup.showing() == Some(id)).then(|| militia_popup.name_rect(at)),
                        Subject::Ship(id) => (ship_popup.showing() == Some(id)).then(|| ship_popup.name_rect(at)),
                        Subject::Fort(id) => (fort_popup.showing() == Some(id)).then(|| fort_popup.name_rect(at)),
                        Subject::Person(id) => (person_popup.showing() == Some(id)).then(|| person_popup.name_rect()),
                        _ => None,
                    };
                    rect.map(|rect| (rect, if at == At::Title { 20 } else { 14 }))
                }
                At::Map(point) => region_labels::label_at(&world, &eye, point).filter(|_| !modal && options.show_named_places).map(|on| (Rect::new(on.x - 110.0, on.y - 14.0, 220.0, 28.0), 15)),
            };
            match place.filter(|_| subject.name(&day).is_some()) {
                Some((rect, size)) => match name_box.show(&style, rect, size) {
                    Some(name_box::Done::Save(typed)) => {
                        // Only keep the name if it is saved too.
                        let mut updated = day.clone();
                        match subject.rename(&mut updated, &typed).and_then(|()| autosave.save_now(&saves, &updated)) {
                            Ok(()) => {
                                day = updated;
                                renamed = true;
                            }
                            Err(message) => name_box.fail(message),
                        }
                    }
                    Some(name_box::Done::GiveUp) => renamed = true,
                    None => {}
                },
                None => renamed = true,
            }
        }
        if renamed {
            renaming = None;
        }

        let mut founded = false;
        if let Some((at, popup)) = naming_city.as_mut() {
            if let Some(typed) = popup.show(&style) {
                // Only keep the city if it is saved too.
                let mut updated = day.clone();
                let region = world.region_at(at.x, at.y).map(|r| r.raw());
                let made = match settling_from {
                    Some(from) => updated.settle_city(from, &typed[0], at.x, at.y, region),
                    None => updated.found_city(&typed[0], at.x, at.y, region),
                };
                match made.and_then(|()| autosave.save_now(&saves, &updated)) {
                    Ok(()) => {
                        day = updated;
                        settling_from = None;
                        camera.fly_to(*at, NEW_CITY_VIEW_DISTANCE);
                        founded = true;
                    }
                    Err(message) => popup.fail(message),
                }
            }
        }
        if founded {
            naming_city = None;
        }
        if naming_city.as_mut().is_some_and(|(_, popup)| popup.take_cancel()) {
            naming_city = None;
        }

        let mut named = false;
        if let Some((region, popup)) = naming_region.as_mut() {
            if let Some(typed) = popup.show(&style) {
                // Only keep the name if it is saved too.
                let mut updated = day.clone();
                match updated.set_region_name(*region, &typed[0]).and_then(|()| updated.assign_region(*region, &typed[1])).and_then(|()| autosave.save_now(&saves, &updated)) {
                    Ok(()) => {
                        day = updated;
                        named = true;
                    }
                    Err(message) => popup.fail(message),
                }
            }
        }
        if named {
            naming_region = None;
        }
        if naming_region.as_mut().is_some_and(|(_, popup)| popup.take_cancel()) {
            naming_region = None;
        }

        let mut noted = false;
        if let Some(popup) = noting.as_mut() {
            if let Some(typed) = popup.show(&style) {
                // Only keep the note if it is saved too.
                let mut updated = day.clone();
                match updated.add_note(&typed[0]).and_then(|()| autosave.save_now(&saves, &updated)) {
                    Ok(()) => {
                        day = updated;
                        noted = true;
                    }
                    Err(message) => popup.fail(message),
                }
            }
        }
        if noted {
            noting = None;
        }
        if noting.as_mut().is_some_and(Popup::take_cancel) {
            noting = None;
        }

        // "Change title" in the person popup closes it and opens the popup for their title and name.
        if let Some(person) = person_popup.take_edit().and_then(|id| day.person(id)) {
            let title_type = day.title_type(person.title_type).map_or("", |t| t.name.as_str());
            editing_person = Some((person.id, Popup::edit_person(&person.name, &person.title, title_type, day.title_types.iter().map(|t| t.name.clone()).collect())));
        }
        let mut edited = false;
        if let Some((id, popup)) = editing_person.as_mut() {
            if let Some(typed) = popup.show(&style) {
                // Only keep the change if it is saved too.
                let mut updated = day.clone();
                match updated.edit_person(*id, &typed[0], &typed[1], &typed[2]).and_then(|()| autosave.save_now(&saves, &updated)) {
                    Ok(()) => {
                        day = updated;
                        edited = true;
                    }
                    Err(message) => popup.fail(message),
                }
            }
        }
        if edited {
            editing_person = None;
        }
        if editing_person.as_mut().is_some_and(|(_, popup)| popup.take_cancel()) {
            editing_person = None;
        }

        let mut introduced = false;
        if let Some(popup) = introducing.as_mut() {
            if let Some(typed) = popup.show(&style) {
                // Only keep the person if they are saved too.
                let mut updated = day.clone();
                match Asking::Person.answer(&mut updated, &typed).and_then(|()| autosave.save_now(&saves, &updated)) {
                    Ok(()) => {
                        day = updated;
                        introduced = true;
                        // They are put on the map next.
                        placing_person = day.people.last().map(|p| p.id);
                        selected_militia = None;
                        selected_ship = None;
                        selected_person = None;
                    }
                    Err(message) => popup.fail(message),
                }
            }
        }
        if introduced {
            introducing = None;
        }
        if introducing.as_mut().is_some_and(Popup::take_cancel) {
            introducing = None;
        }
        next_frame().await;
    }

    autosave.flush(&saves, &day);
    if let Some(message) = autosave.error() {
        eprintln!("{message}");
    }
}

/// Shows why the game couldn't start, until the window is closed.
async fn show_error(style: &Style, message: &str) {
    loop {
        if is_key_pressed(KeyCode::Escape) {
            return;
        }
        clear_background(Color::new(0.1, 0.1, 0.12, 1.0));
        style.text(message, 24.0, 48.0, 22, Weight::Regular, WHITE);
        style.text("Press Esc to quit.", 24.0, 80.0, 18, Weight::Regular, GRAY);
        next_frame().await;
    }
}
