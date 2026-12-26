//! Putting models on the map and taking them away again, with clicks. They aren't saved, and
//! they are gone when another map is opened.

use bevy::prelude::*;
use world_view_bevy::{
    Step,
    camera::Viewpoint,
    controls::{Clicks, Keys, Pointer},
    map::{MapOpened, WorldMap},
    mark::{Mark, Marked, Shape as Outline},
    model_files::ModelFiles,
    models::{MakesRoom, Model, Shape, first_in_sight},
    sight::{Sight, meet},
};

/// How much a key turns a model, in degrees.
const TURN: f32 = 45.0;

/// How far beside a model the cursor can be and still mean it, in window pixels.
const NEAR: f32 = 5.0;

/// How much larger than a model the ring around it is, in map pixels.
const RING: f32 = 0.25;

pub struct PlacingPlugin;

impl Plugin for PlacingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Tools>()
            .add_systems(
                Update,
                (choose_model, turn_model, use_tools, show_aim)
                    .chain()
                    .after(Step::Navigate)
                    .before(Step::Draw)
                    .run_if(resource_exists::<Viewpoint>)
                    .run_if(resource_exists::<WorldMap>),
            )
            .add_observer(
                |_: On<MapOpened>, placed: Query<Entity, With<Placed>>, mut commands: Commands| {
                    remove_all(placed.iter(), &mut commands);
                },
            );
    }
}

/// What clicks on the map do.
#[derive(Resource)]
pub struct Tools {
    /// Whether they do anything at all.
    pub active: bool,
    /// Whether they remove models instead of placing them.
    pub removes: bool,
    /// The name of the model that they place, unless there isn't any.
    pub model: Option<String>,
    /// Where the front of new models faces, in degrees clockwise from north.
    pub heading: f32,
    /// How large new models are, compared to how they were made.
    pub size: f32,
}

impl Default for Tools {
    fn default() -> Self {
        Self {
            active: false,
            removes: false,
            model: None,
            // Toward the user.
            heading: 180.0,
            size: 1.0,
        }
    }
}

/// Marks the models that the user has placed.
#[derive(Component)]
#[require(MakesRoom)]
pub struct Placed;

/// Marks the one that shows where the next one would be.
#[derive(Component)]
pub struct Preview;

pub fn remove_all(models: impl Iterator<Item = Entity>, commands: &mut Commands) {
    for model in models {
        commands.entity(model).despawn();
    }
}

/// Makes sure that there is a model to place, if there is one at all.
fn choose_model(files: Res<ModelFiles>, mut tools: ResMut<Tools>) {
    let is_there = |name: &str| files.names().any(|it| it == name);
    if tools.model.as_deref().is_some_and(is_there) {
        return;
    }
    let first = files.names().next().map(Into::into);
    if tools.model != first {
        tools.model = first;
    }
}

fn turn_model(keys: Keys, mut tools: ResMut<Tools>) {
    if tools.active && !tools.removes && keys.just_pressed(KeyCode::KeyR) {
        tools.heading = (tools.heading + TURN) % 360.0;
    }
}

fn use_tools(
    tools: Res<Tools>,
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    placed: Query<(Entity, &Model, &Shape), With<Placed>>,
    preview: Query<(), (With<Preview>, With<Shape>)>,
    mut clicks: Clicks,
    mut commands: Commands,
) {
    let Some(cursor) = clicks.next(tools.active) else {
        return;
    };
    let sight = viewpoint.sight(cursor);
    if tools.removes {
        if let Some((model, ..)) = meant(placed.iter(), sight, &viewpoint, &map) {
            commands.entity(model).despawn();
        }
    } else if !preview.is_empty()
        && let Some(place) = place_at(sight, &map)
        && let Some(model) = new_model(&tools, place)
    {
        // It has been loaded, so there is something to see.
        commands.spawn((Placed, model));
    }
}

/// The map position that is seen there, unless that is outside of the map.
fn place_at(sight: Sight, map: &WorldMap) -> Option<Vec2> {
    let place = meet(map, sight)?.xz();
    let is_on_map = Rect::from_corners(Vec2::ZERO, map.size()).contains(place);
    is_on_map.then_some(place)
}

fn new_model(tools: &Tools, place: Vec2) -> Option<Model> {
    Some(Model {
        name: tools.model.clone()?,
        place,
        heading: tools.heading.to_radians(),
        size: tools.size,
        lift: 0.0,
    })
}

