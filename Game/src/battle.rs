//! The battle map: one region on its own, with the ground, the trees and rocks, and whatever stands in it, for where the units
//! of two or more countries have come face to face. It stands outside the days of the game, with turns of its own (see
//! [`crate::turns`]): it starts from the day as it is when it is first opened, and changes nothing in it. A battle that is left
//! is taken up again where it was, for as long as the game is open and the units in its region stay as they were in the day.
//!
//! The units that make a region contested are militia and ships, those in forts too. People and buildings are shown, but a
//! person on their own, or a city or fort with nobody of its country's army in it, makes no battle.

use macroquad::models::{draw_mesh, Mesh};
use macroquad::prelude::*;
use nworld_map::region_map::RegionMap;
use nworld_map::regions::RegionId;
use nworld_map::world::{World, CELL_SIZE};
use nworld_view::style::{self, Style, Weight};
use nworld_view::{mouse_ray, pick_terrain, MapView};

use crate::camera::GameCamera;
use crate::combat::{self, BattleResult};
use crate::day::DaySave;
use crate::format::{capitalized, thousands};
use crate::newsreel::{Event, News};
use crate::formation;
use crate::idle_units::Unit;
use crate::ids::{self, CountryId, Guid, MilitiaId};
use crate::miniatures::{Look, Moment};
use crate::movement::Reach;
use crate::movement_mesh;
use crate::movement_view::network_of;
use crate::path::Kind;
use crate::pieces::{self, Token};
use crate::path_view::PathRenderer;
use crate::placement::ClickTracker;
use crate::turns::{self, Turns};
use crate::bridge_view::BridgeRenderer;
use crate::walk::{self, Walks};
use crate::{barracks_view, fort_view, gatherer_view, greyscale, hud, militia_view, person_view, ship_view, shipyard_view, unit_bubbles};

const MARGIN: f32 = 16.0;
const BAR_HEIGHT: f32 = 56.0;
const PANEL_WIDTH: f32 = 300.0;
const ROW: f32 = 20.0;

/// A region where the units of two or more countries stand.
#[derive(Clone, Debug, PartialEq)]
pub struct Contest {
    pub region: RegionId,
    /// The countries with units there, in the order the game has its countries.
    pub countries: Vec<CountryId>,
}

/// The number of the region at (`x`, `z`), if there is one.
fn number_at(world: &World, x: f32, z: f32) -> Option<u16> {
    world.region_at(x, z).map(|r| r.raw())
}

/// The regions where militia or ships of two or more countries stand, in order of their numbers.
pub fn contests(world: &World, day: &DaySave) -> Vec<Contest> {
    let units = day.militias.iter().map(|m| (m.country, m.x, m.z)).chain(day.ships.iter().map(|s| (s.country, s.x, s.z)));
    let mut there: Vec<(u16, CountryId)> = units.filter_map(|(country, x, z)| Some((number_at(world, x, z)?, country))).collect();
    there.sort_by_key(|(region, _)| *region);
    let mut found = Vec::new();
    for group in there.chunk_by(|a, b| a.0 == b.0) {
        let countries: Vec<CountryId> = day.countries.iter().map(|c| c.id).filter(|id| group.iter().any(|(_, c)| c == id)).collect();
        if countries.len() > 1 {
            if let Some(region) = RegionId::from_raw(group[0].0) {
                found.push(Contest { region, countries });
            }
        }
    }
    found
}

/// A copy of `day` with only what is in the region numbered `region`: its units, people, cities, buildings, paths, roads and
/// bridges. The countries are all kept, since what is there belongs to them. The units are formed up (see
/// [`formation::form_up`]), and with the copy comes which way each militia faces.
pub fn only_region(world: &World, day: &DaySave, region: u16) -> (DaySave, Vec<(MilitiaId, Vec2)>) {
    let here = |x: f32, z: f32| number_at(world, x, z) == Some(region);
    let mut shown = day.clone();
    shown.militias.retain(|m| here(m.x, m.z));
    shown.ships.retain(|s| here(s.x, s.z));
    shown.people.retain(|p| p.at.is_some_and(|(x, z)| here(x, z)));
    shown.cities.retain(|c| here(c.x, c.z));
    shown.gatherers.retain(|g| g.region == region);
    shown.shipyards.retain(|s| s.region == Some(region) || here(s.x, s.z));
    shown.barracks.retain(|b| b.region == Some(region) || here(b.x, b.z));
    shown.forts.retain(|f| f.region == Some(region) || here(f.x, f.z));
    shown.paths.retain(|s| s.region == region);
    shown.roads.retain(|s| s.region == region);
    shown.bridge_links.retain(|l| l.region == region);
    shown.road_links.retain(|l| l.region == region);
    shown.bridges.retain(|b| b.regions.contains(&Some(region)) || here(b.first.x, b.first.z) || here(b.second.x, b.second.z));
    let facing = formation::form_up(world, &mut shown, region);
    (shown, facing)
}

/// The piece that stands for the city at (`x`, `z`), for a camera at `eye`. A city's houses would cover much of a region,
/// so on a battle map it is only this.
fn town(world: &World, x: f32, z: f32, eye: Vec3) -> Token {
    Token::at(world, Look::Town, x, z, eye)
}

/// Draws the cities of `shown` as seen by the camera that is set, which is at `eye`.
fn draw_towns(world: &World, shown: &DaySave, eye: Vec3, time: f32) {
    let models = shown.cities.iter().map(|city| {
        let country = shown.country(city.country).map_or(GRAY, |c| c.color.color());
        town(world, city.x, city.z, eye).model(Mat3::IDENTITY, country, Moment { time, busy: false })
    });
    pieces::draw_models(eye, Vec4::ZERO, models);
}

/// The corners of the smallest box, along x and z, that holds the region: the one with the least of each, and the most.
fn bounds(world: &World, region: u16) -> Option<(Vec2, Vec2)> {
    let (across, _) = world.samples();
    let half = world.half_extents();
    let mut found: Option<(Vec2, Vec2)> = None;
    for (k, _) in world.regions().iter().enumerate().filter(|(_, r)| **r == region) {
        let at = vec2((k % across) as f32, (k / across) as f32) * CELL_SIZE - half;
        found = Some(found.map_or((at, at), |(least, most)| (least.min(at), most.max(at))));
    }
    found
}

