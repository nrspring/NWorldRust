//! Small menus that open at a pill in the header or in the footer.

use bevy::{
    input_focus::InputFocus, picking::hover::Hovered, prelude::*, ui::InteractionDisabled,
    ui_widgets::Activate,
};
use world_view_bevy::{
    controls::Keys,
    widgets::{Lit, pill_button},
};

pub struct MenusPlugin;

impl Plugin for MenusPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (close_menus, show_menus).chain().in_set(ShowMenus));
    }
}

/// Whatever locks a menu comes before this.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ShowMenus;

/// Has a pill that opens a menu, and the menu itself.
#[derive(Component, Default)]
#[require(Hovered)]
pub struct Menu {
    pub is_open: bool,
    /// Whether it can't be opened at the moment.
    pub is_locked: bool,
}

/// The pill.
#[derive(Component)]
struct Opener;

/// The box that opens there.
#[derive(Component)]
struct Popup;

/// Adds a menu to a bar. The `tag` is for the `Menu`, and `popup` is the box for its contents.
pub fn spawn_menu(
    bar: &mut ChildSpawnerCommands,
    tag: impl Component,
    popup: impl Bundle,
    fill_pill: impl FnOnce(&mut ChildSpawnerCommands),
    fill_popup: impl FnOnce(&mut ChildSpawnerCommands),
) {
    let place = Node {
        // The pill can get smaller than what is in it.
        min_width: px(0),
        height: percent(100),
        align_items: AlignItems::Center,
        ..default()
    };
    bar.spawn((tag, Menu::default(), place))
        .with_children(|place| {
            place
                .spawn((Opener, pill_button()))
                .with_children(fill_pill)
                .observe(open_or_close);
            place.spawn((Popup, popup)).with_children(fill_popup);
        });
}

fn open_or_close(activate: On<Activate>, parents: Query<&ChildOf>, mut menus: Query<&mut Menu>) {
    if let Ok(place) = parents.get(activate.event_target())
        && let Ok(mut menu) = menus.get_mut(place.parent())
    {
        menu.is_open = !menu.is_open;
    }
}

/// A click next to a menu closes it, and so does the Escape key.
fn close_menus(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Keys,
    mut menus: Query<(&mut Menu, &Hovered)>,
) {
    for (mut menu, is_hovered) in &mut menus {
        let is_elsewhere = !is_hovered.get() && buttons.get_just_pressed().len() > 0;
        if menu.is_open && (is_elsewhere || keys.just_pressed(KeyCode::Escape)) {
            menu.is_open = false;
        }
    }
}

fn show_menus(
    menus: Query<(Entity, &Menu, &Children), Changed<Menu>>,
    openers: Query<(), With<Opener>>,
    mut popups: Query<(&mut Node, &mut Visibility), With<Popup>>,
    parents: Query<&ChildOf>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    for (place, menu, children) in &menus {
        for child in children {
            if openers.contains(*child) {
                match menu.is_open {
                    true => _ = commands.entity(*child).insert(Lit),
                    false => _ = commands.entity(*child).remove::<Lit>(),
                }
                match menu.is_locked {
                    true => _ = commands.entity(*child).insert(InteractionDisabled),
                    false => _ = commands.entity(*child).remove::<InteractionDisabled>(),
                }
            }
            if let Ok((mut node, mut visibility)) = popups.get_mut(*child) {
                // The Tab key only skips what is invisible.
                (node.display, *visibility) = match menu.is_open {
                    true => (Display::Flex, Visibility::Inherited),
                    false => (Display::None, Visibility::Hidden),
                };
            }
        }
        // The arrow keys are for the map again.
        let is_inside = |widget| parents.iter_ancestors(widget).any(|it| it == place);
        if !menu.is_open && focus.get().is_some_and(is_inside) {
            focus.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use world_view_bevy::widgets::popup;

    use super::*;

    #[derive(Component, Clone, Copy, Debug, PartialEq)]
    struct Number(u32);

    /// Two menus side by side.
    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<InputFocus>()
            .add_plugins(MenusPlugin)
            .add_systems(Startup, |mut commands: Commands| {
                commands.spawn_empty().with_children(|bar| {
                    for number in 0..2 {
                        spawn_menu(bar, Number(number), popup(), |_| {}, |_| {});
                    }
                });
            });
        app.update();
        app
    }

    fn place(app: &mut App, number: u32) -> Entity {
        let world = app.world_mut();
        let mut places = world.query::<(Entity, &Number)>();
        let found = places.iter(world).find(|(_, it)| it.0 == number);
        found.unwrap().0
    }

    fn part<T: Component>(app: &mut App, number: u32) -> Entity {
        let place = place(app, number);
        let world = app.world();
        let children = world.get::<Children>(place).unwrap();
        let mut found = children.iter().filter(|it| world.get::<T>(*it).is_some());
        found.next().unwrap()
    }

    fn click_pill(app: &mut App, number: u32) {
        let entity = part::<Opener>(app, number);
        app.world_mut().trigger(Activate { entity });
        app.update();
    }

    fn are_open(app: &mut App) -> [bool; 2] {
        [0, 1].map(|number| {
            let [popup, opener] = [part::<Popup>(app, number), part::<Opener>(app, number)];
            let world = app.world();
            let is_shown = world.get::<Node>(popup).unwrap().display == Display::Flex;
            assert_eq!(world.get::<Lit>(opener).is_some(), is_shown);
            is_shown
        })
    }

    #[test]
    fn menus_open_and_close() {
        let mut app = app();
        assert_eq!(are_open(&mut app), [false, false]);
        click_pill(&mut app, 0);
        assert_eq!(are_open(&mut app), [true, false]);
        click_pill(&mut app, 0);
        assert_eq!(are_open(&mut app), [false, false]);

        // Only a click next to it closes it.
        click_pill(&mut app, 1);
        for (is_hovered, stays_open) in [(true, true), (false, false)] {
            let place = place(&mut app, 1);
            app.world_mut()
                .entity_mut(place)
                .insert(Hovered(is_hovered));
            let mut buttons = ButtonInput::default();
            buttons.press(MouseButton::Left);
            app.insert_resource(buttons);
            app.update();
            assert_eq!(are_open(&mut app), [false, stays_open]);
        }
        app.insert_resource(ButtonInput::<MouseButton>::default());

        click_pill(&mut app, 0);
        let opener = part::<Opener>(&mut app, 0);
        app.insert_resource(InputFocus::from_entity(opener));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        app.update();
        assert_eq!(are_open(&mut app), [false, false]);
        assert_eq!(app.world().resource::<InputFocus>().get(), None);
    }

    #[test]
    fn they_leave_the_focus_of_others_alone() {
        let mut app = app();
        let other = app.world_mut().spawn_empty().id();
        click_pill(&mut app, 0);
        app.insert_resource(InputFocus::from_entity(other));
        click_pill(&mut app, 0);
        assert_eq!(app.world().resource::<InputFocus>().get(), Some(other));
    }
}
