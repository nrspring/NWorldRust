//! Painting on the map with the mouse.

use bevy::{
    prelude::*,
    window::{CursorIcon, PrimaryWindow, SystemCursorIcon},
};

use crate::{
    brush::{Brush, Shape},
    by_hand,
    camera::Viewpoint,
    controls::{Pointer, control_viewpoint},
    deposit_tools::{DepositTool, DepositTools, deposit_at},
    ground::{GroundWork, PastGround},
    history::{Change, History},
    map::{
        Amount, Deposit, Depth, Form, Layer, MapChanged, MapOpened, Paint, Surface, Terrain,
        WorldMap,
    },
    picture::{self, color, color_of_coating, color_of_mineral},
    river_tools::{RiverTools, Tool},
    water::update_depths,
};

pub struct PaintPlugin;

impl Plugin for PaintPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Brush>()
            .init_resource::<Painting>()
            .init_resource::<Mark>()
            .add_systems(
                Update,
                (paint_strokes, mark_place)
                    .chain()
                    .after(control_viewpoint)
                    .before(update_depths)
                    .run_if(resource_exists::<WorldMap>),
            )
            .add_observer(clear_paint)
            // A stroke can't go on where it doesn't belong.
            .add_observer(|_: On<MapOpened>, mut painting: ResMut<Painting>| painting.0 = None);
    }
}

/// Removes all paint in a layer.
#[derive(Event)]
pub struct ClearPaint(pub Layer);

/// Everything painted between pressing the mouse button and letting go of it.
pub struct Stroke {
    /// Contains all pixels that have changed.
    area: URect,
    runs: Vec<Run>,
    /// The ground from before the stroke, if the stroke is about that.
    ground: Option<PastGround>,
}

/// Pixels next to each other that all had the same paint before a stroke.
struct Run {
    start: usize,
    length: u32,
    before: Paint,
}

impl Stroke {
    pub fn new(area: URect) -> Self {
        Self {
            area,
            runs: Vec::new(),
            ground: None,
        }
    }

    /// Starts a stroke in a layer. If that is the one that shapes the ground, it gets another
    /// shape after the stroke.
    pub fn start(area: URect, layer: Layer, work: &GroundWork, map: &WorldMap) -> Self {
        Self {
            ground: (layer == Layer::Form).then(|| PastGround::now(work, map)),
            ..Self::new(area)
        }
    }

    /// Paints a pixel and remembers what was there. Returns whether that changed anything.
    pub fn paint(&mut self, map: &mut WorldMap, index: usize, paint: Paint) -> bool {
        let before = map.paint_at(index);
        if before == paint {
            return false;
        }
        map.set_paint(index, paint);
        match self.runs.last_mut() {
            Some(run) if run.before == before && run.start + run.length as usize == index => {
                run.length += 1;
            }
            _ => self.runs.push(Run {
                start: index,
                length: 1,
                before,
            }),
        }
        true
    }

    /// Puts everything back as it was. Reverting what this returns paints the stroke again.
    pub fn revert(self, world: &mut World) -> Self {
        let area = self.area;
        let mut reverse = Self {
            ground: self.ground.is_some().then(|| {
                let (work, map) = (world.resource(), world.resource());
                PastGround::now(work, map)
            }),
            ..Self::new(area)
        };
        let mut map = world.resource_mut::<WorldMap>();
        for run in self.runs.iter().rev() {
            for index in run.start..run.start + run.length as usize {
                reverse.paint(&mut map, index, run.before);
            }
        }
        world.write_message(MapChanged { area });
        if let Some(ground) = self.ground {
            ground.bring_back(world);
        }
        reverse
    }
}

/// A stroke that isn't finished yet.
struct Ongoing {
    stroke: Stroke,
    /// Where the brush was in the last frame, unless the cursor was outside the window or in
    /// the sky.
    last: Option<Vec2>,
}

/// The stroke that the user is painting right now.
#[derive(Resource, Default)]
pub struct Painting(Option<Ongoing>);

impl Painting {
    pub fn is_busy(&self) -> bool {
        self.0.is_some()
    }
}