/// A line of the list of what is on the battle map: what it says, and whether it heads a country's part.
#[derive(Debug, PartialEq)]
pub struct Line {
    pub text: String,
    pub heading: Option<CountryId>,
}

/// What there is of each country in `shown`, which has only what is in the region: the country, and then its militia, ships,
/// people, cities and forts. A country with nothing there is left out.
pub fn roster(shown: &DaySave) -> Vec<Line> {
    let mut lines = Vec::new();
    for country in &shown.countries {
        let id = country.id;
        let mut theirs: Vec<String> = Vec::new();
        for m in shown.militias.iter().filter(|m| m.country == id) {
            let inside = if m.in_fort.is_some() { ", in a fort" } else if m.aboard.is_some() { ", aboard" } else { "" };
            theirs.push(format!("{} · {} {}{inside}", m.title(), thousands(m.members), m.kind_label().to_lowercase()));
        }
        theirs.extend(shown.ships.iter().filter(|s| s.country == id).map(|s| format!("{} · {}", s.title(), s.kind.noun())));
        theirs.extend(shown.people.iter().filter(|p| p.country == Some(id)).map(|p| format!("{} · {}", p.name, p.title)));
        theirs.extend(shown.cities.iter().filter(|c| c.country == id).map(|c| format!("{} · city of {}", c.name, thousands(c.population))));
        theirs.extend(shown.forts.iter().filter(|f| f.country == id).map(|f| if f.name.is_empty() { f.title().to_owned() } else { format!("{} · {}", f.name, f.size.noun()) }));
        if !theirs.is_empty() {
            lines.push(Line { text: country.name.clone(), heading: Some(id) });
            lines.extend(theirs.into_iter().map(|text| Line { text, heading: None }));
        }
    }
    lines
}

/// What the countries of a contest are called, as they are said together: "Aldoria and Brevon".
pub fn names(day: &DaySave, countries: &[CountryId]) -> String {
    let names: Vec<&str> = countries.iter().map(|id| day.country_name(*id)).collect();
    match names.as_slice() {
        [only] => (*only).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        [] => String::new(),
    }
}

/// The panel on the main map that lists the contested regions, each of which can be clicked to open its battle map. It is
/// only there while some region is contested.
#[derive(Default)]
pub struct BattlePanel {
    rect: Rect,
}

impl BattlePanel {
    /// Whether the mouse is over it, and so is not for the map.
    pub fn has_mouse(&self, mouse: Vec2) -> bool {
        self.rect.contains(mouse)
    }

    /// Draws it with its top at `top`, and returns the region the player clicked. `covered` says that something is drawn over
    /// the mouse's place, which then isn't for this.
    /// Those in `under_way` have a battle that was left before it was over.
    pub fn show(&mut self, style: &Style, day: &DaySave, contests: &[Contest], under_way: &[RegionId], top: f32, covered: bool) -> Option<RegionId> {
        if contests.is_empty() {
            self.rect = Rect::default();
            return None;
        }
        let mouse = if covered { vec2(f32::MIN, f32::MIN) } else { Vec2::from(mouse_position()) };
        let clicked = is_mouse_button_pressed(MouseButton::Left) && !covered;
        let rows = contests.len().min(5);
        let panel = Rect::new(MARGIN, top, PANEL_WIDTH, 34.0 + rows as f32 * 38.0 + if contests.len() > rows { 20.0 } else { 6.0 });
        self.rect = panel;
        style::card(panel, 10.0, style::GLASS);
        style::rounded_rect_lines(panel, 10.0, 1.5, Color::new(style::ERROR.r, style::ERROR.g, style::ERROR.b, 0.7));
        style.text_mid("FACE TO FACE: OPEN BATTLE MAP", panel.x + 12.0, panel.y + 18.0, 10, Weight::Semibold, style::TEXT);
        let mut picked = None;
        for (k, contest) in contests.iter().take(rows).enumerate() {
            let row = Rect::new(panel.x + 6.0, panel.y + 32.0 + k as f32 * 38.0, panel.w - 12.0, 36.0);
            if row.contains(mouse) {
                style::rounded_rect(row, 6.0, style::HOVER);
                if clicked {
                    picked = Some(contest.region);
                }
            }
            style.text_mid(&capitalized(&day.region_label(contest.region.raw())), row.x + 8.0, row.y + 11.0, 13, Weight::Semibold, style::TEXT);
            let going = if under_way.contains(&contest.region) { " · battle under way" } else { "" };
            let who = hud::wrap(style, &format!("{}{going}", names(day, &contest.countries)), 11, row.w - 16.0).into_iter().next().unwrap_or_default();
            style.text_mid(&who, row.x + 8.0, row.y + 27.0, 11, Weight::Regular, style::TEXT_MUTED);
        }
        if contests.len() > rows {
            style.text_mid(&format!("and {} more", contests.len() - rows), panel.x + 14.0, panel.bottom() - 10.0, 10, Weight::Regular, style::TEXT_MUTED);
        }
        picked
    }
}

/// What of the day a battle started from: each militia and ship in the region, how many are in it and where it is.
fn mustered(world: &World, day: &DaySave, region: u16) -> Vec<(Guid, u32, u32, u32)> {
    let militia = day.militias.iter().map(|m| (Guid::from(m.id), m.members, m.x, m.z));
    let ships = day.ships.iter().map(|s| (Guid::from(s.id), 0, s.x, s.z));
    militia.chain(ships).filter(|&(_, _, x, z)| number_at(world, x, z) == Some(region)).map(|(id, members, x, z)| (id, members, x.to_bits(), z.to_bits())).collect()
}

