//! Moving around on the map.
//!
//! With the mouse: scroll to zoom, drag to pan, hold the middle button to look around, click or
//! drag on the minimap to jump. While the left button does something else, such as painting, only
//! the right one pans.
//!
//! With the keyboard: W, A, S, D or the arrow keys to fly, faster with Shift, Q and E to turn,
//! T to tilt the view or to look straight down, N to face north. `markers.rs` and
//! `region_view.rs` have one more each.

use bevy::{
    ecs::system::SystemParam,
    input::mouse::{AccumulatedMouseScroll, MouseScrollPixelsPerLine},
    input_focus::InputFocus,
    prelude::*,
    ui::RelativeCursorPosition,
    window::PrimaryWindow,
};

use crate::{
    Step,
    camera::{Covered, Outlook, Viewpoint},
    map::WorldMap,
    minimap::Minimap,
    sight::meet,
    widgets::{CoversMap, Footer, GAP, Header, MUTED, Modal, PAPER, bar_height, row, text},
};

/// What the user can do, as `explain_controls` says it.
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

/// How much one notch of the mouse wheel zooms.
const ZOOM_PER_NOTCH: f32 = 1.2;

/// How fast the keys move the view, in views per second, and how much faster with Shift.
const FLIGHT: f32 = 0.7;
const FAST: f32 = 2.5;

/// How fast the keys turn the view, in radians per second.
const TURN: f32 = 1.5;

/// How far looking around turns the view, in radians per window pixel.
const TURN_PER_PIXEL: f32 = 0.005;

/// A frame never counts as longer than this, in seconds, so that nothing jumps after a pause.
const LONGEST_FRAME: f32 = 0.1;

/// Tells the user in a panel how to move around.
pub fn explain_controls(panel: &mut ChildSpawnerCommands) {
    for (input, effect) in CONTROLS {
        panel.spawn(row(21.0)).with_children(|row| {
            row.spawn(text(input, 13.0, PAPER));
            row.spawn(text(effect, 13.0, MUTED));
        });
    }
}

pub struct ControlsPlugin;

impl Plugin for ControlsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Outlook>()
            .init_resource::<LeftButton>()
            .init_resource::<InputFocus>()
            .add_systems(
                Update,
                (
                    choose_outlook,
                    control_viewpoint.run_if(resource_exists::<WorldMap>),
                )
                    .chain()
                    .in_set(Step::Navigate)
                    .run_if(resource_exists::<Viewpoint>),
            );
    }
}

/// What the left mouse button is for on the map. The program sets this before `Step::Navigate`.
#[derive(Resource, Default)]
pub struct LeftButton {
    /// Whether it does something else than moving the map, such as painting.
    pub is_taken: bool,
}

/// The mouse cursor and what is under it.
#[derive(SystemParam)]
pub struct Pointer<'w, 's> {
    window: Single<'w, 's, &'static Window, With<PrimaryWindow>>,
    minimap: Single<'w, 's, (&'static RelativeCursorPosition, &'static Node), With<Minimap>>,
    menus: Query<'w, 's, (&'static RelativeCursorPosition, &'static Node), With<CoversMap>>,
    header: Query<'w, 's, &'static Node, With<Header>>,
    footer: Query<'w, 's, &'static Node, With<Footer>>,
}

impl Pointer<'_, '_> {
    /// Where the cursor is in the window, if it is there at all.
    pub fn position(&self) -> Option<Vec2> {
        self.window.cursor_position()
    }

    pub fn window_size(&self) -> Vec2 {
        self.window.size()
    }

    /// Whether there is nothing between the cursor and the map, or the space around the map.
    pub fn is_on_map(&self) -> bool {
        self.position().is_some() && !self.is_on_menu() && !self.minimap.0.cursor_over()
    }

    /// The place on the ground that is seen under the cursor. There is none in the sky.
    pub fn place(&self, viewpoint: &Viewpoint, map: &WorldMap) -> Option<Vec3> {
        meet(map, viewpoint.sight(self.position()?))
    }

    /// The map pixel there, or the nearest one if that is outside of the map.
    pub fn pixel(&self, viewpoint: &Viewpoint, map: &WorldMap) -> Option<UVec2> {
        let place = self.place(viewpoint, map)?;
        let pixel = place.xz().max(Vec2::ZERO).as_uvec2();
        Some(pixel.min(map.area().max - 1))
    }

