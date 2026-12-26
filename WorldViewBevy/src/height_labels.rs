//! Shows on some lines of the topographic map how high they are, as numbers that lie along the
//! line. They always have the same size in the window. `contours.rs` chooses the places for them.

use std::{
    collections::HashMap,
    f32::consts::{FRAC_PI_2, PI},
    time::{Duration, Instant},
};

use bevy::{prelude::*, time::Real, window::PrimaryWindow};

use crate::{
    Step,
    camera::Viewpoint,
    contours::{Line, Place, Places, REACH, SMALLEST, ground_at, is_water, line_near},
    map::{ELEVATIONS_PER_PIXEL, MapChanged, WorldMap},
    markers::Markers,
    picture::snow_line,
    sight::{height_at, meet_between},
    topography::{Topography, tone},
    widgets::WithTheMap,
    widgets::{bold, text},
};

/// How large the digits are, and how wide and high the box of a number is, in window pixels.
const FONT: f32 = 12.0;
const DIGIT: f32 = 6.7;
const HEIGHT: f32 = 14.0;

/// How far the line can be from the middle of a number or from its ends, in window pixels.
const ASIDE: f32 = 6.0;

/// How far apart numbers are, in window pixels. Those on thin lines are only for where there is
/// nothing else.
const SPACING: f32 = 115.0;
const LONELY: f32 = 150.0;

/// How far they are from the middle of the markers for deposits.
const MARKER_SPACING: f32 = 22.0;

/// How much of the space between numbers has to be left for a number to stay when the view changes.
const KEPT: f32 = 0.7;

/// How many numbers there can be in the window.
const MOST: usize = 200;

/// How long it takes a number to appear or to disappear, in seconds.
const FADING: f32 = 0.18;

/// How long it can take in a single frame to choose places.
const PATIENCE: Duration = Duration::from_millis(4);

/// How far a number can lean to the side before it is turned around, so that it is never upside
/// down. That is more than a quarter of a turn, or it could flip back and forth all the time.
const LEANING: f32 = 100.0 * PI / 180.0;

pub struct HeightLabelsPlugin;

impl Plugin for HeightLabelsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Labels>()
            .add_systems(Startup, spawn_layer)
            .add_systems(
                Update,
                (find_places, show_labels)
                    .chain()
                    .in_set(Step::Show)
                    .run_if(resource_exists::<Viewpoint>)
                    .run_if(resource_exists::<WorldMap>),
            );
    }
}

/// What all numbers are in. It fills the window, and is behind everything else that floats over
/// the map.
#[derive(Component)]
struct Layer;

#[derive(Resource, Default)]
struct Labels {
    /// The places that can have a number on this map. They are only known once they are needed.
    places: Option<Places>,
    /// The ones that have a number at the moment.
    shown: HashMap<usize, Label>,
}

struct Label {
    entity: Entity,
    /// Goes from 0 to 1 when it appears.
    strength: f32,
    angle: f32,
}

/// How a place on a line looks in the window.
#[derive(Clone, Copy, Debug)]
struct Spot {
    cursor: Vec2,
    /// The direction of the line, clockwise from the right. It can just as well be the opposite.
    angle: f32,
    /// How bright the ground is there, in proportion to the light.
    tone: f32,
    /// Whether there should be a number.
    is_good: bool,
}

fn spawn_layer(mut commands: Commands) {
    commands.spawn((
        Name::new("Height labels"),
        Layer,
        WithTheMap,
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            overflow: Overflow::clip(),
            ..default()
        },
        GlobalZIndex(-1),
        Pickable::IGNORE,
    ));
}