/// The model that a line of sight points at.
fn meant<'a>(
    models: impl Iterator<Item = (Entity, &'a Model, &'a Shape)>,
    sight: Sight,
    viewpoint: &Viewpoint,
    map: &WorldMap,
) -> Option<(Entity, &'a Model, &'a Shape)> {
    let models = models.map(|it| (it, it.1, it.2));
    first_in_sight(models, sight, map, NEAR / viewpoint.scale())
}

/// Shows what a click would do: the model that it would place, or a ring around the one that it
/// would remove.
pub fn show_aim(
    tools: Res<Tools>,
    pointer: Pointer,
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    placed: Query<(Entity, &Model, &Shape), With<Placed>>,
    mut previews: Query<
        (Entity, &mut Model, &mut Visibility, Option<&Shape>),
        (With<Preview>, Without<Placed>),
    >,
    mut mark: ResMut<Mark>,
    mut commands: Commands,
) {
    if !tools.active && !tools.is_changed() {
        // The mark can be for something else.
        return;
    }
    let cursor = pointer.position().filter(|_| pointer.is_on_map());
    let sight = cursor.map(|cursor| viewpoint.sight(cursor));
    let mut ring = None;
    let mut wanted = None;
    if tools.active && tools.removes {
        let model = sight.and_then(|sight| meant(placed.iter(), sight, &viewpoint, &map));
        ring = model.map(|(_, model, shape)| model.circle(shape));
    } else if tools.active {
        // Until the cursor is somewhere, there is already one that nobody sees. The menu says
        // how large it is.
        let place = sight.and_then(|sight| place_at(sight, &map));
        wanted = new_model(&tools, place.unwrap_or_default()).map(|model| (model, place.is_some()));
    }

    for (preview, mut model, mut visibility, shape) in &mut previews {
        match wanted.take() {
            Some((goal, is_visible)) if goal.name == model.name => {
                if is_visible {
                    ring = shape.map(|shape| goal.circle(shape));
                }
                visibility.set_if_neq(visible(is_visible));
                model.set_if_neq(goal);
            }
            other => {
                wanted = other;
                commands.entity(preview).despawn();
            }
        }
    }
    if let Some((model, is_visible)) = wanted {
        commands.spawn((Preview, model, visible(is_visible)));
    }
    mark.set_if_neq(Mark(ring.map(|(center, reach)| Marked {
        center,
        reach: reach + RING,
        shape: Outline::Round,
        color: None,
    })));
}