/// How many members each country lost in a battle that started with the militia `start` (each with its country and members),
/// is now as `shown` has it, and has seen those in `destroyed` destroyed: in the order the game has its countries, leaving out
/// those that lost none.
fn losses(shown: &DaySave, start: &[(MilitiaId, CountryId, u32)], destroyed: &[MilitiaId]) -> Vec<(CountryId, u32)> {
    let mut found: Vec<(CountryId, u32)> = Vec::new();
    for &(id, country, members) in start {
        let now = if destroyed.contains(&id) { 0 } else { shown.militia(id).map_or(members, |m| m.members) };
        match found.iter_mut().find(|(c, _)| *c == country) {
            Some(entry) => entry.1 += members - now,
            None => found.push((country, members - now)),
        }
    }
    found.retain(|(_, lost)| *lost > 0);
    found.sort_by_key(|(c, _)| shown.countries.iter().position(|k| k.id == *c));
    found
}

/// Puts into `day` what a battle in the region numbered `region` cost (see [`losses`]), which ended with `result`: the members
/// each militia lost, and those destroyed gone, with nothing else of them changed. It is told in the newsreel, and with `take`
/// the winner takes the region. An error says why it can't be done.
fn put_into(day: &mut DaySave, shown: &DaySave, start: &[(MilitiaId, CountryId, u32)], destroyed: &[MilitiaId], region: u16, result: BattleResult, take: bool) -> Result<(), String> {
    for militia in &mut day.militias {
        if let Some(now) = shown.militia(militia.id).filter(|_| start.iter().any(|(id, _, _)| *id == militia.id)) {
            militia.members = now.members;
        }
    }
    day.militias.retain(|m| !destroyed.contains(&m.id));
    day.newsreel.push(News::happening(Event::BattleFought { region, result, losses: losses(shown, start, destroyed) }));
    if take {
        let winner = result.winner().ok_or("Nobody won the battle.")?;
        day.set_region_owner(region, Some(winner))?;
    }
    Ok(())
}

/// What the battle map asks of the game after a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// It stays up.
    Stay,
    /// It is left for now, to be taken up again.
    Back,
    /// The battle is over, and what it cost is to be put into the day, with the region taken by the winner if `take`.
    Apply { take: bool },
}

/// The battle map of one region.
pub struct BattleMap {
    region: RegionId,
    camera: GameCamera,
    /// What is in the region, as it was when the map was opened.
    shown: DaySave,
    paths: PathRenderer,
    roads: PathRenderer,
    bridges: BridgeRenderer,
    /// The units walking to where they were moved, and which way each faces.
    walks: Walks,
    turns: Turns,
    /// What of the day it started from (see [`mustered`]).
    mustered: Vec<(Guid, u32, u32, u32)>,
    /// The unit that was clicked, which shows where it can go.
    selected: Option<Unit>,
    /// Where the selected unit can go, and the tint that shows it, once worked out.
    reach: Option<Reach>,
    meshes: Vec<Mesh>,
    clicks: ClickTracker,
    /// What there is to say at the bottom of the screen, other than what to do.
    note: Option<String>,
    /// How far down the list of what is there is scrolled.
    scroll: usize,
    /// Each militia there was at the start, whose it was and how many it had.
    start: Vec<(MilitiaId, CountryId, u32)>,
    /// The militia that have been destroyed.
    destroyed: Vec<MilitiaId>,
    /// What has happened, the latest last.
    log: Vec<String>,
    /// Why the battle couldn't be put into the game, the last time it was tried.
    failure: Option<String>,
    /// How it ended, once it has, and whether the winner can take the region or why not.
    result: Option<(BattleResult, Result<bool, String>)>,
}

impl BattleMap {
    /// The battle map of `region`: the one among `left` if it is still what `day` has there, and otherwise a new one from
    /// `day`, or `None` if the map has no such region. `view` is set to draw only that region, with its trees, rocks and ore
    /// flat, until [`close`](Self::close).
    pub fn open(world: &World, view: &mut MapView, day: &DaySave, region: RegionId, left: &mut Vec<Self>) -> Option<Self> {
        let earlier = left.iter().position(|battle| battle.region == region).map(|k| left.remove(k));
        let mustered = mustered(world, day, region.raw());
        if let Some(mut battle) = earlier.filter(|battle| battle.mustered == mustered) {
            Self::show_only(world, view, region);
            battle.camera.skip_frame();
            battle.clicks = ClickTracker::default();
            battle.select(None);
            return Some(battle);
        }
        let camera = GameCamera::over(world, bounds(world, region.raw())?);
        Self::show_only(world, view, region);
        let (mut shown, facing) = only_region(world, day, region.raw());
        let mut walks = Walks::default();
        for (id, way) in facing {
            walks.face(id, walk::yaw_of(way));
        }
        let shown_start: Vec<(MilitiaId, CountryId, u32)> = shown.militias.iter().map(|m| (m.id, m.country, m.members)).collect();
        let turns = Turns::new(turns::sides(&shown), day.region_owner(region.raw()), &mut ids::random_unit);
        let mut note = None;
        if let Some(first) = turns.country() {
            turns::begin(&mut shown, first);
            let name = shown.country_name(first);
            note = Some(match turns.defender {
                Some(_) => format!("{name} holds this ground, and moves first."),
                None => format!("Neither side holds this ground: {name} was drawn to move first."),
            });
        }
        Some(Self {
            region,
            camera,
            shown,
            paths: PathRenderer::new(Kind::Path),
            roads: PathRenderer::new(Kind::Road),
            bridges: BridgeRenderer::default(),
            walks,
            scroll: 0,
            turns,
            mustered,
            selected: None,
            reach: None,
            meshes: Vec::new(),
            clicks: ClickTracker::default(),
            note,
            start: shown_start,
            destroyed: Vec::new(),
            log: Vec::new(),
            failure: None,
            result: None,
        })
    }

    /// The region it is fought in.
    pub fn region(&self) -> RegionId {
        self.region
    }

    /// Whether it is still what `day` has in its region, and so can be taken up again.
    pub fn is_current(&self, world: &World, day: &DaySave) -> bool {
        self.mustered == mustered(world, day, self.region.raw())
    }

    /// How many members each country there has lost, in the order the game has its countries, leaving out those that lost none.
    pub fn losses(&self) -> Vec<(CountryId, u32)> {
        losses(&self.shown, &self.start, &self.destroyed)
    }

