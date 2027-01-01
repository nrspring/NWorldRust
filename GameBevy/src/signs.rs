//! The signs that stand over places on the map: a flag and a name on a short line. Cities have
//! them, and so do people. A spinning red triangle is above the name of whoever can't be resupplied.

use bevy::{ecs::system::SystemParam, math::Rot2, prelude::*, text::LineBreak};
use world_view_bevy::widgets::{BRASS, INK, PAPER, bold};

use crate::{
    alert::{self, Alert},
    colors::CountryColor,
    flag::small_flag,
};

/// How far the line below a name goes up from its place, in window pixels.
pub const STEM: f32 = 22.0;

/// How much space there is at least between a sign and what is below it.
pub const SPACE: f32 = 5.0;

/// How far apart the places are that are tried for a sign at the side of others.
const STEP: f32 = 8.0;

/// How far the triangle is above the name, in window pixels.
pub const ABOVE: f32 = 4.0;

/// The box with the name, and what is above it.
#[derive(Component)]
pub struct Plate;

/// The triangle above a name. It is only shown while they can't be resupplied.
#[derive(Component)]
pub struct CutOffIcon;

/// Shows that triangle, or hides it.
pub fn show_cut_off(icon: &mut Mut<Node>, is_cut_off: bool) {
    let display = display_of(is_cut_off);
    if icon.display != display {
        icon.display = display;
    }
}

fn display_of(is_shown: bool) -> Display {
    match is_shown {
        true => Display::Flex,
        false => Display::None,
    }
}

#[derive(Component)]
pub struct Words;

/// The line between the name and its place.
#[derive(Component)]
pub struct Stem;

/// The space below that line, for somebody who stands there.
#[derive(Component)]
pub struct Gap;

/// What signs are in. It fills the window, and is behind everything else that floats over the map,
/// but in front of the heights on the topographic map. Of two layers, the one with the higher
/// `order` is in front.
pub fn layer(order: i32) -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            overflow: Overflow::clip(),
            ..default()
        },
        GlobalZIndex(-1),
        ZIndex(order),
        Pickable::IGNORE,
    )
}

/// What the parts of a sign are in. It has no size, and they are centered above it. It is hidden
/// until something has put it where it belongs.
pub fn anchor() -> impl Bundle {
    let node = Node {
        position_type: PositionType::Absolute,
        width: px(0),
        height: px(0),
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        justify_content: JustifyContent::End,
        ..default()
    };
    (
        node,
        UiTransform::default(),
        Visibility::Hidden,
        Pickable::IGNORE,
    )
}

/// Adds a sign to a layer. `marker` is what tells whose it is. It is hidden until something has put
/// it where it belongs. `alert` is how the triangle is drawn.
pub fn spawn_sign(
    layer: &mut ChildSpawnerCommands,
    marker: impl Bundle,
    name: &str,
    color: CountryColor,
    is_cut_off: bool,
    alert: Handle<Alert>,
) {
    let whole = Node {
        flex_shrink: 0.0,
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        ..default()
    };
    let plate = Node {
        flex_shrink: 0.0,
        align_items: AlignItems::Center,
        column_gap: px(7),
        padding: UiRect::axes(px(9), px(4)),
        border: UiRect::all(px(1)),
        border_radius: BorderRadius::MAX,
        ..default()
    };
    let stem = Node {
        flex_shrink: 0.0,
        width: px(1.5),
        height: px(STEM),
        ..default()
    };
    let gap = Node {
        flex_shrink: 0.0,
        height: px(0),
        ..default()
    };
    layer.spawn((marker, anchor())).with_children(|anchor| {
        let whole = (Plate, whole, Pickable::IGNORE);
        anchor.spawn(whole).with_children(|whole| {
            let mut icon = whole.spawn((CutOffIcon, alert::icon(alert)));
            icon.entry::<Node>().and_modify(move |mut node| {
                // There is some space around the triangle in it.
                node.margin.bottom = px(ABOVE - alert::BELOW);
                node.display = display_of(is_cut_off);
            });
            whole
                .spawn((
                    plate,
                    BackgroundColor(INK.with_alpha(0.86)),
                    BorderColor::all(BRASS.with_alpha(0.45)),
                    BoxShadow::new(Color::BLACK.with_alpha(0.35), px(0), px(2), px(0), px(7)),
                    Pickable::IGNORE,
                ))
                .with_children(|plate| {
                    plate.spawn((small_flag(color, 11.0), Pickable::IGNORE));
                    plate.spawn((
                        Words,
                        bold(name.to_owned(), 13.0, PAPER),
                        TextLayout::linebreak(LineBreak::NoWrap),
                        Pickable::IGNORE,
                    ));
                });
        });
        anchor.spawn((
            Stem,
            stem,
            BackgroundColor(BRASS.with_alpha(0.7)),
            Pickable::IGNORE,
        ));
        anchor.spawn((Gap, gap, Pickable::IGNORE));
    });
}

