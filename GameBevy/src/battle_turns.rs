//! The turns of a battle. Time in a battle has nothing to do with the days of the game:
//! all sides take turns, and when everybody has had one, the next round begins. The country that
//! owns the region defends it and goes first.
//!
//! In a turn, each unit can move as far as its movement lasts. Who can go where is the same as on
//! the map of the world (`reach.rs`), but nobody leaves the region or walks through others. Instead
//! of moving, a unit can attack or entrench. Both take a whole turn, but cavalry can move and then
//! attack. Whoever surrenders can't do anything else anymore. A unit stays entrenched until
//! it moves, and `battle_earthworks.rs` shows that. Cavalry can't entrench.
//!
//! Everybody only has the ammunition that they have brought along (`ammunition.rs`). What is left of
//! it after the battle is what they still have on the map of the world.
//!
//! A fort with a garrison takes part as well (`battle_forts.rs`). It is a single unit that can't move,
//! and everybody inside is hidden until they march out.
//!
//! Ships sail straight ahead and have to turn for anything else, which takes some of their movement.
//! They can shoot after that, but only at other ships, and only to their sides
//! (`battle_broadside.rs`). They neither entrench nor surrender. A fort at the water shoots at them
//! as well, and they at it.
//!
//! The player always sees the battlefield from behind the side whose turn it is.
//!
//! `battle_combat.rs` has what comes of an attack. `battle.rs` saves all of this after every order, and
//! `battle_saves.rs` has what is in the saved game.

use std::{
    f32::consts::{PI, TAU},
    iter,
};

use bevy::{
    ecs::system::SystemParam, input_focus::InputFocus, prelude::*, text::LineBreak,
    ui::InteractionDisabled, ui_widgets::Activate,
};
use world_view_bevy::{
    Step,
    camera::Viewpoint,
    cities::City,
    controls::{Clicks, Keys, Pointer},
    enlargement::Enlargement,
    figures::figure_at,
    map::WorldMap,
    mark::{FiringRange, Mark, Marked, Shape as MarkShape},
    models::{Model, Shape, TeamColor},
    range_view::RangeView,
    region::RegionId,
    roads::{Bridge, Footprint, Road, RoadPlans},
    sight::meet,
    widgets::{BRASS, Footer, MUTED, PAPER, WARNING, bold, pill_button, text},
};

use crate::{
    aim::GOOD,
    ammunition::SHIP_ROUNDS,
    arming::Cannons,
    battle::ForBattle,
    battle_broadside::{Salvo, Vessel, ahead, bombard, is_abeam, is_crippled},
    battle_clash::{Clash, Fighting, Party},
    battle_combat::{self, ARM, Dice, Fighter, Weapon, fight, forecast, roll, usually},
    battle_forts::{Assault, Blows, GATE, GIRTH, SavedFort, Stronghold, Volley, share_losses},
    battle_lines::ways_out,
    battle_menu,
    battle_replay::{self, Film},
    battle_saves::{SavedBattle, SavedWarrior, rounded},
    battle_scene::{Combatant, NameOf, Names, add_part, heading_to, look_ahead},
    camps, coast,
    colors::CountryColor,
    day::{Building, BuildingSize, Day, MOVES},
    dialogs::grouped,
    flag::{Cloth, small_flag},
    fort_store::rounds_in,
    ground,
    ids::{CountryId, SomeId, TroopId},
    meetings::{Meeting, spawn_swords},
    people, placing, radial,
    reach::{Goal, Reach, Traveler, Turning, Works},
    ships::{Ship, ShipKind},
    signs::{Plate, Words},
    stock::Stock,
    troops::TroopKind,
    units::{Info, Means, Unit, tenths},
    walks::Walk,
};

/// How much movement somebody on foot has in each turn. It lasts for as many map pixels on open
/// land. The others have more or less, just as they have more or fewer moves on a day.
const MOVEMENT: f32 = 10.0;

/// Who is faster in a battle than that, compared to how they travel on the map of the world. They
/// carry less than the others.
fn pace(kind: Option<TroopKind>) -> f32 {
    match kind {
        Some(TroopKind::Troops) => 1.5,
        Some(TroopKind::LightCavalry) => 1.25,
        _ => 1.0,
    }
}

/// The same for all ships.
const SHIP_PACE: f32 = 0.7;

/// How far a ship turns with one order, as a share of a full turn.
const TURN: f32 = 0.125;

/// How many moves of the rules for travelling that is for each of them.
const MOVES_EACH: f32 = 20.0;

/// How much space each unit takes up, from its middle to the sides, in map pixels. Others go around
/// that.
const BODY: f32 = 1.6;

/// How far from the others those are who split off, in map pixels, and how many there have to be at
/// least in both units after that.
const BESIDE: [f32; 3] = [3.6, 5.0, 7.0];
const FEWEST: u32 = 50;

/// How far from the walls those can be who march out of a fort.
const OUTSIDE: [f32; 4] = [2.0, 3.6, 5.2, 7.0];

/// How far a click can be from where somebody can go, in map pixels and in window pixels.
const CLOSE: f32 = 0.6;
const CLOSE_IN_WINDOW: f32 = 6.0;

pub struct BattleTurnsPlugin;

impl Plugin for BattleTurnsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                (
                    use_keys,
                    use_click,
                    turn_around,
                    find_reach,
                    show_goal,
                    take_away,
                )
                    .chain()
                    // If the battle is played again, nobody gives orders.
                    .run_if(not(resource_exists::<Film>))
                    .after(Step::Navigate)
                    .before(Step::Draw),
                (show_bar, (add_powers, show_stances, show_powers).chain())
                    // The buttons around the unit are new then.
                    .after(battle_menu::spawn_labels)
                    .before(people::Signs)
                    .in_set(Step::Show),
                muster_forts.after(Step::Navigate).before(Step::Show),
            )
                .run_if(resource_exists::<Turns>)
                .run_if(resource_exists::<Viewpoint>)
                .run_if(resource_exists::<WorldMap>),
        );
    }
}

/// Whose turn it is. It exists during a battle.
#[derive(Resource)]
pub struct Turns {
    region: RegionId,
    /// Where the map of the battle comes from.
    enlargement: Enlargement,
    /// In the order of their turns.
    sides: Vec<Side>,
    now: usize,
    round: u32,
    /// How many attacks there were.
    attacks: u32,
    /// What the player says about the battle. That is only for a moment, when it ends.
    pub verdict: Option<Verdict>,
    /// The side that has its units in front in the window.
    in_front: usize,
    /// The figure of the unit that gets the orders.
    pub selected: Option<Entity>,
    /// Why the last order wasn't possible.
    pub trouble: Option<String>,
    /// What came of the last attack.
    report: Option<String>,
    /// What would come of the one that the cursor is on.
    forecast: Option<String>,
    /// Who surrenders if the player says so once more.
    giving_up: Option<Entity>,
    plan: Plan,
}

/// What a battle is called, and who has won it, if anybody has.
#[derive(Clone, Debug, PartialEq)]
pub struct Verdict {
    pub name: String,
    pub winner: Option<CountryId>,
}

struct Side {
    country: CountryId,
    /// The direction in which the others are when the battle begins.
    ahead: Vec2,
    name: String,
    color: CountryColor,
}

/// Where the selected unit can go.
#[derive(Default)]
struct Plan {
    /// Who it is for, with how much movement they had left.
    about: Option<(Entity, f32)>,
    reach: Option<Reach>,
}

impl Turns {
    /// Goes on with a battle, or begins it.
    pub fn new(day: &Day, meeting: &Meeting, enlargement: Enlargement) -> Option<Self> {
        let region = meeting.region;
        let owner = day.owner_of(region.raw()).map(|it| it.id);
        let saved = day.battle_in(region.raw());
        let mut sides: Vec<_> = meeting.sides.iter().map(|it| it.country).collect();
        // All others stay in the same order. Whoever has come later is behind them.
        match saved {
            Some(saved) => sides.sort_by_key(|country| {
                let mut before = saved.countries.iter();
                before.position(|it| it == country).unwrap_or(usize::MAX)
            }),
            None => sides.sort_by_key(|it| Some(*it) != owner),
        }
        let now = saved.and_then(|saved| sides.iter().position(|it| *it == saved.turn));
        // At first, the player sees the battle like this (`battle_scene.rs`).
        let in_front = sides.iter().position(|it| *it == meeting.sides[0].country);
        let places: Vec<_> = meeting.sides.iter().map(|it| it.place).collect();
        let ways: Vec<_> = meeting.sides.iter().zip(ways_out(&places)).collect();
        let ahead = |country| {
            let way = ways.iter().find(|it| it.0.country == country);
            way.map_or(Vec2::NEG_Y, |it| -it.1)
        };
        let sides = sides.into_iter().filter_map(|it| day.country_by(it));
        let sides = sides.map(|it| Side {
            country: it.id,
            ahead: ahead(it.id),
            name: it.name.clone(),
            color: it.color,
        });
        Some(Self {
            region,
            enlargement,
            sides: sides.collect(),
            now: now.unwrap_or(0),
            round: saved.map_or(1, |it| it.round),
            attacks: saved.map_or(0, |it| it.attacks),
            verdict: None,
            in_front: in_front.unwrap_or(0),
            selected: None,
            trouble: None,
            report: None,
            forecast: None,
            giving_up: None,
            plan: Plan::default(),
        })
    }

    /// How far the battle has got, as it is in the saved game.
    pub fn saved<'a>(&self, warriors: impl Iterator<Item = &'a Warrior>) -> SavedBattle {
        let mut units: Vec<_> = warriors.collect();
        // They are in the same order as in the saved game, so that only changes are different.
        let countries: Vec<_> = self.sides.iter().map(|it| it.country).collect();
        units.sort_by_key(|it| {
            let side = countries.iter().position(|country| *country == it.country);
            (side, it.number)
        });
        let units = units.into_iter().map(|it| SavedWarrior {
            unit: it.unit,
            place: rounded(self.enlargement.origin(it.place)),
            movement: it.left,
            has_fought: it.has_fought,
            is_entrenched: it.is_entrenched,
            members: it.members,
            volleys: it.shot.map(|_| it.volleys),
            cannons: it.cannons,
            has_surrendered: it.has_surrendered,
            part_of: it.part_of,
            has_acted: it.has_acted,
            is_inside: it.is_inside,
            fort: it.hold.as_ref().map(|it| it.state.clone()),
            heading: it.craft.as_ref().map(|it| it.heading),
        });
        SavedBattle {
            region: self.region.raw(),
            is_resolved: false,
            round: self.round,
            attacks: self.attacks,
            name: None,
            winner: None,
            turn: self.side().country,
            scale: self.enlargement.scale,
            units: units.collect(),
            countries,
        }
    }

    /// Where somebody is on the map of the battle.
    pub fn place(&self, saved: &SavedWarrior) -> Vec2 {
        self.enlargement.place(saved.place.into())
    }

    /// Goes to the turn of a saved battle.
    pub fn show(&mut self, saved: &SavedBattle) {
        let mut sides = self.sides.iter();
        self.now = sides.position(|it| it.country == saved.turn).unwrap_or(0);
        self.round = saved.round;
    }

    /// Finds out how far a unit can go, with the places of all `others`.
    pub fn reach_of(
        &self,
        warrior: &Warrior,
        others: impl Iterator<Item = Vec2>,
        map: &WorldMap,
        built: &Built,
    ) -> Reach {
        let others = others.map(|it| (it, BODY));
        let buildings = built.buildings.iter().map(|it| (it.center, it.reach));
        let roads = built.roads.iter();
        let works = Works {
            roads: roads
                .filter_map(|it| Some((it.kind, built.plans.line(it.segment)?)))
                .collect(),
            bridges: built.bridges.iter().map(|it| it.crossing).collect(),
            cities: built.cities.iter().cloned().collect(),
            buildings: buildings.chain(others).collect(),
            within: Some(self.region),
        };
        let traveler = Traveler {
            from: warrior.place,
            moves: MOVES_EACH * warrior.left,
            all_moves: MOVES_EACH * warrior.all,
            means: warrior.means,
            turning: warrior.craft.as_ref().map(|it| Turning {
                heading: it.heading,
                price: MOVES_EACH * it.kind.half_turn() / PI,
            }),
        };
        Reach::new(map, &works, traveler)
    }

    /// Who takes part, in the order of their turns.
    pub fn countries(&self) -> Vec<CountryId> {
        self.sides.iter().map(|it| it.country).collect()
    }

    pub fn color_of(&self, country: CountryId) -> CountryColor {
        let side = self.sides.iter().find(|it| it.country == country);
        side.map_or(CountryColor::numbered(9), |it| it.color)
    }

    /// Lets this country go first. The others stay in the same order. That is only for the
    /// beginning of a battle.
    pub fn let_begin(&mut self, country: CountryId) {
        let in_front = self.sides[self.in_front].country;
        self.sides.sort_by_key(|it| it.country != country);
        self.now = 0;
        let mut sides = self.sides.iter();
        self.in_front = sides.position(|it| it.country == in_front).unwrap_or(0);
        self.select(None);
    }

    /// Says what came of an attack, unless there is something else to say by now.
    pub fn tell(&mut self, report: String) {
        if self.trouble.is_none() && self.giving_up.is_none() {
            self.report = Some(report);
        }
    }

    fn side(&self) -> &Side {
        &self.sides[self.now]
    }

    fn go_on(&mut self) {
        self.now += 1;
        if self.now == self.sides.len() {
            self.now = 0;
            self.round += 1;
        }
        self.select(None);
    }

    fn select(&mut self, unit: Option<Entity>) {
        self.selected = unit;
        self.trouble = None;
        self.report = None;
        self.giving_up = None;
    }

    /// Who has won, as soon as nobody is left who could fight with somebody else. Maybe nobody has.
    /// Ships and those on land can't fight each other, apart from forts, so the ones on land decide
    /// that if both are there.
    pub fn outcome<'a>(&self, warriors: impl Iterator<Item = &'a Warrior>) -> Option<String> {
        let left: Vec<_> = warriors.filter(|it| it.can_fight && !it.is_out()).collect();
        let goes_on = left.iter().enumerate().any(|(number, own)| {
            let mut others = left[number + 1..].iter();
            others.any(|it| {
                let are_forts = own.hold.is_some() && it.hold.is_some();
                own.country != it.country && !are_forts && own.can_meet(it)
            })
        });
        if goes_on {
            return None;
        }
        let winner = [false, true].into_iter().find_map(|at_sea| {
            let mut sides = self.sides.iter();
            sides.find(|side| {
                let mut left = left.iter();
                left.any(|it| it.country == side.country && it.craft.is_some() == at_sea)
            })
        });
        Some(match winner {
            Some(side) => format!("{} has won the battle", side.name),
            None => "Nobody has won the battle".into(),
        })
    }

    /// Whether only ships can be there.
    fn is_at_sea(&self) -> bool {
        coast::is_sea(self.region)
    }
}