pub fn paint_strokes(
    brush: Res<Brush>,
    viewpoint: Res<Viewpoint>,
    pointer: Pointer,
    buttons: Res<ButtonInput<MouseButton>>,
    work: Res<GroundWork>,
    mut map: ResMut<WorldMap>,
    mut painting: ResMut<Painting>,
    mut history: ResMut<History>,
    mut changes: MessageWriter<MapChanged>,
) {
    if brush.active && buttons.just_pressed(MouseButton::Left) && pointer.is_on_map() {
        painting.0 = Some(Ongoing {
            stroke: Stroke::start(URect::EMPTY, brush.layer, &work, &map),
            last: None,
        });
    }
    let Some(mut ongoing) = painting.0.take() else {
        return;
    };

    let position = pointer
        .place(&viewpoint, &map)
        .map(|place| brush.snap(place.xz()));
    if let Some(position) = position
        && ongoing.last != Some(position)
    {
        let sweep = brush.sweep(ongoing.last.unwrap_or(position), position);
        let area = sweep.area(map.area());
        let mut changed = false;
        for y in area.min.y..area.max.y {
            for x in area.min.x..area.max.x {
                let index = map.index(x, y);
                let before = map.paint_at(index);
                let paint = brush.over(before);
                // Most pixels have been painted in an earlier frame, which is quick to check.
                if paint != before && brush.works_on(&map, index) && sweep.touches(x, y) {
                    changed |= ongoing.stroke.paint(&mut map, index, paint);
                }
            }
        }
        if changed {
            ongoing.stroke.area = ongoing.stroke.area.union(area);
            changes.write(MapChanged { area });
        }
    }
    ongoing.last = position;

    // Checked last, so a click that starts and ends within one frame still counts.
    if brush.active && buttons.pressed(MouseButton::Left) {
        painting.0 = Some(ongoing);
    } else if !ongoing.stroke.runs.is_empty() {
        history.record(Change::Paint(ongoing.stroke));
    }
}

fn clear_paint(
    clear: On<ClearPaint>,
    painting: Res<Painting>,
    work: Res<GroundWork>,
    mut map: ResMut<WorldMap>,
    mut history: ResMut<History>,
    mut changes: MessageWriter<MapChanged>,
) {
    let layer = clear.0;
    if painting.is_busy() || !map.is_painted(layer) {
        return;
    }
    let area = map.area();
    let mut stroke = Stroke::start(area, layer, &work, &map);
    for index in 0..map.index(0, area.max.y) {
        let paint = map.paint_at(index).without(layer);
        stroke.paint(&mut map, index, paint);
    }
    history.record(Change::Paint(stroke));
    changes.write(MapChanged { area });
}

/// Shows on the map what the left mouse button would change.
#[derive(Resource, Default, Clone, Copy, PartialEq)]
pub struct Mark(pub Option<Marked>);

#[derive(Clone, Copy, PartialEq)]
pub struct Marked {
    /// A map position.
    pub center: Vec2,
    /// How far it reaches from there, in map pixels.
    pub reach: f32,
    pub shape: Shape,
    /// The color of what it becomes, unless that is different everywhere.
    pub color: Option<picture::Color>,
}

impl Marked {
    fn brush(brush: &Brush, place: Vec2) -> Self {
        let terrain = match brush.layer {
            Layer::Surface => match brush.surface {
                Surface::Land => Some(Terrain::Lowland),
                Surface::Water => Some(Terrain::DeepWater),
                Surface::Generated => None,
            },
            Layer::Depth => match brush.depth {
                Depth::Shallow => Some(Terrain::ShallowWater),
                Depth::Deep => Some(Terrain::DeepWater),
                Depth::ByDistance => None,
            },
            Layer::Form => match brush.form {
                Form::Lowland => Some(Terrain::Lowland),
                Form::Hills | Form::Pass => Some(Terrain::Hills),
                Form::Mountains => Some(Terrain::Mountains),
                Form::Generated => None,
            },
            Layer::Cover => None,
        };
        let color = match brush.layer {
            Layer::Cover => color_of_coating(brush.coating),
            _ => terrain.map(color),
        };
        Self {
            center: brush.snap(place),
            reach: brush.width as f32 / 2.0,
            shape: brush.shape,
            color,
        }
    }