    fn is_on_minimap(&self) -> bool {
        self.minimap.0.cursor_over() && !self.is_on_menu()
    }

    fn is_on_menu(&self) -> bool {
        // A menu that closes under the cursor would otherwise count from then on.
        self.menus
            .iter()
            .any(|(menu, node)| menu.cursor_over() && node.display != Display::None)
    }

    /// What the map has to stay clear of. An open menu, the header and the footer always count,
    /// but the minimap only does while it is in the way of the left button.
    fn covered(&self, left_button: &LeftButton) -> Covered {
        // With space on both sides. The row of menu buttons has no width of its own, and is
        // small enough not to matter.
        let reach = |node: &Node| match node.width {
            Val::Px(width) if node.display != Display::None => GAP + width + GAP,
            _ => 0.0,
        };
        Covered {
            left: self
                .menus
                .iter()
                .map(|(_, node)| reach(node))
                .fold(0.0, f32::max),
            right: if left_button.is_taken {
                reach(self.minimap.1)
            } else {
                0.0
            },
            top: self.header.iter().map(bar_height).sum(),
            bottom: self.footer.iter().map(bar_height).sum(),
        }
    }
}

/// Moving the mouse by less than this many window pixels while the button is down is still a
/// click. Otherwise it moves the map.
const STEADY: f32 = 5.0;

/// Clicks on the map with the left mouse button.
#[derive(SystemParam)]
pub struct Clicks<'w, 's> {
    pointer: Pointer<'w, 's>,
    buttons: Res<'w, ButtonInput<MouseButton>>,
    /// Where the button went down in the window, as long as it could be a click.
    pressed: Local<'s, Option<Vec2>>,
}

impl Clicks<'_, '_> {
    /// Where the cursor is, if this is the end of a click. Has to be called in every frame, with
    /// whether anyone is waiting for clicks.
    pub fn next(&mut self, is_wanted: bool) -> Option<Vec2> {
        let position = self.pointer.position();
        if self.buttons.just_pressed(MouseButton::Left) {
            *self.pressed = position.filter(|_| self.pointer.is_on_map());
        }
        let is_steady =
            |start: &Vec2| position.is_some_and(|position| position.distance(*start) < STEADY);
        *self.pressed = self.pressed.filter(|start| is_wanted && is_steady(start));
        if self.buttons.pressed(MouseButton::Left) {
            return None;
        }
        self.pressed.take().and(position)
    }

    /// The map pixel under the cursor.
    pub fn pixel(&self, viewpoint: &Viewpoint, map: &WorldMap) -> Option<UVec2> {
        self.pointer.pixel(viewpoint, map)
    }
}

/// The keys that move the view.
#[derive(SystemParam)]
pub struct Keys<'w, 's> {
    keys: Res<'w, ButtonInput<KeyCode>>,
    focus: Res<'w, InputFocus>,
    questions: Query<'w, 's, (), With<Modal>>,
}

impl Keys<'_, '_> {
    /// Whether the keys are for the view, and not for a shortcut or a question.
    fn work(&self) -> bool {
        let others = [
            KeyCode::ControlLeft,
            KeyCode::ControlRight,
            KeyCode::AltLeft,
            KeyCode::AltRight,
            KeyCode::SuperLeft,
            KeyCode::SuperRight,
        ];
        !self.keys.any_pressed(others) && self.questions.is_empty()
    }

    pub fn just_pressed(&self, key: KeyCode) -> bool {
        self.work() && self.keys.just_pressed(key)
    }

    /// 1 while the first key is down, -1 while the second one is, and 0 otherwise. The arrow
    /// keys are for sliders and fields while one of those has the focus.
    fn axis(&self, more: [KeyCode; 2], less: [KeyCode; 2]) -> f32 {
        let is_down = |[letter, arrow]: [KeyCode; 2]| {
            self.keys.pressed(letter) || self.focus.get().is_none() && self.keys.pressed(arrow)
        };
        if !self.work() {
            return 0.0;
        }
        f32::from(i8::from(is_down(more)) - i8::from(is_down(less)))
    }