/// A unit that takes part. It belongs to its figure.
#[derive(Component, Clone, Debug)]
pub struct Warrior {
    /// The id of a unit, or of a fort.
    pub unit: SomeId,
    /// Which one of its country it is.
    pub number: usize,
    pub country: CountryId,
    /// What the sign over them says. For troops, that is how many are left.
    pub name: String,
    /// What the player has called them.
    pub title: String,
    pub means: Means,
    /// Only for troops.
    kind: Option<TroopKind>,
    /// For a ship, that is how much of its hull is left.
    pub members: Option<u32>,
    pub has_surrendered: bool,
    /// Whom they have split off from in this battle, and how many times others have from them.
    pub part_of: Option<SomeId>,
    parts: usize,
    /// How many of them were killed in the last attack.
    lost: u32,
    /// Individuals can only move, and neither ships nor cavalry can entrench.
    pub can_fight: bool,
    pub can_entrench: bool,
    /// Where they are, even while their figure is still on its way there.
    pub place: Vec2,
    /// How much movement they have left in this turn, and how much they get.
    pub left: f32,
    pub all: f32,
    /// How far they can shoot, if they can do that.
    pub shot: Option<f32>,
    /// How many times they can still do that, and how many rounds they can carry.
    pub volleys: u32,
    pub most: u32,
    /// How many cannons they have, if they don't have as many as they can use.
    pub cannons: Option<u32>,
    has_fought: bool,
    pub is_entrenched: bool,
    /// Whether they have done anything since the battle began.
    has_acted: bool,
    /// Whether they are in the fort. Then they only do something together with that.
    pub is_inside: bool,
    /// Only for the fort itself. Its members are everybody inside.
    pub hold: Option<Hold>,
    /// Only for ships.
    pub craft: Option<Craft>,
}

/// What there is to know about a ship.
#[derive(Clone, Debug)]
pub struct Craft {
    pub kind: ShipKind,
    /// Where its bow points, as an angle clockwise from north.
    pub heading: f32,
    /// What it can shoot with. Nobody uses those that a transport carries.
    pub cannons: Cannons,
    /// How much movement it gets as long as its hull is good enough.
    speed: f32,
}

/// The same angle with a few digits, between 0 and a full turn.
fn heading_of(angle: f32) -> f32 {
    (angle.rem_euclid(TAU) * 1_000.0).round() / 1_000.0
}

/// What there is to know about a fort.
#[derive(Clone, Debug)]
pub struct Hold {
    pub size: BuildingSize,
    pub state: SavedFort,
    /// What it shoots with, if it does.
    weapon: Option<Weapon>,
    /// How often all of its cannons can still shoot, if there are any.
    pub rounds: Option<u64>,
    /// Individuals inside, who can't do anything.
    pub guests: Vec<String>,
    /// How far its cannons can shoot at ships, from its walls.
    gun_reach: Option<f32>,
    /// Whether the battle is on the water in front of it. Then nobody gets in or out.
    pub is_on_shore: bool,
}

impl Warrior {
    /// If they have been in the battle before, they go on as they were.
    pub fn new(
        info: &Info,
        kind: Option<TroopKind>,
        name: &str,
        place: Vec2,
        saved: Option<&SavedWarrior>,
    ) -> Self {
        // Whoever hasn't done anything still has everything, even if that was less in an older file.
        let left = saved.filter(|it| it.has_acted).map(|it| it.movement);
        let can_entrench = matches!(info.unit, Unit::Troop(_)) && info.means != Means::Horse;
        let all = tenths(pace(kind) * MOVEMENT * info.all_moves / MOVES);
        let mut warrior = Self {
            unit: info.unit.into(),
            number: 0,
            country: info.country,
            name: name.to_owned(),
            title: info.name.to_owned(),
            means: info.means,
            kind,
            members: kind.map(|_| info.people),
            has_surrendered: saved.is_some_and(|it| it.has_surrendered),
            part_of: saved.and_then(|it| it.part_of),
            parts: 0,
            lost: 0,
            can_fight: kind.is_some(),
            can_entrench,
            place,
            left: left.map_or(all, |it| it.clamp(0.0, all)),
            all,
            shot: kind.and_then(battle_combat::shot),
            volleys: saved.and_then(|it| it.volleys).unwrap_or(info.rounds),
            most: kind.map_or(0, TroopKind::most_rounds),
            cannons: None,
            has_fought: saved.is_some_and(|it| it.has_fought),
            // In older files, cavalry can be entrenched.
            is_entrenched: can_entrench && saved.is_some_and(|it| it.is_entrenched),
            has_acted: saved.is_some_and(|it| it.has_acted),
            is_inside: false,
            hold: None,
            craft: None,
        };
        if let Some(members) = saved.and_then(|it| it.members) {
            warrior.set_members(members);
        }
        warrior.set_cannons(saved.and_then(|it| it.cannons).or(info.cannons));
        warrior
    }

    /// The fort in a battle, for the country of those inside.
    pub fn of_fort(
        fort: &Building,
        country: CountryId,
        place: Vec2,
        guests: Vec<String>,
        saved: Option<&SavedWarrior>,
    ) -> Self {
        let state = saved.and_then(|it| it.fort.clone());
        let state = state.unwrap_or(SavedFort {
            worn: fort.worn,
            store: fort.store,
            ..SavedFort::default()
        });
        let name = format!("{} fort", fort.size.name());
        Self {
            unit: fort.id.into(),
            number: usize::MAX,
            country,
            title: name.clone(),
            name,
            means: Means::Land,
            kind: None,
            members: Some(0),
            has_surrendered: saved.is_some_and(|it| it.has_surrendered),
            part_of: None,
            parts: 0,
            lost: 0,
            can_fight: true,
            can_entrench: false,
            place,
            left: 0.0,
            all: 0.0,
            shot: None,
            volleys: 0,
            most: 0,
            cannons: None,
            has_fought: saved.is_some_and(|it| it.has_fought),
            is_entrenched: false,
            has_acted: saved.is_some_and(|it| it.has_acted),
            is_inside: false,
            hold: Some(Hold {
                size: fort.size,
                state,
                weapon: None,
                rounds: None,
                guests,
                gun_reach: None,
                is_on_shore: false,
            }),
            craft: None,
        }
    }

    /// Makes this the warrior of a ship that looks in this direction at first.
    pub fn launch(&mut self, ship: &Ship, heading: f32, saved: Option<&SavedWarrior>) {
        let cannons = match ship.kind.is_warship() {
            true => ship.cannons,
            false => Cannons::default(),
        };
        let heading = saved.and_then(|it| it.heading).unwrap_or(heading);
        self.craft = Some(Craft {
            kind: ship.kind,
            heading: heading_of(heading),
            cannons,
            speed: tenths(SHIP_PACE * self.all),
        });
        self.can_fight = true;
        self.volleys = saved.and_then(|it| it.volleys).unwrap_or(ship.rounds);
        self.set_members(saved.and_then(|it| it.members).unwrap_or(ship.hull()));
        if !saved.is_some_and(|it| it.has_acted) {
            self.left = self.all;
        }
        self.load();
    }

    /// Finds out how far a ship can shoot, and how many rounds it has room for.
    fn load(&mut self) {
        let Some(vessel) = self.vessel() else {
            return;
        };
        self.shot = Vessel {
            rounds: 1,
            ..vessel
        }
        .range();
        self.most = self.shot.map_or(0, |_| SHIP_ROUNDS);
    }

    /// The same for the rules about ships that shoot at each other.
    pub fn vessel(&self) -> Option<Vessel> {
        let craft = self.craft.as_ref()?;
        Some(Vessel {
            kind: craft.kind,
            place: self.place,
            heading: craft.heading,
            hull: self.members.unwrap_or(0),
            cannons: craft.cannons,
            rounds: self.volleys,
        })
    }

    /// How much movement a ship needs for an order to turn.
    fn turn_cost(&self) -> f32 {
        let craft = self.craft.as_ref();
        craft.map_or(0.0, |it| tenths(2.0 * TURN * it.kind.half_turn()))
    }

    pub fn go_inside(&mut self, is_inside: bool) {
        self.is_inside = is_inside;
        self.can_fight = self.kind.is_some() && !is_inside;
    }

    /// For a fort, finds out how strong it is with these inside.
    pub fn muster(&mut self, troops: Vec<Fighter>) {
        let Some(hold) = &mut self.hold else {
            return;
        };
        let is_on_shore = hold.is_on_shore;
        let muskets = troops.iter().filter(|it| !it.kind.is_artillery());
        let volleys: u32 = muskets.map(|it| it.volleys).sum();
        let fort = Stronghold {
            size: hold.size,
            state: &hold.state,
            troops,
        };
        let manned = fort.manned().map(|it| it.1).sum();
        let gun_reach = fort.gun_reach();
        let reach = match is_on_shore {
            true => gun_reach,
            false => fort.reach(),
        };
        (self.members, self.shot, self.cannons) = (Some(fort.people()), reach, Some(manned));
        // This gets less with every shot, whoever fires it.
        self.volleys = volleys + hold.state.store.gunpowder as u32;
        hold.gun_reach = gun_reach;
        hold.rounds = rounds_in(&hold.state.store);
        hold.weapon = self.shot.map(|_| match gun_reach.is_some() {
            true => Weapon::Cannon,
            false => Weapon::Musket,
        });
    }

    /// How far they reach from their middle, if that is more than a few steps.
    pub fn girth(&self) -> f32 {
        if self.hold.is_some() { GIRTH } else { 0.0 }
    }

    /// How far it is to somebody else, or to the walls of their fort.
    fn gap(&self, other: &Self) -> f32 {
        let distance = self.place.distance(other.place);
        (distance - self.girth() - other.girth()).max(0.0)
    }

    /// Without any cannons, artillery can't shoot.
    fn set_cannons(&mut self, cannons: Option<u32>) {
        self.cannons = cannons;
        if cannons == Some(0) {
            (self.shot, self.volleys, self.most) = (None, 0, 0);
        }
    }

    fn set_members(&mut self, members: u32) {
        if let Some(kind) = self.kind {
            self.members = Some(members);
            self.name = kind.count(members);
        }
        if let Some(craft) = &self.craft {
            self.members = Some(members);
            self.all = match is_crippled(craft.kind, members) {
                true => tenths(craft.speed / 2.0),
                false => craft.speed,
            };
            self.left = self.left.min(self.all);
        }
    }

    pub fn lose(&mut self, killed: u32) {
        self.lost = killed;
        self.set_members(self.members.unwrap_or(0).saturating_sub(killed));
    }

    /// Whether nobody of them can take part anymore.
    pub fn is_out(&self) -> bool {
        self.has_surrendered || self.members == Some(0)
    }

    /// The same as `fighter` for those in a fort, where the ground doesn't matter.
    fn inside(&self) -> Option<Fighter> {
        Some(Fighter {
            kind: self.kind?,
            members: if self.is_out() { 0 } else { self.members? },
            place: self.place,
            volleys: self.volleys,
            cannons: self.cannons,
            is_entrenched: false,
            is_in_woods: false,
        })
    }

    fn fighter(&self, map: &WorldMap) -> Option<Fighter> {
        Some(Fighter {
            kind: self.kind?,
            members: self.members?,
            place: self.place,
            volleys: self.volleys,
            cannons: self.cannons,
            is_entrenched: self.is_entrenched,
            is_in_woods: ground::is_wooded(map, self.place),
        })
    }

    /// What they shoot with, if they do that.
    pub fn weapon(&self) -> Option<Weapon> {
        if let Some(hold) = &self.hold {
            return hold.weapon;
        }
        if self.craft.is_some() {
            return self.shot.map(|_| Weapon::Cannon);
        }
        self.kind.and_then(Weapon::of)
    }

    /// How far they can shoot, as long as they have ammunition.
    pub fn range(&self) -> Option<f32> {
        self.shot.filter(|_| self.volleys > 0)
    }

    /// Whether they could ever attack each other. Ships only fight with other ships and with forts.
    fn can_meet(&self, other: &Self) -> bool {
        match [self, other].map(|it| it.craft.is_some()) {
            [true, false] => other.hold.is_some(),
            [false, true] => self.hold.is_some(),
            _ => true,
        }
    }

