//! Undoing and redoing changes, whatever they were made with.

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use bevy::{input_focus::InputFocus, prelude::*, text::EditableText};
use world_view_bevy::{map::WorldMap, shortcuts::Shortcuts};

use crate::{
    files::ClosedMap,
    generation::PastContinents,
    ground::PastSettings,
    paint::{Painting, Stroke},
    regions::PastRegions,
    water::Water,
};

/// How many changes can be undone. The oldest ones are forgotten first.
pub const MOST_STEPS: usize = 10;

/// Using the same slider or field again within this time still counts as the same change.
const PAUSE: Duration = Duration::from_millis(1500);

pub struct HistoryPlugin;

impl Plugin for HistoryPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<History>().add_systems(
            Update,
            (use_shortcuts, notice_release).run_if(resource_exists::<WorldMap>),
        );
    }
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Undo,
    Redo,
}

/// What it takes to go back to how things were before a change.
pub enum Change {
    Paint(Stroke),
    Continents(PastContinents),
    /// The settings for the mountains, the rivers, the climate or the deposits.
    Ground(PastSettings),
    /// The settings for the water, as they were before.
    Water(Water),
    /// The settings for the regions.
    Regions(PastRegions),
    /// Another map was created or opened.
    Map(ClosedMap),
}

impl Change {
    /// Undoes the change. Doing the same with what this returns makes the change again.
    fn revert(self, world: &mut World) -> Self {
        match self {
            Self::Paint(stroke) => Self::Paint(stroke.revert(world)),
            Self::Continents(past) => Self::Continents(past.bring_back(world)),
            Self::Ground(past) => Self::Ground(past.bring_back(world)),
            Self::Water(past) => {
                let mut water = world.resource_mut::<Water>();
                Self::Water(std::mem::replace(&mut *water, past))
            }
            Self::Regions(past) => Self::Regions(past.bring_back(world)),
            Self::Map(closed) => Self::Map(closed.reopen(world)),
        }
    }
}

struct Step {
    change: Change,
    /// The state that reverting the change leads to.
    state: u64,
}

#[derive(Resource, Default)]
pub struct History {
    done: VecDeque<Step>,
    undone: Vec<Step>,
    state: u64,
    newest_state: u64,
    /// Set as long as the latest change could still go on.
    adjustment: Option<Adjustment>,
}

/// The use of a slider or field. It changes a setting many times, but counts as one change.
struct Adjustment {
    control: Entity,
    /// Whether the mouse button has been down since.
    held: bool,
    time: Instant,
}

impl History {
    pub fn can_go(&self, direction: Direction) -> bool {
        match direction {
            Direction::Undo => !self.done.is_empty(),
            Direction::Redo => !self.undone.is_empty(),
        }
    }

    /// A number for what everything looks like now. Undoing a change brings the number from
    /// before it back.
    pub fn state(&self) -> u64 {
        self.state
    }

    /// Has to be called for every change.
    pub fn record(&mut self, change: Change) {
        self.undone.clear();
        self.adjustment = None;
        if self.done.len() == MOST_STEPS {
            self.done.pop_front();
        }
        let state = self.state;
        self.done.push_back(Step { change, state });
        self.enter_new_state();
    }

    /// Like `record`, for a change that may have been made with a slider or field. Then it only
    /// asks for the change if it isn't part of the latest one. `held` is whether the mouse
    /// button is down.
    pub fn record_with(
        &mut self,
        control: Option<Entity>,
        held: bool,
        change: impl FnOnce() -> Change,
    ) {
        let Some(control) = control else {
            self.record(change());
            return;
        };
        let goes_on = self.adjustment.as_ref().is_some_and(|latest| {
            latest.control == control && (latest.held || latest.time.elapsed() < PAUSE)
        });
        if goes_on {
            self.enter_new_state();
        } else {
            self.record(change());
        }
        self.adjustment = Some(Adjustment {
            control,
            held,
            time: Instant::now(),
        });
    }

    fn enter_new_state(&mut self) {
        self.newest_state += 1;
        self.state = self.newest_state;
    }
}

/// Undoes the latest change, or makes the latest undone one again.
pub fn go(world: &mut World, direction: Direction) {
    if world.resource::<Painting>().is_busy() {
        return;
    }
    let mut history = world.resource_mut::<History>();
    let step = match direction {
        Direction::Undo => history.done.pop_back(),
        Direction::Redo => history.undone.pop(),
    };
    let Some(step) = step else {
        return;
    };
    history.adjustment = None;
    let state = std::mem::replace(&mut history.state, step.state);
    let change = step.change.revert(world);

    let mut history = world.resource_mut::<History>();
    match direction {
        Direction::Undo => history.undone.push(Step { change, state }),
        Direction::Redo => history.done.push_back(Step { change, state }),
    }
}

