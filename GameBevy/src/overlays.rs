//! What can be shown over the land, and the menu to turn it on and off. The menu opens above a pill
//! in the footer.

use bevy::{
    ecs::system::SystemParam,
    input_focus::InputFocus,
    picking::hover::Hovered,
    prelude::*,
    ui::Checked,
    ui_widgets::{Activate, ValueChange},
};
use world_view_bevy::{
    controls::Keys,
    region_view::RegionView,
    topography::Topography,
    widgets::{GREEN, Lit, MUTED, PAPER, chevron_up, light, pill_button, popup, switch, text},
};

pub struct OverlaysPlugin;

impl Plugin for OverlaysPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<OverlayMenu>().add_systems(
            Update,
            (
                use_key,
                close_menu,
                show_menu.run_if(resource_changed::<OverlayMenu>),
                show_overlays,
            )
                .chain(),
        );
    }
}

/// Something that can be shown over the land.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
enum Overlay {
    RegionBoundaries,
    TopographicMap,
}

impl Overlay {
    /// In the order in which they are in the menu.
    const ALL: [Self; 2] = [Self::RegionBoundaries, Self::TopographicMap];

    fn name(self) -> &'static str {
        match self {
            Self::RegionBoundaries => "Region boundaries",
            Self::TopographicMap => "Topographic map",
        }
    }

    /// The key that turns it on and off without the menu.
    fn key(self) -> &'static str {
        match self {
            Self::RegionBoundaries => "B",
            Self::TopographicMap => "C",
        }
    }
}

/// Where it says which overlays are shown.
#[derive(SystemParam)]
struct Overlays<'w> {
    regions: ResMut<'w, RegionView>,
    topography: ResMut<'w, Topography>,
}

impl Overlays<'_> {
    fn has(&self, overlay: Overlay) -> bool {
        match overlay {
            Overlay::RegionBoundaries => self.regions.has_borders,
            Overlay::TopographicMap => self.topography.is_shown,
        }
    }

    fn set(&mut self, overlay: Overlay, is_shown: bool) {
        match overlay {
            Overlay::RegionBoundaries => self.regions.has_borders = is_shown,
            Overlay::TopographicMap => self.topography.is_shown = is_shown,
        }
    }
}

#[derive(Resource, Default)]
struct OverlayMenu {
    is_open: bool,
}

/// Has the pill and the menu above it.
#[derive(Component)]
struct Place;

#[derive(Component)]
struct Opener;

/// Is on while any overlay is shown.
#[derive(Component)]
struct Light;

#[derive(Component)]
struct Popup;

pub fn spawn_overlay_menu(footer: &mut ChildSpawnerCommands) {
    let place = Node {
        height: percent(100),
        align_items: AlignItems::Center,
        ..default()
    };
    footer
        .spawn((Place, Hovered::default(), place))
        .with_children(|place| {
            place
                .spawn((Opener, pill_button()))
                .with_children(|pill| {
                    pill.spawn((Light, light()));
                    pill.spawn(text("Overlays", 13.0, PAPER));
                    pill.spawn(chevron_up());
                })
                .observe(|_: On<Activate>, mut menu: ResMut<OverlayMenu>| {
                    menu.is_open = !menu.is_open;
                });
            place.spawn((Popup, popup())).with_children(|popup| {
                for overlay in Overlay::ALL {
                    popup
                        .spawn((overlay, switch(overlay.name(), overlay.key())))
                        .observe(
                            move |change: On<ValueChange<bool>>, mut overlays: Overlays| {
                                overlays.set(overlay, change.value);
                            },
                        );
                }
            });
        });
}

/// The key for region boundaries works in every program, so `world_view_bevy` takes care of it.
fn use_key(keys: Keys, mut overlays: Overlays) {
    if keys.just_pressed(KeyCode::KeyC) {
        let is_shown = overlays.has(Overlay::TopographicMap);
        overlays.set(Overlay::TopographicMap, !is_shown);
    }
}

/// A click next to the menu closes it, and so does the Escape key.
fn close_menu(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Keys,
    place: Single<&Hovered, With<Place>>,
    mut menu: ResMut<OverlayMenu>,
) {
    let is_elsewhere = !place.get() && buttons.get_just_pressed().len() > 0;
    if menu.is_open && (is_elsewhere || keys.just_pressed(KeyCode::Escape)) {
        menu.is_open = false;
    }
}

fn show_menu(
    menu: Res<OverlayMenu>,
    place: Single<Entity, With<Place>>,
    opener: Single<Entity, With<Opener>>,
    popup: Single<(&mut Node, &mut Visibility), With<Popup>>,
    parents: Query<&ChildOf>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    let (mut node, mut visibility) = popup.into_inner();
    if menu.is_open {
        commands.entity(*opener).insert(Lit);
        node.display = Display::Flex;
        *visibility = Visibility::Inherited;
    } else {
        commands.entity(*opener).remove::<Lit>();
        node.display = Display::None;
        // The Tab key only skips what is invisible.
        *visibility = Visibility::Hidden;
        // The arrow keys are for the map again.
        let is_inside = |widget| parents.iter_ancestors(widget).any(|it| it == *place);
        if focus.get().is_some_and(is_inside) {
            focus.clear();
        }
    }
}