    /// Puts what the battle cost into `day`, which must be what it was fought from: the members each militia lost, and those
    /// destroyed gone. The movement points are left as they were. It is told in the newsreel, and with `take` the winner takes
    /// the region. An error says why it can't be done.
    pub fn apply(&self, day: &mut DaySave, take: bool) -> Result<(), String> {
        let (result, _) = self.result.clone().ok_or("The battle isn't over yet.")?;
        put_into(day, &self.shown, &self.start, &self.destroyed, self.region.raw(), result, take)
    }

    /// Sees whether the battle is over, now that a country may have been beaten or may have withdrawn: when one is left, or none.
    fn check_over(&mut self, withdrew: bool) {
        let there = turns::sides(&self.shown);
        if self.turns.keep_only(|id| there.contains(&id)) {
            if let Some(country) = self.turns.country() {
                turns::begin(&mut self.shown, country);
            }
        }
        match self.turns.sides() {
            [winner] => self.finish(BattleResult::Won { winner: *winner, withdrew }),
            [] => self.finish(BattleResult::Draw),
            _ => {}
        }
    }

    /// Ends the battle with `result`.
    fn finish(&mut self, result: BattleResult) {
        self.select(None);
        let owner = self.shown.region_owner(self.region.raw());
        let take = match result {
            BattleResult::Won { winner, .. } if Some(winner) != owner => {
                let mut trial = self.shown.clone();
                trial.set_region_owner(self.region.raw(), Some(winner)).map(|()| true)
            }
            _ => Ok(false),
        };
        self.result = Some((result, take));
    }

    /// The country whose turn it is leaves the field: its units are out of the battle, as they are, and the battle goes on
    /// without it.
    fn withdraw(&mut self) {
        let Some(country) = self.turns.country() else { return };
        self.log.push(format!("{} withdraws", self.shown.country_name(country)));
        self.shown.militias.retain(|m| m.country != country);
        self.shown.ships.retain(|s| s.country != country);
        self.check_over(true);
    }

    /// Has `view` draw only `region`.
    fn show_only(world: &World, view: &mut MapView, region: RegionId) {
        view.set_only_region(world, Some(region));
        // Trees, rocks and ore lie flat here, so that no unit is hidden among them.
        view.set_flat_props(true);
    }

    /// Selects `unit`, or nothing.
    fn select(&mut self, unit: Option<Unit>) {
        self.selected = unit;
        self.reach = None;
        self.meshes.clear();
    }

    /// Ends the turn that is being taken, and the battle once it has gone its full length.
    fn end_turn(&mut self) {
        self.turns.end();
        self.select(None);
        self.note = None;
        if self.turns.round > combat::MOST_ROUNDS {
            let result = self.turns.defender.filter(|id| self.turns.sides().contains(id)).map_or(BattleResult::Draw, |defender| BattleResult::Held { defender });
            self.finish(result);
        } else if let Some(country) = self.turns.country() {
            turns::begin(&mut self.shown, country);
        }
    }

    /// The militia the picked unit is, if it is one.
    fn picked_militia(&self) -> Option<MilitiaId> {
        match self.selected {
            Some(Unit::Militia(id)) => Some(id),
            _ => None,
        }
    }

    /// The unit the ray goes through.
    fn unit_under(&self, world: &World, ray: (Vec3, Vec3)) -> Option<Unit> {
        militia_view::under_ray(ray, world, &self.shown.militias, &self.walks)
            .map(Unit::Militia)
            .or_else(|| ship_view::under_ray(ray, world, &self.shown.ships, &self.walks).map(Unit::Ship))
            .or_else(|| person_view::under_ray(ray, world, &self.shown, &self.walks).map(Unit::Person))
    }

    /// A click on the map: on a unit of the country whose turn it is, it picks it, and on a tinted spot it moves the one picked.
    fn click(&mut self, world: &World, eye: &Camera3D, mouse: Vec2) {
        self.note = None;
        if let Some(unit) = self.unit_under(world, mouse_ray(eye, mouse)) {
            let country = turns::country_of(&self.shown, unit);
            if country == self.turns.country() {
                self.select((self.selected != Some(unit)).then_some(unit));
            } else if let (Some(attacker), Unit::Militia(target)) = (self.picked_militia(), unit) {
                match combat::attack_problem(&self.shown, attacker, target, self.turns.country()) {
                    Ok(ranged) => {
                        let told = combat::strike(&mut self.shown, attacker, target, ranged, (ids::random_unit(), ids::random_unit()), &mut self.destroyed);
                        self.note = Some(told.clone());
                        self.log.push(format!("Round {} · {told}", self.turns.round));
                        self.select(None);
                        self.check_over(false);
                    }
                    Err(message) => self.note = Some(message),
                }
            } else if self.selected.is_some() {
                self.note = Some("Only militia attack, and only militia can be attacked, so far.".to_owned());
            } else {
                self.note = self.turns.country().map(|id| format!("It is {}'s turn: pick one of its units first.", self.shown.country_name(id)));
            }
            return;
        }
        let Some(unit) = self.selected else { return };
        let moved = match (pick_terrain(eye, world, mouse), &self.reach) {
            (Some(at), Some(reach)) => turns::advance(&mut self.shown, reach, unit, at),
            _ => Ok(None),
        };
        match moved {
            Ok(Some(way)) => {
                match unit {
                    Unit::Militia(id) => self.walks.start(id, &way),
                    Unit::Ship(id) => self.walks.start(id, &way),
                    Unit::Person(id) => self.walks.start(id, &way),
                }
                // It stays picked, and what it can still do is worked out again when it gets there.
                self.select(Some(unit));
            }
            Ok(None) => self.select(None),
            Err(message) => self.note = Some(message),
        }
    }

    /// Has `view` draw the whole map again.
    pub fn close(&self, world: &World, view: &mut MapView) {
        view.set_only_region(world, None);
        view.set_flat_props(false);
    }