    fn river_tool(tools: &RiverTools, place: Vec2, map: &WorldMap) -> Self {
        // Large enough to be seen on a map of any size.
        let small = 0.006 * map.size().element_product().sqrt();
        let (reach, terrain) = match tools.tool {
            Tool::Spring => (small, Some(Terrain::FreshWater)),
            Tool::Lake => (tools.lake_width as f32 / 2.0, Some(Terrain::FreshWater)),
            Tool::Remove => (by_hand::reach(map.area().size()), None),
        };
        Self {
            center: place,
            reach,
            shape: Shape::Round,
            color: terrain.map(color),
        }
    }

    /// Shows where a new deposit would be, or which one would be removed.
    fn deposit_tool(
        tools: &DepositTools,
        place: Vec2,
        map: &WorldMap,
        removed: Option<Deposit>,
        scale: f32,
    ) -> Option<Self> {
        /// It is never smaller than this, in window pixels.
        const SMALLEST: f32 = 9.0;

        let mark = |center: Vec2, amount: Amount, color| Self {
            center,
            reach: amount.reach().max(SMALLEST / scale),
            shape: Shape::Round,
            color,
        };
        match tools.tool {
            DepositTool::Place(mineral) => {
                let last = map.size() - 1.0;
                let pixel = place.floor().clamp(Vec2::ZERO, last);
                let index = map.index(pixel.x as u32, pixel.y as u32);
                let color = map
                    .can_hold(mineral, index)
                    .then(|| color_of_mineral(mineral));
                Some(mark(pixel + 0.5, tools.amount, color))
            }
            DepositTool::Remove => removed.map(|it| mark(it.center(), it.amount, None)),
        }
    }
}

pub fn mark_place(
    (brush, tools, deposit_tools): (Res<Brush>, Res<RiverTools>, Res<DepositTools>),
    viewpoint: Res<Viewpoint>,
    painting: Res<Painting>,
    pointer: Pointer,
    map: Res<WorldMap>,
    mut mark: ResMut<Mark>,
    window: Single<(Entity, Option<&CursorIcon>), With<PrimaryWindow>>,
    mut commands: Commands,
) {
    let (window, icon) = *window;
    let is_active = brush.active || tools.active || deposit_tools.active;
    let is_used = is_active && pointer.is_on_map() || painting.is_busy();
    let place = if is_used {
        pointer.place(&viewpoint, &map).map(Vec3::xz)
    } else {
        None
    };
    mark.set_if_neq(Mark(place.and_then(|place| {
        if deposit_tools.active {
            let removed = pointer
                .position()
                .and_then(|it| deposit_at(&map, &viewpoint, it));
            Marked::deposit_tool(&deposit_tools, place, &map, removed, viewpoint.scale())
        } else if tools.active {
            Some(Marked::river_tool(&tools, place, &map))
        } else {
            Some(Marked::brush(&brush, place))
        }
    })));

    let wanted = if is_used {
        SystemCursorIcon::Crosshair
    } else {
        SystemCursorIcon::Default
    };
    if icon
        .and_then(CursorIcon::as_system)
        .copied()
        .unwrap_or_default()
        != wanted
    {
        commands.entity(window).insert(CursorIcon::from(wanted));
    }
}

#[cfg(test)]
mod tests {
    use bevy::ui::RelativeCursorPosition;

    use super::*;
    use crate::{
        history::{Direction, go},
        map::{LOWEST_LAND, Relief},
        testing::{self, create_map, settle},
        water::Water,
        widgets::CoversMap,
    };

    const SIZE: UVec2 = UVec2::new(200, 100);

    /// An app with an empty map, and a brush that is ready to paint a line of land that is
    /// one pixel wide.
    fn app() -> App {
        let mut app = testing::app();
        create_map(&mut app, SIZE);
        let mut brush = app.world_mut().resource_mut::<Brush>();
        brush.active = true;
        brush.width = 1;
        app.update();
        app
    }