/// The parts of signs, for whoever puts them where they belong.
#[derive(SystemParam)]
pub struct SignParts<'w, 's> {
    plates: Query<'w, 's, &'static ComputedNode, With<Plate>>,
    stems: Query<'w, 's, &'static mut Node, With<Stem>>,
}

impl SignParts<'_, '_> {
    /// How large the box of a sign with these parts is. In the first frame, nobody knows that.
    pub fn size(&self, parts: &Children) -> Option<Vec2> {
        let plate = parts.iter().find_map(|it| self.plates.get(it).ok())?;
        let size = plate.size() * plate.inverse_scale_factor();
        (size.min_element() > 0.0).then_some(size)
    }

    /// Lifts the box so far above the place of the sign in the window that it is in front of none
    /// of what is `taken`. The result is where it is then.
    pub fn stand(&mut self, parts: &Children, foot: Vec2, size: Vec2, taken: &[Rect]) -> Rect {
        let bottom = free_bottom(taken, foot.x, foot.y - STEM, size);
        self.set_stem(parts, foot.y - bottom);
        let corner = Vec2::new(foot.x - size.x / 2.0, bottom - size.y);
        Rect::from_corners(corner, corner + size)
    }

    /// Changes how long the line below a sign is.
    pub fn set_stem(&mut self, parts: &Children, length: f32) {
        for part in parts {
            if let Ok(mut stem) = self.stems.get_mut(*part)
                && stem.height != px(length)
            {
                stem.height = px(length);
            }
        }
    }
}

