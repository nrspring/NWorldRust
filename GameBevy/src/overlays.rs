//! What can be shown over the land, and other ways to look at it, with the menu to turn them on and
//! off. The menu opens above a pill in the footer.

use bevy::{
    ecs::system::SystemParam,
    prelude::*,
    ui::{Checked, InteractionDisabled},
    ui_widgets::ValueChange,
};
use world_view_bevy::{
    cities::CityView,
    controls::Keys,
    region_view::RegionView,
    topography::Topography,
    widgets::{GREEN, MUTED, PAPER, chevron_up, light, popup, switch, text},
};

use crate::{map_labels::MapLabels, menus::spawn_menu, region_labels::RegionLabels};

pub struct OverlaysPlugin;

impl Plugin for OverlaysPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (use_key, show_overlays).chain());
    }
}

/// Something that can be shown over the land, or another way to look at it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
enum Overlay {
    RegionBoundaries,
    /// Regions are in the colors of the countries that they belong to.
    RegionOwnership,
    /// What the player has called regions.
    RegionNames,
    /// What the player has written on the map.
    Labels,
    TopographicMap,
    /// Cities are only drawn on the ground, so that they don't hide anybody.
    FlatCities,
}

impl Overlay {
    /// In the order in which they are in the menu.
    const ALL: [Self; 6] = [
        Self::RegionBoundaries,
        Self::RegionOwnership,
        Self::RegionNames,
        Self::Labels,
        Self::TopographicMap,
        Self::FlatCities,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::RegionBoundaries => "Region boundaries",
            Self::RegionOwnership => "Region ownership",
            Self::RegionNames => "Region names",
            Self::Labels => "Labels",
            Self::TopographicMap => "Topographic map",
            Self::FlatCities => "Flat cities",
        }
    }

    /// The key that turns it on and off without the menu, if there is one.
    fn key(self) -> &'static str {
        match self {
            Self::TopographicMap => "T",
            Self::RegionBoundaries
            | Self::RegionOwnership
            | Self::RegionNames
            | Self::Labels
            | Self::FlatCities => "",
        }
    }
}

/// Where it says which overlays are shown.
#[derive(SystemParam)]
struct Overlays<'w> {
    regions: ResMut<'w, RegionView>,
    names: ResMut<'w, RegionLabels>,
    labels: ResMut<'w, MapLabels>,
    topography: ResMut<'w, Topography>,
    cities: ResMut<'w, CityView>,
}

impl Overlays<'_> {
    fn has(&self, overlay: Overlay) -> bool {
        match overlay {
            Overlay::RegionBoundaries => self.regions.has_borders,
            Overlay::RegionOwnership => self.regions.shows_owners,
            Overlay::RegionNames => self.names.are_shown,
            Overlay::Labels => self.labels.are_shown,
            Overlay::TopographicMap => self.topography.is_shown,
            Overlay::FlatCities => self.cities.is_flat,
        }
    }

    /// Whether the player can't turn it on or off at the moment.
    fn is_locked(&self, overlay: Overlay) -> bool {
        match overlay {
            Overlay::RegionNames => self.names.is_locked,
            Overlay::Labels => self.labels.is_locked(),
            _ => false,
        }
    }

    fn set(&mut self, overlay: Overlay, is_shown: bool) {
        match overlay {
            Overlay::RegionBoundaries => self.regions.has_borders = is_shown,
            Overlay::RegionOwnership => self.regions.shows_owners = is_shown,
            Overlay::RegionNames => self.names.are_shown = is_shown,
            Overlay::Labels => self.labels.are_shown = is_shown,
            Overlay::TopographicMap => self.topography.is_shown = is_shown,
            Overlay::FlatCities => self.cities.is_flat = is_shown,
        }
    }
}

#[derive(Component)]
struct OverlayMenu;

/// Is on while any overlay is shown.
#[derive(Component)]
struct Light;

pub fn spawn_overlay_menu(footer: &mut ChildSpawnerCommands) {
    spawn_menu(
        footer,
        OverlayMenu,
        popup(),
        |pill| {
            pill.spawn((Light, light()));
            pill.spawn(text("Overlays", 13.0, PAPER));
            pill.spawn(chevron_up());
        },
        |popup| {
            for overlay in Overlay::ALL {
                popup
                    .spawn((overlay, switch(overlay.name(), overlay.key())))
                    .observe(
                        move |change: On<ValueChange<bool>>, mut overlays: Overlays| {
                            overlays.set(overlay, change.value);
                        },
                    );
            }
        },
    );
}

fn use_key(keys: Keys, mut overlays: Overlays) {
    if keys.just_pressed(KeyCode::KeyT) {
        let overlay = Overlay::TopographicMap;
        let is_shown = overlays.has(overlay);
        overlays.set(overlay, !is_shown);
    }
}

