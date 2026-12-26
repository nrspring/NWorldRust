//! The signs that stand over places on the map: a flag and a name on a short line. Cities have
//! them, and so do people.

use bevy::{prelude::*, text::LineBreak};
use world_view_bevy::widgets::{BRASS, INK, PAPER, bold};

use crate::{colors::CountryColor, flag::small_flag};

/// How far the line below a name goes up from its place, in window pixels.
pub const STEM: f32 = 22.0;

/// How much space there is at least between a sign and what is below it.
pub const SPACE: f32 = 5.0;

/// The box with the name.
#[derive(Component)]
pub struct Plate;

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

/// Adds a sign to a layer. `marker` is what tells whose it is. It is hidden until something has put
/// it where it belongs.
pub fn spawn_sign(
    layer: &mut ChildSpawnerCommands,
    marker: impl Bundle,
    name: &str,
    color: CountryColor,
) {
    // It has no size, and what is in it is centered above it.
    let anchor = Node {
        position_type: PositionType::Absolute,
        width: px(0),
        height: px(0),
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        justify_content: JustifyContent::End,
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
    layer
        .spawn((
            marker,
            anchor,
            UiTransform::default(),
            Visibility::Hidden,
            Pickable::IGNORE,
        ))
        .with_children(|anchor| {
            anchor
                .spawn((
                    Plate,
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
            anchor.spawn((
                Stem,
                stem,
                BackgroundColor(BRASS.with_alpha(0.7)),
                Pickable::IGNORE,
            ));
            anchor.spawn((Gap, gap, Pickable::IGNORE));
        });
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
