//! What the player has written on the map, in the window. Smaller labels are only there from close
//! up, so that there aren't too many of them. `labeling.rs` is for writing them.

use bevy::{prelude::*, text::LineBreak, time::Real, window::PrimaryWindow};
use world_view_bevy::{
    Step as Phase,
    camera::Viewpoint,
    map::WorldMap,
    sight::{height_at, is_behind_land},
    widgets::{BRASS, PAPER, WithTheMap, bold},
};

use crate::{
    day::{self, LabelSize},
    founding::{Founding, Step},
    game::Game,
    ids::LabelId,
    labeling::Labeling,
    signs,
};

/// How long it takes a label to appear or to disappear, in seconds.
const FADING: f32 = 0.2;

/// How high over the ground they are, in map pixels, so that they aren't behind the peak that they
/// are on.
const LIFT: f32 = 0.6;

impl LabelSize {
    /// How large the letters are, in window pixels.
    fn font(self) -> f32 {
        match self {
            Self::Small => 13.0,
            Self::Medium => 16.0,
            Self::Large => 23.0,
        }
    }

    /// How much larger than on the whole map everything has to be for the label to be there.
    fn zoom(self) -> f32 {
        match self {
            Self::Small => 5.0,
            Self::Medium => 2.0,
            Self::Large => 0.0,
        }
    }
}

pub struct MapLabelsPlugin;

impl Plugin for MapLabelsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MapLabels>()
            .add_systems(Startup, spawn_layer)
            .add_systems(
                Update,
                (follow_labeling, show_labels)
                    .chain()
                    .in_set(Labels)
                    .in_set(Phase::Show)
                    .run_if(resource_exists::<Viewpoint>)
                    .run_if(resource_exists::<WorldMap>),
            );
    }
}

/// When the labels are put where they belong. The names of regions make way for them.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Labels;

/// Whether the labels are on the map. While the player writes some, all of them are, and that can't
/// be changed. After that, it is as it was before.
#[derive(Resource)]
pub struct MapLabels {
    pub are_shown: bool,
    /// Whether they were shown before the player began to write.
    before: Option<bool>,
}

impl Default for MapLabels {
    fn default() -> Self {
        Self {
            are_shown: true,
            before: None,
        }
    }
}

impl MapLabels {
    pub fn is_locked(&self) -> bool {
        self.before.is_some()
    }
}

/// It is in front of the names of regions, but behind everything else over the map.
#[derive(Component)]
struct Layer;

/// A label in the window. The one that the player is busy with has no id.
#[derive(Component)]
pub struct Shown {
    pub id: Option<LabelId>,
    size: LabelSize,
    /// How much of it can be seen, from 0 to 1.
    strength: f32,
    /// Where it is in the window, if it can be seen.
    pub area: Option<Rect>,
}

fn spawn_layer(mut commands: Commands) {
    let layer = (Layer, WithTheMap, signs::layer(-1));
    commands.spawn((Name::new("Labels on the map"), layer));
}

fn follow_labeling(founding: Res<Founding>, mut labels: ResMut<MapLabels>) {
    let is_labeling = founding.step == Some(Step::Labels);
    match labels.before {
        None if is_labeling => {
            labels.before = Some(labels.are_shown);
            labels.are_shown = true;
        }
        Some(before) if !is_labeling => {
            labels.before = None;
            labels.are_shown = before;
        }
        _ => {}
    }
}

