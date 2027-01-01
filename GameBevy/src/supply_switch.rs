//! The switch in a dialog that says whether something can be resupplied. `shortage.rs` and
//! `forts.rs` have the rules for that.

use bevy::{prelude::*, ui::Checked, ui_widgets::ValueChange};
use world_view_bevy::widgets::{MUTED, PAPER, bold, switch_for, text};

use crate::{
    cards::{Notice, column},
    day::Day,
    dialogs::ShowParts,
    game::Game,
    subject::Subject,
    units::Unit,
};

pub struct SupplySwitchPlugin;

impl Plugin for SupplySwitchPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            show_switch
                .in_set(ShowParts)
                .run_if(any_with_component::<SupplySwitch>)
                .run_if(resource_exists::<Game>),
        );
    }
}

/// The switch, with what it is for.
#[derive(Component)]
pub struct SupplySwitch(Subject);

/// What it means for ships.
const WARSHIP: &str = "While this is off, it gets no gunpowder or cannon balls. The ship itself isn't \
                       damaged.";
const TRANSPORT: &str = "While this is off, each troop on board loses 5 to 10 percent of its members \
                         each day. The ship itself isn't damaged.";
const FLEET: &str = "While this is off, its warships get no gunpowder or cannon balls, and each troop \
                     on board loses 5 to 10 percent of its members each day. The ships themselves \
                     aren't damaged.";

/// Adds the switch to a dialog, with what happens without supplies.
pub fn spawn_supply_switch(dialog: &mut ChildSpawnerCommands, day: &Day, subject: Subject) {
    let part = Node {
        flex_shrink: 0.0,
        ..column(0.0)
    };
    let is_fleet = |id| day.army(id).is_some_and(|it| it.at_sea);
    let words = match subject {
        Subject::Unit(Unit::Army(id)) if is_fleet(id) => FLEET,
        Subject::Unit(unit @ Unit::Ship(_)) if day.hold_in_words(unit).is_some() => TRANSPORT,
        Subject::Unit(Unit::Ship(_)) => WARSHIP,
        Subject::City(_) => {
            "While this is off, it loses 5 to 10 percent of its people each day, and no ammunition \
             comes from it."
        }
        Subject::Unit(Unit::Troop(_)) => {
            "While this is off, they get no gunpowder, bullets or cannon balls, and lose 5 to 10 \
             percent of their members each day."
        }
        Subject::Unit(Unit::Army(_)) => {
            "While this is off, it gets no gunpowder, bullets or cannon balls, and each troop in \
             it loses 5 to 10 percent of its members each day."
        }
        _ => {
            "While this is off, it gets no cannons or ammunition, and those inside live on the \
             supplies. When nothing is left, each troop loses 5 to 10 percent of its members each day."
        }
    };
    dialog.spawn(part).with_children(|part| {
        let name = bold("Can be resupplied", 15.0, PAPER);
        let mut switch = part.spawn((SupplySwitch(subject), switch_for(name, "")));
        // Its name is right above the words, and there is some space around it for the cursor.
        switch
            .entry::<Node>()
            .and_modify(|mut node| node.margin = UiRect::horizontal(px(-9)));
        switch.observe(choose);
        part.spawn(text(words, 13.0, MUTED));
    });
}

fn choose(
    change: On<ValueChange<bool>>,
    switches: Query<&SupplySwitch>,
    mut game: ResMut<Game>,
    mut notice: Single<&mut Text, With<Notice>>,
) {
    let Ok(SupplySwitch(subject)) = switches.get(change.source) else {
        return;
    };
    let result = game.change(|day| subject.set_cut_off(day, !change.value));
    notice.0 = result.err().unwrap_or_default();
}

fn show_switch(
    game: Res<Game>,
    switch: Single<(Entity, Ref<SupplySwitch>)>,
    mut commands: Commands,
) {
    let (entity, switch) = switch.into_inner();
    if !switch.is_added() && !game.is_changed() {
        return;
    }
    let about = switch.0.about(game.day());
    let mut entity = commands.entity(entity);
    match about.is_some_and(|it| it.is_cut_off) {
        true => _ = entity.remove::<Checked>(),
        false => _ = entity.insert(Checked),
    }
}