fn show_overlays(
    overlays: Overlays,
    switches: Query<(
        Entity,
        &Overlay,
        Has<Checked>,
        Has<InteractionDisabled>,
        &Children,
    )>,
    mut names: Query<&mut TextColor>,
    mut light: Single<&mut BackgroundColor, With<Light>>,
    mut commands: Commands,
) {
    for (switch, overlay, is_on, was_locked, children) in &switches {
        let is_locked = overlays.is_locked(*overlay);
        match (overlays.has(*overlay), is_on) {
            (true, false) => _ = commands.entity(switch).insert(Checked),
            (false, true) => _ = commands.entity(switch).remove::<Checked>(),
            _ => {}
        }
        match (is_locked, was_locked) {
            (true, false) => _ = commands.entity(switch).insert(InteractionDisabled),
            (false, true) => _ = commands.entity(switch).remove::<InteractionDisabled>(),
            _ => {}
        }
        let color = if is_locked { MUTED } else { PAPER };
        for child in children {
            if let Ok(mut name) = names.get_mut(*child) {
                name.set_if_neq(TextColor(color));
            }
        }
    }
    let has_any = Overlay::ALL.into_iter().any(|it| overlays.has(it));
    light.set_if_neq(BackgroundColor(if has_any { GREEN } else { MUTED }));
}

#[cfg(test)]
mod tests {
    use bevy::input_focus::InputFocus;

    use super::*;

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<InputFocus>()
            .init_resource::<RegionView>()
            .init_resource::<RegionLabels>()
            .init_resource::<MapLabels>()
            .init_resource::<Topography>()
            .init_resource::<CityView>()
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

    /// Whether the switch of an overlay is on.
    fn is_on(app: &mut App, overlay: Overlay) -> bool {
        let world = app.world_mut();
        let mut switches = world.query::<(&Overlay, Has<Checked>)>();
        let found = switches.iter(world).find(|(it, _)| **it == overlay);
        found.unwrap().1
    }

    fn shown(app: &mut App) -> [bool; 6] {
        app.update();
        let shown = Overlay::ALL.map(|overlay| is_on(app, overlay));
        let light = find::<Light>(app);
        let world = app.world();
        let color = world.get::<BackgroundColor>(light).unwrap().0;
        assert_eq!(color, if shown.contains(&true) { GREEN } else { MUTED });
        let regions = world.resource::<RegionView>();
        let expected = [
            regions.has_borders,
            regions.shows_owners,
            world.resource::<RegionLabels>().are_shown,
            world.resource::<MapLabels>().are_shown,
            world.resource::<Topography>().is_shown,
            world.resource::<CityView>().is_flat,
        ];
        assert_eq!(shown, expected);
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
    fn the_names_of_regions_stay_on_while_the_player_gives_them() {
        let mut app = app();
        let mut locked = |is_naming: bool| {
            app.world_mut().resource_mut::<RegionLabels>().is_locked = is_naming;
            app.update();
            let world = app.world_mut();
            let mut locked = world.query_filtered::<&Overlay, With<InteractionDisabled>>();
            locked.iter(world).copied().collect::<Vec<_>>()
        };
        assert!(locked(false).is_empty());
        assert_eq!(locked(true), [Overlay::RegionNames]);
        assert!(locked(false).is_empty());
    }

    #[test]
    fn switches_turn_overlays_on_and_off() {
        let mut app = app();
        assert_eq!(shown(&mut app), [true, true, true, true, false, false]);
        switch_to(&mut app, Overlay::TopographicMap, true);
        assert_eq!(shown(&mut app), [true, true, true, true, true, false]);
        switch_to(&mut app, Overlay::RegionBoundaries, false);
        assert_eq!(shown(&mut app), [false, true, true, true, true, false]);
        switch_to(&mut app, Overlay::RegionNames, false);
        switch_to(&mut app, Overlay::Labels, false);
        switch_to(&mut app, Overlay::RegionOwnership, false);
        assert_eq!(shown(&mut app), [false, false, false, false, true, false]);
        switch_to(&mut app, Overlay::FlatCities, true);
        assert_eq!(shown(&mut app), [false, false, false, false, true, true]);
        switch_to(&mut app, Overlay::TopographicMap, false);
        switch_to(&mut app, Overlay::FlatCities, false);
        assert_eq!(shown(&mut app), [false; 6]);

        // Keys do the same. The one for region boundaries isn't part of this.
        app.world_mut().resource_mut::<RegionView>().has_borders = true;
        assert_eq!(shown(&mut app), [true, false, false, false, false, false]);
        for (key, expected) in [
            (KeyCode::KeyT, [true, false, false, false, true, false]),
            // These don't do anything.
            (KeyCode::KeyC, [true, false, false, false, true, false]),
            (KeyCode::KeyO, [true, false, false, false, true, false]),
            (KeyCode::KeyF, [true, false, false, false, true, false]),
            (KeyCode::KeyT, [true, false, false, false, false, false]),
        ] {
            let world = app.world_mut();
            let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            keys.press(key);
            assert_eq!(shown(&mut app), expected);
        }
    }
}