    /// The fort in the rules, with these troops inside.
    fn stronghold(&self, troops: Vec<Fighter>) -> Option<Stronghold<'_>> {
        let hold = self.hold.as_ref()?;
        Some(Stronghold {
            size: hold.size,
            state: &hold.state,
            troops,
        })
    }

    /// The cannons that they fire at somebody, if one of the two is a ship. `troops` are those in
    /// the fort, if the other one is that.
    pub fn guns_at(&self, other: &Self, troops: &[Fighter], is_second: bool) -> Cannons {
        let gap = self.gap(other);
        if let Some(vessel) = self.vessel() {
            return vessel.guns_to(other.place, gap, is_second);
        }
        let fort = self.stronghold(troops.to_vec());
        fort.map_or(Cannons::default(), |it| it.barrage(gap).guns)
    }

    fn salvo(&self, guns: Cannons) -> Salvo {
        Salvo {
            guns,
            from: self.place,
            is_on_land: self.hold.is_some(),
        }
    }

    /// Whether that is a fort in a battle against ships.
    pub fn is_on_shore(&self) -> bool {
        self.hold.as_ref().is_some_and(|it| it.is_on_shore)
    }

    /// Whether an enemy is close enough for an attack.
    fn reaches(&self, other: &Self) -> bool {
        if self.craft.is_some() || other.craft.is_some() {
            let is_enemy = other.country != self.country && !other.is_out();
            let gap = self.gap(other);
            return is_enemy
                && self.can_meet(other)
                && match (self.vessel(), &self.hold) {
                    (Some(own), _) => !own.guns_to(other.place, gap, false).is_empty(),
                    (None, Some(hold)) => hold.gun_reach.is_some_and(|it| gap <= it),
                    (None, None) => false,
                };
        }
        let reach = match self.hold {
            // Nobody gets to the others over the walls.
            Some(_) => self.range(),
            // Horses don't get over them either.
            None if other.hold.is_some() && self.means == Means::Horse => None,
            None => Some(self.range().unwrap_or(ARM).max(ARM)),
        };
        let is_enemy = other.country != self.country && other.can_fight && !other.is_out();
        is_enemy && reach.is_some_and(|it| self.gap(other) <= it)
    }

    /// Whether they can attack one of these now.
    fn has_target<'a>(&self, mut others: impl Iterator<Item = &'a Self>) -> bool {
        self.check(Order::Fight).is_ok() && others.any(|it| self.reaches(it))
    }

    /// Takes over everything from how they were in a saved battle, when so many `parts` had split
    /// off from them.
    pub fn become_like(&mut self, saved: &SavedWarrior, place: Vec2, parts: usize) {
        self.place = place;
        self.left = saved.movement;
        self.has_fought = saved.has_fought;
        self.is_entrenched = self.can_entrench && saved.is_entrenched;
        self.has_acted = saved.has_acted;
        self.has_surrendered = saved.has_surrendered;
        // Before they have split up, they may have had some.
        self.go_inside(saved.is_inside);
        self.can_fight |= self.hold.is_some();
        if let (Some(hold), Some(state)) = (&mut self.hold, &saved.fort) {
            hold.state = state.clone();
        }
        self.shot = self.kind.and_then(battle_combat::shot);
        self.most = self.kind.map_or(0, TroopKind::most_rounds);
        if let (Some(craft), Some(heading)) = (&mut self.craft, saved.heading) {
            craft.heading = heading;
        }
        self.load();
        self.volleys = saved.volleys.unwrap_or(self.most);
        self.set_cannons(saved.cannons);
        self.lost = 0;
        if let Some(members) = saved.members {
            // Those who have split off weren't killed.
            if parts <= self.parts {
                self.lose(self.members.unwrap_or(0).saturating_sub(members));
            }
            self.parts = parts;
            self.set_members(members);
        }
    }

    /// Says why they can't follow an order, if that is so.
    fn check(&self, order: Order) -> Result<(), String> {
        let name = &self.name;
        match order {
            _ if self.is_out() => Err(format!("{name} can't do anything anymore.")),
            Order::Fight if !self.can_fight => Err(format!("{name} can't fight.")),
            Order::Surrender if self.is_on_shore() => {
                Err(format!("{name}: nobody can come ashore to capture them."))
            }
            Order::Surrender if !self.can_fight || self.craft.is_some() => {
                Err(format!("{name} can't surrender."))
            }
            Order::TurnLeft | Order::TurnRight => match self.craft.is_some() {
                true if self.left >= self.turn_cost() => Ok(()),
                true => Err(format!(
                    "{name}: there isn't enough movement left for that."
                )),
                false => Err(format!("{name} can turn without an order.")),
            },
            Order::Fight if self.craft.is_some() && self.shot.is_none() => {
                Err(format!("{name} has no cannons."))
            }
            Order::Fight if self.craft.is_some() && self.has_fought => {
                Err(format!("{name} has fired already."))
            }
            Order::Fight if self.craft.is_some() && self.volleys == 0 => {
                Err(format!("{name} has no ammunition left."))
            }
            // Ships can do that after they have moved.
            Order::Fight if self.craft.is_some() => Ok(()),
            Order::Split if !self.can_fight || self.kind.is_none() => {
                Err(format!("{name} can't split up."))
            }
            Order::Split if self.has_fought || self.left <= 0.0 => {
                Err(format!("{name}: they are done for this turn."))
            }
            Order::Split if self.members < Some(2 * FEWEST) => {
                Err(format!("{name}: there are too few of them to split up."))
            }
            Order::Fight if self.has_fought => Err(format!("{name}: they have attacked already.")),
            // Cavalry can charge.
            Order::Fight if self.means == Means::Horse => Ok(()),
            Order::Entrench if !self.can_entrench => Err(format!("{name} can't entrench.")),
            Order::Entrench if self.is_entrenched => {
                Err(format!("{name}: they are entrenched already."))
            }
            Order::Fight | Order::Entrench if self.left < self.all => {
                Err(format!("{name}: that takes a whole turn."))
            }
            _ => Ok(()),
        }
    }

    fn follow(&mut self, order: Order) -> Result<(), String> {
        self.check(order)?;
        match order {
            Order::Fight => self.has_fought = true,
            Order::Entrench => self.is_entrenched = true,
            Order::Surrender => (self.has_surrendered, self.is_entrenched) = (true, false),
            Order::TurnLeft | Order::TurnRight => {
                let way = if order == Order::TurnLeft {
                    -TURN
                } else {
                    TURN
                };
                self.left = tenths((self.left - self.turn_cost()).max(0.0));
                if let Some(craft) = &mut self.craft {
                    craft.heading = heading_of(craft.heading + way * TAU);
                }
                self.has_acted = true;
                return Ok(());
            }
            Order::Split | Order::EndTurn => return Ok(()),
        }
        self.left = 0.0;
        self.has_acted = true;
        Ok(())
    }

    fn move_to(&mut self, goal: &Goal) {
        self.place = goal.place;
        self.left = tenths((self.left - goal.cost / MOVES_EACH).max(0.0));
        self.is_entrenched = false;
        self.has_acted = true;
        if let (Some(craft), Some(heading)) = (&mut self.craft, goal.heading) {
            craft.heading = heading_of(heading);
        }
    }

    /// The next turn of their country begins.
    fn renew(&mut self) {
        self.left = self.all;
        self.has_fought = false;
        if let Some(hold) = &mut self.hold {
            hold.state.marched = 0;
        }
    }

    /// The sign over them, with what they are doing.
    fn sign(&self) -> String {
        let mut sign = self.name.clone();
        if self.hold.is_some() {
            let inside = grouped(self.members.unwrap_or(0).into());
            sign += &format!("  \u{b7}  {inside} inside");
        }
        if self.is_entrenched {
            sign += "  \u{b7}  Entrenched";
        }
        if self.has_fought {
            sign += match self.craft.is_some() || self.is_on_shore() {
                true => "  \u{b7}  Has fired",
                false => "  \u{b7}  Has attacked",
            };
        }
        sign
    }
}

/// What the player can do apart from moving somebody.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// To attack somebody.
    Fight,
    Entrench,
    /// Half of them become a unit of their own until the battle is over.
    Split,
    Surrender,
    /// Only for ships. Everybody else turns without that.
    TurnLeft,
    TurnRight,
    EndTurn,
}

/// The battle is over, so nothing is lit up anymore.
pub fn end(world: &mut World) {
    if world.remove_resource::<Turns>().is_some() {
        world.resource_mut::<RangeView>().0 = None;
        world.resource_mut::<Mark>().0 = None;
        world.resource_mut::<FiringRange>().0 = None;
        _ = world.run_system_cached(radial::clear);
    }
}

pub fn press(
    activate: On<Activate>,
    buttons: Query<&Order>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    if let Ok(order) = buttons.get(activate.event_target()) {
        commands.run_system_cached_with(give, *order);
        // The keys are for the map again.
        focus.clear();
    }
}

fn give(
    In(order): In<Order>,
    mut turns: ResMut<Turns>,
    mut warriors: Query<&mut Warrior>,
    figures: Query<Entity, With<Warrior>>,
    mut commands: Commands,
) {
    if order == Order::EndTurn {
        // Nobody waits for those who have nobody left.
        for _ in 0..turns.sides.len() {
            turns.go_on();
            let country = turns.side().country;
            let mut left = warriors.iter().filter(|it| it.country == country);
            if left.any(|it| it.can_fight && !it.is_out()) {
                break;
            }
        }
        let country = turns.side().country;
        for mut warrior in warriors.iter_mut().filter(|it| it.country == country) {
            warrior.renew();
        }
        for mut warrior in warriors.iter_mut().filter(|it| it.lost > 0) {
            warrior.lost = 0;
        }
        return;
    }
    let Some(figure) = turns.selected else {
        return;
    };
    let Ok(warrior) = warriors.get(figure) else {
        return;
    };
    let checked = warrior.check(order);
    turns.report = None;
    if order == Order::Fight && checked.is_ok() {
        let is_target = |it: &Entity| warriors.get(*it).is_ok_and(|it| warrior.reaches(it));
        let targets: Vec<_> = figures.iter().filter(is_target).collect();
        match targets[..] {
            [] => {
                turns.trouble = Some(match warrior.craft {
                    Some(_) => format!("{}: no enemy is close enough on its sides.", warrior.name),
                    None => format!("{}: no enemy is close enough.", warrior.name),
                });
            }
            [target] => commands.run_system_cached_with(attack, [figure, target]),
            _ => turns.trouble = Some("Click on the enemy to attack.".into()),
        }
        return;
    }
    if order == Order::Split && checked.is_ok() {
        turns.giving_up = None;
        commands.run_system_cached_with(split, figure);
        return;
    }
    // There is no way back from that, so the player has to say it twice.
    if order == Order::Surrender && checked.is_ok() && turns.giving_up != Some(figure) {
        turns.giving_up = Some(figure);
        let why = "They would be lost for good. Click on Surrender once more to do that.";
        turns.trouble = Some(format!("{}: {why}", warrior.name));
        return;
    }
    turns.giving_up = None;
    if let Ok(mut warrior) = warriors.get_mut(figure) {
        turns.trouble = warrior.follow(order).err();
        if warrior.has_surrendered {
            let (country, is_fort) = (warrior.country, warrior.hold.is_some());
            let report = match is_fort {
                true => "Everybody in the fort has surrendered.".into(),
                false => format!("{} have surrendered.", warrior.name),
            };
            let others = warriors.iter_mut().filter(|it| it.country == country);
            for mut inside in others.filter(|it| is_fort && it.is_inside) {
                inside.has_surrendered = true;
            }
            turns.select(None);
            turns.report = Some(report);
        }
    }
}

/// Half of a unit goes to a free place next to the others. They can do as much in this turn as
/// those. Whether that is possible is known already, unless there is no room.
fn split(
    In(figure): In<Entity>,
    mut turns: ResMut<Turns>,
    mut warriors: Query<(Entity, &mut Warrior, &Model, &TeamColor)>,
    names: Single<(Entity, &Names)>,
    map: Res<WorldMap>,
    built: Built,
    mut commands: Commands,
) {
    let there = warriors.iter().filter(|it| !it.1.is_out());
    let others: Vec<_> = there.map(|it| it.1.place).collect();
    let numbers = warriors.iter().map(|it| it.1.number);
    let number = numbers.max().unwrap_or(0) + 1;
    let Ok((_, mut whole, model, color)) = warriors.get_mut(figure) else {
        return;
    };
    // It doesn't matter how much movement they have left for that.
    let fresh = Warrior {
        left: whole.all,
        ..whole.clone()
    };
    let taken = others.iter().copied().filter(|it| *it != whole.place);
    let reach = turns.reach_of(&fresh, taken, &map, &built);
    // The best places are at their sides, and then behind them.
    let side = turns.side();
    let ways = [90.0_f32, -90.0, 135.0, -135.0, 180.0, 45.0, -45.0, 0.0];
    let ways = ways.map(|it| Vec2::from_angle(it.to_radians()).rotate(side.ahead));
    let mut places = BESIDE
        .into_iter()
        .flat_map(|it| ways.map(|way| whole.place + it * way));
    let goal = places.find_map(|place| {
        let goal = reach.goal_near(&map, place, CLOSE)?;
        let mut others = others.iter();
        others
            .all(|it| it.distance(goal.place) > 2.0 * BODY)
            .then_some(goal)
    });
    let Some(goal) = goal else {
        turns.trouble = Some(format!("{}: there is no room to split up.", whole.name));
        return;
    };
    let all = whole.members.unwrap_or(0);
    let mut part = Warrior {
        unit: TroopId::new().into(),
        part_of: Some(whole.unit),
        number,
        place: goal.place,
        is_entrenched: false,
        has_acted: true,
        lost: 0,
        ..whole.clone()
    };
    part.set_members(all / 2);
    whole.set_members(all - all / 2);
    if let Some(cannons) = whole.cannons {
        part.set_cannons(Some(cannons / 2));
        whole.set_cannons(Some(cannons - cannons / 2));
    }
    whole.has_acted = true;
    let report = format!("{} have split off.", part.name);
    let look = (model.clone(), *color);
    let color = side.color;
    let part = add_part(&mut commands, *names, look, color, part);
    let bridges = built.bridges.iter().map(|it| it.crossing).collect();
    let walk = Walk::new(reach.route(&goal), bridges);
    commands.entity(part).insert(walk);
    (turns.trouble, turns.report) = (None, Some(report));
}

/// The first unit attacks the other. Whether it can is known already.
pub fn attack(
    In(figures): In<[Entity; 2]>,
    mut turns: ResMut<Turns>,
    mut warriors: Query<&mut Warrior>,
    map: Res<WorldMap>,
    mut commands: Commands,
) {
    for mut warrior in &mut warriors {
        if warrior.lost > 0 {
            warrior.lost = 0;
        }
    }
    let is_ship = |it: &Entity| warriors.get(*it).is_ok_and(|it| it.craft.is_some());
    if figures.iter().any(is_ship) {
        commands.run_system_cached_with(broadside, figures);
        return;
    }
    let has_fort = figures
        .iter()
        .any(|it| warriors.get(*it).is_ok_and(|it| it.hold.is_some()));
    if has_fort {
        attack_with_fort(figures, &mut turns, &mut warriors, &map, &mut commands);
        return;
    }
    let Ok([mut own, mut other]) = warriors.get_many_mut(figures) else {
        return;
    };
    let (Some(first), Some(second)) = (own.fighter(&map), other.fighter(&map)) else {
        return;
    };
    let killed = fight([&first, &second], &mut Dice::new());
    if let Err(why) = own.follow(Order::Fight) {
        turns.trouble = Some(why);
        return;
    }
    turns.attacks += 1;
    let shoots = [first.shoots_at(&second), second.shoots_at(&first)];
    own.volleys -= u32::from(shoots[0].is_some());
    other.volleys -= u32::from(shoots[1].is_some());
    let names = [own.name.clone(), other.name.clone()];
    own.lose(killed[0]);
    other.lose(killed[1]);
    let lost = killed.map(|it| grouped(it.into()));
    let report = format!(
        "You kill {} of {}, and lose {}.",
        lost[1], names[1], lost[0]
    );
    // They are done for this turn, and their buttons would be in front of what happens.
    turns.select(None);
    let [name, other_name] = names;
    let party = |number: usize, name: String, warrior: &Warrior| Party {
        figure: figures[number],
        name,
        color: turns.color_of(warrior.country),
        killed: killed[number],
        left: warrior.members.unwrap_or(0),
        shoots: shoots[number],
        cannons: warrior.cannons,
        fires: None,
        is_ship: false,
    };
    let parties = [party(0, name, &own), party(1, other_name, &other)];
    Clash::new(parties, 1.0, Some(report)).begin(&mut commands);
}

/// The first one shoots at the other one. At least one of them is a ship, and the other one can be a
/// fort. If a ship also has an enemy on its other side, it shoots at the closest one there too.
fn broadside(
    In([figure, target]): In<[Entity; 2]>,
    mut turns: ResMut<Turns>,
    mut warriors: Query<&mut Warrior>,
    figures: Query<Entity, With<Warrior>>,
    mut commands: Commands,
) {
    let Ok(before) = warriors.get(figure).cloned() else {
        return;
    };
    let Ok(first) = warriors.get(target).cloned() else {
        return;
    };
    let troops = garrison_of(before.country, warriors.iter());
    let second = before.vessel().and_then(|own| {
        let side = own.side_to(first.place);
        let others = figures.iter().filter_map(|entity| {
            let other = warriors.get(entity).ok()?;
            let is_there = before.reaches(other) && own.side_to(other.place) != side;
            is_there.then(|| (entity, before.gap(other)))
        });
        others.min_by(|a, b| a.1.total_cmp(&b.1)).map(|it| it.0)
    });
    let Ok(mut warrior) = warriors.get_mut(figure) else {
        return;
    };
    if let Err(why) = warrior.follow(Order::Fight) {
        turns.trouble = Some(why);
        return;
    }
    if before.hold.is_none() {
        warrior.volleys = warrior.volleys.saturating_sub(1);
    }
    let fort = before.stronghold(troops.clone());
    if let Some(barrage) = fort.map(|it| it.barrage(before.gap(&first))) {
        let effect = Effect {
            store: Some(barrage.store),
            ..Effect::default()
        };
        change_fort(&mut warriors, figure, effect);
    }
    turns.attacks += 1;
    // They are done for this turn, and their buttons would be in front of what happens.
    turns.select(None);
    let mut dice = Dice::new();
    let (mut hits, mut results, mut clashes) = (Vec::new(), Vec::new(), Vec::new());
    for (number, entity) in iter::once(target).chain(second).enumerate() {
        let Ok(other) = warriors.get(entity).cloned() else {
            continue;
        };
        let guns = before.guns_at(&other, &troops, number > 0);
        let (name, target) = (&before.name, &other.name);
        let lost = if let Some(vessel) = other.vessel() {
            let salvo = before.salvo(guns);
            let damage = salvo.shoot(&vessel, &mut dice);
            if let Ok(mut other) = warriors.get_mut(entity) {
                other.lose(damage);
            }
            hits.push(match damage {
                0 => format!("{name} misses {target}"),
                _ => format!("{name} does {damage} damage to {target}"),
            });
            if damage == vessel.hull {
                results.push(format!(" {target} sinks!"));
            }
            damage
        } else {
            let inside = garrison_of(other.country, warriors.iter());
            let Some(fort) = other.stronghold(inside) else {
                continue;
            };
            let (blows, damage) = bombard(&fort, guns);
            let killed = roll(&blows, fort.people(), &mut dice);
            let effect = Effect {
                killed,
                damage,
                attacker: Some(before.country),
                ..Effect::default()
            };
            results.extend(change_fort(&mut warriors, entity, effect));
            hits.push(format!(
                "{name} kills {} in the fort",
                grouped(killed.into())
            ));
            killed
        };
        let party = |figure: Entity, warrior: &Warrior, killed: u32, fires: Option<u32>| Party {
            figure,
            name: warrior.name.clone(),
            color: turns.color_of(warrior.country),
            killed,
            left: warrior.members.unwrap_or(0).saturating_sub(killed),
            shoots: fires.map(|_| Weapon::Cannon),
            cannons: warrior.cannons,
            fires,
            is_ship: warrior.craft.is_some(),
        };
        clashes.push([
            party(figure, &before, 0, Some(guns.count())),
            party(entity, &other, lost, None),
        ]);
    }
    let report = format!("{}.{}", hits.join(", and "), results.concat());
    let last = clashes.len().saturating_sub(1);
    for (number, parties) in clashes.into_iter().enumerate() {
        let report = (number == last).then(|| report.clone());
        Clash::new(parties, 1.0, report).begin(&mut commands);
    }
}