    /// Where the user wants to fly, to the right and forward, in views per second.
    fn flight(&self) -> Vec2 {
        let direction = Vec2::new(
            self.axis(
                [KeyCode::KeyD, KeyCode::ArrowRight],
                [KeyCode::KeyA, KeyCode::ArrowLeft],
            ),
            self.axis(
                [KeyCode::KeyW, KeyCode::ArrowUp],
                [KeyCode::KeyS, KeyCode::ArrowDown],
            ),
        );
        let shift = [KeyCode::ShiftLeft, KeyCode::ShiftRight];
        let speed = if self.keys.any_pressed(shift) {
            FLIGHT * FAST
        } else {
            FLIGHT
        };
        direction.normalize_or_zero() * speed
    }

    /// How fast the user wants to turn clockwise, in radians per second.
    fn turning(&self) -> f32 {
        TURN * self.axis([KeyCode::KeyE; 2], [KeyCode::KeyQ; 2])
    }
}

/// Switches between a view that tilts and one from straight above. Both start with north at
/// the top.
fn choose_outlook(keys: Keys, mut outlook: ResMut<Outlook>, mut viewpoint: ResMut<Viewpoint>) {
    if keys.just_pressed(KeyCode::KeyT) {
        outlook.tilts = !outlook.tilts;
    }
    if outlook.is_changed() && !outlook.is_added() || keys.just_pressed(KeyCode::KeyN) {
        viewpoint.settle();
    }
}

/// What a mouse button is doing for as long as it is down.
#[derive(Clone, Copy)]
pub enum Grab {
    /// Holding on to the place that was under the cursor when the button went down.
    Map(Vec3),
    /// Looking around. The cursor was here in the last frame.
    Look(Vec2),
    Minimap,
}

