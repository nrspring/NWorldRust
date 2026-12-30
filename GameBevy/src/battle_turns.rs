//! The turns of a battle on land. Time in a battle has nothing to do with the days of the game:
//! all sides take turns, and when everybody has had one, the next round begins. The country that
//! owns the region defends it and goes first.
//!
//! In a turn, each unit can move as far as its movement lasts. Who can go where is the same as on
//! the map of the world (`reach.rs`), but nobody leaves the region or walks through others. Instead
//! of moving, a unit can fight or entrench. Both take a whole turn. A unit stays entrenched until
//! it moves, and `battle_earthworks.rs` shows that. Cavalry can't entrench.
//!
//! The player always sees the battlefield from behind the side whose turn it is.
//!
//! Nothing comes of fighting yet. `battle.rs` saves all of this after every order, and
//! `battle_saves.rs` has what is in the saved game.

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
    models::{Model, Shape},
    range_view::RangeView,
    region::{RegionId, RegionKind},
    roads::{Bridge, Footprint, Road, RoadPlans},
    sight::meet,
    widgets::{BRASS, Footer, MUTED, PAPER, WARNING, bold, pill_button, text},
};

use crate::{
    aim::GOOD,
    battle::ForBattle,
    battle_lines::ways_out,
    battle_menu,
    battle_replay::{self, Film},
    battle_saves::{SavedBattle, SavedWarrior, rounded},
    battle_scene::{Combatant, NameOf, look_ahead},
    colors::CountryColor,
    day::{Day, MOVES},
    flag::{Cloth, small_flag},
    ids::CountryId,
    meetings::{Meeting, spawn_swords},
    people, placing, radial,
    reach::{Goal, Reach, Traveler, Works},
    signs::{Plate, Words},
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
        Some(TroopKind::LightTroops) => 1.5,
        Some(TroopKind::LightCavalry) => 1.25,
        _ => 1.0,
    }
}

/// How far somebody can shoot, in map pixels. When a battle begins, the front rows are about 48 of
/// them apart.
fn shot(kind: Option<TroopKind>) -> Option<f32> {
    match kind {
        Some(TroopKind::Archers) => Some(20.0),
        Some(TroopKind::LongArchers) => Some(30.0),
        _ => None,
    }
}

/// How many moves of the rules for travelling that is for each of them.
const MOVES_EACH: f32 = 20.0;

/// How much space each unit takes up, from its middle to the sides, in map pixels. Others go around
/// that.
const BODY: f32 = 1.6;

/// How far a click can be from where somebody can go, in map pixels and in window pixels.
const CLOSE: f32 = 0.6;
const CLOSE_IN_WINDOW: f32 = 6.0;

pub struct BattleTurnsPlugin;

impl Plugin for BattleTurnsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                (use_keys, use_click, turn_around, find_reach, show_goal)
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
            )
                .run_if(resource_exists::<Turns>)
                .run_if(resource_exists::<Viewpoint>)
                .run_if(resource_exists::<WorldMap>),
        );
    }
}

/// Whose turn it is. It exists during a battle on land.
#[derive(Resource)]
pub struct Turns {
    region: RegionId,
    /// Where the map of the battle comes from.
    enlargement: Enlargement,
    /// In the order of their turns.
    sides: Vec<Side>,
    now: usize,
    round: u32,
    /// The side that has its units in front in the window.
    in_front: usize,
    /// The figure of the unit that gets the orders.
    pub selected: Option<Entity>,
    /// Why the last order wasn't possible.
    pub trouble: Option<String>,
    plan: Plan,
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
    /// Goes on with a battle, or begins it. There are no turns at sea.
    pub fn new(day: &Day, meeting: &Meeting, enlargement: Enlargement) -> Option<Self> {
        let region = meeting.region;
        if region.kind() != RegionKind::Land {
            return None;
        }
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
            in_front: in_front.unwrap_or(0),
            selected: None,
            trouble: None,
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
            unit: it.unit.into(),
            place: rounded(self.enlargement.origin(it.place)),
            movement: it.left,
            has_fought: it.has_fought,
            is_entrenched: it.is_entrenched,
            has_acted: it.has_acted,
        });
        SavedBattle {
            region: self.region.raw(),
            is_resolved: false,
            round: self.round,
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
        };
        Reach::new(map, &works, traveler)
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
    }
}