    /// Takes the keyboard and mouse for this frame and draws the battle map, `dt` seconds after the last frame and `time`
    /// seconds into the game. Returns what the game is to do: the button at the top leaves it, and so does Esc with no unit
    /// picked. The other buttons at the top, and Enter, end the turn and withdraw; once it is over, the buttons of the card
    /// that says how it ended put it into the game.
    pub fn frame(&mut self, style: &Style, world: &World, region_map: &RegionMap, view: &mut MapView, dt: f32, time: f32) -> Step {
        let mouse = Vec2::from(mouse_position());
        let lines = roster(&self.shown);
        let room = (((screen_height() - BAR_HEIGHT - MARGIN * 3.0 - 20.0) / ROW) as usize).max(3);
        let rows = lines.len().min(room);
        let panel = Rect::new(screen_width() - PANEL_WIDTH - MARGIN, BAR_HEIGHT + MARGIN, PANEL_WIDTH, rows as f32 * ROW + 20.0);
        let back = Rect::new(screen_width() - MARGIN - 160.0, 10.0, 160.0, 36.0);
        let end = Rect::new(back.x - 10.0 - 130.0, 10.0, 130.0, 36.0);
        let withdraw = Rect::new(end.x - 10.0 - 110.0, 10.0, 110.0, 36.0);
        self.walks.update(dt);
        let over = self.result.is_some();
        let summary = summary_card();
        let over_interface = mouse.y < BAR_HEIGHT || (rows > 0 && panel.contains(mouse)) || (over && summary.contains(mouse));

        self.camera.update(world, dt, !over_interface);
        let eye = self.camera.camera(world);
        view.set_show_regions(false);
        view.set_show_region_colors(false);
        view.set_greyscale(false);
        greyscale::set(None);
        // The units and buildings are small here, to leave room between them.
        pieces::set_board(true);
        view.draw(world, &eye, time);
        self.paths.draw(world, region_map, &self.shown);
        self.roads.draw(world, region_map, &self.shown);
        self.bridges.draw(world, &self.shown);
        draw_towns(world, &self.shown, eye.position, time);
        gatherer_view::draw(world, &self.shown, eye.position, time);
        shipyard_view::draw(world, &self.shown, eye.position, time);
        barracks_view::draw(world, &self.shown, eye.position, time);
        fort_view::draw(world, &self.shown, eye.position, time);
        militia_view::draw(world, &self.shown, &self.walks, time, eye.position);
        ship_view::draw(world, &self.shown, &self.walks, time, eye.position);
        person_view::draw(world, &self.shown, &self.walks, time, eye.position);

        // What the player does: not while a unit is still on its way.
        let walking = self.walks.any();
        let clicked = self.clicks.update(!over_interface);
        if clicked && !walking && !over {
            self.click(world, &eye, mouse);
        }
        let pressed = |rect: Rect| rect.contains(mouse) && is_mouse_button_pressed(MouseButton::Left);
        if !walking && !over && self.turns.country().is_some() {
            if pressed(end) || is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) {
                self.end_turn();
            } else if pressed(withdraw) {
                self.withdraw();
            }
        }
        // The enemies the picked militia can attack from where it stands are ringed in red.
        if let Some(attacker) = self.picked_militia().filter(|_| !walking) {
            for foe in &self.shown.militias {
                if combat::attack_problem(&self.shown, attacker, foe.id, self.turns.country()).is_ok() {
                    draw_ring(world, vec2(foe.x, foe.z), pieces::BOARD_RADIUS * 1.6, RED);
                }
            }
        }
        let escaped = is_key_pressed(KeyCode::Escape);
        let leaving = escaped && self.selected.is_none();
        if escaped {
            self.select(None);
        }
        // Where the picked unit can go, over everything on the map.
        if !self.walks.any() {
            if let (Some(unit), None) = (self.selected, &self.reach) {
                let network = network_of(&self.shown, &self.paths, &self.roads);
                self.reach = turns::reach(world, &network, &self.shown, self.region.raw(), unit);
                self.meshes = self.reach.as_ref().map_or_else(Vec::new, |reach| movement_mesh::build(world, reach));
            }
            for mesh in &self.meshes {
                draw_mesh(mesh);
            }
        }

        set_default_camera();
        unit_bubbles::draw(world, &self.shown, &self.walks, &eye, self.camera.pitch());
        // The unit or city under the mouse says who it is.
        if !over_interface {
            let ray = mouse_ray(&eye, mouse);
            let militia = militia_view::under_ray(ray, world, &self.shown.militias, &self.walks).and_then(|id| self.shown.militia(id)).map(|m| (m.title().to_owned(), m.country));
            let ship = || ship_view::under_ray(ray, world, &self.shown.ships, &self.walks).and_then(|id| self.shown.ship(id)).map(|s| (s.title().to_owned(), s.country));
            let city = || self.shown.cities.iter().find(|c| town(world, c.x, c.z, ray.0).hit(ray).is_some()).map(|c| (c.name.clone(), c.country));
            let person = || person_view::under_ray(ray, world, &self.shown, &self.walks).and_then(|id| self.shown.person(id)).and_then(|p| Some((p.name.clone(), p.country?)));
            if let Some((name, country)) = militia.or_else(ship).or_else(person).or_else(city) {
                let text = format!("{name} · {}", self.shown.country_name(country));
                let width = style.measure(&text, 13, Weight::Semibold).width + 24.0;
                let tip = Rect::new((mouse.x + 18.0).min(screen_width() - width - 8.0), mouse.y + 18.0, width, 30.0);
                style::card(tip, 8.0, style::GLASS);
                style.text_mid(&text, tip.x + 12.0, tip.center().y, 13, Weight::Semibold, style::TEXT);
            }
        }

        // The bar across the top: where this is, and the way back.
        draw_rectangle(0.0, 0.0, screen_width(), BAR_HEIGHT, style::PANEL);
        style.text("Battle map", MARGIN, 25.0, 18, Weight::Semibold, style::TEXT);
        let contested = contests(world, &self.shown).into_iter().find(|c| c.region == self.region);
        let who = contested.map_or_else(String::new, |c| format!(" · {}", names(&self.shown, &c.countries)));
        style.text(&format!("{}{who}", capitalized(&self.shown.region_label(self.region.raw()))), MARGIN, 44.0, 12, Weight::Regular, style::TEXT_MUTED);
        let over_back = back.contains(mouse);
        let pressed_back = pressed(back);
        style::rounded_rect(back, 8.0, if over_back { style::ACCENT_HOVER } else { style::HOVER });
        style.text_centered("Back to the map", back, 14, Weight::Semibold, if over_back { WHITE } else { style::TEXT });