    /// Runs one frame with the cursor over a map position, or outside the window.
    fn frame(app: &mut App, position: Option<Vec2>) {
        let cursor = position.map(|position| {
            let viewpoint = app.world().resource::<Viewpoint>();
            viewpoint.cursor_at(Vec3::new(position.x, 0.0, position.y))
        });
        let world = app.world_mut();
        world
            .query::<&mut Window>()
            .single_mut(world)
            .unwrap()
            .set_cursor_position(cursor);
        app.update();
        mouse(app).clear();
    }

    fn mouse(app: &mut App) -> Mut<'_, ButtonInput<MouseButton>> {
        app.world_mut().resource_mut()
    }

    /// Paints a line from one map position to the next.
    fn stroke(app: &mut App, positions: &[Vec2]) {
        mouse(app).press(MouseButton::Left);
        for &position in positions {
            frame(app, Some(position));
        }
        mouse(app).release(MouseButton::Left);
        frame(app, positions.last().copied());
    }

    fn row(y: f32, xs: &[f32]) -> Vec<Vec2> {
        xs.iter().map(|&x| Vec2::new(x, y + 0.5)).collect()
    }

    /// Makes water shallow up to exactly this distance from land.
    fn set_reach(app: &mut App, reach: u32) {
        *app.world_mut().resource_mut::<Water>() = Water {
            shallow_reach: reach,
            shallow_variability: 0.0,
        };
    }

    fn count(app: &App, wanted: Terrain) -> usize {
        let map = app.world().resource::<WorldMap>();
        let terrain = map.terrain(map.area());
        terrain.filter(|terrain| *terrain == wanted).count()
    }

    fn land(app: &App) -> usize {
        count(app, Terrain::Lowland)
    }

    fn shallow(app: &App) -> usize {
        count(app, Terrain::ShallowWater)
    }

    #[test]
    fn dragging_paints_and_moving_does_not() {
        let mut app = app();
        frame(&mut app, Some(Vec2::new(10.5, 10.5)));
        frame(&mut app, Some(Vec2::new(30.5, 10.5)));
        assert_eq!(land(&app), 0);

        stroke(&mut app, &row(20.0, &[50.5, 59.5, 69.5]));
        assert_eq!(land(&app), 20);
        // The button is up again.
        frame(&mut app, Some(Vec2::new(90.5, 20.5)));
        assert_eq!(land(&app), 20);

        app.world_mut().resource_mut::<Brush>().surface = Surface::Water;
        stroke(&mut app, &row(20.0, &[55.5, 64.5]));
        assert_eq!(land(&app), 10);
    }

    #[test]
    fn a_quick_click_paints_a_dot() {
        let mut app = app();
        mouse(&mut app).press(MouseButton::Left);
        mouse(&mut app).release(MouseButton::Left);
        frame(&mut app, Some(Vec2::new(10.5, 10.5)));
        assert_eq!(land(&app), 1);
    }

    #[test]
    fn a_stroke_that_leaves_the_window_does_not_jump_to_where_it_comes_back() {
        let mut app = app();
        mouse(&mut app).press(MouseButton::Left);
        frame(&mut app, Some(Vec2::new(10.5, 10.5)));
        frame(&mut app, None);
        frame(&mut app, Some(Vec2::new(60.5, 10.5)));
        assert_eq!(land(&app), 2);
    }

    #[test]
    fn nothing_is_painted_under_the_menu_or_with_another_tool() {
        let mut app = app();
        app.world_mut().resource_mut::<Brush>().active = false;
        stroke(&mut app, &row(20.0, &[50.5, 60.5]));
        assert_eq!(land(&app), 0);

        app.world_mut().resource_mut::<Brush>().active = true;
        let world = app.world_mut();
        world
            .query_filtered::<&mut RelativeCursorPosition, With<CoversMap>>()
            .single_mut(world)
            .unwrap()
            .cursor_over = true;
        stroke(&mut app, &row(20.0, &[50.5, 60.5]));
        assert_eq!(land(&app), 0);
    }

    #[test]
    fn strokes_can_be_undone_and_redone() {
        let mut app = app();
        stroke(&mut app, &row(20.0, &[50.5, 59.5]));
        stroke(&mut app, &row(30.0, &[50.5, 54.5]));
        app.world_mut().resource_mut::<Brush>().surface = Surface::Water;
        // Crosses land and empty sea.
        stroke(&mut app, &row(20.0, &[40.5, 53.5]));
        assert_eq!(land(&app), 11);

        let mut seen = Vec::new();
        let directions = [Direction::Undo; 4].into_iter().chain([Direction::Redo; 4]);
        for direction in directions {
            go(app.world_mut(), direction);
            seen.push(land(&app));
        }
        assert_eq!(seen, [15, 10, 0, 0, 10, 15, 11, 11]);

        // Painting something new leaves nothing to redo.
        go(app.world_mut(), Direction::Undo);
        stroke(&mut app, &row(30.0, &[50.5, 51.5]));
        assert!(!app.world().resource::<History>().can_go(Direction::Redo));
    }

    #[test]
    fn nothing_is_undone_in_the_middle_of_a_stroke() {
        let mut app = app();
        stroke(&mut app, &row(20.0, &[50.5, 59.5]));
        mouse(&mut app).press(MouseButton::Left);
        frame(&mut app, Some(Vec2::new(10.5, 10.5)));
        go(app.world_mut(), Direction::Undo);
        assert_eq!(land(&app), 11);
    }

    #[test]
    fn clearing_brings_the_generated_land_back_and_can_be_undone() {
        let mut app = app();
        let mut map = app.world_mut().resource_mut::<WorldMap>();
        let pixels = map.index(0, SIZE.y);
        map.set_land(vec![true; pixels], Relief::flat(pixels));
        app.world_mut().resource_mut::<Brush>().surface = Surface::Water;
        stroke(&mut app, &row(20.0, &[50.5, 59.5]));
        assert_eq!(land(&app), pixels - 10);

        app.world_mut().trigger(ClearPaint(Layer::Surface));
        assert_eq!(land(&app), pixels);
        go(app.world_mut(), Direction::Undo);
        assert_eq!(land(&app), pixels - 10);
    }

    #[test]
    fn restoring_removes_paint() {
        let mut app = app();
        stroke(&mut app, &row(20.0, &[50.5, 59.5]));
        app.world_mut().resource_mut::<Brush>().surface = Surface::Generated;
        stroke(&mut app, &row(20.0, &[50.5, 54.5]));
        assert_eq!(land(&app), 5);
    }

    #[test]
    fn the_depth_brush_leaves_land_alone() {
        let mut app = app();
        stroke(&mut app, &row(20.0, &[50.5, 59.5]));
        set_reach(&mut app, 0);
        app.world_mut().resource_mut::<Brush>().layer = Layer::Depth;
        stroke(&mut app, &row(20.0, &[40.5, 69.5]));
        assert_eq!((land(&app), shallow(&app)), (10, 20));

        // The land didn't get any depth that would come to light later.
        app.world_mut().trigger(ClearPaint(Layer::Surface));
        app.update();
        assert_eq!((land(&app), shallow(&app)), (0, 20));
        go(app.world_mut(), Direction::Undo);
        app.update();

        app.world_mut().resource_mut::<Brush>().depth = Depth::ByDistance;
        stroke(&mut app, &row(20.0, &[40.5, 44.5]));
        assert_eq!((land(&app), shallow(&app)), (10, 15));
        app.world_mut().trigger(ClearPaint(Layer::Depth));
        assert_eq!((land(&app), shallow(&app)), (10, 0));
        go(app.world_mut(), Direction::Undo);
        assert_eq!((land(&app), shallow(&app)), (10, 15));
    }

    #[test]
    fn the_brush_for_the_ground_works_on_land_and_passes_need_mountains() {
        let mut app = app();
        stroke(&mut app, &row(20.0, &[50.5, 59.5]));
        app.world_mut().resource_mut::<Brush>().layer = Layer::Form;
        stroke(&mut app, &row(20.0, &[40.5, 54.5]));
        settle(&mut app);
        assert_eq!((count(&app, Terrain::Mountains), land(&app)), (5, 5));

        app.world_mut().resource_mut::<Brush>().form = Form::Pass;
        stroke(&mut app, &row(20.0, &[53.5, 69.5]));
        settle(&mut app);
        assert_eq!((count(&app, Terrain::Mountains), land(&app)), (3, 7));
        // Neither the sea nor the lowlands remember any of it.
        let map = app.world().resource::<WorldMap>();
        let has_form = |paint: &&Paint| paint.has(Layer::Form);
        assert_eq!(map.paint().iter().filter(has_form).count(), 5);

        app.world_mut().trigger(ClearPaint(Layer::Form));
        settle(&mut app);
        assert_eq!(land(&app), 10);
        go(app.world_mut(), Direction::Undo);
        assert_eq!(count(&app, Terrain::Mountains), 3);
    }

    #[test]
    fn the_ground_waits_for_the_end_of_a_stroke() {
        let mut app = app();
        app.world_mut().resource_mut::<Brush>().width = 40;
        stroke(&mut app, &row(50.0, &[60.5, 140.5]));
        let highest = |app: &App| {
            let map = app.world().resource::<WorldMap>();
            *map.elevations().iter().max().unwrap()
        };
        app.world_mut().resource_mut::<Brush>().layer = Layer::Form;
        mouse(&mut app).press(MouseButton::Left);
        for x in 80..120 {
            frame(&mut app, Some(Vec2::new(x as f32, 50.0)));
        }
        settle(&mut app);
        // It already looks like mountains.
        assert!(count(&app, Terrain::Mountains) > 1000);
        assert_eq!(highest(&app), LOWEST_LAND);
        mouse(&mut app).release(MouseButton::Left);
        settle(&mut app);
        assert!(highest(&app) > 100);
        go(app.world_mut(), Direction::Undo);
        assert_eq!(highest(&app), LOWEST_LAND);
        assert_eq!(count(&app, Terrain::Mountains), 0);
    }

    #[test]
    fn shallow_water_follows_the_land_while_painting() {
        let mut app = app();
        set_reach(&mut app, 1);
        mouse(&mut app).press(MouseButton::Left);
        frame(&mut app, Some(Vec2::new(50.5, 20.5)));
        assert_eq!((land(&app), shallow(&app)), (1, 4));
        frame(&mut app, Some(Vec2::new(51.5, 20.5)));
        assert_eq!((land(&app), shallow(&app)), (2, 6));
        mouse(&mut app).release(MouseButton::Left);
        app.update();

        go(app.world_mut(), Direction::Undo);
        app.update();
        assert_eq!((land(&app), shallow(&app)), (0, 0));
    }

    #[test]
    fn a_stroke_ends_when_another_map_is_opened() {
        let mut app = app();
        mouse(&mut app).press(MouseButton::Left);
        frame(&mut app, Some(Vec2::new(10.5, 10.5)));
        assert_eq!(land(&app), 1);

        create_map(&mut app, SIZE / 2 + 20);
        frame(&mut app, Some(Vec2::new(30.5, 10.5)));
        assert_eq!(land(&app), 0);
    }

    #[test]
    fn every_change_is_reported_with_its_area() {
        let mut app = app();
        set_reach(&mut app, 3);
        app.update();
        app.world_mut()
            .resource_mut::<Messages<MapChanged>>()
            .clear();
        stroke(&mut app, &row(20.0, &[50.5, 59.5]));
        go(app.world_mut(), Direction::Undo);

        let changes = app.world().resource::<Messages<MapChanged>>();
        let areas: Vec<URect> = changes
            .iter_current_update_messages()
            .map(|change| change.area)
            .collect();
        // The undone stroke covers everything that was painted since the button went down.
        assert_eq!(areas.last(), Some(&URect::new(50, 20, 60, 21)));

        // The water around it changes too, as far as it was shallow.
        app.world_mut()
            .resource_mut::<Messages<MapChanged>>()
            .clear();
        app.update();
        let changes = app.world().resource::<Messages<MapChanged>>();
        let areas: Vec<URect> = changes
            .iter_current_update_messages()
            .map(|change| change.area)
            .collect();
        assert_eq!(areas, [URect::new(47, 17, 63, 24)]);
    }
}