/// A unit that takes part. It belongs to its figure.
#[derive(Component, Clone, Debug)]
pub struct Warrior {
    pub unit: Unit,
    /// Which one of its country it is.
    pub number: usize,
    pub country: CountryId,
    /// What the sign over them says.
    pub name: String,
    means: Means,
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
    has_fought: bool,
    pub is_entrenched: bool,
    /// Whether they have done anything since the battle began.
    has_acted: bool,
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
        Self {
            unit: info.unit,
            number: 0,
            country: info.country,
            name: name.to_owned(),
            means: info.means,
            can_fight: !matches!(info.unit, Unit::Person(_)),
            can_entrench,
            place,
            left: left.map_or(all, |it| it.clamp(0.0, all)),
            all,
            shot: shot(kind),
            has_fought: saved.is_some_and(|it| it.has_fought),
            // In older files, cavalry can be entrenched.
            is_entrenched: can_entrench && saved.is_some_and(|it| it.is_entrenched),
            has_acted: saved.is_some_and(|it| it.has_acted),
        }
    }

    /// Takes over everything from how they were in a saved battle.
    pub fn become_like(&mut self, saved: &SavedWarrior, place: Vec2) {
        self.place = place;
        self.left = saved.movement;
        self.has_fought = saved.has_fought;
        self.is_entrenched = self.can_entrench && saved.is_entrenched;
        self.has_acted = saved.has_acted;
    }

    /// Says why they can't follow an order, if that is so.
    fn check(&self, order: Order) -> Result<(), String> {
        let name = &self.name;
        match order {
            Order::Fight if !self.can_fight => Err(format!("{name} can't fight.")),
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
            Order::EndTurn => return Ok(()),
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
    }

    /// The next turn of their country begins.
    fn renew(&mut self) {
        self.left = self.all;
        self.has_fought = false;
    }

    /// The sign over them, with what they are doing.
    fn sign(&self) -> String {
        let mut sign = self.name.clone();
        if self.is_entrenched {
            sign += "  \u{b7}  Entrenched";
        }
        if self.has_fought {
            sign += "  \u{b7}  Fighting";
        }
        sign
    }
}

/// What the player can do apart from moving somebody.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Fight,
    Entrench,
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

fn give(In(order): In<Order>, mut turns: ResMut<Turns>, mut warriors: Query<&mut Warrior>) {
    if order == Order::EndTurn {
        turns.go_on();
        let country = turns.side().country;
        for mut warrior in warriors.iter_mut().filter(|it| it.country == country) {
            warrior.renew();
        }
        return;
    }
    let selected = turns.selected.and_then(|it| warriors.get_mut(it).ok());
    if let Some(mut warrior) = selected {
        turns.trouble = warrior.follow(order).err();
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
    figures: Query<'w, 's, (Entity, &'static Model, &'static Shape), With<Warrior>>,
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
        let figure = figure_at(&self.figures, cursor, &self.viewpoint, &self.map);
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
        } else {
            turns.trouble = Some(format!("It is the turn of {}.", turns.side().name));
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
    turns.trouble = None;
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
    let places: Vec<_> = warriors.iter().map(|it| it.place).collect();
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
            let others = warriors.iter().filter(|it| it.0 != figure);
            turns.reach_of(warrior, others.map(|it| it.1.place), &map, &built)
        });
    let reach = reach.filter(|it| !it.is_empty());
    view.0 = reach.as_ref().map(Reach::range);
    turns.plan = Plan { about, reach };
}