/// Chooses the places again when the map isn't the same anymore, but not before someone wants to
/// see them.
fn find_places(
    mut changes: MessageReader<MapChanged>,
    map: Res<WorldMap>,
    topography: Res<Topography>,
    mut labels: ResMut<Labels>,
    mut commands: Commands,
) {
    if changes.read().count() > 0 {
        labels.places = None;
    }
    if !topography.is_shown || labels.places.is_none() {
        for (_, label) in labels.shown.drain() {
            commands.entity(label.entity).despawn();
        }
    }
    if !topography.is_shown {
        return;
    }
    let start = Instant::now();
    let interval = topography.contours(map.size());
    let places = labels
        .places
        .get_or_insert_with(|| Places::new(&map, interval));
    while !places.are_complete() && start.elapsed() < PATIENCE {
        places.choose_more(&map);
    }
}

fn show_labels(
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    (topography, markers): (Res<Topography>, Res<Markers>),
    window: Single<&Window, With<PrimaryWindow>>,
    layer: Single<Entity, With<Layer>>,
    time: Res<Time<Real>>,
    mut labels: ResMut<Labels>,
    mut looks: Query<(
        &mut UiTransform,
        &mut TextColor,
        &mut BackgroundColor,
        &mut BoxShadow,
    )>,
    mut commands: Commands,
) {
    let Labels { places, shown } = &mut *labels;
    let Some(places) = places.as_ref().filter(|_| topography.is_shown) else {
        return;
    };
    let places = places.chosen();
    let view = View {
        viewpoint: &viewpoint,
        map: &map,
        window: window.size(),
        window_scale: window.scale_factor(),
    };
    let discs = markers.discs(&viewpoint, &map).into_iter();
    let discs: Vec<Vec2> = discs.map(|(_, disc)| disc).collect();
    let good = view.choose(places, shown, &discs);

    let change = time.delta_secs() / FADING;
    shown.retain(|index, label| {
        let spot = good.get(index).copied();
        let change = if spot.is_some() { change } else { -change };
        label.strength = (label.strength + change).min(1.0);
        let spot = spot.or_else(|| view.spot(&places[*index]));
        let (Some(spot), true) = (spot, label.strength > 0.0) else {
            commands.entity(label.entity).despawn();
            return false;
        };
        label.angle = upright(spot.angle, label.angle);
        if let Ok((mut transform, mut color, mut back, mut edge)) = looks.get_mut(label.entity) {
            let wanted = look(&places[*index], &spot, label);
            transform.set_if_neq(wanted.0);
            color.set_if_neq(wanted.1);
            back.set_if_neq(wanted.2);
            edge.set_if_neq(wanted.3);
        }
        true
    });

    for (index, spot) in good {
        shown.entry(index).or_insert_with(|| {
            let mut label = Label {
                entity: Entity::PLACEHOLDER,
                strength: 0.0,
                angle: upright(spot.angle, 0.0),
            };
            let place = &places[index];
            let (transform, color, back, edge) = look(place, &spot, &label);
            let content = number(place.height);
            let (content, font, _) = match place.line {
                Line::Thick => bold(content, FONT, color.0),
                Line::Usual | Line::Thin => text(content, FONT, color.0),
            };
            let node = Node {
                position_type: PositionType::Absolute,
                left: px(0),
                top: px(0),
                width: px(width(place)),
                height: px(HEIGHT),
                ..default()
            };
            let parts = (
                (node, transform, back, edge, Pickable::IGNORE),
                (content, font, color),
                TextLayout::new(Justify::Center, LineBreak::NoWrap),
                ChildOf(*layer),
            );
            label.entity = commands.spawn(parts).id();
            label
        });
    }
}

/// What the number for a line says, given its height in map pixels.
fn number(height: f32) -> String {
    format!("{:.0}", height * ELEVATIONS_PER_PIXEL)
}

/// How wide the box of a number is, in window pixels.
fn width(place: &Place) -> f32 {
    DIGIT * number(place.height).len() as f32 + 2.0
}