        // Whose turn it is, and the way to end it.
        if let Some(country) = self.turns.country().and_then(|id| self.shown.country(id)).filter(|_| !over) {
            let over_withdraw = withdraw.contains(mouse);
            style::rounded_rect(withdraw, 8.0, if over_withdraw { style::BORDER_STRONG } else { style::HOVER });
            style.text_centered("Withdraw", withdraw, 14, Weight::Semibold, style::ERROR);
            let over_end = end.contains(mouse);
            style::rounded_rect(end, 8.0, if over_end { style::ACCENT_HOVER } else { style::ACCENT });
            style.text_centered("End turn", end, 14, Weight::Semibold, WHITE);
            let role = if self.turns.defender == Some(country.id) { " (defending)" } else { "" };
            let text = format!("Round {} · {}'s turn{role}", self.turns.round, country.name);
            let width = style.measure(&text, 16, Weight::Semibold).width;
            // In the middle, unless the window is too narrow for that.
            let x = ((screen_width() - width) * 0.5).min(withdraw.x - width - 16.0);
            style::rounded_rect(Rect::new(x - 24.0, back.center().y - 8.0, 16.0, 16.0), 4.0, country.color.color());
            style.text_mid(&text, x, back.center().y, 16, Weight::Semibold, style::TEXT);
        }

        // What to do, what an attack on the enemy under the mouse would cost, or what has just happened.
        let ray = mouse_ray(&eye, mouse);
        let aimed = self.picked_militia().filter(|_| !over_interface && !over).and_then(|attacker| {
            let target = militia_view::under_ray(ray, world, &self.shown.militias, &self.walks)?;
            let (unit, foe) = (self.shown.militia(attacker)?, self.shown.militia(target)?);
            (foe.country != unit.country).then(|| match combat::attack_problem(&self.shown, attacker, target, self.turns.country()) {
                Ok(ranged) => {
                    let ((least, most), (lost_least, lost_most)) = combat::forecast(unit, foe, ranged);
                    let verb = if ranged { "Shoot at" } else { "Attack" };
                    format!("{verb} {}: they lose {}–{}, you lose {}–{}. Click to attack.", foe.title(), thousands(least), thousands(most), thousands(lost_least), thousands(lost_most))
                }
                Err(message) => message,
            })
        });
        let hint = aimed.or_else(|| self.note.clone()).unwrap_or_else(|| {
            if over {
                "The battle is over.".to_owned()
            } else if self.selected.is_some() {
                "Click a tinted spot to move there, or a red-ringed enemy to attack it. Esc puts the unit down.".to_owned()
            } else {
                "Click a unit to see where it can move. Enter ends the turn.".to_owned()
            }
        });
        let width = style.measure(&hint, 13, Weight::Semibold).width + 28.0;
        let card = Rect::new((screen_width() - width) * 0.5, screen_height() - MARGIN - 32.0, width, 32.0);
        style::card(card, 8.0, style::GLASS);
        style.text_mid(&hint, card.x + 14.0, card.center().y, 13, Weight::Semibold, style::TEXT);

        // Who and what is there, by country.
        if rows > 0 {
            if panel.contains(mouse) && mouse_wheel().1 != 0.0 {
                self.scroll = if mouse_wheel().1 > 0.0 { self.scroll.saturating_sub(1) } else { self.scroll + 1 };
            }
            self.scroll = self.scroll.min(lines.len() - rows);
            style::card(panel, 10.0, style::GLASS);
            for (k, line) in lines.iter().skip(self.scroll).take(rows).enumerate() {
                let y = panel.y + 10.0 + k as f32 * ROW + ROW * 0.5;
                let (x, weight, color) = match line.heading {
                    Some(id) => {
                        if let Some(country) = self.shown.country(id) {
                            style::rounded_rect(Rect::new(panel.x + 12.0, y - 6.0, 12.0, 12.0), 3.0, country.color.color());
                        }
                        (panel.x + 30.0, Weight::Semibold, style::TEXT)
                    }
                    None => (panel.x + 30.0, Weight::Regular, style::TEXT_MUTED),
                };
                let mut text = line.text.clone();
                while text.chars().count() > 4 && style.measure(&text, 12, weight).width > panel.right() - x - 10.0 {
                    text.pop();
                    text.pop();
                    text.push('…');
                }
                style.text_mid(&text, x, y, 12, weight, color);
            }
        }

        // What has happened so far, the latest at the bottom.
        let shown_log = self.log.len().min(LOG_LINES);
        if shown_log > 0 {
            let card = Rect::new(MARGIN, screen_height() - MARGIN * 2.0 - 32.0 - shown_log as f32 * ROW - 16.0, LOG_WIDTH.min(screen_width() * 0.4), shown_log as f32 * ROW + 16.0);
            style::card(card, 10.0, style::GLASS);
            for (k, line) in self.log.iter().skip(self.log.len() - shown_log).enumerate() {
                let text = hud::wrap(style, line, 11, card.w - 24.0).into_iter().next().unwrap_or_default();
                style.text_mid(&text, card.x + 12.0, card.y + 8.0 + (k as f32 + 0.5) * ROW, 11, Weight::Regular, style::TEXT_MUTED);
            }
        }

        let mut step = if leaving || pressed_back { Step::Back } else { Step::Stay };
        if let Some((result, take)) = self.result.clone() {
            if let Some(chosen) = self.draw_summary(style, summary, mouse, result, &take) {
                step = chosen;
            }
        }

