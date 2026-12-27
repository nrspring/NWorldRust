//! The switch in a dialog that puts something under siege, or lifts the siege. `siege.rs` and
//! `forts.rs` have the rules for that.

use bevy::{prelude::*, ui::Checked, ui_widgets::ValueChange};
use world_view_bevy::widgets::{MUTED, PAPER, bold, switch_for, text};

use crate::{
    cards::{Notice, column},
    dialogs::ShowParts,
    game::Game,
    subject::Subject,
    units::Unit,
};

pub struct SiegeSwitchPlugin;

impl Plugin for SiegeSwitchPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            show_switch
                .in_set(ShowParts)
                .run_if(any_with_component::<SiegeSwitch>)
                .run_if(resource_exists::<Game>),
        );
    }
}

/// The switch, with what it is for.
#[derive(Component)]
pub struct SiegeSwitch(Subject);

/// Adds the switch to a dialog, with what a siege means.
pub fn spawn_siege(dialog: &mut ChildSpawnerCommands, subject: Subject) {
    let part = Node {
        flex_shrink: 0.0,
        ..column(0.0)
    };
    let words = match subject {
        Subject::City(_) => "While this is on, it loses 5 to 10 percent of its people each day.",
        Subject::Unit(Unit::Troop(_)) => {
            "While this is on, they lose 5 to 10 percent of their members each day."
        }
        Subject::Unit(Unit::Army(_)) => {
            "While this is on, each troop in it loses 5 to 10 percent of its members each day."
        }
        _ => {
            "While this is on, those inside live on the supplies. When nothing is left, each troop \
             loses 5 to 10 percent of its members each day."
        }
    };
    dialog.spawn(part).with_children(|part| {
        let name = bold("Under siege", 15.0, PAPER);
        let mut switch = part.spawn((SiegeSwitch(subject), switch_for(name, "")));
        // Its name is right above the words, and there is some space around it for the cursor.
        switch
            .entry::<Node>()
            .and_modify(|mut node| node.margin = UiRect::horizontal(px(-9)));
        switch.observe(besiege);
        part.spawn(text(words, 13.0, MUTED));
    });
}

fn besiege(
    change: On<ValueChange<bool>>,
    switches: Query<&SiegeSwitch>,
    mut game: ResMut<Game>,
    mut notice: Single<&mut Text, With<Notice>>,
) {
    let Ok(SiegeSwitch(subject)) = switches.get(change.source) else {
        return;
    };
    let result = game.change(|day| subject.set_siege(day, change.value));
    notice.0 = result.err().unwrap_or_default();
}

fn show_switch(
    game: Res<Game>,
    switch: Single<(Entity, Ref<SiegeSwitch>)>,
    mut commands: Commands,
) {
    let (entity, switch) = switch.into_inner();
    if !switch.is_added() && !game.is_changed() {
        return;
    }
    let about = switch.0.about(game.day());
    let mut entity = commands.entity(entity);
    match about.is_some_and(|it| it.is_besieged) {
        true => _ = entity.insert(Checked),
        false => _ = entity.remove::<Checked>(),
    }
}