/// Puts the labels where they belong in the window.
fn show_labels(
    game: Option<Res<Game>>,
    (view, labeling): (Res<MapLabels>, Res<Labeling>),
    (viewpoint, map): (Res<Viewpoint>, Res<WorldMap>),
    window: Single<&Window, With<PrimaryWindow>>,
    time: Res<Time<Real>>,
    layer: Single<Entity, With<Layer>>,
    mut shown: Query<(
        Entity,
        &mut Shown,
        &mut Text,
        &mut TextFont,
        &mut TextColor,
        &mut TextShadow,
        &mut UiTransform,
        &mut Visibility,
        &ComputedNode,
    )>,
    mut commands: Commands,
) {
    // What the player is busy with is there instead of what it was before.
    let draft = labeling.draft.as_ref();
    let changed = draft.and_then(|it| it.id);
    let saved: &[day::Label] = game.as_ref().map_or(&[], |it| &it.day().labels);
    let saved = saved.iter().filter(|it| Some(it.id) != changed);
    let saved = saved.map(|it| (Some(it.id), it.words.as_str(), it.place.into(), it.size));
    let draft = draft.map(|it| (None, it.shown_words(), it.place, it.size));
    let wanted: Vec<(Option<LabelId>, &str, Vec2, LabelSize)> = saved.chain(draft).collect();

    let whole = window.height() / map.size().y;
    let step = time.delta_secs() / FADING;
    for (
        entity,
        mut label,
        mut words,
        mut font,
        mut color,
        mut shadow,
        mut transform,
        mut visibility,
        node,
    ) in &mut shown
    {
        let Some((id, content, place, size)) = wanted.iter().find(|it| it.0 == label.id) else {
            commands.entity(entity).despawn();
            continue;
        };
        if words.0 != *content {
            words.0 = (*content).into();
        }
        if label.size != *size {
            label.size = *size;
            *font = bold("", size.font(), PAPER).1;
        }
        let place = place.extend(height_at(&map, *place) + LIFT).xzy();
        let is_seen = viewpoint.is_ahead(place) && !is_behind_land(&map, viewpoint.eye(), place);
        let is_close = || viewpoint.scale_at(place) >= size.zoom() * whole;
        let is_wanted = is_seen && view.are_shown && (view.is_locked() || is_close());
        label.strength = match is_seen {
            true => (label.strength + if is_wanted { step } else { -step }).clamp(0.0, 1.0),
            false => 0.0,
        };
        visibility.set_if_neq(match label.strength > 0.0 {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        });
        label.area = None;
        if is_seen {
            let size = node.size() * node.inverse_scale_factor();
            let corner = (viewpoint.cursor_at(place) - size / 2.0).round();
            transform.set_if_neq(UiTransform::from_translation(Val2::px(corner.x, corner.y)));
            if is_wanted {
                label.area = Some(Rect::from_corners(corner, corner + size));
            }
        }
        // The one that a click would change stands out, and so does the one that is changing.
        let is_marked = id.is_none() || *id == labeling.pointed_at();
        let look = if is_marked { BRASS } else { PAPER };
        color.set_if_neq(TextColor(look.with_alpha(label.strength)));
        let dark = Color::BLACK.with_alpha(0.8 * label.strength);
        if shadow.color != dark {
            shadow.color = dark;
        }
    }
    for (id, words, _, size) in wanted {
        if !shown.iter().any(|it| it.1.id == id) {
            commands.entity(*layer).with_children(|layer| {
                spawn_label(layer, id, words, size);
            });
        }
    }
}

fn spawn_label(
    layer: &mut ChildSpawnerCommands,
    id: Option<LabelId>,
    words: &str,
    size: LabelSize,
) {
    let label = Shown {
        id,
        size,
        strength: 0.0,
        area: None,
    };
    layer.spawn((
        label,
        bold(words, size.font(), PAPER.with_alpha(0.0)),
        TextLayout::linebreak(LineBreak::NoWrap),
        TextShadow {
            offset: Vec2::splat(1.5),
            color: Color::NONE,
        },
        Node {
            position_type: PositionType::Absolute,
            ..default()
        },
        UiTransform::default(),
        Visibility::Hidden,
        Pickable::IGNORE,
    ));
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{data_folder::tests::Folder, founding::tests::app, game::tests::founded_game};

    /// Adds this to a game that has begun already.
    pub fn add_labels(app: &mut App) {
        app.add_plugins(MapLabelsPlugin);
        app.world_mut().run_system_cached(spawn_layer).unwrap();
    }

    #[test]
    fn small_labels_are_only_there_from_close_up() {
        let folder = Folder::new("map-labels");
        drop(founded_game(&folder));
        let mut app = app(&folder);
        add_labels(&mut app);
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(|day| {
            for size in LabelSize::ALL {
                day.write_label(None, size.name(), Vec2::new(50.0, 70.0).into(), size)?;
            }
            Ok(())
        })
        .unwrap();
        let mut visible = |zoom: f32, step: Option<Step>, are_shown: Option<bool>| {
            let world = app.world_mut();
            world.resource_mut::<Founding>().step = step;
            if let Some(are_shown) = are_shown {
                world.resource_mut::<MapLabels>().are_shown = are_shown;
            }
            // In tests, the window has another size than what the view is for.
            let mut windows = world.query::<&mut Window>();
            let view = world.resource::<Viewpoint>();
            let whole = view.scale_at(Vec3::new(50.0, LIFT, 70.0)) / zoom;
            let height = whole * world.resource::<WorldMap>().size().y;
            let mut window = windows.single_mut(world).unwrap();
            window.resolution.set(height, height);
            for _ in 0..2 {
                let mut time = app.world_mut().resource_mut::<Time<Real>>();
                time.advance_by(std::time::Duration::from_secs(1));
                app.update();
            }
            let world = app.world_mut();
            let mut labels = world.query::<(&Shown, &Visibility, &Text)>();
            let labels = labels.iter(world).filter(|it| *it.1 != Visibility::Hidden);
            labels.map(|it| it.2.0.clone()).collect::<Vec<_>>()
        };
        assert_eq!(visible(1.1, None, None), ["Large"]);
        assert_eq!(visible(3.0, None, None), ["Medium", "Large"]);
        assert_eq!(visible(8.0, None, None), ["Small", "Medium", "Large"]);
        assert!(visible(8.0, None, Some(false)).is_empty());
        // The player sees all of them while they write, and after that it is as it was.
        assert_eq!(visible(1.1, Some(Step::Labels), None).len(), 3);
        assert!(visible(8.0, None, None).is_empty());
    }
}