        // The main map's are their usual size again.
        pieces::set_board(false);
        step
    }

    /// Draws the card that says how the battle ended and what it cost, in `card`, and returns what was clicked on it.
    fn draw_summary(&self, style: &Style, card: Rect, mouse: Vec2, result: BattleResult, take: &Result<bool, String>) -> Option<Step> {
        style::card(card, 12.0, style::GLASS);
        let name = |id: CountryId| self.shown.country_name(id);
        let place = self.shown.region_label(self.region.raw());
        let title = match result {
            BattleResult::Won { winner, withdrew: false } => format!("{} wins the field", name(winner)),
            BattleResult::Won { winner, withdrew: true } => format!("{} holds the field: the others withdrew", name(winner)),
            BattleResult::Held { defender } => format!("{} holds {place}", name(defender)),
            BattleResult::Draw => "Neither side wins".to_owned(),
        };
        style.text(&title, card.x + 20.0, card.y + 34.0, 18, Weight::Semibold, style::TEXT);
        let mut y = card.y + 64.0;
        let losses = self.losses();
        if losses.is_empty() {
            style.text("Nobody was lost.", card.x + 20.0, y, 13, Weight::Regular, style::TEXT_MUTED);
            y += 22.0;
        }
        for (country, lost) in losses {
            let started: u32 = self.start.iter().filter(|(_, c, _)| *c == country).map(|(_, _, m)| m).sum();
            if let Some(c) = self.shown.country(country) {
                style::rounded_rect(Rect::new(card.x + 20.0, y - 11.0, 12.0, 12.0), 3.0, c.color.color());
            }
            style.text(&format!("{} lost {} of {}", name(country), thousands(lost), thousands(started)), card.x + 40.0, y, 13, Weight::Regular, style::TEXT);
            y += 22.0;
        }
        let note = match take {
            Ok(true) => format!("{} can take {place} now.", result.winner().map_or("The winner", name)),
            Ok(false) => "Nothing changes hands.".to_owned(),
            Err(why) => why.clone(),
        };
        let note = hud::wrap(style, &note, 12, card.w - 40.0).into_iter().next().unwrap_or_default();
        style.text(&note, card.x + 20.0, y + 4.0, 12, Weight::Regular, style::TEXT_MUTED);

        let clicked = is_mouse_button_pressed(MouseButton::Left);
        let both = *take == Ok(true);
        let half = (card.w - 50.0) / 2.0;
        let buttons: Vec<(Rect, &str, Step)> = if both {
            vec![
                (Rect::new(card.x + 20.0, card.bottom() - 52.0, half, 36.0), "Keep the losses only", Step::Apply { take: false }),
                (Rect::new(card.x + 30.0 + half, card.bottom() - 52.0, half, 36.0), "Take the region", Step::Apply { take: true }),
            ]
        } else {
            vec![(Rect::new(card.x + 20.0, card.bottom() - 52.0, card.w - 40.0, 36.0), "Apply to the game", Step::Apply { take: false })]
        };
        let mut chosen = None;
        for (k, (rect, label, step)) in buttons.into_iter().enumerate() {
            let hover = rect.contains(mouse);
            let main = k == 1 || !both;
            let fill = match (main, hover) {
                (true, true) => style::ACCENT_HOVER,
                (true, false) => style::ACCENT,
                (false, true) => style::BORDER_STRONG,
                (false, false) => style::HOVER,
            };
            style::rounded_rect(rect, 8.0, fill);
            style.text_centered(label, rect, 14, Weight::Semibold, if main { WHITE } else { style::TEXT });
            if hover && clicked {
                chosen = Some(step);
            }
        }
        if let Some(message) = &self.failure {
            style.text(message, card.x + 20.0, card.bottom() + 20.0, 12, Weight::Semibold, style::ERROR);
        }
        chosen
    }

    /// Shows why the battle couldn't be put into the game.
    pub fn fail(&mut self, message: String) {
        self.failure = Some(message);
    }
}

/// How many lines of what happened are shown, and how wide they are, in pixels.
const LOG_LINES: usize = 5;
const LOG_WIDTH: f32 = 520.0;

/// Where the card that says how the battle ended goes: in the middle of the screen.
fn summary_card() -> Rect {
    let (w, h) = (440.0, 260.0);
    Rect::new((screen_width() - w) * 0.5, (screen_height() - h) * 0.5, w, h)
}

