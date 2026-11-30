//! The battle map: one region on its own, with the ground, the trees and rocks, and whatever stands in it, for where the units
//! of two or more countries have come face to face. It stands outside the days of the game: it is a look at the day as it is
//! when it is opened, and changes nothing in it. It is where turn-based battles are to be fought.
//!
//! The units that make a region contested are militia and ships, those in forts too. People and buildings are shown, but a
//! person on their own, or a city or fort with nobody of its country's army in it, makes no battle.

use macroquad::prelude::*;
use nworld_map::region_map::RegionMap;
use nworld_map::regions::RegionId;
use nworld_map::world::{World, CELL_SIZE};
use nworld_view::style::{self, Style, Weight};
use nworld_view::{mouse_ray, MapView};

use crate::army;
use crate::camera::GameCamera;
use crate::day::DaySave;
use crate::format::{capitalized, thousands};
use crate::ids::{CountryId, MilitiaId};
use crate::miniatures::{Look, Moment};
use crate::militia;
use crate::path::Kind;
use crate::pieces::{self, Token};
use crate::path_view::PathRenderer;
use crate::bridge_view::BridgeRenderer;
use crate::walk::Walks;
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
/// bridges. The countries are all kept, since what is there belongs to them.
pub fn only_region(world: &World, day: &DaySave, region: u16) -> DaySave {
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
    break_out(world, &mut shown, region);
    shown
}

/// How near two militia can stand, in meters, before one is moved so that both can be seen.
const TOO_CLOSE: f32 = 10.0;

/// Has each unit stand for itself, as it does on a battle map: no army is shown as one, and any militia that stands where
/// another does, as those of an army do, moves a little way off, to dry ground in the region numbered `region` that no other
/// militia is on, if there is any. The one that stood for its army on the map keeps the place.
fn break_out(world: &World, shown: &mut DaySave, region: u16) {
    // Those that stand for themselves on the map are placed first, and then those that marched behind them.
    let mut order: Vec<MilitiaId> = shown.militias.iter().filter(|m| !m.is_inside()).map(|m| m.id).collect();
    order.sort_by_key(|id| shown.militia(*id).is_some_and(|m| army::is_follower(&shown.militias, m)));
    for militia in &mut shown.militias {
        militia.army = None;
    }
    let mut taken: Vec<Vec2> = Vec::new();
    for (n, id) in order.into_iter().enumerate() {
        let Some(militia) = shown.militias.iter_mut().find(|m| m.id == id) else { continue };
        let mut at = vec2(militia.x, militia.z);
        if taken.iter().any(|other| other.distance(at) < TOO_CLOSE) {
            // With no ground to spare, they still stand a little apart.
            at = militia::split_spot(world, at, &taken, &|p| number_at(world, p.x, p.y).filter(|&r| r == region))
                .unwrap_or_else(|| at + Vec2::from_angle(n as f32 * 2.4) * 12.0);
            (militia.x, militia.z) = (at.x, at.y);
        }
        taken.push(at);
    }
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
    pub fn show(&mut self, style: &Style, day: &DaySave, contests: &[Contest], top: f32, covered: bool) -> Option<RegionId> {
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
            let who = hud::wrap(style, &names(day, &contest.countries), 11, row.w - 16.0).into_iter().next().unwrap_or_default();
            style.text_mid(&who, row.x + 8.0, row.y + 27.0, 11, Weight::Regular, style::TEXT_MUTED);
        }
        if contests.len() > rows {
            style.text_mid(&format!("and {} more", contests.len() - rows), panel.x + 14.0, panel.bottom() - 10.0, 10, Weight::Regular, style::TEXT_MUTED);
        }
        picked
    }
}

/// The battle map of one region, while it is up.
pub struct BattleMap {
    region: RegionId,
    camera: GameCamera,
    /// What is in the region, as it was when the map was opened.
    shown: DaySave,
    paths: PathRenderer,
    roads: PathRenderer,
    bridges: BridgeRenderer,
    /// Nobody walks on it yet.
    walks: Walks,
    /// How far down the list of what is there is scrolled.
    scroll: usize,
}

