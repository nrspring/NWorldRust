//! The mark on the ground that shows what a click would change, such as the edge of a brush.

use bevy::prelude::*;

use crate::picture::Color;

/// Shows on the map what the left mouse button would change. The program sets it between
/// `Step::Navigate` and `Step::Show`.
#[derive(Resource, Default, Clone, Copy, PartialEq)]
pub struct Mark(pub Option<Marked>);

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