/// Dark digits on a patch that looks like the ground, so that the line has a gap there.
fn look(
    place: &Place,
    spot: &Spot,
    label: &Label,
) -> (UiTransform, TextColor, BackgroundColor, BoxShadow) {
    let corner = spot.cursor - Vec2::new(width(place), HEIGHT) / 2.0;
    let transform = UiTransform {
        translation: Val2::px(corner.x, corner.y),
        rotation: Rot2::radians(label.angle),
        ..default()
    };
    let gray = |brightness: f32, alpha: f32| {
        Color::linear_rgba(brightness, brightness, brightness, alpha * label.strength)
    };
    let digits = match place.line {
        Line::Thick | Line::Usual => gray(0.0, 1.0),
        Line::Thin => gray(0.0, 0.8),
    };
    let ground = gray(spot.tone, 0.8);
    (
        transform,
        TextColor(digits),
        BackgroundColor(ground),
        BoxShadow::new(ground, px(0), px(0), px(0), px(4)),
    )
}

/// The angle that means the same direction for a line as `angle` does, but that isn't upside down
/// for a number. It stays as close to what it was `before` as possible.
fn upright(angle: f32, before: f32) -> f32 {
    let within_half_a_turn = |angle: f32| (angle + FRAC_PI_2).rem_euclid(PI) - FRAC_PI_2;
    let near = before + within_half_a_turn(angle - before);
    if near.abs() <= LEANING {
        near
    } else {
        within_half_a_turn(near)
    }
}

/// How many map pixels there are in a pixel of the window somewhere.
struct Footprint {
    /// In the direction in which there are the most. That is what `surface.wesl` goes by.
    largest: f32,
    average: f32,
}

/// What the user sees of the map.
struct View<'a> {
    viewpoint: &'a Viewpoint,
    map: &'a WorldMap,
    window: Vec2,
    window_scale: f32,
}