impl BattleMap {
    /// The battle map of `region` as `day` has it, or `None` if the map has no such region. `view` is set to draw only that
    /// region until [`close`](Self::close).
    pub fn open(world: &World, view: &mut MapView, day: &DaySave, region: RegionId) -> Option<Self> {
        let camera = GameCamera::over(world, bounds(world, region.raw())?);
        view.set_only_region(world, Some(region));
        Some(Self {
            region,
            camera,
            shown: only_region(world, day, region.raw()),
            paths: PathRenderer::new(Kind::Path),
            roads: PathRenderer::new(Kind::Road),
            bridges: BridgeRenderer::default(),
            walks: Walks::default(),
            scroll: 0,
        })
    }

    /// Has `view` draw the whole map again.
    pub fn close(self, world: &World, view: &mut MapView) {
        view.set_only_region(world, None);
    }

    /// Takes the keyboard and mouse for this frame and draws the battle map, `dt` seconds after the last frame and `time`
    /// seconds into the game. Returns whether it is to stay up: Esc and the button at the top close it.
    pub fn frame(&mut self, style: &Style, world: &World, region_map: &RegionMap, view: &mut MapView, dt: f32, time: f32) -> bool {
        let mouse = Vec2::from(mouse_position());
        let lines = roster(&self.shown);
        let room = (((screen_height() - BAR_HEIGHT - MARGIN * 3.0 - 20.0) / ROW) as usize).max(3);
        let rows = lines.len().min(room);
        let panel = Rect::new(screen_width() - PANEL_WIDTH - MARGIN, BAR_HEIGHT + MARGIN, PANEL_WIDTH, rows as f32 * ROW + 20.0);
        let back = Rect::new(screen_width() - MARGIN - 160.0, 10.0, 160.0, 36.0);
        let over_interface = mouse.y < BAR_HEIGHT || (rows > 0 && panel.contains(mouse));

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

        set_default_camera();
        unit_bubbles::draw(world, &self.shown, &self.walks, &eye, self.camera.pitch());
        // The unit or city under the mouse says who it is.
        if !over_interface {
            let ray = mouse_ray(&eye, mouse);
            let militia = militia_view::under_ray(ray, world, &self.shown.militias, &self.walks).and_then(|id| self.shown.militia(id)).map(|m| (m.title().to_owned(), m.country));
            let ship = || ship_view::under_ray(ray, world, &self.shown.ships, &self.walks).and_then(|id| self.shown.ship(id)).map(|s| (s.title().to_owned(), s.country));
            let city = || self.shown.cities.iter().find(|c| town(world, c.x, c.z, ray.0).hit(ray).is_some()).map(|c| (c.name.clone(), c.country));
            if let Some((name, country)) = militia.or_else(ship).or_else(city) {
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
        let note = "The day is paused here. Nothing on this map changes the game.";
        style.text_mid(note, back.x - 16.0 - style.measure(note, 12, Weight::Regular).width, back.center().y, 12, Weight::Regular, style::TEXT_MUTED);
        let over_back = back.contains(mouse);
        style::rounded_rect(back, 8.0, if over_back { style::ACCENT_HOVER } else { style::ACCENT });
        style.text_centered("Back to the map", back, 14, Weight::Semibold, WHITE);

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

        // The main map's are their usual size again.
        pieces::set_board(false);

        !(is_key_pressed(KeyCode::Escape) || (over_back && is_mouse_button_pressed(MouseButton::Left)))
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
        let shown = only_region(&world, &day, region.raw());
        assert_eq!(day, before, "the army is still an army");
        assert!(shown.militias.iter().all(|m| m.army.is_none()));
        let (first, second) = (shown.militia(a).unwrap(), shown.militia(c).unwrap());
        assert!(vec2(first.x, first.z).distance(vec2(second.x, second.z)) >= 12.0, "apart on the battle map");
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
        let shown = only_region(&world, &day, region.raw());
        assert_eq!(day, before, "the day is left as it is");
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
}