fn show_overlays(
    overlays: Overlays,
    switches: Query<(Entity, &Overlay, Has<Checked>)>,
    mut light: Single<&mut BackgroundColor, With<Light>>,
    mut commands: Commands,
) {
    for (switch, overlay, is_on) in &switches {
        match (overlays.has(*overlay), is_on) {
            (true, false) => _ = commands.entity(switch).insert(Checked),
            (false, true) => _ = commands.entity(switch).remove::<Checked>(),
            _ => {}
        }
    }
    let has_any = Overlay::ALL.into_iter().any(|it| overlays.has(it));
    light.set_if_neq(BackgroundColor(if has_any { GREEN } else { MUTED }));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<InputFocus>()
            .init_resource::<RegionView>()
            .init_resource::<Topography>()
            .add_plugins(OverlaysPlugin)
            .add_systems(Startup, |mut commands: Commands| {
                commands.spawn_empty().with_children(spawn_overlay_menu);
            });
        app.update();
        app
    }

    fn find<T: Component>(app: &mut App) -> Entity {
        let world = app.world_mut();
        let mut found = world.query_filtered::<Entity, With<T>>();
        found.single(world).unwrap()
    }

    fn click_pill(app: &mut App) {
        let entity = find::<Opener>(app);
        app.world_mut().trigger(Activate { entity });
        app.update();
    }

    fn is_open(app: &mut App) -> bool {
        let [popup, opener] = [find::<Popup>(app), find::<Opener>(app)];
        let world = app.world();
        let is_shown = world.get::<Node>(popup).unwrap().display == Display::Flex;
        assert_eq!(world.get::<Lit>(opener).is_some(), is_shown);
        is_shown
    }

    #[test]
    fn the_menu_opens_and_closes() {
        let mut app = app();
        assert!(!is_open(&mut app));
        click_pill(&mut app);
        assert!(is_open(&mut app));
        click_pill(&mut app);
        assert!(!is_open(&mut app));

        // Only a click next to it closes it.
        click_pill(&mut app);
        for (is_hovered, stays_open) in [(true, true), (false, false)] {
            let place = find::<Place>(&mut app);
            app.world_mut()
                .entity_mut(place)
                .insert(Hovered(is_hovered));
            let mut buttons = ButtonInput::default();
            buttons.press(MouseButton::Left);
            app.insert_resource(buttons);
            app.update();
            assert_eq!(is_open(&mut app), stays_open);
        }
        app.insert_resource(ButtonInput::<MouseButton>::default());

        click_pill(&mut app);
        let opener = find::<Opener>(&mut app);
        app.insert_resource(InputFocus::from_entity(opener));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        app.update();
        assert!(!is_open(&mut app));
        assert_eq!(app.world().resource::<InputFocus>().get(), None);
    }

    #[test]
    fn leaves_the_focus_of_others_alone() {
        let mut app = app();
        let other = app.world_mut().spawn_empty().id();
        click_pill(&mut app);
        app.insert_resource(InputFocus::from_entity(other));
        click_pill(&mut app);
        assert_eq!(app.world().resource::<InputFocus>().get(), Some(other));
    }

    /// Whether the switch of an overlay is on.
    fn is_on(app: &mut App, overlay: Overlay) -> bool {
        let world = app.world_mut();
        let mut switches = world.query::<(&Overlay, Has<Checked>)>();
        let found = switches.iter(world).find(|(it, _)| **it == overlay);
        found.unwrap().1
    }

    fn shown(app: &mut App) -> [bool; 2] {
        app.update();
        let shown = Overlay::ALL.map(|overlay| is_on(app, overlay));
        let light = find::<Light>(app);
        let world = app.world();
        let color = world.get::<BackgroundColor>(light).unwrap().0;
        assert_eq!(color, if shown.contains(&true) { GREEN } else { MUTED });
        let has_borders = world.resource::<RegionView>().has_borders;
        assert_eq!(
            shown,
            [has_borders, world.resource::<Topography>().is_shown]
        );
        shown
    }

    fn switch_to(app: &mut App, overlay: Overlay, value: bool) {
        let world = app.world_mut();
        let mut switches = world.query::<(Entity, &Overlay)>();
        let found = switches.iter(world).find(|(_, it)| **it == overlay);
        let source = found.unwrap().0;
        world.trigger(ValueChange {
            source,
            value,
            is_final: true,
        });
    }

    #[test]
    fn switches_turn_overlays_on_and_off() {
        let mut app = app();
        assert_eq!(shown(&mut app), [true, false]);
        switch_to(&mut app, Overlay::TopographicMap, true);
        assert_eq!(shown(&mut app), [true, true]);
        switch_to(&mut app, Overlay::RegionBoundaries, false);
        assert_eq!(shown(&mut app), [false, true]);
        switch_to(&mut app, Overlay::TopographicMap, false);
        assert_eq!(shown(&mut app), [false, false]);

        // Keys do the same. The one for region boundaries isn't part of this.
        app.world_mut().resource_mut::<RegionView>().has_borders = true;
        assert_eq!(shown(&mut app), [true, false]);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyC);
        assert_eq!(shown(&mut app), [true, true]);
    }
}