impl View<'_> {
    /// The places that should have a number now. Those that have one already come first, so that
    /// numbers don't jump from one place to another. They stay clear of the `markers`.
    fn choose(
        &self,
        places: &[Place],
        shown: &HashMap<usize, Label>,
        markers: &[Vec2],
    ) -> HashMap<usize, Spot> {
        let is_thin = |index: &usize| places[*index].line == Line::Thin;
        let mut shown: Vec<usize> = shown.keys().copied().collect();
        shown.sort_by_key(|index| (is_thin(index), *index));
        let shown = shown.into_iter().map(|index| (index, KEPT));
        let others = (0..places.len()).filter(|index| !is_thin(index));
        let others = others.chain((0..places.len()).filter(is_thin));

        let mut chosen = HashMap::new();
        let mut cursors: Vec<Vec2> = Vec::new();
        for (index, share) in shown.chain(others.map(|index| (index, 1.0))) {
            let place = &places[index];
            let spacing = match place.line {
                Line::Thick | Line::Usual => SPACING,
                Line::Thin => LONELY,
            };
            let is_free = |cursor: Vec2| {
                let is_far = |spacing: f32| {
                    move |other: &Vec2| other.distance_squared(cursor) >= spacing * spacing
                };
                cursors.iter().all(is_far(share * spacing))
                    && markers.iter().all(is_far(MARKER_SPACING))
            };
            // This sorts out most of them quickly.
            if !self.rough_cursor(place).is_some_and(is_free) {
                continue;
            }
            if let Some(spot) = self.spot(place)
                && spot.is_good
                && is_free(spot.cursor)
            {
                cursors.push(spot.cursor);
                chosen.insert(index, spot);
                if chosen.len() == MOST {
                    break;
                }
            }
        }
        chosen
    }

    /// About where a place is in the window, unless it is outside of it or too far away.
    fn rough_cursor(&self, place: &Place) -> Option<Vec2> {
        let position = on_ground(place.position, place.height);
        let distance = self.viewpoint.eye().distance(position);
        // At the edges of the window, things are further away than what counts for their size.
        if self.pixel_at(0.7 * distance) > place.spaced || !self.viewpoint.is_ahead(position) {
            return None;
        }
        let cursor = self.viewpoint.cursor_at(position);
        self.is_near_window(cursor).then_some(cursor)
    }

    fn is_near_window(&self, cursor: Vec2) -> bool {
        Rect::from_corners(Vec2::ZERO, self.window)
            .inflate(2.0 * HEIGHT)
            .contains(cursor)
    }

    /// Where a place is in the window, unless it is outside of it or can't have a number.
    fn spot(&self, place: &Place) -> Option<Spot> {
        let position = on_ground(place.position, place.height);

        // From further away, the line leaves out more of what is small.
        let slope = ground_at(self.map, place.position, 1.0).slope;
        let size = SMALLEST * self.footprint(position, slope)?.largest / self.window_scale;
        let (position, ground) = line_near(self.map, place.position, place.height, size)?;

        let position = on_ground(position, height_at(self.map, position));
        let cursor = self.viewpoint.cursor_at(position);
        if !self.is_near_window(cursor) {
            return None;
        }
        let Footprint { largest, average } = self.footprint(position, ground.slope)?;

        // It lies along the line between two places on both sides of it.
        let way = ground.slope.perp().normalize() * largest;
        let beside = |way: Vec2| self.viewpoint.cursor_at(position + on_ground(way, 0.0));
        let pixels = 0.5 * beside(way).distance(beside(-way));
        let way = way * REACH.x / pixels.max(0.1);
        let ends = [-way, way].map(|way| {
            let (end, _) = line_near(self.map, position.xz() + way, place.height, size)?;
            let end = on_ground(end, height_at(self.map, end));
            let is_ahead = self.viewpoint.is_ahead(end);
            is_ahead.then(|| self.viewpoint.cursor_at(end))
        });
        let (along, is_straight) = match ends {
            [Some(start), Some(end)] => {
                let along = (end - start).normalize_or(Vec2::X);
                let aside = [cursor - start, end - cursor]
                    .map(|half| half.perp_dot(along).abs().max(REACH.x - half.dot(along)));
                (along, aside[0].max(aside[1]) <= ASIDE)
            }
            _ => ((beside(way) - cursor).normalize_or(Vec2::X), false),
        };

        // Its patch is as bright as land, so there has to be land all around it.
        let is_on_land = || {
            [-REACH.x, 0.0, REACH.x].into_iter().all(|x| {
                [-REACH.y, REACH.y].into_iter().all(|y| {
                    let cursor = cursor + along * x + along.perp() * y;
                    self.is_land_at(cursor, position)
                })
            })
        };
        Some(Spot {
            cursor,
            angle: along.to_angle(),
            tone: tone(ground.height, ground.slope, snow_line(self.map.size())),
            is_good: largest <= place.clear
                && average <= place.spaced
                && is_straight
                && is_on_land()
                && self.is_in_sight(position, 3.0 * largest),
        })
    }

    /// How many map pixels there are in a pixel of the window for something that far away.
    fn pixel_at(&self, distance: f32) -> f32 {
        distance / self.viewpoint.distance() / self.viewpoint.scale()
    }

    /// The same for the ground in some place, given its slope. There is none if it faces away from
    /// the camera.
    fn footprint(&self, place: Vec3, slope: Vec2) -> Option<Footprint> {
        if !self.viewpoint.is_ahead(place) {
            return None;
        }
        let step = 0.5 * self.pixel_at(self.viewpoint.eye().distance(place));
        let change = |way: Vec3| {
            let [before, after] =
                [place - way * step, place + way * step].map(|end| self.viewpoint.cursor_at(end));
            (after - before) / (2.0 * step)
        };
        let window_per_map = Mat2::from_cols(
            change(Vec3::new(1.0, slope.x, 0.0)),
            change(Vec3::new(0.0, slope.y, 1.0)),
        );
        let area = window_per_map.determinant();
        if area <= 1e-9 {
            return None;
        }
        let map_per_window = window_per_map.inverse();
        let [across, down] = [map_per_window.x_axis, map_per_window.y_axis].map(Vec2::length);
        Some(Footprint {
            largest: across.max(down),
            average: area.sqrt().recip(),
        })
    }

    /// Whether there is land under the cursor that isn't much further away than a place. Behind the
    /// top of a hill, it can be.
    fn is_land_at(&self, cursor: Vec2, place: Vec3) -> bool {
        /// Which part of the way is compared to the ground, and in how many steps.
        const PART: (f32, f32) = (0.85, 1.2);
        const STEPS: usize = 10;

        let sight = self.viewpoint.sight(cursor);
        let distance = sight.from.distance(place) / sight.direction.length();
        let part = (PART.0 * distance, PART.1 * distance);
        meet_between(self.map, sight, part, STEPS)
            .is_some_and(|place| !is_water(self.map, place.xz()))
    }

    /// Whether there is no mountain in front of a place. It can be `depth` map pixels below the
    /// ground.
    fn is_in_sight(&self, place: Vec3, depth: f32) -> bool {
        /// How many places on the way there are compared to the ground. Most are close to the end,
        /// because the line of sight is high above the ground anywhere else.
        const STEPS: usize = 48;

        let eye = self.viewpoint.eye();
        (1..STEPS).all(|number| {
            let way = (number as f32 / STEPS as f32).powi(2);
            let between = place.lerp(eye, way);
            height_at(self.map, between.xz()) <= between.y + depth
        })
    }
}

