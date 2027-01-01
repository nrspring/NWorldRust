//! The game. It begins with the opening screen, where the player says where the data of the game
//! is. Then it opens the map and the saved game that are there. `world_view_bevy` shows the map,
//! and lets the player move around. In a new game, the player founds a country first.
//!
//! `game.rs` has the state of the game and its files, and `day.rs` what is in them. The other
//! modules show that, and ask the player what to change.

mod aim;
mod alert;
mod ammunition;
mod armies;
mod arming;
mod arming_part;
mod army_drop;
mod battle;
mod battle_broadside;
mod battle_clash;
mod battle_combat;
mod battle_earthworks;
mod battle_first;
mod battle_forts;
mod battle_garrison;
mod battle_lines;
mod battle_menu;
mod battle_naming;
mod battle_replay;
mod battle_report;
mod battle_ruins;
mod battle_saves;
mod battle_scene;
mod battle_ships;
mod battle_turns;
mod blur;
mod build_dialog;
mod building_dialog;
mod building_signs;
mod buildings;
mod calendar;
mod camps;
mod cards;
mod cargo;
mod cargo_part;
mod cheats;
mod claims;
mod coast;
mod colors;
mod country_areas;
mod country_dialog;
mod crowds;
mod daily;
mod data_folder;
mod day;
mod day_menu;
mod destroying;
mod dialogs;
mod dragging;
mod factories;
mod factory_part;
mod flag;
mod fleet_drop;
mod footer;
mod forecast;
mod formations;
mod fort_store;
mod forts;
mod founding;
mod game;
mod garrison;
mod ground;
mod header;
mod ids;
mod json;
mod labeling;
mod map_labels;
mod meetings;
mod mending;
mod mending_part;
mod menus;
mod moves;
mod mustering;
mod names;
mod news;
mod newsreel;
mod opening;
mod orders;
mod overlays;
mod palette;
mod people;
mod pins;
mod placing;
mod production;
mod progress;
mod radial;
mod raising;
mod ranks;
mod reach;
mod recording;
mod region_labels;
mod region_naming;
mod replay;
mod resupplying;
mod roadblocks;
mod roads;
mod rules;
mod settings;
mod ships;
mod shores;
mod shortage;
mod signs;
mod site;
mod stock;
mod store_part;
mod subject;
mod subject_dialog;
mod supply;
mod supply_switch;
mod tiles;
mod towns;
mod trade;
mod trade_dialog;
mod troops;
mod units;
mod walks;
mod wear;

use alert::AlertPlugin;
use battle::BattlePlugin;
use bevy::prelude::*;
use blur::BlurPlugin;
use building_signs::BuildingSignsPlugin;
use claims::ClaimsPlugin;
use country_areas::CountryAreasPlugin;
use dialogs::DialogsPlugin;
use dragging::DraggingPlugin;
use flag::FlagPlugin;
use footer::FooterPlugin;
use forecast::ForecastPlugin;
use founding::FoundingPlugin;
use header::HeaderPlugin;
use map_labels::MapLabelsPlugin;
use menus::MenusPlugin;
use opening::OpeningPlugin;
use palette::PalettePlugin;
use people::PeoplePlugin;
use pins::PinsPlugin;
use radial::RadialPlugin;
use region_labels::RegionLabelsPlugin;
use replay::ReplayPlugin;
use towns::TownsPlugin;
use world_view_bevy::{WorldViewPlugin, model_files::ModelFilesPlugin};

/// The name of the game, as it is in the title bar.
const TITLE: &str = "NWorld";

fn main() {
    App::new()
        .add_plugins(ModelFilesPlugin)
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: TITLE.into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((
            WorldViewPlugin,
            (MenusPlugin, HeaderPlugin, ForecastPlugin, FooterPlugin),
            (FlagPlugin, TownsPlugin, CountryAreasPlugin),
            (PeoplePlugin, ClaimsPlugin, BuildingSignsPlugin),
            (
                FoundingPlugin,
                DialogsPlugin,
                PalettePlugin,
                (RadialPlugin, DraggingPlugin, BattlePlugin),
                (BlurPlugin, AlertPlugin, PinsPlugin, ReplayPlugin),
                (RegionLabelsPlugin, MapLabelsPlugin),
            ),
            OpeningPlugin {
                settings: settings::file(),
            },
        ))
        .run();
}
