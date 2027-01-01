//! The mark on the ground that shows what a click would change, such as the edge of a brush.

use bevy::prelude::*;

use crate::picture::Color;

/// Shows on the map what the left mouse button would change. The program sets it between
/// `Step::Navigate` and `Step::Show`.
#[derive(Resource, Default, Clone, Copy, PartialEq)]
pub struct Mark(pub Option<Marked>);

/// How far somebody can shoot: from this map position, that many map pixels. Ships can only shoot to
/// both sides. For those, there is also the direction in which the bow points. The program sets it
/// between `Step::Navigate` and `Step::Show`, and `brush.wesl` draws a broken red line there.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq)]
pub struct FiringRange(pub Option<(Vec2, f32)>, pub Option<Vec2>);

#[derive(Clone, Copy, PartialEq)]
pub struct Marked {
    /// A map position.
    pub center: Vec2,
    /// How far it reaches from there, in map pixels.
    pub reach: f32,
    pub shape: Shape,
    /// The color of what it becomes, unless that is different everywhere.
    pub color: Option<Color>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Round,
    Square,
}