/// What an attack does to a fort, or what the fort needs for its own.
#[derive(Default)]
struct Effect {
    killed: u32,
    /// How much older the walls are.
    damage: u32,
    /// Who has attacked it, if that could do any harm.
    attacker: Option<CountryId>,
    /// Which of the troops inside have shot, by their number.
    shooters: Vec<usize>,
    /// What is in the store now, if that is different.
    store: Option<Stock>,
}

/// Changes a fort and everybody inside. The result says what has happened to the walls, if that is
/// anything.
fn change_fort(
    warriors: &mut Query<&mut Warrior>,
    figure: Entity,
    effect: Effect,
) -> Option<String> {
    let country = warriors.get(figure).ok()?.country;
    let inside = warriors.iter_mut();
    let inside = inside.filter(|it| it.is_inside && it.country == country);
    let mut inside: Vec<_> = inside.collect();
    let members: Vec<_> = inside
        .iter()
        .filter_map(|it| it.inside())
        .map(|it| it.members)
        .collect();
    let losses = share_losses(effect.killed, &members);
    for (number, (warrior, lost)) in inside.iter_mut().zip(losses).enumerate() {
        warrior.volleys -= u32::from(effect.shooters.contains(&number));
        let left = warrior.members.unwrap_or(0).saturating_sub(lost);
        warrior.set_members(left);
        warrior.has_acted = true;
    }
    let troops = garrison_of(country, warriors.iter());
    let mut fort = warriors.get_mut(figure).ok()?;
    let hold = fort.hold.as_mut()?;
    let before = hold.state.walls();
    hold.state.worn += effect.damage;
    hold.state.store = effect.store.unwrap_or(hold.state.store);
    hold.state.attacker = effect.attacker.or(hold.state.attacker);
    let now = hold.state.walls();
    fort.lost = effect.killed;
    fort.has_acted = true;
    fort.muster(troops);
    match now {
        0 if before > 0 => Some(" There is a breach in the walls!".into()),
        _ if now < before => Some(format!(" {now}% is left of the walls.")),
        _ => None,
    }
}

/// What could happen when one of two attacks the other, and one of them is a fort.
struct Assailment {
    /// Which of the two is the fort.
    fort: usize,
    /// What the fort does, if it shoots, and what the others do.
    volley: Option<Volley>,
    assault: Assault,
    /// What each of them does to the other.
    blows: [Blows; 2],
}

impl Assailment {
    /// The first one attacks the other. `troops` are those in the fort.
    fn new(pair: [&Warrior; 2], troops: Vec<Fighter>, map: &WorldMap) -> Option<Self> {
        let fort = pair.iter().position(|it| it.hold.is_some())?;
        let hold = pair[fort].hold.as_ref()?;
        let unit = pair[1 - fort].fighter(map)?;
        let distance = pair[0].gap(pair[1]);
        let stronghold = Stronghold {
            size: hold.size,
            state: &hold.state,
            troops,
        };
        let mut assault = stronghold.assault(&unit, distance);
        // Nobody storms it in return for a shot.
        if fort == 0 && assault.weapon.is_none() {
            assault = Assault::default();
        }
        let is_storm = fort == 1 && assault.is_possible() && assault.weapon.is_none();
        let volley = (!is_storm).then(|| stronghold.volley(&unit, distance));
        let own = match &volley {
            Some(volley) => volley.blows.clone(),
            None => stronghold.defend(&unit),
        };
        let mut blows = [own, assault.blows.clone()];
        if fort == 1 {
            blows.reverse();
        }
        Some(Self {
            fort,
            volley,
            assault,
            blows,
        })
    }
}

/// Everybody in the fort of a country.
pub fn garrison_of<'a>(
    country: CountryId,
    warriors: impl Iterator<Item = &'a Warrior>,
) -> Vec<Fighter> {
    let inside = warriors.filter(|it| it.is_inside && it.country == country);
    inside.filter_map(Warrior::inside).collect()
}

/// The same as an attack between two units, if one of them is a fort.
fn attack_with_fort(
    figures: [Entity; 2],
    turns: &mut Turns,
    warriors: &mut Query<&mut Warrior>,
    map: &WorldMap,
    commands: &mut Commands,
) -> Option<()> {
    let pair = warriors.get_many(figures).ok()?.map(Warrior::clone);
    let fort = pair.iter().find(|it| it.hold.is_some())?;
    let troops = garrison_of(fort.country, warriors.iter());
    let what = Assailment::new([&pair[0], &pair[1]], troops, map)?;
    let mut dice = Dice::new();
    let people = [0, 1].map(|it| pair[it].members.unwrap_or(0));
    let killed = [
        roll(&what.blows[1], people[0], &mut dice),
        roll(&what.blows[0], people[1], &mut dice),
    ];

    let mut own = warriors.get_mut(figures[0]).ok()?;
    if let Err(why) = own.follow(Order::Fight) {
        turns.trouble = Some(why);
        return None;
    }
    turns.attacks += 1;
    let attacker = pair[1 - what.fort].country;
    let volley = what.volley.as_ref();
    let effect = Effect {
        killed: killed[what.fort],
        damage: what.assault.damage,
        attacker: what.assault.is_possible().then_some(attacker),
        shooters: volley.map_or(Vec::new(), |it| it.shooters.clone()),
        store: volley.map(|it| it.store),
    };
    let walls = change_fort(warriors, figures[what.fort], effect);
    let mut unit = warriors.get_mut(figures[1 - what.fort]).ok()?;
    unit.volleys -= u32::from(what.assault.weapon.is_some());
    unit.lose(killed[1 - what.fort]);

    let lost = killed.map(|it| grouped(it.into()));
    let target = match what.fort {
        0 => format!("of {}", pair[1].name),
        _ => "in the fort".into(),
    };
    let mut report = format!("You kill {} {target}, and lose {}.", lost[1], lost[0]);
    report += &walls.unwrap_or_default();
    turns.select(None);
    let party = |number: usize| {
        let volley = what.volley.as_ref().filter(|it| !it.blows.is_empty());
        let shoots = match number == what.fort {
            true => volley.map(|it| match it.cannons {
                0 => Weapon::Musket,
                _ => Weapon::Cannon,
            }),
            false => what.assault.weapon,
        };
        Party {
            figure: figures[number],
            name: pair[number].name.clone(),
            color: turns.color_of(pair[number].country),
            killed: killed[number],
            left: people[number] - killed[number],
            shoots,
            cannons: match number == what.fort {
                true => volley.map(|it| it.cannons),
                false => pair[number].cannons,
            },
            fires: None,
            is_ship: false,
        }
    };
    let parties = [party(0), party(1)];
    Clash::new(parties, 1.0, Some(report)).begin(commands);
    Some(())
}

/// Lets a unit in the fort march out. It stands in front of the walls then, and can't go any further in
/// this turn, but riders can still charge.
pub fn march_out(
    In(figure): In<Entity>,
    mut turns: ResMut<Turns>,
    mut warriors: Query<(Entity, &mut Warrior, &mut Model, &mut Visibility)>,
    map: Res<WorldMap>,
    built: Built,
    mut commands: Commands,
) {
    let Ok((_, warrior, ..)) = warriors.get(figure) else {
        return;
    };
    let (country, means) = (warrior.country, warrior.means);
    if !warrior.is_inside || warrior.is_out() || country != turns.side().country {
        return;
    }
    if turns.is_at_sea() {
        turns.trouble = Some("They can only march out in a battle on land.".into());
        return;
    }
    let mut all = warriors.iter();
    let fort = all.find(|it| it.1.hold.is_some() && it.1.country == country);
    let Some((fort, walls, ..)) = fort else {
        return;
    };
    turns.report = None;
    if walls
        .hold
        .as_ref()
        .is_some_and(|it| it.state.marched >= GATE)
    {
        turns.trouble = Some(format!("Only {GATE} units can march out in a turn."));
        return;
    }
    let middle = walls.place;
    let there = warriors
        .iter()
        .filter(|it| !it.1.is_out() && !it.1.is_inside);
    let others: Vec<_> = there
        .filter(|it| it.0 != fort)
        .map(|it| it.1.place)
        .collect();
    let ahead = turns.side().ahead;
    let ways = camps::around(ahead.x.atan2(-ahead.y));
    let mut places = OUTSIDE
        .into_iter()
        .flat_map(|it| ways.iter().map(move |way| middle + (GIRTH + it) * *way));
    let place = places.find(|it| {
        let is_wooded = means == Means::Horse && ground::is_wooded(&map, *it);
        ground::any_region_at(&map, *it) == Some(turns.region)
            && means.can_be_at(&map, *it)
            && !is_wooded
            && others.iter().all(|other| other.distance(*it) > 2.0 * BODY)
            && built.is_free(*it)
    });
    let Some(place) = place else {
        turns.trouble = Some("There is no room in front of the fort.".into());
        return;
    };
    let Ok((_, mut warrior, mut model, mut visibility)) = warriors.get_mut(figure) else {
        return;
    };
    warrior.go_inside(false);
    (warrior.place, warrior.left, warrior.has_acted) = (place, 0.0, true);
    let report = format!("{} march out of the fort.", warrior.name);
    model.place = middle + GIRTH * (place - middle).normalize_or(ahead);
    visibility.set_if_neq(Visibility::Inherited);
    let walk = Walk::new(vec![model.place, place], Vec::new());
    commands.entity(figure).insert(walk);
    let troops = garrison_of(country, warriors.iter().map(|it| it.1));
    if let Ok((_, mut fort, ..)) = warriors.get_mut(fort) {
        if let Some(hold) = &mut fort.hold {
            hold.state.marched += 1;
        }
        fort.has_acted = true;
        fort.muster(troops);
    }
    (turns.trouble, turns.report, turns.giving_up) = (None, Some(report), None);
}

/// Keeps the forts up to date with who is inside, also while the battle is played again.
fn muster_forts(mut warriors: Query<&mut Warrior>) {
    let forts = warriors.iter().filter(|it| it.hold.is_some());
    let forts: Vec<_> = forts.map(|it| it.country).collect();
    for country in forts {
        let troops = garrison_of(country, warriors.iter());
        let mut all = warriors.iter_mut();
        let fort = all.find(|it| it.hold.is_some() && it.country == country);
        if let Some(mut fort) = fort {
            // Nothing else has to know about that.
            fort.bypass_change_detection().muster(troops);
        }
    }
}