fn visible(is_visible: bool) -> Visibility {
    match is_visible {
        true => Visibility::Inherited,
        false => Visibility::Hidden,
    }
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs, process,
        sync::atomic::{AtomicU32, Ordering},
    };

    use bevy::{input_focus::InputFocus, ui::RelativeCursorPosition, window::PrimaryWindow};
    use world_view_bevy::{
        controls::LeftButton,
        map::{self, MapPlugin},
        minimap::Minimap,
        widgets::CoversMap,
    };

    use super::*;

    const SIZE: UVec2 = UVec2::new(200, 150);

    /// Shows a map from above. Nothing loads the files, but it looks as if something did.
    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<InputFocus>()
            .init_resource::<LeftButton>()
            .init_resource::<Mark>()
            .insert_resource(two_models())
            .insert_resource(Viewpoint::new(SIZE.as_vec2(), SIZE.as_vec2()))
            .add_plugins((MapPlugin, PlacingPlugin))
            .add_systems(Last, give_shape);
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        app.world_mut()
            .spawn((Minimap, RelativeCursorPosition::default(), Node::default()));
        app.world_mut().spawn((CoversMap, Node::default()));
        open_map(&mut app);
        tools(&mut app).active = true;
        app.update();
        app
    }

    /// A house and a windmill, whatever is in the real folder.
    fn two_models() -> ModelFiles {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = env::temp_dir().join(format!("placing-{}-{number}", process::id()));
        fs::create_dir_all(&folder).unwrap();
        for file in ["windmill.glb", "house.glb"] {
            fs::write(folder.join(file), "").unwrap();
        }
        let files = ModelFiles::new(folder.clone());
        fs::remove_dir_all(folder).unwrap();
        files
    }

    fn give_shape(models: Query<Entity, (With<Model>, Without<Shape>)>, mut commands: Commands) {
        let corners = [Vec3::new(-1.0, 0.0, -1.0), Vec3::new(1.0, 2.0, 1.0)];
        for model in &models {
            let shape = Shape::around(&corners).unwrap();
            commands.entity(model).insert(shape);
        }
    }

    fn open_map(app: &mut App) {
        map::open(app.world_mut(), WorldMap::new(SIZE.x, SIZE.y));
        app.update();
    }

    fn tools(app: &mut App) -> Mut<'_, Tools> {
        app.world_mut().resource_mut()
    }

    /// Moves the cursor to a map position, and does something there.
    fn at(app: &mut App, place: Vec2, act: impl FnOnce(&mut ButtonInput<MouseButton>)) {
        let viewpoint = app.world().resource::<Viewpoint>();
        let cursor = viewpoint.cursor_at(Vec3::new(place.x, 0.0, place.y));
        let world = app.world_mut();
        let mut window = world.query::<&mut Window>().single_mut(world).unwrap();
        window.set_cursor_position(Some(cursor));
        act(&mut world.resource_mut());
        app.update();
        let mut buttons = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        buttons.clear();
    }

    fn click(app: &mut App, place: Vec2) {
        at(app, place, |buttons| buttons.press(MouseButton::Left));
        at(app, place, |buttons| buttons.release(MouseButton::Left));
        app.update();
    }

    /// The models that have been placed, or the preview.
    fn models<T: Component>(app: &mut App) -> Vec<Model> {
        let world = app.world_mut();
        let mut found: Vec<Model> = world
            .query_filtered::<&Model, With<T>>()
            .iter(world)
            .cloned()
            .collect();
        found.sort_by(|a, b| a.place.x.total_cmp(&b.place.x));
        found
    }

    fn mark(app: &App) -> Option<Vec2> {
        Some(app.world().resource::<Mark>().0?.center)
    }

    #[test]
    fn a_click_places_what_the_preview_shows() {
        let mut app = app();
        let place = Vec2::new(60.0, 70.0);
        at(&mut app, place, |_| {});
        let preview = models::<Preview>(&mut app).remove(0);
        // The first one in the folder, as long as nobody has chosen another one.
        assert_eq!(preview.name, "house");
        assert!(preview.place.distance(place) < 0.01);
        assert!(mark(&app).unwrap().distance(place) < 0.01);
        assert!(models::<Placed>(&mut app).is_empty());
        click(&mut app, place);
        assert_eq!(models::<Placed>(&mut app), [preview]);

        let mut tools = tools(&mut app);
        (tools.model, tools.size) = (Some("windmill".into()), 2.0);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyR);
        click(&mut app, Vec2::new(90.0, 70.0));
        let windmill = models::<Placed>(&mut app).remove(1);
        assert_eq!((windmill.name.as_str(), windmill.size), ("windmill", 2.0));
        assert!(windmill.heading > 180.0_f32.to_radians());

        // Not outside of the map, not by dragging, and not while the menu is closed.
        click(&mut app, Vec2::new(-2.0, 70.0));
        at(&mut app, place, |buttons| buttons.press(MouseButton::Left));
        let there = place + 20.0;
        at(&mut app, there, |buttons| {
            buttons.release(MouseButton::Left)
        });
        self::tools(&mut app).active = false;
        click(&mut app, Vec2::new(120.0, 70.0));
        assert_eq!(models::<Placed>(&mut app).len(), 2);
        assert!(models::<Preview>(&mut app).is_empty());
        assert_eq!(mark(&app), None);
    }

    #[test]
    fn a_click_removes_a_model() {
        let mut app = app();
        for x in [60.0, 90.0] {
            click(&mut app, Vec2::new(x, 70.0));
        }
        tools(&mut app).removes = true;
        click(&mut app, Vec2::new(75.0, 70.0));
        assert_eq!(mark(&app), None);
        assert_eq!(models::<Placed>(&mut app).len(), 2);
        assert!(models::<Preview>(&mut app).is_empty());

        at(&mut app, Vec2::new(90.5, 69.5), |_| {});
        assert!(mark(&app).unwrap().distance(Vec2::new(90.0, 70.0)) < 0.01);
        click(&mut app, Vec2::new(90.5, 69.5));
        let left = models::<Placed>(&mut app);
        assert_eq!(left.len(), 1);
        assert!(left[0].place.x < 61.0);

        // They are gone with the map that they were on.
        open_map(&mut app);
        assert!(models::<Placed>(&mut app).is_empty());
    }
}
