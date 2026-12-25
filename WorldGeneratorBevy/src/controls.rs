//! Mouse controls: scroll to zoom, drag to pan, click or drag on the minimap to jump.
//! While the user is painting, only the right and middle buttons pan.

use bevy::{
    ecs::system::SystemParam,
    input::mouse::{AccumulatedMouseScroll, MouseScrollPixelsPerLine},
    prelude::*,
    ui::RelativeCursorPosition,
    window::PrimaryWindow,
};

use crate::{
    brush::Brush,
    camera::{Covered, Viewpoint},
    minimap::Minimap,
    widgets::{CoversMap, GAP},
};

/// How much one notch of the mouse wheel zooms.
const ZOOM_PER_NOTCH: f32 = 1.2;

pub struct ControlsPlugin;

impl Plugin for ControlsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            control_viewpoint.run_if(resource_exists::<Viewpoint>),
        );
    }
}

/// The mouse cursor and what is under it.
#[derive(SystemParam)]
pub struct Pointer<'w, 's> {
    window: Single<'w, 's, &'static Window, With<PrimaryWindow>>,
    minimap: Single<'w, 's, (&'static RelativeCursorPosition, &'static Node), With<Minimap>>,
    menus: Query<'w, 's, (&'static RelativeCursorPosition, &'static Node), With<CoversMap>>,
}

impl Pointer<'_, '_> {
    /// Where the cursor is in the window, if it is there at all.
    pub fn position(&self) -> Option<Vec2> {
        self.window.cursor_position()
    }

    /// Whether there is nothing between the cursor and the map, or the space around the map.
    pub fn is_on_map(&self) -> bool {
        self.position().is_some() && !self.is_on_menu() && !self.minimap.0.cursor_over()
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

    /// What the user has to be able to move the map out from under. An open menu always
    /// counts, but the minimap only does while it is in the way of painting.
    fn covered(&self, painting: bool) -> Covered {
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
            right: if painting { reach(self.minimap.1) } else { 0.0 },
        }
    }
}

/// What a mouse button is holding on to.
#[derive(Clone, Copy)]
pub enum Grab {
    /// The map position that was under the cursor when the button went down.
    Map(Vec2),
    Minimap,
}

pub fn control_viewpoint(
    pointer: Pointer,
    brush: Res<Brush>,
    buttons: Res<ButtonInput<MouseButton>>,
    scroll: Res<AccumulatedMouseScroll>,
    pixels_per_line: Res<MouseScrollPixelsPerLine>,
    mut viewpoint: ResMut<Viewpoint>,
    mut held: Local<Option<(MouseButton, Grab)>>,
) {
    let size = pointer.window.size();
    if size.min_element() <= 0.0 {
        // The window is minimized.
        return;
    }
    viewpoint.resize(size, pointer.covered(brush.active));

    let cursor = pointer.position();
    let cursor_on_map = cursor.filter(|_| pointer.is_on_map());
    let notches = scroll.to_lines(&pixels_per_line).delta.y;
    if notches != 0.0 && !pointer.is_on_menu() {
        let target = cursor_on_map.unwrap_or(size / 2.0);
        viewpoint.zoom_at(target, ZOOM_PER_NOTCH.powf(notches));
    }

    for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
        let paints = brush.active && button == MouseButton::Left && cursor_on_map.is_some();
        if paints || !buttons.just_pressed(button) {
            continue;
        }
        let grab = if let Some(cursor) = cursor_on_map {
            Some(Grab::Map(viewpoint.position_at(cursor)))
        } else if pointer.is_on_minimap() {
            Some(Grab::Minimap)
        } else {
            None
        };
        *held = grab.map(|grab| (button, grab));
    }
    match *held {
        Some((_, Grab::Map(position))) => {
            if let Some(cursor) = cursor {
                viewpoint.drag_to(position, cursor);
            }
        }
        Some((_, Grab::Minimap)) => {
            // Runs from -0.5 to 0.5 across the minimap.
            if let Some(offset) = pointer.minimap.0.normalized {
                let position = (offset + 0.5) * viewpoint.map();
                viewpoint.look_at(position);
            }
        }
        None => {}
    }
    // Checked last, so a click that starts and ends within one frame still counts.
    if held.is_some_and(|(button, _)| !buttons.pressed(button)) {
        *held = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: Vec2 = Vec2::new(1024.0, 768.0);

    /// Close enough to the map that it can be moved in every direction.
    fn zoomed_in() -> Viewpoint {
        let mut viewpoint = Viewpoint::new(MAP, MAP);
        viewpoint.zoom_at(MAP / 2.0, 4.0);
        viewpoint
    }

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseScroll>()
            .init_resource::<MouseScrollPixelsPerLine>()
            .init_resource::<Brush>()
            .insert_resource(zoomed_in())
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
        app.world().resource::<Viewpoint>().visible().center()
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
    fn only_the_other_buttons_pan_while_painting() {
        let mut app = app();
        app.world_mut().resource_mut::<Brush>().active = true;
        let start = center(&app);
        for (button, pans) in [
            (MouseButton::Left, false),
            (MouseButton::Right, true),
            (MouseButton::Middle, true),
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
            viewpoint.cursor_at(Vec2::ZERO).x
        };
        assert!((left_edge(Display::Flex) - 300.0 - 2.0 * GAP).abs() < 0.1);
        assert!(left_edge(Display::None) < 20.0);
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
        let visible = |app: &App| app.world().resource::<Viewpoint>().visible();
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
        let width = |app: &App| app.world().resource::<Viewpoint>().visible().width();
        let before = width(&app);
        app.insert_resource(AccumulatedMouseScroll {
            delta: Vec2::Y,
            ..default()
        });
        frame(&mut app, Vec2::new(600.0, 300.0), None);
        assert!((before / width(&app) - ZOOM_PER_NOTCH).abs() < 0.001);
    }
}