fn on_ground(position: Vec2, height: f32) -> Vec3 {
    Vec3::new(position.x, height, position.y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        camera::Outlook,
        contours::tests::{all_places, middle, mountain},
        sight::meet,
    };

    const WINDOW: Vec2 = Vec2::new(1280.0, 720.0);

    /// Looks at the mountain from closer than the whole map.
    fn viewpoint(map: &WorldMap, zoom: f32, heading: f32, tilt: f32) -> Viewpoint {
        let mut viewpoint = Viewpoint::new(map.size(), WINDOW);
        let outlook = Outlook { tilts: false };
        let middle = on_ground(middle(), 0.0);
        viewpoint.zoom_by(zoom, middle, WINDOW / 2.0);
        viewpoint.finish(&outlook, map);
        viewpoint.turn(heading, tilt);
        viewpoint.finish(&outlook, map);
        viewpoint
    }

    fn view<'a>(viewpoint: &'a Viewpoint, map: &'a WorldMap) -> View<'a> {
        View {
            viewpoint,
            map,
            window: WINDOW,
            window_scale: 1.0,
        }
    }

    #[test]
    fn numbers_are_never_upside_down() {
        for turns in -8..=8 {
            let angle = 0.3 + turns as f32 * PI;
            assert!((upright(angle, 0.0) - 0.3).abs() < 1e-4);
        }
        // Close to upright, it stays the way it is for a while, and then turns around.
        let degrees = |angle: f32, before: f32| {
            upright(angle.to_radians(), before.to_radians())
                .to_degrees()
                .round()
        };
        assert_eq!(degrees(95.0, 85.0), 95.0);
        assert_eq!(degrees(-85.0, 85.0), 95.0);
        assert_eq!(degrees(105.0, 98.0), -75.0);
        assert_eq!(degrees(-105.0, -98.0), 75.0);
    }

    #[test]
    fn numbers_lie_on_their_lines() {
        let map = mountain();
        let places = all_places(&map);
        for (zoom, heading, tilt) in [(1.0, 0.0, 0.0), (2.0, 0.8, 0.6), (5.0, -2.0, 1.1)] {
            let viewpoint = viewpoint(&map, zoom, heading, tilt);
            let view = view(&viewpoint, &map);
            let chosen = view.choose(places.chosen(), &HashMap::new(), &[]);
            assert!(chosen.len() > 5, "{} with {zoom}", chosen.len());

            for (index, spot) in &chosen {
                let place = &places.chosen()[*index];
                let along = Vec2::from_angle(spot.angle);
                for (cursor, aside) in [
                    (spot.cursor, 1.0),
                    (spot.cursor + REACH.x * along, ASIDE),
                    (spot.cursor - REACH.x * along, ASIDE),
                ] {
                    // This is the ground that one sees there, so nothing is in front of it.
                    let seen = meet(&map, viewpoint.sight(cursor)).unwrap();
                    let distance = viewpoint.eye().distance(seen);
                    let pixel = view.pixel_at(distance) / tilt.cos();
                    // Lines don't go around what is small, which moves them a little.
                    let error = (seen.y - place.height).abs() / 0.2 - 0.5;
                    assert!(error <= aside * pixel, "{error} {place:?} {spot:?}");
                    assert!(!is_water(&map, seen.xz()), "{place:?} {spot:?}");
                }
                for (other, other_spot) in &chosen {
                    let distance = spot.cursor.distance(other_spot.cursor);
                    assert!(index == other || distance >= SPACING, "{distance}");
                }
            }
        }
    }

    #[test]
    fn numbers_stay_where_they_are_and_clear_of_markers() {
        let map = mountain();
        let places = all_places(&map);
        let chosen_from =
            |viewpoint: &Viewpoint, shown: &HashMap<usize, Label>, markers: &[Vec2]| {
                view(viewpoint, &map).choose(places.chosen(), shown, markers)
            };
        let before = viewpoint(&map, 2.0, 0.0, 0.5);
        let first = chosen_from(&before, &HashMap::new(), &[]);
        let label = |index: &usize| {
            let label = Label {
                entity: Entity::PLACEHOLDER,
                strength: 1.0,
                angle: 0.0,
            };
            (*index, label)
        };
        let shown: HashMap<usize, Label> = first.keys().map(label).collect();

        // From a little further away, there isn't as much space between them.
        let after = viewpoint(&map, 1.7, 0.0, 0.5);
        let second = chosen_from(&after, &shown, &[]);
        let kept = first.keys().filter(|index| second.contains_key(index));
        assert!(kept.count() * 4 >= first.len() * 3);

        let markers: Vec<Vec2> = first.values().map(|spot| spot.cursor).collect();
        let third = chosen_from(&before, &shown, &markers);
        assert!(!third.is_empty());
        for spot in third.values() {
            let is_far = |marker: &Vec2| marker.distance(spot.cursor) >= MARKER_SPACING;
            assert!(markers.iter().all(is_far), "{spot:?}");
        }
    }

    #[test]
    fn numbers_are_only_there_on_the_topographic_map() {
        let map = mountain();
        let area = map.area();
        let mut app = App::new();
        app.add_message::<MapChanged>()
            .init_resource::<Topography>()
            .init_resource::<Markers>()
            .init_resource::<Time<Real>>()
            .insert_resource(viewpoint(&map, 2.0, 0.0, 0.5))
            .insert_resource(map)
            .add_plugins(HeightLabelsPlugin);
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        let run = |app: &mut App| {
            for _ in 0..60 {
                let mut time = app.world_mut().resource_mut::<Time<Real>>();
                time.update_with_duration(Duration::from_millis(20));
                app.update();
            }
            let mut numbers = app.world_mut().query::<(&Text, &TextColor)>();
            let numbers = numbers.iter(app.world());
            numbers
                .map(|(text, color)| (text.0.parse::<u32>().unwrap(), color.0.alpha()))
                .collect::<Vec<_>>()
        };

        assert!(run(&mut app).is_empty());
        app.world_mut().resource_mut::<Topography>().is_shown = true;
        let numbers = run(&mut app);
        assert!(numbers.len() > 5);
        for (number, alpha) in &numbers {
            assert!(number % 10 == 0 && (10..2400).contains(number), "{number}");
            assert!(*alpha >= 0.8, "{alpha}");
        }

        // After a change, all places are chosen again.
        app.world_mut().write_message(MapChanged { area });
        assert_eq!(run(&mut app).len(), numbers.len());

        app.world_mut().resource_mut::<Topography>().is_shown = false;
        assert!(run(&mut app).is_empty());
    }
}
