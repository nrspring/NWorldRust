//! The pins over buildings. They look like those of the deposits, but have the color of the country
//! that the building belongs to, and a sign for what kind of building that is. Those that take
//! something from the ground have the same sign as the deposit. `building_signs.rs` puts the pins
//! where they belong.

use bevy::{
    asset::{AssetPath, embedded_asset, embedded_path},
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
};
use world_view_bevy::camera::Viewpoint;

use crate::day::{BuildingKind, BuildingSize};

/// How far below the middle of the disc the tip is, how far around the disc something is drawn, and
/// how far below the tip. All of that is in radii of the disc. `pin.wesl` has the same numbers.
const TIP: f32 = 1.9;
const REACH: f32 = 1.35;
const BELOW: f32 = 0.2;

/// From this distance on, no pin is shown, in map pixels, or from several times the distance to the
/// middle of the view on. This is the same as for deposits.
const FARTHEST: f32 = 500.0;
const FARTHEST_IN_VIEW: f32 = 5.0;

/// How large a map pixel is in the window until pins get smaller, and until they are gone, in
/// window pixels. The buildings of a region are so close together that they would cover each other
/// after that. This isn't so for those that are on a deposit.
const CLOSE: f32 = 3.5;
const FAR: f32 = 2.5;

/// From this brightness on, a color needs a dark sign.
const BRIGHT: f32 = 0.4;

/// The colors of the sign.
const INK: LinearRgba = LinearRgba::rgb(0.012, 0.016, 0.026);
const PAPER: LinearRgba = LinearRgba::rgb(0.85, 0.81, 0.72);

pub struct PinsPlugin;

impl Plugin for PinsPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "pin.wesl");
        app.add_plugins(UiMaterialPlugin::<Pin>::default());
    }
}

/// How a pin is drawn.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug, PartialEq)]
pub struct Pin {
    #[uniform(0)]
    color: LinearRgba,
    #[uniform(0)]
    sign_color: LinearRgba,
    #[uniform(0)]
    sign: u32,
}

impl UiMaterial for Pin {
    fn fragment_shader() -> ShaderRef {
        let path = AssetPath::from_path_buf(embedded_path!("pin.wesl"));
        path.with_source("embedded").into()
    }
}

impl Pin {
    pub fn new(kind: BuildingKind, color: Color) -> Self {
        let sign_color = match color.luminance() > BRIGHT {
            true => INK,
            false => PAPER,
        };
        Self {
            color: color.into(),
            sign_color,
            sign: sign_of(kind),
        }
    }
}

/// The number of a sign in `pin.wesl`.
fn sign_of(kind: BuildingKind) -> u32 {
    match kind {
        // A tree, a boulder, an ingot, a crystal and a drop.
        BuildingKind::Sawmill => 0,
        BuildingKind::Quarry => 1,
        BuildingKind::IronMine => 2,
        BuildingKind::SulphurMine => 3,
        BuildingKind::OilWell => 4,
        // A keg and an anvil.
        BuildingKind::PowderMill => 10,
        BuildingKind::Ironworks => 11,
        // A sword, a cannon, a horseshoe, an anchor and a tower.
        BuildingKind::Barracks => 5,
        BuildingKind::ArtilleryRange => 6,
        BuildingKind::Stable => 7,
        BuildingKind::Shipyard => 8,
        BuildingKind::Fort => 9,
    }
}

/// How large the pin for a kind of building at a place is in the window, compared to its usual
/// size. Those further away than the middle of the view are smaller, and very far away, there are
/// none.
pub fn scale_at(viewpoint: &Viewpoint, kind: BuildingKind, place: Vec3) -> f32 {
    let room = match kind.mineral() {
        Some(_) => 1.0,
        None => ((viewpoint.scale_at(place) - FAR) / (CLOSE - FAR)).clamp(0.0, 1.0),
    };
    let (distance, clear) = (viewpoint.eye().distance(place), viewpoint.distance());
    let farthest = FARTHEST.max(FARTHEST_IN_VIEW * clear);
    let left = ((farthest - distance) / (0.3 * farthest)).clamp(0.0, 1.0);
    (1.1 * clear / distance.max(1e-3)).clamp(0.55, 1.0) * left * room
}

/// How large its node is at a scale, in window pixels.
pub fn size_of(size: BuildingSize, scale: f32) -> Vec2 {
    let radius = match size {
        BuildingSize::Small => 9.5,
        BuildingSize::Medium => 10.5,
        BuildingSize::Large => 11.5,
    };
    let whole = Vec2::new(2.0 * REACH, REACH + TIP + BELOW);
    // Half a pixel more or less doesn't matter, and it doesn't need a new layout for that.
    (2.0 * scale * radius * whole).round() / 2.0
}

/// How much of a node that is this high is below the tip.
pub fn below_tip(height: f32) -> f32 {
    height * BELOW / (REACH + TIP + BELOW)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::colors::CountryColor;

    #[test]
    fn every_kind_has_its_own_sign() {
        let signs: HashSet<_> = BuildingKind::ALL.into_iter().map(sign_of).collect();
        assert_eq!(signs.len(), BuildingKind::ALL.len());
        assert!(signs.iter().all(|it| *it < 12));
    }

    #[test]
    fn signs_stand_out_from_the_color_of_the_country() {
        let dark = CountryColor::ALL.map(|color| {
            let pin = Pin::new(BuildingKind::Fort, color.into());
            pin.sign_color == INK
        });
        // Only yellow is that bright.
        assert_eq!(dark.iter().filter(|it| **it).count(), 1);
        assert!(dark[2]);
    }

    #[test]
    fn pins_get_smaller_with_the_distance() {
        let viewpoint = Viewpoint::new(Vec2::splat(2_000.0), Vec2::new(1600.0, 900.0));
        let (eye, clear) = (viewpoint.eye(), viewpoint.distance());
        let scale_of = |kind, share| scale_at(&viewpoint, kind, eye - share * clear * Vec3::Y);
        let scale = |share: f32| scale_of(BuildingKind::Quarry, share);
        assert_eq!(scale(0.5), 1.0);
        assert_eq!(scale(1.0), 1.0);
        assert!((scale(1.5) - 1.1 / 1.5).abs() < 1e-3);
        assert_eq!(scale(3.0), 0.55);
        assert_eq!(scale(5.1), 0.0);
        // From up here, all of the map is in the window, and there is no room for the others.
        assert!(viewpoint.scale() < FAR);
        assert_eq!(scale_of(BuildingKind::Barracks, 1.0), 0.0);
        assert_eq!(scale_of(BuildingKind::Barracks, 0.1), 1.0);
        let size = size_of(BuildingSize::Large, 1.0);
        assert_eq!(size, Vec2::new(31.0, 39.5));
        assert!(size_of(BuildingSize::Small, 1.0).x < size.x);
        assert!((2.0..2.5).contains(&below_tip(size.y)));
    }
}