/// Those who were killed or have surrendered aren't on the battlefield anymore, as soon as nothing
/// is shown about that. `battle_ships.rs` lets ships sink.
fn take_away(mut warriors: Query<(&Warrior, &mut Visibility), Without<Fighting>>) {
    for (warrior, mut visibility) in &mut warriors {
        let is_gone = warrior.is_out() && warrior.hold.is_none() && warrior.craft.is_none();
        if is_gone || warrior.is_inside {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
}

fn use_keys(keys: Keys, focus: Res<InputFocus>, mut turns: ResMut<Turns>, mut commands: Commands) {
    // `battle.rs` only leaves the battle if nobody is selected.
    if turns.selected.is_some() && keys.just_pressed(KeyCode::Escape) {
        turns.select(None);
    }
    let orders = [
        (KeyCode::KeyF, Order::Fight),
        (KeyCode::KeyE, Order::Entrench),
        (KeyCode::Enter, Order::EndTurn),
    ];
    for (key, order) in orders {
        // A button with the focus uses the Enter key itself.
        if keys.just_pressed(key) && focus.get().is_none() {
            commands.run_system_cached_with(give, order);
        }
    }
}

/// Everybody on the battlefield, and what is under the cursor.
#[derive(SystemParam)]
struct Field<'w, 's> {
    viewpoint: Res<'w, Viewpoint>,
    map: Res<'w, WorldMap>,
    figures:
        Query<'w, 's, (Entity, &'static Model, &'static Shape, &'static Visibility), With<Warrior>>,
    names: Query<'w, 's, &'static NameOf>,
    plates: Query<
        'w,
        's,
        (
            &'static ComputedNode,
            &'static UiGlobalTransform,
            &'static InheritedVisibility,
            &'static ChildOf,
        ),
        With<Plate>,
    >,
}

impl Field<'_, '_> {
    /// The unit that has its figure or its name there.
    fn unit_at(&self, cursor: Vec2) -> Option<Entity> {
        let there = self.figures.iter().filter(|it| *it.3 != Visibility::Hidden);
        let there = there.map(|(figure, model, shape, _)| (figure, model, shape));
        let figure = figure_at(there, cursor, &self.viewpoint, &self.map);
        figure.map(|it| it.0).or_else(|| {
            let mut plates = self.plates.iter();
            plates.find_map(|(node, transform, is_shown, parent)| {
                let cursor = cursor / node.inverse_scale_factor();
                let is_there = is_shown.get() && node.contains_point(*transform, cursor);
                let name = self.names.get(parent.parent()).ok()?;
                (is_there && self.figures.contains(name.0)).then_some(name.0)
            })
        })
    }

    fn goal_at(&self, cursor: Vec2, reach: &Reach) -> Option<Goal> {
        let place = meet(&self.map, self.viewpoint.sight(cursor))?;
        let close = CLOSE.max(CLOSE_IN_WINDOW / self.viewpoint.scale_at(place));
        reach.goal_near(&self.map, place.xz(), close)
    }
}

/// A click selects somebody of the side whose turn it is, or sends them somewhere. They stay
/// selected then, because they may have some movement left.
fn use_click(
    mut clicks: Clicks,
    field: Field,
    mut turns: ResMut<Turns>,
    mut warriors: Query<(&mut Warrior, Option<&Walk>), With<Combatant>>,
    bridges: Query<&Bridge>,
    mut commands: Commands,
) {
    let Some(cursor) = clicks.next(true) else {
        return;
    };
    if let Some(unit) = field.unit_at(cursor) {
        let country = warriors.get(unit).map(|it| it.0.country);
        if country == Ok(turns.side().country) {
            turns.select(Some(unit));
            return;
        }
        let selected = turns.selected.and_then(|it| warriors.get(it).ok());
        let target = warriors.get(unit).ok();
        let result = match (selected, target) {
            (Some((own, _)), Some((target, _))) => own.check(Order::Fight).and_then(|()| {
                let far = || match own.craft {
                    Some(_) => {
                        let (own, target) = (&own.name, &target.name);
                        format!("{own}: {target} isn't on one of its sides, or is too far away.")
                    }
                    None if target.craft.is_some() => {
                        format!("{}: {} is out of range.", own.name, target.name)
                    }
                    None => format!("{}: {} are too far away.", own.name, target.name),
                };
                own.reaches(target).ok_or_else(far)
            }),
            _ => Err(format!("It is the turn of {}.", turns.side().name)),
        };
        turns.report = None;
        turns.trouble = result.err();
        if let Some(figure) = turns.selected.filter(|_| turns.trouble.is_none()) {
            commands.run_system_cached_with(attack, [figure, unit]);
        }
        return;
    }
    let reach = turns.plan.reach.as_ref();
    let found = reach.and_then(|it| {
        let goal = field.goal_at(cursor, it)?;
        Some((goal, it.route(&goal)))
    });
    let selected = turns
        .selected
        .and_then(|it| Some((it, warriors.get_mut(it).ok()?)));
    let (Some((goal, route)), Some((figure, (mut warrior, walk)))) = (found, selected) else {
        turns.select(None);
        return;
    };
    // They may still be on their way to where they have to be before that.
    let mut places = walk.map_or(Vec::new(), Walk::rest);
    places.extend(route);
    let bridges = bridges.iter().map(|it| it.crossing).collect();
    commands.entity(figure).insert(Walk::new(places, bridges));
    warrior.move_to(&goal);
    (turns.trouble, turns.report, turns.giving_up) = (None, None, None);
}

/// Shows the battlefield from the other end when it is somebody else's turn.
fn turn_around(
    mut turns: ResMut<Turns>,
    mut viewpoint: ResMut<Viewpoint>,
    warriors: Query<&Warrior>,
    cities: Query<&City>,
) {
    if turns.in_front == turns.now {
        return;
    }
    turns.in_front = turns.now;
    let there = warriors.iter().filter(|it| !it.is_out());
    let places: Vec<_> = there.map(|it| it.place).collect();
    let cities: Vec<_> = cities.iter().map(City::middle).collect();
    look_ahead(&mut viewpoint, &places, &cities, turns.side().ahead);
}

/// What is on the battlefield that makes a difference for those who move.
#[derive(SystemParam)]
pub struct Built<'w, 's> {
    plans: Res<'w, RoadPlans>,
    roads: Query<'w, 's, &'static Road>,
    bridges: Query<'w, 's, &'static Bridge>,
    cities: Query<'w, 's, &'static City>,
    buildings: Query<'w, 's, &'static Footprint, With<Model>>,
}

impl Built<'_, '_> {
    /// Whether nothing is built at a place.
    fn is_free(&self, place: Vec2) -> bool {
        let mut buildings = self.buildings.iter();
        let mut cities = self.cities.iter();
        buildings.all(|it| it.center.distance(place) > it.reach)
            && cities.all(|it| it.distance(place) > BODY)
    }
}

/// Finds out how far the selected unit can go, and lights that up.
fn find_reach(
    mut turns: ResMut<Turns>,
    warriors: Query<(Entity, &Warrior)>,
    map: Res<WorldMap>,
    built: Built,
    mut view: ResMut<RangeView>,
) {
    let selected = turns.selected.and_then(|it| warriors.get(it).ok());
    let about = selected.map(|(figure, warrior)| (figure, warrior.left));
    if turns.plan.about == about {
        return;
    }
    let reach = selected
        .filter(|it| it.1.left > 0.0)
        .map(|(figure, warrior)| {
            let others = warriors
                .iter()
                .filter(|it| it.0 != figure && !it.1.is_out());
            turns.reach_of(warrior, others.map(|it| it.1.place), &map, &built)
        });
    let reach = reach.filter(|it| !it.is_empty());
    view.0 = reach.as_ref().map(Reach::range);
    turns.plan = Plan { about, reach };
}

/// Puts a ring where a click would send the selected unit, or else around the unit itself. For
/// those with guns, there is also a line that shows how far they could shoot from there. On an enemy, it
/// says what would come of an attack.
fn show_goal(
    mut turns: ResMut<Turns>,
    pointer: Pointer,
    field: Field,
    warriors: Query<&Warrior>,
    mut mark: ResMut<Mark>,
    mut firing: ResMut<FiringRange>,
) {
    let selected = turns.selected.and_then(|it| warriors.get(it).ok());
    let goal = selected.and_then(|_| {
        let cursor = pointer.position().filter(|_| pointer.is_on_map());
        let cursor = cursor.filter(|it| field.unit_at(*it).is_none());
        field.goal_at(cursor?, turns.plan.reach.as_ref()?)
    });
    let center = selected.map(|it| goal.map_or(it.place, |it| it.place));
    let shot = selected.and_then(|it| Some(it.range()? + it.girth()));
    // A ship looks where it was going when it gets there.
    let heading = selected.and_then(|it| it.craft.as_ref()).map(|it| {
        let heading = goal.and_then(|it| it.heading);
        ahead(heading.unwrap_or(it.heading))
    });
    firing.set_if_neq(FiringRange(center.zip(shot), heading));
    let forecast = selected.and_then(|own| {
        let cursor = pointer.position().filter(|_| pointer.is_on_map())?;
        let other = warriors.get(field.unit_at(cursor)?).ok()?;
        let can_attack = own.check(Order::Fight).is_ok() && own.reaches(other);
        if !can_attack {
            return None;
        }
        let words = |(least, most): (u32, u32)| match least == most {
            true => grouped(most.into()),
            false => format!("{} to {}", grouped(least.into()), grouped(most.into())),
        };
        if own.craft.is_some() || other.craft.is_some() {
            let fort = [own, other].into_iter().find(|it| it.hold.is_some());
            let troops = fort.map(|it| garrison_of(it.country, warriors.iter()));
            let troops = troops.unwrap_or_default();
            let guns = own.guns_at(other, &troops, false);
            let Some(vessel) = other.vessel() else {
                let fort = other.stronghold(troops)?;
                let (blows, damage) = bombard(&fort, guns);
                let killed = words(usually(&blows, fort.people()));
                let walls = fort.state.walls();
                let left = SavedFort {
                    worn: fort.state.worn + damage,
                    ..fort.state.clone()
                };
                let walls = match left.walls() {
                    _ if walls == 0 => String::new(),
                    0 => " That makes a breach in its walls.".into(),
                    left => format!(" {left}% of its walls would be left."),
                };
                return Some(format!(
                    "Fire at the fort: it usually loses {killed}.{walls}"
                ));
            };
            let salvo = own.salvo(guns);
            let (least, most) = salvo.usually(&vessel);
            let along = match salvo.rakes(&vessel) {
                true => " That is twice as much as from its side.",
                false => "",
            };
            return Some(format!(
                "Fire at {}: it usually loses {least} to {most} of the {} that are left of its \
                 hull.{along}",
                other.name, vessel.hull
            ));
        }
        let fort = [own, other].into_iter().find(|it| it.hold.is_some());
        let [lost, killed] = match fort {
            Some(fort) => {
                let troops = garrison_of(fort.country, warriors.iter());
                let what = Assailment::new([own, other], troops, &field.map)?;
                let people = |it: &Warrior| it.members.unwrap_or(0);
                [
                    usually(&what.blows[1], people(own)),
                    usually(&what.blows[0], people(other)),
                ]
            }
            None => forecast([&own.fighter(&field.map)?, &other.fighter(&field.map)?]),
        };
        Some({
            let (target, killed, lost) = (&other.name, words(killed), words(lost));
            format!("Attack {target}: they usually lose {killed}, and you lose {lost}.")
        })
    });
    if turns.forecast != forecast {
        turns.forecast = forecast;
    }
    let ring = placing::RING;
    mark.set_if_neq(Mark(center.map(|center| {
        Marked {
            center,
            reach: (BODY + selected.map_or(0.0, Warrior::girth))
                .max(ring.smallest / field.viewpoint.scale()),
            shape: MarkShape::Round,
            color: Some(GOOD),
        }
    })));
}

/// What a text in the footer is about.
#[derive(Component, Clone, Copy, PartialEq)]
enum Label {
    Side,
    Round,
    /// Who is selected, or what is wrong.
    Unit,
}

#[derive(Component)]
struct SideFlag;

/// Adds the controls to the footer. If the battle is played again, those are for that.
pub fn spawn_bar(world: &mut World, turns: &Turns, is_film: bool) {
    let mut footer = world.query_filtered::<Entity, With<Footer>>();
    // In tests, there may be none.
    let Some(footer) = footer.iter(world).next() else {
        return;
    };
    let row = Node {
        flex_grow: 1.0,
        flex_basis: px(0),
        min_width: px(0),
        height: percent(100),
        padding: UiRect::left(px(8)),
        align_items: AlignItems::Center,
        column_gap: px(8),
        ..default()
    };
    // What doesn't fit is cut off.
    let cut = Node {
        flex_grow: 1.0,
        flex_basis: px(0),
        min_width: px(0),
        margin: UiRect::left(px(8)),
        overflow: Overflow::clip_x(),
        ..default()
    };
    let line = || {
        let whole = Node {
            flex_shrink: 0.0,
            ..default()
        };
        (whole, TextLayout::linebreak(LineBreak::NoWrap))
    };
    let color = turns.side().color;
    world.commands().entity(footer).with_children(|footer| {
        footer.spawn((ForBattle, row)).with_children(|row| {
            row.spawn((SideFlag, small_flag(color, 13.0)));
            row.spawn((Label::Side, bold("", 13.0, PAPER), line()));
            row.spawn((Label::Round, text("", 13.0, MUTED), line()));
            row.spawn(cut)
                .with_child((Label::Unit, text("", 13.0, PAPER), line()));
            if is_film {
                battle_replay::spawn_controls(row);
                return;
            }
            let orders: &[_] = match turns.is_at_sea() {
                true => &[(Order::Fight, "Fire"), (Order::EndTurn, "End turn")],
                false => &[
                    (Order::Fight, "Fight"),
                    (Order::Entrench, "Entrench"),
                    (Order::EndTurn, "End turn"),
                ],
            };
            for &(order, words) in orders {
                let mut pill = row.spawn((order, pill_button()));
                pill.entry::<Node>()
                    .and_modify(|mut node| node.flex_shrink = 0.0);
                pill.with_child((text(words, 13.0, PAPER), line()))
                    .observe(press);
            }
        });
    });
}

fn show_bar(
    turns: Res<Turns>,
    film: Option<Res<Film>>,
    warriors: Query<&Warrior>,
    flag: Option<Single<&mut Cloth, With<SideFlag>>>,
    mut labels: Query<(&Label, &mut Text, &mut TextColor)>,
    buttons: Query<(Entity, &Order, Has<InteractionDisabled>)>,
    mut commands: Commands,
) {
    let side = turns.side();
    if let Some(mut flag) = flag {
        flag.set_if_neq(Cloth(side.color));
    }
    let selected = turns.selected.and_then(|it| warriors.get(it).ok());
    let outcome = turns.outcome(warriors.iter()).filter(|_| film.is_none());
    for (label, mut words, mut color) in &mut labels {
        let (now, wanted) = match (label, &turns.trouble, selected) {
            (Label::Side, ..) if film.is_some() => (side.name.clone(), PAPER),
            (Label::Side, ..) if let Some(outcome) = &outcome => (outcome.clone(), PAPER),
            (Label::Side, ..) => (format!("{}: your turn", side.name), PAPER),
            (Label::Round, ..) => (format!("Round {}", turns.round), MUTED),
            (Label::Unit, Some(trouble), _) => (trouble.clone(), WARNING),
            (Label::Unit, None, _) if let Some(forecast) = &turns.forecast => {
                (forecast.clone(), PAPER)
            }
            (Label::Unit, None, _) if let Some(report) = &turns.report => (report.clone(), PAPER),
            (Label::Unit, None, Some(it)) if it.hold.is_some() => (it.sign(), PAPER),
            (Label::Unit, None, Some(it)) => {
                let movement = format!("{} of {} movement left", it.left, it.all);
                (format!("{}  \u{b7}  {movement}", it.sign()), PAPER)
            }
            (Label::Unit, None, None) if let Some(film) = &film => (film.caption().into(), PAPER),
            (Label::Unit, None, None) => {
                let what_to_do = match turns.is_at_sea() {
                    true => "Click on a ship, and then where it should go.",
                    false => "Click on a unit, and then where it should go.",
                };
                (what_to_do.into(), MUTED)
            }
        };
        words.set_if_neq(Text(now));
        color.set_if_neq(TextColor(wanted));
    }
    for (button, order, was_locked) in &buttons {
        let is_open = match order {
            Order::EndTurn => true,
            Order::Fight => selected.is_some_and(|it| it.has_target(warriors.iter())),
            _ => selected.is_some_and(|it| it.check(*order).is_ok()),
        };
        match (is_open, was_locked) {
            (false, false) => _ = commands.entity(button).insert(InteractionDisabled),
            (true, true) => _ = commands.entity(button).remove::<InteractionDisabled>(),
            _ => {}
        }
    }
}

/// What is behind the name on a sign: what the unit can still do in this turn.
#[derive(Component, Clone, Copy, PartialEq)]
enum Power {
    /// How much movement it has left.
    Move,
    /// Two crossed swords, if it can attack somebody from where it is.
    Fight,
    /// How many times it can still shoot, if it has any guns.
    Rounds,
    /// That there is no wall left of a fort.
    Breach,
    /// How many of it were killed in the last attack.
    Loss,
}

fn add_powers(
    names: Query<Entity, Added<NameOf>>,
    children: Query<&Children>,
    words: Query<&ChildOf, With<Words>>,
    mut commands: Commands,
) {
    let hidden = || Node {
        flex_shrink: 0.0,
        display: Display::None,
        ..default()
    };
    for name in &names {
        let mut parts = children.iter_descendants(name);
        let Some(row) = parts.find_map(|it| words.get(it).ok()) else {
            continue;
        };
        commands.entity(row.parent()).with_children(|row| {
            let line = TextLayout::linebreak(LineBreak::NoWrap);
            let movement = (Power::Move, bold("", 13.0, BRASS), line, hidden());
            row.spawn((movement, Pickable::IGNORE));
            let rounds = (Power::Rounds, bold("", 13.0, MUTED), line, hidden());
            row.spawn((rounds, Pickable::IGNORE));
            let breach = (
                Power::Breach,
                bold("Breached", 13.0, WARNING),
                line,
                hidden(),
            );
            row.spawn((breach, Pickable::IGNORE));
            let loss = (Power::Loss, bold("", 13.0, WARNING), line, hidden());
            row.spawn((loss, Pickable::IGNORE));
            row.spawn((Power::Fight, hidden(), Pickable::IGNORE))
                .with_children(|it| spawn_swords(it, 12.0));
        });
    }
}

/// Only the side whose turn it is can do anything. What isn't possible isn't there. Everybody can
/// see how much ammunition the others have.
fn show_powers(
    turns: Res<Turns>,
    warriors: Query<&Warrior>,
    fighting: Query<(), With<Fighting>>,
    names: Query<(Entity, &NameOf)>,
    children: Query<&Children>,
    mut powers: Query<(&Power, &mut Node, Option<&mut Text>)>,
) {
    for (name, NameOf(figure)) in &names {
        let Ok(warrior) = warriors.get(*figure) else {
            continue;
        };
        if fighting.contains(*figure) {
            continue;
        }
        let has_turn = warrior.country == turns.side().country;
        for part in children.iter_descendants(name) {
            let Ok((power, mut node, words)) = powers.get_mut(part) else {
                continue;
            };
            let is_shown = match power {
                Power::Move => has_turn && warrior.left > 0.0,
                Power::Fight => has_turn && warrior.has_target(warriors.iter()),
                Power::Rounds => {
                    warrior.shot.is_some() || warrior.hold.is_some() || warrior.craft.is_some()
                }
                Power::Breach => {
                    let hold = warrior.hold.as_ref();
                    hold.is_some_and(|it| it.state.is_breached())
                }
                Power::Loss => warrior.lost > 0,
            };
            let display = match is_shown {
                true => Display::Flex,
                false => Display::None,
            };
            if node.display != display {
                node.display = display;
            }
            if let Some(mut words) = words {
                words.set_if_neq(Text(match power {
                    Power::Breach => "Breached".into(),
                    Power::Rounds if let Some(hold) = &warrior.hold => {
                        let walls = hold.state.walls();
                        let walls = (walls > 0).then(|| format!("Walls {walls}%"));
                        let cannons = warrior.cannons.filter(|it| *it > 0);
                        let cannons = cannons.map(|it| format!("Cannons {it}"));
                        let rounds = hold.rounds.map(|it| format!("Rounds {it}"));
                        let facts = [walls, cannons, rounds].into_iter().flatten();
                        facts.collect::<Vec<_>>().join("  \u{b7}  ")
                    }
                    Power::Rounds if let Some(craft) = &warrior.craft => {
                        let hull = warrior.members.unwrap_or(0);
                        let hull = format!("Hull {hull} of {}", craft.kind.hull());
                        let rounds = warrior.shot.map(|_| match warrior.volleys {
                            0 => "No ammunition".into(),
                            left => format!("Rounds {left}"),
                        });
                        let facts = [Some(hull), rounds].into_iter().flatten();
                        facts.collect::<Vec<_>>().join("  \u{b7}  ")
                    }
                    Power::Rounds if warrior.volleys == 0 => "No ammunition".into(),
                    Power::Rounds => format!("Rounds {}", warrior.volleys),
                    Power::Loss => format!("\u{2212}{}", grouped(warrior.lost.into())),
                    _ => format!("\u{2192} {}", warrior.left),
                }));
            }
        }
    }
}

/// Says on the signs over the units what they are doing. Those who can't do anything at the moment
/// have darker ones, and those whom the selected unit could attack have red ones.
fn show_stances(
    turns: Res<Turns>,
    firing: Res<FiringRange>,
    warriors: Query<&Warrior>,
    fighting: Query<(), With<Fighting>>,
    names: Query<(Entity, &NameOf)>,
    children: Query<&Children>,
    mut words: Query<(&mut Text, &mut TextColor), With<Words>>,
) {
    for (name, NameOf(figure)) in &names {
        let Ok(warrior) = warriors.get(*figure) else {
            continue;
        };
        if fighting.contains(*figure) {
            continue;
        }
        let can_act = warrior.country == turns.side().country
            && (warrior.left > 0.0 || warrior.has_target(warriors.iter()));
        let selected = turns.selected.and_then(|it| warriors.get(it).ok());
        let is_close =
            selected.is_some_and(|it| it.check(Order::Fight).is_ok() && it.reaches(warrior));
        let is_shot_at = warrior.country != turns.side().country
            && warrior.can_fight
            && selected.is_some_and(|it| {
                let is_same = it.craft.is_some() == warrior.craft.is_some();
                is_same || it.craft.is_some() && warrior.hold.is_some()
            })
            && firing.0.is_some_and(|(from, reach)| {
                let offset = warrior.place - from;
                offset.length() - warrior.girth() <= reach
                    && firing
                        .1
                        .is_none_or(|ahead| is_abeam(heading_to(ahead), offset))
            });
        let (sign, wanted) = match (is_close || is_shot_at, can_act) {
            (true, _) => (warrior.sign() + "  \u{b7}  In range", WARNING),
            (false, true) => (warrior.sign(), PAPER),
            (false, false) => (warrior.sign(), MUTED),
        };
        for part in children.iter_descendants(name) {
            if let Ok((mut words, mut color)) = words.get_mut(part) {
                words.set_if_neq(Text(sign.clone()));
                color.set_if_neq(TextColor(wanted));
            }
        }
    }
}

#[cfg(test)]
pub mod tests {
    use bevy::text::EditableText;
    use world_view_bevy::{
        camera::Outlook,
        widgets::{Lit, Look},
    };

    use super::*;
    use crate::{
        armies::tests::add_troop,
        battle::{Change, Next},
        battle_clash::tests::wait,
        battle_naming::{NameField, Victor},
        data_folder::tests::Folder,
        day::BuildingKind,
        day::Claim,
        dialogs::{
            Close, Dialog,
            tests::{click, click_row, find as find_one, is_open, words_in},
        },
        fort_store::most,
        founding::tests::{app, click_at, day, map, press_on_map},
        game::{Game, tests::founded_game},
        ground,
        ids::PersonId,
        meetings::{
            meetings,
            tests::{HERE, met},
        },
        troops::TroopKind,
    };

    /// A battle that has just begun. The first country has a city there.
    pub fn begun(folder: &Folder) -> App {
        begun_on(folder, met().0)
    }

    /// A day on which the second country has everybody in a fort: 500 light artillery, 800 troops and
    /// 100 militia, with somebody who can't fight. There is no city.
    pub fn besieged() -> Day {
        let (mut day, [player, enemy]) = met();
        let region = HERE.unwrap();
        day.cities.clear();
        day.claims.push(Claim {
            region,
            country: enemy,
        });
        let place = Vec2::new(80.0, 60.0);
        day.choose_country(enemy).unwrap();
        let fort = day.build(BuildingKind::Fort, place, 0.0, region).unwrap();
        let building = day.buildings.last_mut().unwrap();
        building.size = BuildingSize::Medium;
        building.store = most(BuildingSize::Medium);
        add_troop(&mut day, "Guards", TroopKind::Troops, 800);
        add_troop(&mut day, "Watch", TroopKind::Militia, 100);
        for troop in &mut day.troops[2..] {
            (troop.country, troop.place, troop.fort) = (enemy, place.into(), Some(fort));
        }
        let mut guest = day.people[0].clone();
        (guest.id, guest.name) = (PersonId::new(), "Otto".into());
        (guest.country, guest.fort) = (enemy, Some(fort));
        guest.place = Some(Vec2::new(70.0, 60.0).into());
        day.people.push(guest);
        day.choose_country(player).unwrap();
        day
    }

    pub fn begun_on(folder: &Folder, day: Day) -> App {
        let mut game = founded_game(folder);
        game.change(|it| {
            *it = day;
            Ok(())
        })
        .unwrap();
        let mut app = app(folder);
        app.world_mut().spawn((Footer, Node::default()));
        let map = app.world().resource::<WorldMap>();
        let region = meetings(app.world().resource::<Game>().day(), map)[0].region;
        app.world_mut().resource_mut::<Next>().0 = Some(Change::Begin(region));
        app.update();
        // In the game, the camera does that.
        let size = app.world().resource::<WorldMap>().size();
        app.insert_resource(Viewpoint::new(size, size));
        app.update();
        app.update();
        // The owner of the region goes first.
        app.world_mut().trigger(Close);
        app.update();
        app
    }

    /// Lets the first unit attack the other from this far away.
    pub fn fight_at(app: &mut App, names: [&str; 2], distance: f32) {
        let enemy = find(app, names[1]).1.place;
        put(app, names[0], enemy - distance * Vec2::X);
        select(app, names[0]);
        press_button(app, Order::Fight);
        app.update();
    }

    #[test]
    fn the_player_chooses_who_goes_first() {
        let folder = Folder::new("battle-first");
        let mut app = begun(&folder);
        let leave_and_come_back = |app: &mut App| {
            press_on_map(app, KeyCode::Escape);
            press_on_map(app, KeyCode::Escape);
            let region = RegionId::from_raw(day(app).battles[0].region).unwrap();
            app.world_mut().resource_mut::<Next>().0 = Some(Change::Begin(region));
            app.update();
            let size = app.world().resource::<WorldMap>().size();
            app.insert_resource(Viewpoint::new(size, size));
            app.update();
        };
        // Nobody has done anything yet, so there is the same question again.
        let [own, enemy] = turns(&app).countries()[..] else {
            panic!("There are two sides.");
        };
        leave_and_come_back(&mut app);
        assert!(is_open(&mut app));
        click_row(&mut app, enemy);
        assert!(!is_open(&mut app));
        assert_eq!(turns(&app).countries(), [enemy, own]);
        assert_eq!(turns(&app).side().country, enemy);
        select(&mut app, "500 light artillery");
        press_button(&mut app, Order::Entrench);

        leave_and_come_back(&mut app);
        assert!(!is_open(&mut app));
        assert_eq!(turns(&app).side().country, enemy);
        press_button(&mut app, Order::EndTurn);
        assert_eq!((turns(&app).side().country, turns(&app).round), (own, 1));
        press_button(&mut app, Order::EndTurn);
        assert_eq!((turns(&app).side().country, turns(&app).round), (enemy, 2));
    }

    fn turns(app: &App) -> &Turns {
        app.world().resource::<Turns>()
    }

    pub fn find(app: &mut App, name: &str) -> (Entity, Warrior) {
        let world = app.world_mut();
        let mut warriors = world.query::<(Entity, &Warrior)>();
        let found = warriors.iter(world).find(|it| it.1.name == name).unwrap();
        (found.0, found.1.clone())
    }

    pub fn select(app: &mut App, name: &str) {
        let unit = find(app, name).0;
        app.world_mut().resource_mut::<Turns>().select(Some(unit));
        app.update();
    }

    pub fn press_button(app: &mut App, order: Order) {
        let world = app.world_mut();
        let mut buttons = world.query::<(Entity, &Order)>();
        let button = buttons.iter(world).find(|it| *it.1 == order).unwrap().0;
        click(app, button);
    }

    /// Sends the selected unit to the farthest place on open land in this direction.
    pub fn go(app: &mut App, way: Vec2, distance: f32) -> Vec2 {
        let selected = turns(app).selected.unwrap();
        let from = app.world().get::<Warrior>(selected).unwrap().place;
        click_at(app, from + distance * way);
        app.world().get::<Warrior>(selected).unwrap().place
    }

    #[test]
    fn whoever_owns_the_region_goes_first() {
        let map = map();
        let names = |day: &Day| {
            let meeting = &meetings(day, &map)[0];
            let enlargement = Enlargement::new(&map, meeting.region).unwrap();
            let turns = Turns::new(day, meeting, enlargement).unwrap();
            turns
                .sides
                .into_iter()
                .map(|it| it.name)
                .collect::<Vec<_>>()
        };
        let (mut day, [player, enemy]) = met();
        assert_eq!(names(&day), ["Aldoria", "Borduria"]);
        // It makes no difference who begins the battle.
        day.choose_country(enemy).unwrap();
        assert_eq!(names(&day), ["Aldoria", "Borduria"]);
        // The region belongs to the others now, and then to nobody.
        day.cities[0].country = enemy;
        day.choose_country(player).unwrap();
        assert_eq!(names(&day), ["Borduria", "Aldoria"]);
        day.cities.clear();
        assert_eq!(names(&day), ["Aldoria", "Borduria"]);
        day.claims.push(Claim {
            region: HERE.unwrap(),
            country: enemy,
        });
        assert_eq!(names(&day), ["Borduria", "Aldoria"]);
    }

    #[test]
    fn units_only_get_as_far_as_their_movement_lasts() {
        let folder = Folder::new("battle-moves");
        let mut app = begun(&folder);
        let before = app.world().resource::<RangeView>().0.is_some();
        assert!(!before);
        let (figure, militia) = find(&mut app, "1,000 militia");
        assert_eq!((militia.left, militia.all), (10.0, 10.0));
        assert_eq!(find(&mut app, "100 light cavalry").1.all, 25.0);
        select(&mut app, "1,000 militia");
        assert!(app.world().resource::<RangeView>().0.is_some());

        let place = go(&mut app, Vec2::X, 4.0);
        assert!((place.distance(militia.place) - 4.0).abs() < 0.5);
        assert!(app.world().get::<Walk>(figure).is_some());
        let left = find(&mut app, "1,000 militia").1.left;
        assert!((5.0..6.5).contains(&left), "{left}");
        // They can go on, but not further than that. A click there selects nobody.
        assert_eq!(go(&mut app, Vec2::X, 25.0), place);
    }

    #[test]
    fn nobody_leaves_the_region_or_walks_through_others() {
        let folder = Folder::new("battle-limits");
        let mut app = begun(&folder);
        select(&mut app, "1,000 militia");
        let other = find(&mut app, "100 light cavalry").1.place;
        let world = app.world();
        let map = world.resource::<WorldMap>();
        let turns = turns(&app);
        let reach = turns.plan.reach.as_ref().unwrap();
        assert!(reach.goal_near(map, other, 0.5).is_none());
        let range = reach.range();
        for (index, _) in range.left.iter().enumerate().filter(|it| it.1.is_some()) {
            let cell = Vec2::new(
                (index % range.columns) as f32,
                (index / range.columns) as f32,
            );
            let place = range.corner + range.cell * (cell + 0.5);
            assert_eq!(ground::any_region_at(map, place), Some(turns.region));
        }
    }

    #[test]
    fn fighting_and_entrenching_take_a_whole_turn() {
        let folder = Folder::new("battle-orders");
        let mut app = begun(&folder);
        select(&mut app, "1,000 militia");
        press_button(&mut app, Order::Entrench);
        let militia = |app: &mut App| find(app, "1,000 militia").1;
        assert!(militia(&mut app).is_entrenched);
        assert_eq!(militia(&mut app).left, 0.0);
        assert!(app.world().resource::<RangeView>().0.is_none());
        press_on_map(&mut app, KeyCode::KeyF);
        assert!(!militia(&mut app).has_fought);
        assert!(turns(&app).trouble.is_some());

        // Cavalry never entrenches, even if it still has the whole turn.
        select(&mut app, "100 light cavalry");
        press_on_map(&mut app, KeyCode::KeyE);
        let riders = find(&mut app, "100 light cavalry").1;
        assert!(!riders.is_entrenched && riders.left == riders.all);
        let trouble = turns(&app).trouble.as_deref();
        assert_eq!(trouble, Some("100 light cavalry can't entrench."));

        // Whoever has moved can't do either.
        select(&mut app, "100 light cavalry");
        go(&mut app, Vec2::X, 3.0);
        for key in [KeyCode::KeyF, KeyCode::KeyE] {
            press_on_map(&mut app, key);
            let riders = find(&mut app, "100 light cavalry").1;
            assert!(!riders.has_fought && !riders.is_entrenched && riders.left > 0.0);
        }
        // Individuals only move.
        select(&mut app, "Mara Voss");
        press_on_map(&mut app, KeyCode::KeyF);
        assert!(!find(&mut app, "Mara Voss").1.has_fought);

        // They are still entrenched in the next round, until they move.
        press_button(&mut app, Order::EndTurn);
        assert_eq!(militia(&mut app).left, 0.0);
        press_on_map(&mut app, KeyCode::Enter);
        assert_eq!((turns(&app).now, turns(&app).round), (0, 2));
        assert!(militia(&mut app).is_entrenched);
        assert_eq!(militia(&mut app).left, 10.0);
        select(&mut app, "1,000 militia");
        go(&mut app, Vec2::X, 3.0);
        assert!(!militia(&mut app).is_entrenched);
        press_button(&mut app, Order::EndTurn);
        // Nobody is close enough for an attack.
        select(&mut app, "500 light artillery");
        press_on_map(&mut app, KeyCode::KeyF);
        let cannons = find(&mut app, "500 light artillery").1;
        assert!(!cannons.has_fought && cannons.left > 0.0);
        let trouble = turns(&app).trouble.as_deref();
        assert_eq!(
            trouble,
            Some("500 light artillery: no enemy is close enough.")
        );
    }

    #[test]
    fn everybody_sees_the_battle_from_their_own_side() {
        let folder = Folder::new("battle-views");
        let mut app = begun(&folder);
        let names = ["1,000 militia", "500 light artillery"];
        let [own, enemy] = names.map(|it| find(&mut app, it).1.place);
        // Which of these two is closer to the player, after the view has turned.
        let is_own_in_front = |app: &mut App| {
            app.update();
            let map = map();
            let mut viewpoint = app.world_mut().resource_mut::<Viewpoint>();
            viewpoint.advance(10.0, Vec2::ZERO, &Outlook::default(), &map);
            let [own, enemy] = [own, enemy].map(|it| viewpoint.cursor_at(it.extend(0.0).xzy()));
            assert!((own.x - enemy.x).abs() < (own.y - enemy.y).abs());
            own.y > enemy.y
        };
        press_button(&mut app, Order::EndTurn);
        assert!(!is_own_in_front(&mut app));
        press_button(&mut app, Order::EndTurn);
        assert!(is_own_in_front(&mut app));
    }

    /// Puts somebody somewhere, without any order.
    fn put(app: &mut App, name: &str, place: Vec2) {
        let figure = find(app, name).0;
        app.world_mut().get_mut::<Warrior>(figure).unwrap().place = place;
        app.world_mut().get_mut::<Model>(figure).unwrap().place = place;
    }

    fn warrior(app: &App, figure: Entity) -> Warrior {
        app.world().get::<Warrior>(figure).unwrap().clone()
    }

    #[test]
    fn units_attack_whoever_is_close_enough() {
        let folder = Folder::new("battle-attack");
        let mut app = begun(&folder);
        let names = ["1,000 militia", "100 light cavalry", "500 light artillery"];
        let [militia, riders, cannons] = names.map(|it| find(&mut app, it).0);
        let enemy = warrior(&app, cannons).place;
        put(&mut app, names[0], enemy - 3.0 * Vec2::X);
        select(&mut app, names[0]);
        press_button(&mut app, Order::Fight);
        app.update();
        let [now, other] = [militia, cannons].map(|it| warrior(&app, it));
        assert!(now.has_fought && now.left == 0.0 && !other.has_fought);
        let [left, others_left] = [&now, &other].map(|it| it.members.unwrap());
        assert!(left < 1_000 && others_left < 500, "{left} {others_left}");
        assert_eq!(now.name, format!("{left} militia"));
        assert_eq!((now.lost, other.lost), (1_000 - left, 500 - others_left));
        // The footer says that when it has been shown.
        assert!(turns(&app).report.is_none());
        wait(&mut app, 2.5);
        assert!(turns(&app).report.is_some());
        // Only once in a turn.
        press_on_map(&mut app, KeyCode::KeyF);
        assert_eq!(warrior(&app, cannons).members, Some(others_left));

        // Cavalry can still attack after it has moved.
        put(&mut app, names[1], enemy - 8.0 * Vec2::Y);
        select(&mut app, names[1]);
        go(&mut app, Vec2::Y, 5.0);
        let now = warrior(&app, riders);
        assert!(now.left < now.all && now.place.distance(enemy) < ARM);
        press_on_map(&mut app, KeyCode::KeyF);
        app.update();
        let now = warrior(&app, riders);
        assert!(now.has_fought && now.left == 0.0);

        // All of that is in the saved game, but the troops only get smaller when it is over.
        press_on_map(&mut app, KeyCode::Escape);
        press_on_map(&mut app, KeyCode::Escape);
        let units = &day(&app).battles[0].units;
        assert!(units.iter().any(|it| it.members == Some(left)));
        assert_eq!(day(&app).troops[0].members, 1_000);
    }

    #[test]
    fn a_battle_with_fights_gets_a_name() {
        let folder = Folder::new("battle-name");
        let mut app = begun(&folder);
        let names = ["1,000 militia", "500 light artillery"];
        let cannons = find(&mut app, names[1]).1;
        let (enemy, enemy_country) = (cannons.place, cannons.country);
        put(&mut app, names[0], enemy - 3.0 * Vec2::X);
        select(&mut app, names[0]);
        press_button(&mut app, Order::Fight);
        app.update();
        let end = |app: &mut App| {
            app.world_mut().resource_mut::<Next>().0 = Some(Change::End);
            app.update();
            app.update();
        };
        end(&mut app);
        // The battle is still there, and the Escape key only goes back to it.
        assert!(is_open(&mut app) && !app.world().contains_resource::<Game>());
        press_on_map(&mut app, KeyCode::Escape);
        assert!(!is_open(&mut app) && !app.world().contains_resource::<Game>());

        end(&mut app);
        let dialog = find_one::<Dialog>(&mut app);
        let words = words_in(&mut app, dialog);
        for part in [
            "The battle is over",
            "Nobody",
            "Battle near Port Aldor",
            "Militia",
        ] {
            assert!(words.iter().any(|it| it == part), "{words:?}");
        }
        let field = find_one::<NameField>(&mut app);
        let typed = app.world().get::<EditableText>(field).unwrap().value();
        assert_eq!(typed.to_string(), "Battle of Port Aldor");
        let submit = |app: &mut App, name: &str| {
            let world = app.world_mut();
            world.entity_mut(field).insert(EditableText::new(name));
            let mut buttons = world.query::<(Entity, &Look)>();
            let mut buttons = buttons.iter(world);
            let button = buttons.find(|it| *it.1 == Look::Primary).unwrap().0;
            click(app, button);
        };
        submit(&mut app, " ");
        assert!(is_open(&mut app));
        let words = words_in(&mut app, dialog);
        let why = "Enter a name for the battle.";
        assert!(words.iter().any(|it| it == why), "{words:?}");

        // Both sides are still there, so the player has to say who has won.
        let lit = |app: &mut App| {
            let world = app.world_mut();
            let mut lit = world.query_filtered::<&Victor, With<Lit>>();
            lit.single(world).unwrap().0
        };
        assert_eq!(lit(&mut app), None);
        let world = app.world_mut();
        let mut victors = world.query::<(Entity, &Victor)>();
        let victor = victors.iter(world).find(|it| it.1.0 == Some(enemy_country));
        let victor = victor.unwrap().0;
        click(&mut app, victor);
        assert_eq!(lit(&mut app), Some(enemy_country));
        submit(&mut app, "Long  Morning");
        assert!(!is_open(&mut app));
        let day = day(&app);
        assert!(day.battles[0].is_resolved);
        assert_eq!(day.battle_names, ["Long Morning"]);
        let news: Vec<_> = day.newsreel.iter().map(|it| it.headline(day)).collect();
        let [.., first, second, last] = &news[..] else {
            panic!("{news:?}");
        };
        let lost = 1_500 - day.troops[0].members - day.troops[2].members;
        assert!(lost > 0);
        assert!(first.starts_with("Aldoria loses") && first.ends_with("in Long Morning"));
        assert!(second.starts_with("Borduria loses"));
        assert_eq!(last, "Borduria wins Long Morning after 1 round");
    }

    #[test]
    fn a_unit_can_split_up() {
        let folder = Folder::new("battle-split");
        let mut app = begun(&folder);
        let (militia, before) = find(&mut app, "1,000 militia");
        select(&mut app, "1,000 militia");
        app.world_mut()
            .run_system_cached_with(give, Order::Split)
            .unwrap();
        app.update();
        app.update();
        let parts = |app: &mut App| {
            let world = app.world_mut();
            let mut warriors = world.query::<(Entity, &Warrior)>();
            let parts = warriors.iter(world).filter(|it| it.1.name == "500 militia");
            parts.map(|it| (it.0, it.1.clone())).collect::<Vec<_>>()
        };
        let found = parts(&mut app);
        assert_eq!(found.len(), 2);
        assert!(found.iter().all(|it| it.1.left == before.all));
        assert!(found[0].1.place.distance(found[1].1.place) > 2.0 * BODY);
        assert_eq!(found.iter().filter(|it| it.0 == militia).count(), 1);
        // Both have a name, and can do different things.
        let world = app.world_mut();
        let mut names = world.query::<&NameOf>();
        let named = names
            .iter(world)
            .filter(|it| found.iter().any(|(figure, _)| it.0 == *figure));
        assert_eq!(named.count(), 2);
        press_on_map(&mut app, KeyCode::KeyE);
        let entrenched = parts(&mut app)
            .iter()
            .filter(|it| it.1.is_entrenched)
            .count();
        assert_eq!(entrenched, 1);

        // All of that is still so when the battle goes on, and they are one unit again after it.
        press_on_map(&mut app, KeyCode::Escape);
        press_on_map(&mut app, KeyCode::Escape);
        assert_eq!(day(&app).troops.len(), 4);
        let region = RegionId::from_raw(day(&app).battles[0].region).unwrap();
        app.world_mut().resource_mut::<Next>().0 = Some(Change::Begin(region));
        app.update();
        app.update();
        let again = parts(&mut app);
        assert_eq!(again.len(), 2);
        assert_eq!(again.iter().filter(|it| it.1.is_entrenched).count(), 1);
        app.world_mut().resource_mut::<Next>().0 = Some(Change::End);
        app.update();
        let members = day(&app).troops.iter().map(|it| it.members);
        assert_eq!(members.collect::<Vec<_>>(), [1_000, 100, 500]);
    }

    #[test]
    fn cannons_run_out_of_ammunition() {
        let folder = Folder::new("battle-ammunition");
        let mut app = begun(&folder);
        let names = ["1,000 militia", "500 light artillery"];
        let [militia, cannons] = names.map(|it| find(&mut app, it).0);
        let place = warrior(&app, cannons).place - 15.0 * Vec2::X;
        put(&mut app, names[0], place);
        for left in (0..6).rev() {
            press_button(&mut app, Order::EndTurn);
            select(&mut app, names[1]);
            press_button(&mut app, Order::Fight);
            app.update();
            assert_eq!(warrior(&app, cannons).volleys, left);
            press_button(&mut app, Order::EndTurn);
        }
        let now = warrior(&app, cannons);
        assert_eq!(now.members, Some(500));
        assert_eq!(now.range(), None);
        let members = warrior(&app, militia).members;
        assert!(members < Some(1_000));
        press_button(&mut app, Order::EndTurn);
        select(&mut app, names[1]);
        press_on_map(&mut app, KeyCode::KeyF);
        assert_eq!(warrior(&app, militia).members, members);
        assert_eq!(app.world().resource::<FiringRange>().0, None);

        // They don't get new ones by leaving the battle.
        press_on_map(&mut app, KeyCode::Escape);
        press_on_map(&mut app, KeyCode::Escape);
        let units = &day(&app).battles[0].units;
        assert!(units.iter().any(|it| it.volleys == Some(0)));
        // After it, they still don't have any, and the others have everything.
        let mut day = day(&app).clone();
        day.end_battle(day.battles[0].region);
        let left = |kind| {
            let troop = day.troops.iter().find(|it| it.kind == kind);
            troop.unwrap().rounds_left()
        };
        assert_eq!(left(TroopKind::LightArtillery), 0);
        assert_eq!(left(TroopKind::Militia), 10);
    }

    #[test]
    fn a_battle_is_won_when_the_others_have_nobody_left() {
        let folder = Folder::new("battle-won");
        let mut app = begun(&folder);
        press_button(&mut app, Order::EndTurn);
        select(&mut app, "500 light artillery");
        let cannons = find(&mut app, "500 light artillery").0;
        let outcome = |app: &mut App| {
            let world = app.world_mut();
            let mut warriors = world.query::<&Warrior>();
            let warriors: Vec<_> = warriors.iter(world).cloned().collect();
            turns(app).outcome(warriors.iter())
        };
        let surrender = |app: &mut App| {
            app.world_mut()
                .run_system_cached_with(give, Order::Surrender)
                .unwrap();
            app.update();
        };
        // The first time, it is only a question.
        surrender(&mut app);
        assert!(!warrior(&app, cannons).is_out());
        assert_eq!(outcome(&mut app), None);
        surrender(&mut app);
        assert!(warrior(&app, cannons).is_out());
        let is_hidden = app.world().get::<Visibility>(cannons) == Some(&Visibility::Hidden);
        assert!(is_hidden);
        let won = Some("Aldoria has won the battle".to_owned());
        assert_eq!(outcome(&mut app), won);
        // They don't get a turn anymore.
        press_button(&mut app, Order::EndTurn);
        press_button(&mut app, Order::EndTurn);
        assert_eq!(turns(&app).now, 0);

        // The player only has to leave. Then they are gone for good.
        assert_eq!(turns(&app).selected, None);
        press_on_map(&mut app, KeyCode::Escape);
        assert!(day(&app).battles[0].is_resolved);
        assert!(day(&app).troops.iter().all(|it| it.members != 500));
        assert_eq!(app.world().resource::<Game>().unfinished(), None);
    }

    #[test]
    fn signs_show_what_units_can_still_do() {
        let folder = Folder::new("battle-powers");
        let mut app = begun(&folder);
        // The movement that is shown, and whether the swords are there.
        let shown = |app: &mut App, name: &str| {
            let figure = find(app, name).0;
            let world = app.world_mut();
            let mut names = world.query::<(Entity, &NameOf)>();
            let name = names.iter(world).find(|it| it.1.0 == figure).unwrap().0;
            let mut children = world.query::<&Children>();
            let parts = children.query(world);
            let parts: Vec<_> = parts.iter_descendants(name).collect();
            let part = |power: Power| {
                let mut parts = parts.iter().map(|it| world.entity(*it));
                let part = parts.find(|it| it.get::<Power>() == Some(&power)).unwrap();
                let is_shown = part.get::<Node>().unwrap().display != Display::None;
                is_shown.then(|| part.get::<Text>().map_or(String::new(), |it| it.0.clone()))
            };
            (part(Power::Move), part(Power::Fight).is_some())
        };
        let movement = |it: &str| Some(format!("\u{2192} {it}"));
        assert_eq!(shown(&mut app, "1,000 militia"), (movement("10"), false));
        // The swords are only there if somebody can be attacked.
        let cannons = find(&mut app, "500 light artillery").1.place;
        put(&mut app, "1,000 militia", cannons - 3.0 * Vec2::X);
        put(&mut app, "100 light cavalry", cannons - 3.5 * Vec2::Y);
        app.update();
        assert_eq!(shown(&mut app, "1,000 militia"), (movement("10"), true));
        assert_eq!(shown(&mut app, "100 light cavalry"), (movement("25"), true));
        // Individuals only move, and it isn't the turn of the others.
        assert_eq!(shown(&mut app, "Mara Voss"), (movement("10"), false));
        assert_eq!(shown(&mut app, "500 light artillery"), (None, false));

        // Too far away, but they may be able to go on.
        select(&mut app, "100 light cavalry");
        go(&mut app, Vec2::NEG_Y, 4.0);
        app.update();
        let left = find(&mut app, "100 light cavalry").1.left;
        let expected = (movement(&left.to_string()), false);
        assert_eq!(shown(&mut app, "100 light cavalry"), expected);
        select(&mut app, "1,000 militia");
        press_button(&mut app, Order::Entrench);
        app.update();
        assert_eq!(shown(&mut app, "1,000 militia"), (None, false));
        press_button(&mut app, Order::EndTurn);
        app.update();
        assert_eq!(
            shown(&mut app, "500 light artillery"),
            (movement("15"), true)
        );
        assert_eq!(shown(&mut app, "100 light cavalry"), (None, false));
    }

    #[test]
    fn the_footer_says_whose_turn_it_is() {
        let folder = Folder::new("battle-footer");
        let mut app = begun(&folder);
        let before = app.world().contains_resource::<Game>();
        assert!(!before);
        let footer = crate::dialogs::tests::find::<Footer>(&mut app);
        let words = |app: &mut App| words_in(app, footer).join(" ");
        assert!(words(&mut app).contains("Aldoria: your turn Round 1"));
        press_button(&mut app, Order::EndTurn);
        assert!(words(&mut app).contains("Borduria: your turn Round 1"));
        select(&mut app, "500 light artillery");
        assert!(words(&mut app).contains("15 of 15 movement left"));

        // The Escape key is for the unit first. After the battle, everything is as before.
        press_on_map(&mut app, KeyCode::Escape);
        assert_eq!(turns(&app).selected, None);
        press_on_map(&mut app, KeyCode::Escape);
        assert!(!app.world().contains_resource::<Turns>());
        assert_eq!(words(&mut app), "");
        assert_eq!(day(&app).date, crate::calendar::Date::FIRST);
    }

    const FORT: &str = "Medium fort";

    fn hold(app: &mut App) -> Hold {
        find(app, FORT).1.hold.unwrap()
    }

    #[test]
    fn a_fort_shoots_with_everything_at_once() {
        let folder = Folder::new("battle-fort");
        let mut app = begun_on(&folder, besieged());
        let (figure, fort) = find(&mut app, FORT);
        assert_eq!((fort.members, turns(&app).sides.len()), (Some(1_400), 2));
        // There are no figures for those inside.
        let guards = find(&mut app, "800 troops").0;
        let is_hidden = |app: &App, figure: Entity| {
            *app.world().get::<Visibility>(figure).unwrap() == Visibility::Hidden
        };
        assert!(is_hidden(&app, guards) && !is_hidden(&app, figure));
        // It is as far away as it takes to get to the walls.
        put(&mut app, "1,000 militia", fort.place - 8.0 * Vec2::X);
        select(&mut app, FORT);
        let store = hold(&mut app).state.store;
        press_button(&mut app, Order::Fight);
        app.update();
        let fort = find(&mut app, FORT).1;
        assert!(fort.has_fought && fort.has_acted);
        // The militia has shot back.
        assert_eq!(fort.members, Some(1_400 - fort.lost));
        let left = hold(&mut app).state.store;
        assert!(left.gunpowder < store.gunpowder && left.cannon_balls < store.cannon_balls);
        let militia = warriors_named(&mut app, "militia", 0);
        assert!(militia.members < Some(1_000), "{militia:?}");
        // All muskets of those inside have shot too, but not the cannons of the artillery.
        for (name, shots) in [("troops", 1), ("light artillery", 0)] {
            let warrior = warriors_named(&mut app, name, 1);
            assert_eq!(warrior.volleys + shots, warrior.most);
        }
        // It doesn't go anywhere, and it can't do that twice.
        let place = find(&mut app, FORT).1.place;
        select(&mut app, FORT);
        press_button(&mut app, Order::Fight);
        assert!(turns(&app).trouble.is_some());
        assert_eq!(fort.place, place);
        assert!(!is_hidden(&app, figure));
    }

    /// Those of a country who are called like this, no matter how many are left.
    fn warriors_named(app: &mut App, name: &str, country: usize) -> Warrior {
        let country = day_countries(app)[country];
        let world = app.world_mut();
        let mut warriors = world.query::<&Warrior>();
        let mut found = warriors.iter(world);
        let found = found.find(|it| it.country == country && it.name.ends_with(name));
        found.unwrap().clone()
    }

    fn day_countries(app: &App) -> Vec<CountryId> {
        let mut countries = turns(app).countries();
        // The fort's country owns the region, so it goes first.
        countries.reverse();
        countries
    }

    #[test]
    fn walls_protect_those_inside_and_keep_riders_out() {
        let folder = Folder::new("battle-walls");
        let mut app = begun_on(&folder, besieged());
        press_button(&mut app, Order::EndTurn);
        let (_, fort) = find(&mut app, FORT);
        put(&mut app, "100 light cavalry", fort.place - 4.0 * Vec2::X);
        put(&mut app, "1,000 militia", fort.place - 4.0 * Vec2::Y);
        select(&mut app, "100 light cavalry");
        press_button(&mut app, Order::Fight);
        assert!(turns(&app).trouble.as_ref().unwrap().contains("no enemy"));
        select(&mut app, "1,000 militia");
        press_button(&mut app, Order::Fight);
        app.update();
        let (figure, fort) = find(&mut app, FORT);
        let inside = ["troops", "light artillery", "militia"];
        let inside = inside.map(|it| warriors_named(&mut app, it, 1).members.unwrap());
        assert!(fort.lost > 0, "{fort:?}");
        assert_eq!(fort.members, Some(1_400 - fort.lost));
        assert_eq!(inside.iter().sum::<u32>(), 1_400 - fort.lost);
        // Nobody damages walls on foot, but the fort remembers who it was.
        let player = day_countries(&app)[0];
        let state = hold(&mut app).state;
        assert_eq!((state.walls(), state.attacker), (100, Some(player)));
        assert!(app.world().get::<Visibility>(figure).is_some());
    }

    #[test]
    fn two_units_can_march_out_in_a_turn() {
        let folder = Folder::new("battle-gate");
        let mut app = begun_on(&folder, besieged());
        let march = |app: &mut App, name: &str| {
            let figure = find(app, name).0;
            let world = app.world_mut();
            world.run_system_cached_with(march_out, figure).unwrap();
            app.update();
            find(app, name).1
        };
        let fort = find(&mut app, FORT).1;
        let guards = march(&mut app, "800 troops");
        assert!(!guards.is_inside && guards.can_fight && guards.left == 0.0);
        let distance = guards.place.distance(fort.place);
        assert!((GIRTH..GIRTH + 8.0).contains(&distance), "{distance}");
        assert_eq!(find(&mut app, FORT).1.members, Some(600));
        march(&mut app, "500 light artillery");
        assert!(march(&mut app, "100 militia").is_inside);
        assert!(turns(&app).trouble.is_some());
        // It is the same after a break.
        let region = turns(&app).region;
        app.world_mut().resource_mut::<Next>().0 = Some(Change::Leave);
        app.update();
        app.world_mut().resource_mut::<Next>().0 = Some(Change::Begin(region));
        app.update();
        app.update();
        let again = find(&mut app, "800 troops").1;
        assert!(!again.is_inside && again.place.distance(guards.place) < 0.1);
        assert_eq!(hold(&mut app).state.marched, 2);
        assert_eq!(find(&mut app, FORT).1.members, Some(100));
        // The last ones can follow in the next turn. Nobody is left in the fort then.
        press_button(&mut app, Order::EndTurn);
        assert!(march(&mut app, "100 militia").is_inside);
        press_button(&mut app, Order::EndTurn);
        assert!(!march(&mut app, "100 militia").is_inside);
        assert_eq!(find(&mut app, FORT).1.members, Some(0));
        let all = all_warriors(&mut app);
        assert!(turns(&app).outcome(all.iter()).is_none());
        // They are on the map of the world after the battle, where they were at the end.
        app.world_mut().resource_mut::<Next>().0 = Some(Change::End);
        app.update();
        app.update();
        let day = day(&app);
        assert!(day.troops.iter().all(|it| it.fort.is_none()));
        assert_eq!(day.owner_of(region.raw()).unwrap().id, day.countries[1].id);
    }

    fn all_warriors(app: &mut App) -> Vec<Warrior> {
        let world = app.world_mut();
        world.query::<&Warrior>().iter(world).cloned().collect()
    }

    #[test]
    fn a_fort_surrenders_with_everybody_inside() {
        let folder = Folder::new("battle-fort-surrenders");
        let mut app = begun_on(&folder, besieged());
        select(&mut app, FORT);
        press_button(&mut app, Order::Surrender);
        let all = all_warriors(&mut app);
        assert!(turns(&app).outcome(all.iter()).is_none());
        press_button(&mut app, Order::Surrender);
        let all = all_warriors(&mut app);
        let inside: Vec<_> = all.iter().filter(|it| it.is_inside).collect();
        assert!(inside.len() == 3 && inside.iter().all(|it| it.has_surrendered));
        assert!(turns(&app).outcome(all.iter()).is_some());
    }

    #[test]
    fn a_battle_goes_on_as_it_was() {
        let folder = Folder::new("battle-goes-on");
        let mut app = begun(&folder);
        select(&mut app, "1,000 militia");
        press_button(&mut app, Order::Entrench);
        select(&mut app, "100 light cavalry");
        go(&mut app, Vec2::X, 5.0);
        press_button(&mut app, Order::EndTurn);
        select(&mut app, "500 light artillery");
        press_button(&mut app, Order::Entrench);
        let names = [
            "1,000 militia",
            "100 light cavalry",
            "Mara Voss",
            "500 light artillery",
        ];
        let all = |app: &mut App| names.map(|it| find(app, it).1);
        let before = all(&mut app);
        let region = turns(&app).region;
        assert!(before[0].is_entrenched && before[3].is_entrenched);
        press_on_map(&mut app, KeyCode::Escape);
        press_on_map(&mut app, KeyCode::Escape);
        assert_eq!(day(&app).battles[0].units.len(), 4);

        // The file has it too. By then, there are more units, and one stands where another was.
        let saved = Game::open(&folder.0).unwrap();
        assert_eq!(saved.day().battles, day(&app).battles);
        app.insert_resource(saved);
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(|day| {
            let country = day.countries[1].id;
            let place = day.troops.last().unwrap().place;
            add_troop(day, "Late", TroopKind::Troops, 200);
            let troop = day.troops.last_mut().unwrap();
            (troop.country, troop.place) = (country, place);
            Ok(())
        })
        .unwrap();
        app.world_mut().resource_mut::<Next>().0 = Some(Change::Begin(region));
        app.update();
        app.update();
        assert_eq!((turns(&app).now, turns(&app).round), (1, 1));
        for (now, before) in all(&mut app).iter().zip(&before) {
            let distance = now.place.distance(before.place);
            assert!(distance < 0.01, "{} is {distance} away", now.name);
            assert!((now.left - before.left).abs() < 0.01);
            assert_eq!(now.has_fought, before.has_fought);
            assert_eq!(now.is_entrenched, before.is_entrenched);
        }
        let late = find(&mut app, "200 troops").1;
        assert_eq!(late.left, late.all);
        for other in all(&mut app) {
            assert!(late.place.distance(other.place) > 1.0);
        }
    }

    #[test]
    fn artillery_without_cannons_cannot_shoot() {
        let (mut day, _) = met();
        let id = day.troops[0].id;
        day.troops[0].kind = TroopKind::Artillery;
        let warrior = |cannons| {
            let mut day = day.clone();
            day.troops[0].cannons = cannons;
            let info = day.unit(Unit::Troop(id)).unwrap();
            Warrior::new(&info, Some(TroopKind::Artillery), "", Vec2::ZERO, None)
        };
        for cannons in [None, Some(4)] {
            let warrior = warrior(cannons);
            assert!(warrior.range() > Some(ARM) && warrior.cannons == cannons);
        }
        let empty = warrior(Some(0));
        assert_eq!((empty.range(), empty.shot, empty.volleys), (None, None, 0));
        // They can still fight hand-to-hand.
        assert!(empty.can_fight);
    }

    #[test]
    fn some_are_faster_and_some_shoot_farther() {
        let (day, _) = met();
        let warrior = |kind| Warrior::new(&day.units().next().unwrap(), kind, "", Vec2::ZERO, None);
        let all = |kind| warrior(Some(kind)).all;
        assert_eq!(all(TroopKind::Militia), 10.0);
        assert_eq!(all(TroopKind::Troops), 15.0);
        assert_eq!(all(TroopKind::LightCavalry), 12.5);
        let shot = |kind| warrior(Some(kind)).shot;
        assert_eq!(shot(TroopKind::HeavyCavalry), None);
        assert!(shot(TroopKind::LightArtillery) > shot(TroopKind::Troops));
        assert_eq!(warrior(None).shot, None);
        assert!(shot(TroopKind::Artillery) > shot(TroopKind::LightArtillery));

        // They were slower in battles that began before that. Only those who moved had less left.
        let info = day.units().next().unwrap();
        let left = |has_acted| {
            let saved = SavedWarrior {
                is_inside: false,
                fort: None,
                heading: None,
                unit: info.unit.into(),
                place: Vec2::ZERO.into(),
                movement: 10.0,
                has_fought: false,
                is_entrenched: false,
                members: None,
                volleys: None,
                cannons: None,
                has_surrendered: false,
                part_of: None,
                has_acted,
            };
            let kind = Some(TroopKind::Troops);
            Warrior::new(&info, kind, "", Vec2::ZERO, Some(&saved)).left
        };
        assert_eq!([false, true].map(left), [15.0, 10.0]);
    }

    #[test]
    fn it_shows_whom_somebody_can_hit() {
        let folder = Folder::new("battle-range");
        let mut app = begun(&folder);
        let firing = |app: &App| app.world().resource::<FiringRange>().0;
        select(&mut app, "1,000 militia");
        assert_eq!(firing(&app).map(|it| it.1), Some(8.0));
        press_button(&mut app, Order::EndTurn);
        assert_eq!(firing(&app), None);
        let (_, cannons) = find(&mut app, "500 light artillery");
        let (figure, _) = find(&mut app, "1,000 militia");
        let sign = |app: &mut App| {
            let world = app.world_mut();
            let mut names = world.query::<(Entity, &NameOf)>();
            let name = names.iter(world).find(|it| it.1.0 == figure).unwrap().0;
            words_in(app, name).join(" ")
        };
        for (distance, is_target) in [(19.0, true), (21.0, false)] {
            let mut militia = app.world_mut().get_mut::<Warrior>(figure).unwrap();
            militia.place = cannons.place - distance * Vec2::X;
            select(&mut app, "500 light artillery");
            app.update();
            assert_eq!(firing(&app), Some((cannons.place, 20.0)));
            assert_eq!(sign(&mut app).contains("In range"), is_target);
        }
        press_on_map(&mut app, KeyCode::Escape);
        assert_eq!(firing(&app), None);
    }
}