pub(crate) fn control_viewpoint(
    pointer: Pointer,
    keys: Keys,
    left_button: Res<LeftButton>,
    buttons: Res<ButtonInput<MouseButton>>,
    scroll: Res<AccumulatedMouseScroll>,
    pixels_per_line: Res<MouseScrollPixelsPerLine>,
    time: Res<Time>,
    outlook: Res<Outlook>,
    map: Res<WorldMap>,
    mut viewpoint: ResMut<Viewpoint>,
    mut held: Local<Option<(MouseButton, Grab)>>,
) {
    let size = pointer.window.size();
    if size.min_element() <= 0.0 {
        // The window is minimized.
        return;
    }
    viewpoint.resize(size, pointer.covered(&left_button));
    let seconds = time.delta_secs().min(LONGEST_FRAME);
    let turning = keys.turning();
    if turning != 0.0 {
        viewpoint.turn(turning * seconds, 0.0);
    }

    let cursor = pointer.position();
    let cursor_on_map = cursor.filter(|_| pointer.is_on_map());
    let hold = |viewpoint: &Viewpoint, cursor: Vec2| {
        viewpoint.hold(cursor, meet(&map, viewpoint.sight(cursor)))
    };
    let notches = scroll.to_lines(&pixels_per_line).delta.y;
    if notches != 0.0 && !pointer.is_on_menu() {
        let target = cursor_on_map.unwrap_or(size / 2.0);
        let place = hold(&viewpoint, target);
        viewpoint.zoom_by(ZOOM_PER_NOTCH.powf(notches), place, target);
    }

    for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
        let is_taken = left_button.is_taken && button == MouseButton::Left;
        if is_taken && cursor_on_map.is_some() || !buttons.just_pressed(button) {
            continue;
        }
        let grab = if let Some(cursor) = cursor_on_map {
            Some(if button == MouseButton::Middle {
                Grab::Look(cursor)
            } else {
                Grab::Map(hold(&viewpoint, cursor))
            })
        } else if pointer.is_on_minimap() {
            Some(Grab::Minimap)
        } else {
            None
        };
        *held = grab.map(|grab| (button, grab));
    }

    if let Some((_, Grab::Look(last))) = &mut *held
        && let Some(cursor) = cursor
    {
        let turn = (cursor - *last) * TURN_PER_PIXEL;
        *last = cursor;
        if turn != Vec2::ZERO {
            viewpoint.turn(turn.x, -turn.y);
        }
    }
    viewpoint.advance(seconds, keys.flight(), &outlook, &map);
    match *held {
        Some((_, Grab::Map(place))) => {
            if let Some(cursor) = cursor {
                viewpoint.drag_to(place, cursor);
            }
        }
        Some((_, Grab::Minimap)) => {
            // Runs from -0.5 to 0.5 across the minimap.
            if let Some(offset) = pointer.minimap.0.normalized {
                let position = (offset + 0.5) * viewpoint.map();
                viewpoint.look_at(position);
            }
        }
        Some((_, Grab::Look(_))) | None => {}
    }
    if held.is_some() || keys.flight() != Vec2::ZERO {
        viewpoint.stop_flying();
    }
    // Checked last, so a click that starts and ends within one frame still counts.
    if held.is_some_and(|(button, _)| !buttons.pressed(button)) {
        *held = None;
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::{
        camera::Shot,
        widgets::{footer, header},
    };

    const MAP: Vec2 = Vec2::new(1024.0, 768.0);

    /// Close enough to the map that it can be moved in every direction.
    fn zoomed_in() -> Viewpoint {
        let mut viewpoint = Viewpoint::new(MAP, MAP);
        let middle = viewpoint.hold(MAP / 2.0, None);
        viewpoint.zoom_by(4.0, middle, MAP / 2.0);
        viewpoint.finish(&Outlook { tilts: false }, &WorldMap::new(1024, 768));
        viewpoint
    }

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Time>()
            .init_resource::<AccumulatedMouseScroll>()
            .init_resource::<MouseScrollPixelsPerLine>()
            .insert_resource(zoomed_in())
            .insert_resource(WorldMap::new(1024, 768))
            .insert_resource(Outlook { tilts: false })
            .add_plugins(ControlsPlugin);
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        app.world_mut()
            .spawn((Minimap, RelativeCursorPosition::default(), Node::default()));
        app.world_mut().spawn((CoversMap, Node::default()));
        app.update();
        app
    }

    /// Runs one frame with the cursor somewhere in the window, and over the minimap if given.
    fn frame(app: &mut App, cursor: Vec2, minimap: Option<Vec2>) {
        let world = app.world_mut();
        world
            .query::<&mut Window>()
            .single_mut(world)
            .unwrap()
            .set_cursor_position(Some(cursor));
        *world
            .query_filtered::<&mut RelativeCursorPosition, With<Minimap>>()
            .single_mut(world)
            .unwrap() = RelativeCursorPosition {
            cursor_over: minimap.is_some(),
            normalized: minimap,
        };
        let mut time = app.world_mut().resource_mut::<Time>();
        time.advance_by(Duration::from_millis(16));
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .clear();
        app.insert_resource(AccumulatedMouseScroll::default());
    }

    fn mouse(app: &mut App) -> Mut<'_, ButtonInput<MouseButton>> {
        app.world_mut().resource_mut()
    }

    fn center(app: &App) -> Vec2 {
        app.world().resource::<Viewpoint>().center()
    }

    #[test]
    fn dragging_pans_only_while_the_button_is_held() {
        let mut app = app();
        let start = center(&app);

        frame(&mut app, Vec2::new(600.0, 300.0), None);
        assert_eq!(center(&app), start);

        mouse(&mut app).press(MouseButton::Left);
        frame(&mut app, Vec2::new(600.0, 300.0), None);
        frame(&mut app, Vec2::new(500.0, 340.0), None);
        let panned = center(&app);
        assert!(panned.x > start.x && panned.y < start.y);

        mouse(&mut app).release(MouseButton::Left);
        frame(&mut app, Vec2::new(500.0, 340.0), None);
        frame(&mut app, Vec2::new(100.0, 100.0), None);
        assert!(center(&app).distance(panned) < 0.01);
    }

    #[test]
    fn only_the_right_button_pans_while_the_left_one_is_taken() {
        let mut app = app();
        app.insert_resource(LeftButton { is_taken: true });
        let start = center(&app);
        for (button, pans) in [
            (MouseButton::Left, false),
            (MouseButton::Right, true),
            (MouseButton::Middle, false),
        ] {
            app.insert_resource(zoomed_in());
            mouse(&mut app).press(button);
            frame(&mut app, Vec2::new(600.0, 300.0), None);
            frame(&mut app, Vec2::new(500.0, 340.0), None);
            mouse(&mut app).release(button);
            frame(&mut app, Vec2::new(500.0, 340.0), None);
            assert_eq!(center(&app) != start, pans, "{button:?}");
        }
    }

    #[test]
    fn only_an_open_menu_gives_the_map_room_to_move_aside() {
        let mut app = app();
        let world = app.world_mut();
        let menu = world
            .query_filtered::<Entity, With<CoversMap>>()
            .single(world)
            .unwrap();
        let mut left_edge = |display: Display| {
            app.world_mut().entity_mut(menu).insert(Node {
                display,
                width: px(300),
                ..default()
            });
            frame(&mut app, Vec2::new(500.0, 300.0), None);
            let mut viewpoint = app.world_mut().resource_mut::<Viewpoint>();
            viewpoint.look_at(Vec2::ZERO);
            viewpoint.cursor_at(Vec3::ZERO).x
        };
        assert!((left_edge(Display::Flex) - 300.0 - 2.0 * GAP).abs() < 0.1);
        assert!(left_edge(Display::None) < 20.0);
    }

    #[test]
    fn the_whole_map_is_between_the_header_and_the_footer() {
        let mut app = app();
        // Where the first and the last row of the map can get to.
        let edges = |app: &mut App| {
            frame(app, Vec2::new(500.0, 300.0), None);
            let mut viewpoint = app.world_mut().resource_mut::<Viewpoint>();
            [Vec2::ZERO, MAP].map(|corner| {
                viewpoint.look_at(corner);
                viewpoint.cursor_at(Vec3::new(corner.x, 0.0, corner.y)).y
            })
        };
        let before = edges(&mut app);
        app.world_mut().spawn(footer(30.0));
        app.world_mut().spawn(header(40.0));
        let after = edges(&mut app);
        assert!((after[0] - before[0] - 40.0).abs() < 2.5, "{after:?}");
        assert!((before[1] - after[1] - 30.0).abs() < 2.5, "{after:?}");
    }

    #[test]
    fn the_user_can_end_a_flight() {
        let mut app = app();
        let start = center(&app);
        let goal = Shot {
            center: MAP / 4.0,
            height: 100.0,
        };
        let wait = |app: &mut App, frames: usize| {
            for _ in 0..frames {
                app.world_mut()
                    .resource_mut::<Time>()
                    .advance_by(Duration::from_millis(16));
                frame(app, Vec2::new(500.0, 300.0), None);
            }
        };
        app.world_mut().resource_mut::<Viewpoint>().fly_to(goal);
        wait(&mut app, 40);
        let halfway = center(&app);
        assert!(halfway.distance(start) > 1.0 && halfway.distance(goal.center) > 1.0);
        mouse(&mut app).press(MouseButton::Left);
        wait(&mut app, 1);
        let held = center(&app);
        mouse(&mut app).release(MouseButton::Left);
        wait(&mut app, 200);
        assert!(center(&app).distance(held) < 0.01);

        // If nobody does, it gets there.
        app.world_mut().resource_mut::<Viewpoint>().fly_to(goal);
        wait(&mut app, 200);
        assert!(center(&app).distance(goal.center) < 0.01);
    }

    #[test]
    fn a_quick_click_on_the_minimap_moves_the_view() {
        let mut app = app();
        mouse(&mut app).press(MouseButton::Left);
        mouse(&mut app).release(MouseButton::Left);
        frame(
            &mut app,
            Vec2::new(1100.0, 600.0),
            Some(Vec2::new(-0.25, 0.25)),
        );
        assert!(center(&app).distance(MAP * Vec2::new(0.25, 0.75)) < 0.01);
    }

    #[test]
    fn using_the_menu_leaves_the_map_alone() {
        let mut app = app();
        let visible = |app: &App| app.world().resource::<Viewpoint>().outline();
        frame(&mut app, Vec2::new(100.0, 100.0), None);
        let before = visible(&app);

        let world = app.world_mut();
        world
            .query_filtered::<&mut RelativeCursorPosition, With<CoversMap>>()
            .single_mut(world)
            .unwrap()
            .cursor_over = true;
        app.insert_resource(AccumulatedMouseScroll {
            delta: Vec2::Y,
            ..default()
        });
        mouse(&mut app).press(MouseButton::Left);
        frame(&mut app, Vec2::new(100.0, 100.0), None);
        frame(&mut app, Vec2::new(300.0, 200.0), None);

        assert_eq!(visible(&app), before);
    }

    #[test]
    fn scrolling_up_zooms_in() {
        let mut app = app();
        let scale = |app: &App| app.world().resource::<Viewpoint>().scale();
        let before = scale(&app);
        app.insert_resource(AccumulatedMouseScroll {
            delta: Vec2::Y,
            ..default()
        });
        for _ in 0..60 {
            frame(&mut app, Vec2::new(600.0, 300.0), None);
        }
        assert!((scale(&app) / before - ZOOM_PER_NOTCH).abs() < 0.001);
    }

    #[test]
    fn the_middle_button_looks_around() {
        let mut app = app();
        let direction = |app: &App| {
            let viewpoint = app.world().resource::<Viewpoint>();
            viewpoint.sight(Vec2::new(640.0, 360.0)).direction
        };
        mouse(&mut app).press(MouseButton::Middle);
        frame(&mut app, Vec2::new(600.0, 300.0), None);
        assert!(direction(&app).distance(Vec3::NEG_Y) < 1e-3);
        frame(&mut app, Vec2::new(700.0, 200.0), None);
        // Up in the window is the north, and so is where a tilted view goes.
        assert!(direction(&app).z < -0.3 && direction(&app).x > 0.1);
    }

    #[test]
    fn keys_fly_and_turn_unless_they_are_for_something_else() {
        let mut app = app();
        let mut moves = |keys: &[KeyCode], focus: Option<Entity>| {
            app.insert_resource(zoomed_in());
            app.insert_resource(InputFocus::default());
            if let Some(focus) = focus {
                app.insert_resource(InputFocus::from_entity(focus));
            }
            let mut input = ButtonInput::<KeyCode>::default();
            for &key in keys {
                input.press(key);
            }
            app.insert_resource(input);
            for _ in 0..30 {
                frame(&mut app, Vec2::new(600.0, 300.0), None);
            }
            let moved = center(&app) - MAP / 2.0;
            let shift = app.world().resource::<Viewpoint>().sight(MAP).direction;
            (moved, shift)
        };
        let (still, straight) = moves(&[], None);
        assert!(still.length() < 0.01);

        let (north, _) = moves(&[KeyCode::KeyW], None);
        assert!(north.y < -10.0 && north.x.abs() < 0.01);
        let (fast, _) = moves(&[KeyCode::KeyW, KeyCode::ShiftLeft], None);
        assert!(fast.y < 2.0 * north.y);
        let (east, _) = moves(&[KeyCode::ArrowRight], None);
        assert!(east.x > 10.0 && east.y.abs() < 0.01);
        let (_, turned) = moves(&[KeyCode::KeyE], None);
        assert!(turned.distance(straight) > 0.05);

        // Ctrl+S saves, and arrow keys move the slider that was used last.
        assert_eq!(moves(&[KeyCode::KeyS, KeyCode::ControlLeft], None).0, still);
        let slider = Some(Entity::PLACEHOLDER);
        assert_eq!(moves(&[KeyCode::ArrowRight], slider).0, still);
        assert!(moves(&[KeyCode::KeyD], slider).0.x > 10.0);
    }

    #[test]
    fn t_and_n_change_the_outlook() {
        let mut app = app();
        let press = |app: &mut App, key: KeyCode| {
            let mut input = ButtonInput::<KeyCode>::default();
            input.press(key);
            app.insert_resource(input);
            frame(app, Vec2::new(600.0, 300.0), None);
            app.insert_resource(ButtonInput::<KeyCode>::default());
            for _ in 0..200 {
                frame(app, Vec2::new(600.0, 300.0), None);
            }
            let viewpoint = app.world().resource::<Viewpoint>();
            (viewpoint.tilt(), viewpoint.sight(Vec2::ZERO).direction)
        };
        let (tilt, _) = press(&mut app, KeyCode::KeyT);
        assert!(tilt > 0.1);
        let (tilt, straight) = press(&mut app, KeyCode::KeyT);
        assert!(tilt < 1e-3);

        app.world_mut().resource_mut::<Viewpoint>().turn(1.0, 0.0);
        let (_, direction) = press(&mut app, KeyCode::KeyN);
        assert!(direction.distance(straight) < 0.01);
    }
}