/// The boxes of signs and the lines below them, for whoever also moves the boxes to the side.
#[derive(SystemParam)]
pub struct SignMoves<'w, 's> {
    parts: Query<'w, 's, (&'static mut UiTransform, Has<Stem>), Or<(With<Plate>, With<Stem>)>>,
}

impl SignMoves<'_, '_> {
    /// Leans the line of a sign, so that it goes from its place to the middle of the lower edge of
    /// the box when that is so far to the `side`. The result is how long the line has to be.
    pub fn lean(&mut self, parts: &Children, side: f32, height: f32) -> f32 {
        let length = side.hypot(height);
        for part in parts {
            if let Ok((mut transform, is_stem)) = self.parts.get_mut(*part) {
                // The line is turned around its middle, and has pushed the box up.
                let more = length - height;
                transform.set_if_neq(match is_stem {
                    true => UiTransform {
                        translation: Val2::px(side / 2.0, more / 2.0),
                        rotation: Rot2::radians(side.atan2(height)),
                        ..default()
                    },
                    false => UiTransform::from_translation(Val2::px(side, more)),
                });
            }
        }
        length
    }
}

/// Where the box of a sign belongs in a window that has `room` for signs: as in
/// [`SignParts::stand`], but if it would be above that room, it is at the side of the others
/// instead, as close to its place as possible.
pub fn place_in(room: Rect, foot: Vec2, size: Vec2, taken: &[Rect]) -> Rect {
    let rect = |x: f32, bottom: f32| {
        let corner = Vec2::new(x - size.x / 2.0, bottom - size.y);
        Rect::from_corners(corner, corner + size)
    };
    let wanted = foot.y - STEM;
    let above = rect(foot.x, free_bottom(taken, foot.x, wanted, size));
    // Whoever is out of view can take their sign along.
    if above.min.y >= room.min.y || !room.contains(foot) {
        return above;
    }
    let lowest = wanted.max(room.min.y + size.y);
    let steps = (room.width() / STEP) as i32;
    let sides = (0..=steps).flat_map(|it| [it, -it]);
    let places = sides.filter_map(|it| {
        let x = foot.x + it as f32 * STEP;
        let place = rect(x, free_bottom(taken, x, lowest, size));
        let is_in =
            place.min.y >= room.min.y && place.min.x >= room.min.x && place.max.x <= room.max.x;
        let line = Vec2::new(x - foot.x, place.max.y - foot.y);
        is_in.then_some((line.length(), place))
    });
    let best = places.min_by(|a, b| a.0.total_cmp(&b.0));
    let best = best.map(|it| it.1);
    let best = best.or_else(|| place_anywhere(room, Vec2::new(foot.x, lowest), size, taken));
    // Without any room at all, it is better in front of another one than out of the window.
    best.unwrap_or(rect(foot.x, room.min.y + size.y))
}

/// The closest free place for a box that should have the middle of its lower edge at `wanted`, also
/// if that is further down.
fn place_anywhere(room: Rect, wanted: Vec2, size: Vec2, taken: &[Rect]) -> Option<Rect> {
    let space = Vec2::new(size.x / 2.0, size.y);
    let columns = (room.width() / STEP) as i32;
    let rows = (room.height() / STEP) as i32;
    let mut best: Option<(f32, Rect)> = None;
    for row in 0..=rows {
        let down = row as f32 * STEP;
        if best.is_some_and(|it| it.0 <= down) {
            break;
        }
        for column in (0..=columns).flat_map(|it| [it, -it]) {
            let way = Vec2::new(column as f32 * STEP, down);
            if best.is_some_and(|it| it.0 <= way.length()) {
                break;
            }
            let bottom = wanted + way;
            let place = Rect::from_corners(bottom - space, bottom + space.with_y(0.0));
            let around = place.inflate(SPACE - 0.5);
            let is_free = || !taken.iter().any(|it| overlap(around, *it));
            if room.contains(place.min) && room.contains(place.max) && is_free() {
                best = Some((way.length(), place));
            }
        }
    }
    best.map(|it| it.1)
}

fn overlap(a: Rect, b: Rect) -> bool {
    a.min.x < b.max.x && b.min.x < a.max.x && a.min.y < b.max.y && b.min.y < a.max.y
}

/// What moves an anchor to a place in the window.
pub fn at(place: Vec2) -> UiTransform {
    UiTransform::from_translation(Val2::px(place.x, place.y))
}

/// How low the bottom of a sign can be in the window, so that it is in front of none of what is
/// `taken`. It is `bottom` or above. The sign has this `size`, and its middle is at `x`.
pub fn free_bottom(taken: &[Rect], x: f32, mut bottom: f32, size: Vec2) -> f32 {
    let left = x - size.x / 2.0 - SPACE;
    let right = x + size.x / 2.0 + SPACE;
    loop {
        let in_the_way = taken.iter().filter(|it| {
            let is_beside = it.max.x < left || it.min.x > right;
            !is_beside && it.min.y - SPACE < bottom && it.max.y > bottom - size.y
        });
        match in_the_way.map(|it| it.min.y).reduce(f32::min) {
            Some(top) => bottom = top - SPACE,
            None => return bottom,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_go_to_the_side_if_there_is_no_room_above() {
        let room = Rect::new(0.0, 36.0, 1200.0, 700.0);
        let size = Vec2::new(150.0, 24.0);
        let foot = Vec2::new(600.0, 200.0);
        let mut taken = Vec::new();
        for _ in 0..30 {
            let place = place_in(room, foot, size, &taken);
            assert!(place.min.y >= 36.0 && place.max.y <= 178.0, "{place:?}");
            assert!(place.min.x >= 0.0 && place.max.x <= 1200.0, "{place:?}");
            for other in &taken {
                assert!(place.intersect(*other).is_empty(), "{place:?} {other:?}");
            }
            taken.push(place);
        }
        // As long as there is room, they are above each other.
        assert!(taken[..5].iter().all(|it| it.center().x == 600.0));
        assert!(taken[5].center().x != 600.0);

        // Close to the upper edge, they are still in view, and so is one without any room.
        let place = place_in(room, Vec2::new(600.0, 50.0), size, &[]);
        assert_eq!(place.min.y, 36.0);
        assert_eq!(place_in(room, foot, size, &[room]).min.y, 36.0);

        // If everything above them is full, they go further down.
        let foot = Vec2::new(600.0, 80.0);
        let mut taken = Vec::new();
        for _ in 0..30 {
            let place = place_in(room, foot, size, &taken);
            assert!(taken.iter().all(|it| !overlap(place, *it)), "{place:?}");
            assert!(room.contains(place.min) && room.contains(place.max));
            taken.push(place);
        }
        assert!(taken.iter().any(|it| it.min.y > foot.y));
    }

    #[test]
    fn signs_go_up_until_nothing_is_in_the_way() {
        let size = Vec2::new(80.0, 24.0);
        let other = |x: f32, top: f32| Rect::new(x - 40.0, top, x + 40.0, top + 24.0);
        let bottom = |taken: &[Rect]| free_bottom(taken, 100.0, 200.0, size);
        assert_eq!(bottom(&[]), 200.0);
        // Beside it, below it and far above it.
        for taken in [
            other(190.0, 180.0),
            other(100.0, 210.0),
            other(100.0, 100.0),
        ] {
            assert_eq!(bottom(&[taken]), 200.0);
        }
        // One on top of the other.
        let taken = [other(120.0, 180.0), other(90.0, 140.0)];
        assert_eq!(bottom(&taken[..1]), 180.0 - SPACE);
        assert_eq!(bottom(&taken), 140.0 - SPACE);
    }
}
