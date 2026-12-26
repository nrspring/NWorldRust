//! Shows from far away where the deposits are, with a marker for each of them. They always have
//! about the same size in the window, however far away they are. Those of deposits that somebody
//! uses already are gone from close by, because a building says enough about it.

use bevy::{
    asset::{RenderAssetUsages, embedded_asset},
    camera::visibility::NoFrustumCulling,
    mesh::{Indices, PrimitiveTopology},
    pbr::MaterialPlugin,
    prelude::*,
};

use crate::{
    Step,
    camera::Viewpoint,
    controls::Keys,
    grid::smooth_step,
    map::{Amount, Deposit, WorldMap},
    sight::height_at,
    surface::{LandMaterial, MaterialFor, OnMap, show_look},
};

pub struct MarkersPlugin;

impl Plugin for MarkersPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "markers.wesl");
        app.add_plugins(MaterialPlugin::<LandMaterial<Marker>>::default())
            .init_resource::<MaterialFor<Marker>>()
            .init_resource::<Markers>()
            .init_resource::<Drawn>()
            .add_systems(
                Update,
                (use_key, show_look::<Marker>, draw_markers)
                    .chain()
                    .in_set(Step::Show)
                    .run_if(resource_exists::<Viewpoint>)
                    .run_if(resource_exists::<WorldMap>),
            );
    }
}

/// From how close by there are no markers for deposits that are in use, as window pixels per map
/// pixel. `markers.wesl` has the same number.
const CLOSE: f32 = 3.5;

/// How the user wants to see deposits from far away.
#[derive(Resource)]
pub struct Markers {
    pub are_shown: bool,
    /// The deposits with something on them that takes what is there, such as a mine.
    pub in_use: Vec<Deposit>,
}

impl Default for Markers {
    fn default() -> Self {
        Self {
            are_shown: true,
            in_use: Vec::new(),
        }
    }
}

impl Markers {
    /// All deposits that have a marker which isn't behind the camera, with about where its disc is
    /// in the window at the moment.
    pub fn discs(&self, viewpoint: &Viewpoint, map: &WorldMap) -> Vec<(Deposit, Vec2)> {
        /// How far above the ground the pins end, in map pixels, and how far above that the middle
        /// of a disc is, in window pixels. `markers.wesl` is more exact about both.
        const ABOVE: f32 = 1.0;
        const PIN: f32 = 18.0;

        if !self.are_shown {
            return Vec::new();
        }
        let tilted = smooth_step(0.1, 0.6, viewpoint.tilt().sin());
        map.deposits()
            .map(|deposit| {
                let center = deposit.center();
                let height = height_at(map, center) + ABOVE * tilted;
                (*deposit, Vec3::new(center.x, height, center.y))
            })
            .filter(|(deposit, place)| {
                let is_close = || viewpoint.scale_at(*place) > CLOSE;
                viewpoint.is_ahead(*place) && !(self.in_use.contains(deposit) && is_close())
            })
            .map(|(deposit, place)| {
                let disc = viewpoint.cursor_at(place) - Vec2::new(0.0, PIN * tilted);
                (deposit, disc)
            })
            .collect()
    }
}

#[derive(Clone, TypePath)]
struct Marker;

impl OnMap for Marker {
    const SHADER: &str = "markers.wesl";
    const ALPHA: AlphaMode = AlphaMode::Blend;
    const LAYER: f32 = 1.0;
}

/// The markers that there are at the moment. All of them are a single mesh.
#[derive(Resource, Default)]
struct Drawn {
    /// Whether somebody uses them, too.
    deposits: Vec<(Deposit, bool)>,
    entity: Option<Entity>,
}

fn use_key(keys: Keys, mut markers: ResMut<Markers>) {
    if keys.just_pressed(KeyCode::KeyM) {
        markers.are_shown = !markers.are_shown;
    }
}

fn draw_markers(
    map: Res<WorldMap>,
    markers: Res<Markers>,
    material: Res<MaterialFor<Marker>>,
    mut drawn: ResMut<Drawn>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut commands: Commands,
) {
    let mut wanted: Vec<(Deposit, bool)> = match markers.are_shown {
        true => map
            .deposits()
            .map(|it| (*it, markers.in_use.contains(it)))
            .collect(),
        false => Vec::new(),
    };
    // Those further south are in front of the others, as long as north is up.
    wanted.sort_by_key(|(deposit, _)| (deposit.y, deposit.x));
    if drawn.deposits == wanted {
        return;
    }
    if let Some(entity) = drawn.entity.take() {
        commands.entity(entity).despawn();
    }
    if !wanted.is_empty() {
        let markers = (
            Name::new("Markers"),
            Mesh3d(meshes.add(mesh(&wanted))),
            MeshMaterial3d(material.0.clone()),
            NoFrustumCulling,
        );
        drawn.entity = Some(commands.spawn(markers).id());
    }
    drawn.deposits = wanted;
}

/// Four corners for each marker, which `markers.wesl` puts where they belong. The position has
/// the place on the map and the amount, which is higher for those that are in use, and the normal
/// says which corner it is and what of.
fn mesh(deposits: &[(Deposit, bool)]) -> Mesh {
    const CORNERS: [(f32, f32); 4] = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];

    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut indices = Vec::new();
    for (deposit, is_used) in deposits {
        let first = positions.len() as u32;
        let amount = deposit.amount as usize + Amount::ALL.len() * usize::from(*is_used);
        let Vec2 { x, y } = deposit.center();
        for (across, up) in CORNERS {
            positions.push([x, amount as f32, y]);
            normals.push([across, up, f32::from(deposit.mineral as u8)]);
        }
        indices.extend([0, 1, 2, 0, 2, 3].map(|corner| first + corner));
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_indices(Indices::U32(indices))
}

#[cfg(test)]
mod tests {
    use bevy::mesh::VertexAttributeValues;

    use super::*;
    use crate::map::Mineral;

    #[test]
    fn every_deposit_has_four_corners_that_can_be_seen() {
        let deposits = [
            Deposit {
                mineral: Mineral::Oil,
                amount: Amount::Large,
                x: 7,
                y: 9,
            },
            Deposit {
                mineral: Mineral::Stone,
                amount: Amount::Small,
                x: 20,
                y: 30,
            },
        ];
        let [oil, stone] = deposits;
        let mesh = mesh(&[(oil, false), (stone, true)]);
        let vectors = |attribute| match mesh.attribute(attribute) {
            Some(VertexAttributeValues::Float32x3(values)) => values.clone(),
            _ => panic!("there should be vectors"),
        };
        let positions = vectors(Mesh::ATTRIBUTE_POSITION);
        assert_eq!(positions[..4], [[7.5, 2.0, 9.5]; 4]);
        assert_eq!(positions[4..], [[20.5, 3.0, 30.5]; 4]);
        let corners = vectors(Mesh::ATTRIBUTE_NORMAL);
        assert!(corners[..4].iter().all(|corner| corner[2] == 2.0));
        assert!(corners[4..].iter().all(|corner| corner[2] == 0.0));

        // Seen from the front, corners go around to the left.
        let indices: Vec<usize> = mesh.indices().unwrap().iter().collect();
        assert_eq!(indices.len(), 12);
        for triangle in indices.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|at| Vec3::from(corners[triangle[at]]).xy());
            assert!((b - a).perp_dot(c - a) > 0.0);
        }
    }
}