/// Draws a ring of `radius` meters round `at` on the ground, in `color`, as seen by the camera that is set.
fn draw_ring(world: &World, at: Vec2, radius: f32, color: Color) {
    const SIDES: usize = 24;
    let point = |k: usize| {
        let p = at + Vec2::from_angle(std::f32::consts::TAU * k as f32 / SIDES as f32) * radius;
        vec3(p.x, world.surface_height(p.x, p.y) + 0.6, p.y)
    };
    for k in 0..SIDES {
        draw_line_3d(point(k), point(k + 1), color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::Date;
    use crate::test_support;

    #[test]
    fn each_unit_of_an_army_stands_for_itself_on_the_battle_map() {
        let world = test_support::regioned_continent();
        let (mut day, near, _) = day_with_two_armies(&world);
        day.select_country(day.countries[0].id).unwrap();
        let region = world.region_at(near.x, near.y).unwrap();
        day.found_city("Second", near.x + 300.0, near.y, None).unwrap();
        let city = day.cities[2].id;
        day.cities[2].population = 2_000;
        day.raise_militia(city, 40, near).unwrap();
        let (a, c) = (day.militias[0].id, day.militias[2].id);
        day.join_army(a, c, (Some(region.raw()), Some(region.raw()))).unwrap();
        assert_eq!(day.militia(a).map(|m| (m.x, m.z)), day.militia(c).map(|m| (m.x, m.z)), "together on the map");

        let before = day.clone();
        let (shown, _) = only_region(&world, &day, region.raw());
        assert_eq!(day, before, "the army is still an army");
        assert!(shown.militias.iter().all(|m| m.army.is_none()));
        let (first, second) = (shown.militia(a).unwrap(), shown.militia(c).unwrap());
        let apart = vec2(first.x, first.z).distance(vec2(second.x, second.z));
        assert!(apart >= formation::SPACING * 0.9 && apart < formation::SPACING * 2.5, "side by side on the battle map: {apart}");
        assert_eq!(roster(&shown).iter().filter(|l| l.text.contains("militia")).count(), 2);
    }

    /// A day with Aldoria and Brevon, and a militia of 50 of each, camped in two of the first spots of `world`.
    fn day_with_two_armies(world: &World) -> (DaySave, Vec2, Vec2) {
        let spots = test_support::land_spots(world, 12);
        let (near, far) = (spots[0], *spots.iter().find(|s| world.region_at(s.x, s.y) != world.region_at(spots[0].x, spots[0].y)).unwrap());
        let mut day = DaySave::new(Date::FIRST, "Assets/map.nworld");
        day.found_country("Aldoria").unwrap();
        day.found_country("Brevon").unwrap();
        for (n, spot) in [near, far].into_iter().enumerate() {
            day.select_country(day.countries[n].id).unwrap();
            day.add_money(day.countries[n].id, 100_000).unwrap();
            day.found_city(&format!("City {n}"), spot.x, spot.y, None).unwrap();
            day.cities[n].population = 2_000;
            day.raise_militia(day.cities[n].id, 50, spot).unwrap();
        }
        (day, near, far)
    }

    #[test]
    fn a_region_is_contested_while_units_of_two_countries_stand_in_it() {
        let world = test_support::regioned_continent();
        let (mut day, near, _) = day_with_two_armies(&world);
        let (aldoria, brevon) = (day.countries[0].id, day.countries[1].id);
        assert!(contests(&world, &day).is_empty(), "each in a region of its own");

        // Brevon's militia comes to where Aldoria's is.
        (day.militias[1].x, day.militias[1].z) = (near.x, near.y);
        let region = world.region_at(near.x, near.y).unwrap();
        assert_eq!(contests(&world, &day), [Contest { region, countries: vec![aldoria, brevon] }]);
        assert_eq!(names(&day, &[aldoria, brevon]), "Aldoria and Brevon");

        // People alone, however many countries they are of, make no battle.
        day.militias.truncate(1);
        day.found_person("Mara Voss", "President", "Head of State").unwrap();
        day.people[0].at = Some((near.x, near.y));
        day.people[0].country = Some(brevon);
        assert!(contests(&world, &day).is_empty());
    }

    #[test]
    fn the_battle_map_has_only_what_is_in_the_region_and_lists_it_by_country() {
        let world = test_support::regioned_continent();
        let (mut day, near, far) = day_with_two_armies(&world);
        (day.militias[1].x, day.militias[1].z) = (near.x, near.y);
        let region = world.region_at(near.x, near.y).unwrap();
        let before = day.clone();
        let (shown, facing) = only_region(&world, &day, region.raw());
        assert_eq!(day, before, "the day is left as it is");
        // The two stand on the same spot, so they fall back from each other and face across the gap.
        let (first, second) = (&shown.militias[0], &shown.militias[1]);
        let across = vec2(second.x - first.x, second.z - first.z);
        assert!(across.length() > formation::SPACING * 2.0, "{across}");
        assert_eq!(facing.len(), 2);
        assert!(facing[0].1.dot(facing[1].1) < -0.99, "face to face: {facing:?}");
        assert_eq!((shown.militias.len(), shown.countries.len()), (2, 2));
        assert_eq!(shown.cities.len(), 1, "the city in the other region is left out: {far:?}");

        let lines = roster(&shown);
        let headings: Vec<&str> = lines.iter().filter(|l| l.heading.is_some()).map(|l| l.text.as_str()).collect();
        assert_eq!(headings, ["Aldoria", "Brevon"]);
        assert!(lines.iter().any(|l| l.text.contains("50 militia")), "{lines:?}");
        assert!(lines.iter().any(|l| l.text.ends_with("city of 1,950")), "{lines:?}");

        // The box round the region holds the places in it.
        let (least, most) = bounds(&world, region.raw()).unwrap();
        assert!(near.cmpge(least - CELL_SIZE).all() && near.cmple(most + CELL_SIZE).all(), "{least} {near} {most}");
        assert!(bounds(&world, 0xFFFF).is_none());
    }

    #[test]
    fn what_a_battle_cost_goes_into_the_day_and_the_winner_may_take_the_region() {
        let world = test_support::regioned_continent();
        let (mut day, near, _) = day_with_two_armies(&world);
        (day.militias[1].x, day.militias[1].z) = (near.x, near.y);
        let region = world.region_at(near.x, near.y).unwrap().raw();
        let (aldoria, brevon) = (day.countries[0].id, day.countries[1].id);
        day.militias[0].points = 37;
        let (mut shown, _) = only_region(&world, &day, region);
        let start: Vec<_> = shown.militias.iter().map(|m| (m.id, m.country, m.members)).collect();
        let mut destroyed = Vec::new();
        let (a, b) = (shown.militias[0].id, shown.militias[1].id);
        // They fight until Brevon's is gone.
        let at = |s: &DaySave, id| s.militia(id).map(|m| vec2(m.x, m.z)).unwrap();
        let next_to = at(&shown, b) + vec2(formation::SPACING, 0.0);
        if let Some(m) = shown.militias.iter_mut().find(|m| m.id == a) {
            (m.x, m.z) = (next_to.x, next_to.y);
        }
        while shown.militia(b).is_some() {
            turns::begin(&mut shown, aldoria);
            combat::strike(&mut shown, a, b, false, (1.0, 0.0), &mut destroyed);
        }
        assert_eq!(turns::sides(&shown), [aldoria]);
        let lost = losses(&shown, &start, &destroyed);
        assert_eq!(lost.iter().find(|(c, _)| *c == brevon).map(|l| l.1), Some(50));

        let mut after = day.clone();
        let won = BattleResult::Won { winner: aldoria, withdrew: false };
        put_into(&mut after, &shown, &start, &destroyed, region, won, false).unwrap();
        assert!(after.militia(b).is_none(), "destroyed");
        let kept = after.militia(a).unwrap();
        assert_eq!((kept.members, kept.points, (kept.x, kept.z)), (shown.militia(a).unwrap().members, 37, (day.militias[0].x, day.militias[0].z)), "only the members change");
        assert!(after.newsreel.last().unwrap().headline(&after).starts_with("Aldoria wins the battle in"));
        assert_eq!(after.region_owner(region), day.region_owner(region), "the region doesn't change hands by itself");

        let mut taken = day.clone();
        taken.region_owners.retain(|o| o.region != region);
        put_into(&mut taken, &shown, &start, &destroyed, region, won, true).unwrap();
        assert_eq!(taken.region_owner(region), Some(aldoria));
    }
}