/// Puts a ring where a click would send the selected unit, or else around the unit itself. For
/// archers, there is also a line that shows how far they could shoot from there.
fn show_goal(
    turns: Res<Turns>,
    pointer: Pointer,
    field: Field,
    warriors: Query<&Warrior>,
    mut mark: ResMut<Mark>,
    mut firing: ResMut<FiringRange>,
) {
    let selected = turns.selected.and_then(|it| warriors.get(it).ok());
    let center = selected.map(|warrior| {
        let cursor = pointer.position().filter(|_| pointer.is_on_map());
        let cursor = cursor.filter(|it| field.unit_at(*it).is_none());
        let reach = turns.plan.reach.as_ref();
        let goal = reach.and_then(|it| field.goal_at(cursor?, it));
        goal.map_or(warrior.place, |it| it.place)
    });
    let shot = selected.and_then(|it| it.shot);
    firing.set_if_neq(FiringRange(center.zip(shot)));
    let ring = placing::RING;
    mark.set_if_neq(Mark(center.map(|center| Marked {
        center,
        reach: BODY.max(ring.smallest / field.viewpoint.scale()),
        shape: MarkShape::Round,
        color: Some(GOOD),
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
            for (order, words) in [
                (Order::Fight, "Fight"),
                (Order::Entrench, "Entrench"),
                (Order::EndTurn, "End turn"),
            ] {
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
    for (label, mut words, mut color) in &mut labels {
        let (now, wanted) = match (label, &turns.trouble, selected) {
            (Label::Side, ..) if film.is_some() => (side.name.clone(), PAPER),
            (Label::Side, ..) => (format!("{}: your turn", side.name), PAPER),
            (Label::Round, ..) => (format!("Round {}", turns.round), MUTED),
            (Label::Unit, Some(trouble), _) => (trouble.clone(), WARNING),
            (Label::Unit, None, Some(it)) => {
                let movement = format!("{} of {} movement left", it.left, it.all);
                (format!("{}  \u{b7}  {movement}", it.sign()), PAPER)
            }
            (Label::Unit, None, None) if let Some(film) = &film => (film.caption().into(), PAPER),
            (Label::Unit, None, None) => {
                let what_to_do = "Click on a unit, and then where it should go.";
                (what_to_do.into(), MUTED)
            }
        };
        words.set_if_neq(Text(now));
        color.set_if_neq(TextColor(wanted));
    }
    for (button, order, was_locked) in &buttons {
        let is_open =
            *order == Order::EndTurn || selected.is_some_and(|it| it.check(*order).is_ok());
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
    /// Two crossed swords, if it can fight.
    Fight,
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
            row.spawn((Power::Fight, hidden(), Pickable::IGNORE))
                .with_children(|it| spawn_swords(it, 12.0));
        });
    }
}

/// Only the side whose turn it is can do anything. What isn't possible isn't there.
fn show_powers(
    turns: Res<Turns>,
    warriors: Query<&Warrior>,
    names: Query<(Entity, &NameOf)>,
    children: Query<&Children>,
    mut powers: Query<(&Power, &mut Node, Option<&mut Text>)>,
) {
    for (name, NameOf(figure)) in &names {
        let Ok(warrior) = warriors.get(*figure) else {
            continue;
        };
        let can_act = warrior.country == turns.side().country && warrior.left > 0.0;
        for part in children.iter_descendants(name) {
            let Ok((power, mut node, words)) = powers.get_mut(part) else {
                continue;
            };
            let is_shown = match power {
                Power::Move => can_act,
                Power::Fight => can_act && warrior.check(Order::Fight).is_ok(),
            };
            let display = match is_shown {
                true => Display::Flex,
                false => Display::None,
            };
            if node.display != display {
                node.display = display;
            }
            if let Some(mut words) = words {
                words.set_if_neq(Text(format!("\u{2192} {}", warrior.left)));
            }
        }
    }
}

/// Says on the signs over the units what they are doing. Those who can't do anything at the moment
/// have darker ones, and those whom the selected archers could hit have red ones.
fn show_stances(
    turns: Res<Turns>,
    firing: Res<FiringRange>,
    warriors: Query<&Warrior>,
    names: Query<(Entity, &NameOf)>,
    children: Query<&Children>,
    mut words: Query<(&mut Text, &mut TextColor), With<Words>>,
) {
    for (name, NameOf(figure)) in &names {
        let Ok(warrior) = warriors.get(*figure) else {
            continue;
        };
        let can_act = warrior.country == turns.side().country && warrior.left > 0.0;
        let is_target = warrior.country != turns.side().country
            && firing
                .0
                .is_some_and(|(from, reach)| from.distance(warrior.place) <= reach);
        let (sign, wanted) = match (is_target, can_act) {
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
    use world_view_bevy::camera::Outlook;

    use super::*;
    use crate::{
        armies::tests::add_troop,
        battle::{Change, Next},
        data_folder::tests::Folder,
        day::Claim,
        dialogs::tests::{click, words_in},
        founding::tests::{app, click_at, day, map, press_on_map},
        game::{Game, tests::founded_game},
        ground,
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

    fn begun_on(folder: &Folder, day: Day) -> App {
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
        app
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
        select(&mut app, "500 archers");
        press_button(&mut app, Order::Fight);
        let archers = find(&mut app, "500 archers").1;
        assert!(archers.has_fought && archers.left == 0.0);
    }

    #[test]
    fn everybody_sees_the_battle_from_their_own_side() {
        let folder = Folder::new("battle-views");
        let mut app = begun(&folder);
        let names = ["1,000 militia", "500 archers"];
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
        assert_eq!(shown(&mut app, "1,000 militia"), (movement("10"), true));
        assert_eq!(shown(&mut app, "100 light cavalry"), (movement("25"), true));
        // Individuals only move, and it isn't the turn of the others.
        assert_eq!(shown(&mut app, "Mara Voss"), (movement("10"), false));
        assert_eq!(shown(&mut app, "500 archers"), (None, false));

        // Whoever has moved can't fight, but may be able to go on.
        select(&mut app, "100 light cavalry");
        go(&mut app, Vec2::X, 3.0);
        app.update();
        let left = find(&mut app, "100 light cavalry").1.left;
        let expected = (movement(&left.to_string()), false);
        assert_eq!(shown(&mut app, "100 light cavalry"), expected);
        select(&mut app, "1,000 militia");
        press_button(&mut app, Order::Fight);
        app.update();
        assert_eq!(shown(&mut app, "1,000 militia"), (None, false));
        press_button(&mut app, Order::EndTurn);
        app.update();
        assert_eq!(shown(&mut app, "500 archers"), (movement("10"), true));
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
        select(&mut app, "500 archers");
        assert!(words(&mut app).contains("10 of 10 movement left"));

        // The Escape key is for the unit first. After the battle, everything is as before.
        press_on_map(&mut app, KeyCode::Escape);
        assert_eq!(turns(&app).selected, None);
        press_on_map(&mut app, KeyCode::Escape);
        assert!(!app.world().contains_resource::<Turns>());
        assert_eq!(words(&mut app), "");
        assert_eq!(day(&app).date, crate::calendar::Date::FIRST);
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
        select(&mut app, "500 archers");
        press_button(&mut app, Order::Fight);
        let names = [
            "1,000 militia",
            "100 light cavalry",
            "Mara Voss",
            "500 archers",
        ];
        let all = |app: &mut App| names.map(|it| find(app, it).1);
        let before = all(&mut app);
        let region = turns(&app).region;
        assert!(before[0].is_entrenched && before[3].has_fought);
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
            add_troop(day, "Late", TroopKind::HeavyTroops, 200);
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
        let late = find(&mut app, "200 heavy troops").1;
        assert_eq!(late.left, late.all);
        for other in all(&mut app) {
            assert!(late.place.distance(other.place) > 1.0);
        }
    }

    #[test]
    fn light_units_are_faster_and_long_archers_shoot_further() {
        let (day, _) = met();
        let warrior = |kind| Warrior::new(&day.units().next().unwrap(), kind, "", Vec2::ZERO, None);
        let all = |kind| warrior(Some(kind)).all;
        assert_eq!(all(TroopKind::Militia), 10.0);
        assert_eq!(all(TroopKind::LightTroops), 15.0);
        assert_eq!(all(TroopKind::LightCavalry), 12.5);
        let shot = |kind| warrior(Some(kind)).shot;
        assert_eq!(shot(TroopKind::LightTroops), None);
        assert_eq!(warrior(None).shot, None);
        assert!(shot(TroopKind::LongArchers) > shot(TroopKind::Archers));

        // They were slower in battles that began before that. Only those who moved had less left.
        let info = day.units().next().unwrap();
        let left = |has_acted| {
            let saved = SavedWarrior {
                unit: info.unit.into(),
                place: Vec2::ZERO.into(),
                movement: 10.0,
                has_fought: false,
                is_entrenched: false,
                has_acted,
            };
            let kind = Some(TroopKind::LightTroops);
            Warrior::new(&info, kind, "", Vec2::ZERO, Some(&saved)).left
        };
        assert_eq!([false, true].map(left), [15.0, 10.0]);
    }

    #[test]
    fn it_shows_whom_archers_can_hit() {
        let folder = Folder::new("battle-archers");
        let mut app = begun(&folder);
        let firing = |app: &App| app.world().resource::<FiringRange>().0;
        select(&mut app, "1,000 militia");
        assert_eq!(firing(&app), None);
        press_button(&mut app, Order::EndTurn);
        let (_, archers) = find(&mut app, "500 archers");
        let (figure, _) = find(&mut app, "1,000 militia");
        let sign = |app: &mut App| {
            let world = app.world_mut();
            let mut names = world.query::<(Entity, &NameOf)>();
            let name = names.iter(world).find(|it| it.1.0 == figure).unwrap().0;
            words_in(app, name).join(" ")
        };
        for (distance, is_target) in [(19.0, true), (21.0, false)] {
            let mut militia = app.world_mut().get_mut::<Warrior>(figure).unwrap();
            militia.place = archers.place - distance * Vec2::X;
            select(&mut app, "500 archers");
            app.update();
            assert_eq!(firing(&app), Some((archers.place, 20.0)));
            assert_eq!(sign(&mut app).contains("In range"), is_target);
        }
        press_on_map(&mut app, KeyCode::Escape);
        assert_eq!(firing(&app), None);
    }
}