fn use_shortcuts(
    mut shortcuts: Shortcuts,
    fields: Query<(), With<EditableText>>,
    focus: Option<ResMut<InputFocus>>,
    mut commands: Commands,
) {
    let mut used = false;
    for shortcut in shortcuts.read() {
        let direction = match shortcut.letter.as_str() {
            "z" if shortcut.shift => Direction::Redo,
            "z" => Direction::Undo,
            "y" => Direction::Redo,
            _ => continue,
        };
        commands.queue(move |world: &mut World| go(world, direction));
        used = true;
    }
    // A field that is being typed into would keep showing what has just been undone.
    if used
        && let Some(mut focus) = focus
        && focus.get().is_some_and(|widget| fields.contains(widget))
    {
        focus.clear();
    }
}

/// Letting go of a slider ends the change, except for the usual pause.
fn notice_release(buttons: Res<ButtonInput<MouseButton>>, mut history: ResMut<History>) {
    if !buttons.pressed(MouseButton::Left)
        && history
            .adjustment
            .as_ref()
            .is_some_and(|latest| latest.held)
        && let Some(latest) = &mut history.adjustment
    {
        latest.held = false;
        latest.time = Instant::now();
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;
    use bevy::input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
    };

    use world_view_bevy::map::{Paint, Surface, Terrain};

    use super::*;
    use crate::{
        files::CreateMap,
        generation::{Continents, EditContinents},
        testing::{app, create_map, settle, terrain},
    };

    /// Changes the seed, with a slider or field if there is one.
    fn set_seed(app: &mut App, control: Option<Entity>, seed: u32) {
        app.world_mut()
            .run_system_once(move |mut edit: EditContinents| {
                edit.apply(control, |continents| continents.settings.seed = seed);
            })
            .unwrap();
        settle(app);
    }

    fn add_continents(app: &mut App) {
        app.world_mut()
            .run_system_once(|mut edit: EditContinents| {
                edit.apply(None, |continents| continents.added = true);
            })
            .unwrap();
        settle(app);
    }

    fn seed(app: &App) -> u32 {
        app.world().resource::<Continents>().settings.seed
    }

    fn step(app: &mut App, direction: Direction) {
        go(app.world_mut(), direction);
        settle(app);
    }

    fn steps(app: &App) -> usize {
        app.world().resource::<History>().done.len()
    }

    /// Makes the latest change look as if it was made a while ago.
    fn wait(app: &mut App) {
        let mut history = app.world_mut().resource_mut::<History>();
        history.adjustment.as_mut().unwrap().time -= 2 * PAUSE;
    }

    fn mouse(app: &mut App) -> Mut<'_, ButtonInput<MouseButton>> {
        app.world_mut().resource_mut()
    }

    #[test]
    fn exactly_the_latest_ten_changes_can_be_undone() {
        let mut app = app();
        create_map(&mut app, UVec2::new(96, 64));
        add_continents(&mut app);
        let mut seen = Vec::new();
        for seed in 100..112 {
            set_seed(&mut app, None, seed);
            seen.push(terrain(&app));
        }

        for back in 1..=10 {
            step(&mut app, Direction::Undo);
            assert_eq!(seed(&app), 111 - back as u32);
            assert_eq!(terrain(&app), seen[11 - back]);
        }
        assert!(!app.world().resource::<History>().can_go(Direction::Undo));
        step(&mut app, Direction::Undo);
        assert_eq!(seed(&app), 101);

        for _ in 0..10 {
            step(&mut app, Direction::Redo);
        }
        assert_eq!(terrain(&app), seen[11]);
        assert!(!app.world().resource::<History>().can_go(Direction::Redo));
    }

    #[test]
    fn different_kinds_of_changes_are_undone_in_order() {
        let mut app = app();
        create_map(&mut app, UVec2::new(96, 64));
        let empty = terrain(&app);
        add_continents(&mut app);
        let grown = terrain(&app);
        let mut stroke = Stroke::new(URect::new(0, 0, 96, 64));
        let mut map = app.world_mut().resource_mut::<WorldMap>();
        for index in 0..500 {
            let paint = Paint {
                surface: Surface::Land,
                ..default()
            };
            stroke.paint(&mut map, index, paint);
        }
        app.world_mut()
            .resource_mut::<History>()
            .record(Change::Paint(stroke));
        app.update();
        let painted = terrain(&app);
        let old_seed = seed(&app);
        set_seed(&mut app, None, 77);
        let regrown = terrain(&app);
        create_map(&mut app, UVec2::new(80, 70));
        let replaced = terrain(&app);
        assert_eq!(replaced, vec![Terrain::DeepWater; 80 * 70]);

        let states = [empty, grown, painted, regrown, replaced];
        for state in states.iter().rev().skip(1) {
            step(&mut app, Direction::Undo);
            assert_eq!(&terrain(&app), state);
        }
        assert_eq!(seed(&app), old_seed);
        assert!(!app.world().resource::<Continents>().added);
        for state in &states[1..] {
            step(&mut app, Direction::Redo);
            assert_eq!(&terrain(&app), state);
        }
    }

    #[test]
    fn dragging_a_slider_is_one_change() {
        let mut app = app();
        create_map(&mut app, UVec2::new(96, 64));
        add_continents(&mut app);
        let (slider, other) = (Entity::from_raw_u32(1), Entity::from_raw_u32(2));
        let before = seed(&app);

        mouse(&mut app).press(MouseButton::Left);
        for seed in 100..120 {
            set_seed(&mut app, slider, seed);
            // Even if the mouse rests for a while.
            wait(&mut app);
        }
        mouse(&mut app).release(MouseButton::Left);
        app.update();
        assert_eq!(steps(&app), 2);

        // The next time, it is a new change. So is using something else.
        wait(&mut app);
        set_seed(&mut app, slider, 200);
        set_seed(&mut app, other, 201);
        assert_eq!(steps(&app), 4);
        for expected in [200, 119, before] {
            step(&mut app, Direction::Undo);
            assert_eq!(seed(&app), expected);
        }
    }

    #[test]
    fn quick_steps_with_the_keyboard_are_one_change() {
        let mut app = app();
        create_map(&mut app, UVec2::new(96, 64));
        add_continents(&mut app);
        let slider = Entity::from_raw_u32(1);
        for seed in 100..104 {
            set_seed(&mut app, slider, seed);
        }
        assert_eq!(steps(&app), 2);

        // After undoing, the slider starts a new change.
        step(&mut app, Direction::Undo);
        set_seed(&mut app, slider, 300);
        assert_eq!(steps(&app), 2);
        assert!(!app.world().resource::<History>().can_go(Direction::Redo));
    }

    #[test]
    fn settings_without_continents_are_not_changes_to_the_map() {
        let mut app = app();
        create_map(&mut app, UVec2::new(96, 64));
        set_seed(&mut app, None, 100);
        assert_eq!(seed(&app), 100);
        assert_eq!(steps(&app), 0);
    }

    #[test]
    fn a_change_can_be_undone_while_its_continents_still_grow() {
        let mut app = app();
        create_map(&mut app, UVec2::new(96, 64));
        add_continents(&mut app);
        let before = terrain(&app);
        app.world_mut()
            .run_system_once(|mut edit: EditContinents| {
                edit.apply(None, |continents| continents.settings.seed = 500);
            })
            .unwrap();
        app.update();
        step(&mut app, Direction::Undo);
        assert_eq!(terrain(&app), before);

        step(&mut app, Direction::Redo);
        assert_eq!(seed(&app), 500);
        assert_ne!(terrain(&app), before);
    }

    #[test]
    fn the_first_map_cannot_be_undone() {
        let mut app = app();
        app.world_mut().trigger(CreateMap {
            size: UVec2::new(96, 64),
        });
        app.update();
        assert!(!app.world().resource::<History>().can_go(Direction::Undo));
    }

    #[test]
    fn the_usual_shortcuts_undo_and_redo() {
        let mut app = app();
        create_map(&mut app, UVec2::new(96, 64));
        add_continents(&mut app);
        let first = seed(&app);
        set_seed(&mut app, None, 100);
        let window = app.world_mut().spawn_empty().id();
        let mut press = |letter: &str, modifiers: &[KeyCode]| {
            let mut keys = ButtonInput::default();
            for &modifier in modifiers {
                keys.press(modifier);
            }
            app.insert_resource::<ButtonInput<KeyCode>>(keys);
            app.world_mut().write_message(KeyboardInput {
                key_code: KeyCode::KeyA,
                logical_key: Key::Character(letter.into()),
                state: ButtonState::Pressed,
                text: None,
                repeat: false,
                window,
            });
            app.update();
            seed(&app)
        };

        assert_eq!(press("z", &[]), 100);
        assert_eq!(press("z", &[KeyCode::ControlLeft]), first);
        assert_eq!(press("y", &[KeyCode::ControlRight]), 100);
        assert_eq!(press("z", &[KeyCode::ControlLeft]), first);
        let shifted = [KeyCode::ControlLeft, KeyCode::ShiftLeft];
        assert_eq!(press("Z", &shifted), 100);
    }
}
