//! What the buildings of cities look like. They are models like all others, and the names of
//! their files say what they are for: there can be any number of cottages, for example, as
//! `cottage_1`, `cottage_2` and so on.
//!
//! No two houses next to each other should look the same, so their walls and roofs get slightly
//! different colors. For that, the materials in the files have to be called `Walls` and `Roof`.
//! From afar, there is only a simple shape for each house, which this works out from its model.

use std::{
    collections::{HashMap, HashSet},
    f32::consts::FRAC_PI_2,
};

use bevy::{
    asset::RenderAssetUsages,
    camera::primitives::Aabb,
    gltf::Gltf,
    math::Affine3A,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

use crate::{
    camera::Viewpoint,
    city_ground::Roof,
    city_plan::{Building, Kind},
    city_site::Quad,
    map::Biome,
    model_files::ModelFiles,
    model_parts::{Contents, Corner, Finish, Part, Pictures, Piece, read},
    models::{ModelMaterial, Outside, Shape},
    noise::Rng,
};

/// What the walls and the roofs of houses are multiplied by, for some variety. In deserts, there
/// are other ones.
const WALLS: [Vec3; 6] = [
    Vec3::new(1.0, 1.0, 1.0),
    Vec3::new(1.16, 1.12, 1.05),
    Vec3::new(1.06, 0.93, 0.7),
    Vec3::new(1.08, 0.84, 0.7),
    Vec3::new(0.84, 0.87, 0.88),
    Vec3::new(1.0, 0.96, 0.86),
];
const ROOFS: [Vec3; 5] = [
    Vec3::new(1.0, 1.0, 1.0),
    Vec3::new(1.2, 1.02, 0.9),
    Vec3::new(0.78, 0.74, 0.74),
    Vec3::new(1.0, 0.82, 0.68),
    Vec3::new(0.9, 0.92, 0.92),
];
const DRY_WALLS: [Vec3; 4] = [
    Vec3::new(1.15, 1.02, 0.82),
    Vec3::new(1.08, 0.88, 0.62),
    Vec3::new(1.25, 1.18, 1.05),
    Vec3::new(1.02, 0.8, 0.58),
];
const DRY_ROOFS: [Vec3; 3] = [
    Vec3::new(1.25, 1.15, 0.9),
    Vec3::new(1.1, 0.95, 0.72),
    Vec3::new(1.4, 1.25, 1.0),
];

/// The color of snow on a roof that is seen from afar. From close up, `models.wesl` has it.
const SNOW: Vec3 = Vec3::new(0.76, 0.8, 0.85);

/// How far the simple roofs reach out over the walls, in map pixels.
const EAVES: f32 = 0.04;

impl Kind {
    /// What the names of its models begin with.
    pub fn name(self) -> &'static str {
        match self {
            Self::Cottage => "cottage",
            Self::Townhouse => "townhouse",
            Self::Block => "city_block",
            Self::Church => "church",
            Self::MarketHall => "market_hall",
            Self::TownHall => "town_hall",
            Self::Cathedral => "cathedral",
        }
    }

    /// Whether a model with this name is one for these buildings: it can have a number.
    fn has(self, name: &str) -> bool {
        name.strip_prefix(self.name()).is_some_and(|rest| {
            let number = rest.strip_prefix('_');
            rest.is_empty() || number.is_some_and(|number| number.parse::<u32>().is_ok())
        })
    }

    /// Whether there are many of them, so that they don't have to look the same.
    pub fn is_house(self) -> bool {
        matches!(self, Self::Cottage | Self::Townhouse | Self::Block)
    }
}

/// The kinds of buildings that there is no model for. They are missing in all cities.
pub fn missing(files: &ModelFiles) -> impl Iterator<Item = Kind> {
    let has_model = |kind: &Kind| files.names().any(|name| kind.has(name));
    Kind::ALL.into_iter().filter(move |kind| !has_model(kind))
}

/// How a building differs from others with the same model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Dress {
    walls: usize,
    roof: usize,
    is_dry: bool,
    is_snowy: bool,
}

impl Dress {
    fn of(building: &Building, biome: Biome) -> Self {
        let mut random = Rng::new(building.whim.into()).fork(3);
        let is_dry = biome == Biome::Desert;
        let (walls, roof) = match (building.kind.is_house(), is_dry) {
            (false, _) => (0, 0),
            (true, false) => (random.index(WALLS.len()), random.index(ROOFS.len())),
            (true, true) => (random.index(DRY_WALLS.len()), random.index(DRY_ROOFS.len())),
        };
        Self {
            walls,
            roof,
            is_dry,
            is_snowy: biome == Biome::Snow,
        }
    }

    fn tint(self, part: Part) -> Vec3 {
        match (part, self.is_dry) {
            (Part::Walls, false) => WALLS[self.walls],
            (Part::Walls, true) => DRY_WALLS[self.walls],
            (Part::Roof, false) => ROOFS[self.roof],
            (Part::Roof, true) => DRY_ROOFS[self.roof],
            (Part::Other, _) => Vec3::ONE,
        }
    }
}

/// A building from a file.
struct Original {
    shape: Shape,
    pieces: Vec<Piece>,
    simple: Simple,
}

impl Original {
    fn read(file: &Handle<Gltf>, contents: &mut Contents, known: &mut Pictures) -> Option<Self> {
        let (shape, pieces) = read(file, contents, known)?;
        let mut surface = Surface::default();
        for piece in &pieces {
            let picture = piece.material.base_color_texture.as_ref();
            let picture = picture.and_then(|picture| contents.pictures.get(picture));
            surface.add(&piece.corners, &piece.indices, picture);
        }
        Some(Self {
            shape,
            pieces,
            simple: surface.simplify(&shape),
        })
    }
}

/// The meshes that a building consists of, with their materials.
pub type Dressed = Vec<(Handle<Mesh>, Handle<ModelMaterial>)>;

/// All models for buildings that are loaded.
#[derive(Resource, Default)]
pub struct CityModels {
    /// The names of the models that there are.
    names: Vec<String>,
    /// Those that can't be used have nothing.
    originals: HashMap<String, Option<Original>>,
    dressed: HashMap<(String, Dress), Dressed>,
    /// With and without snow.
    materials: HashMap<(Finish, bool), Handle<ModelMaterial>>,
    pictures: Pictures,
    /// The one for simple shapes.
    plain: Option<Handle<ModelMaterial>>,
    /// Changes when buildings look different from before. It is 0 until all models are loaded.
    pub version: u32,
}

/// Loads the models, and follows when their files change.
pub fn load_city_models(
    mut models: ResMut<CityModels>,
    mut files: ResMut<ModelFiles>,
    mut events: MessageReader<AssetEvent<Gltf>>,
    mut contents: Contents,
) {
    let models = models.bypass_change_detection();
    let names: Vec<String> = files
        .names()
        .filter(|name| Kind::ALL.iter().any(|kind| kind.has(name)))
        .map(Into::into)
        .collect();
    let mut is_new = models.names != names;
    let changed: HashSet<AssetId<Gltf>> = events
        .read()
        .filter_map(|event| match event {
            AssetEvent::LoadedWithDependencies { id } => Some(*id),
            _ => None,
        })
        .collect();
    for name in &names {
        let file = files.bypass_change_detection().load(name, &contents.server);
        if models.originals.contains_key(name) && !changed.contains(&file.id()) {
            continue;
        }
        let state = contents.server.recursive_dependency_load_state(file);
        let original = if state.is_loaded() {
            Original::read(file, &mut contents, &mut models.pictures)
        } else if state.is_failed() {
            None
        } else {
            // They only show up all at once.
            return;
        };
        models.originals.insert(name.clone(), original);
        is_new = true;
    }
    if is_new || models.version == 0 {
        models.names = names;
        models.dressed.clear();
        models.version += 1;
    }
}

impl CityModels {
    /// The name and the model of a building, if there is one. Another model for the same kind of
    /// building only changes those buildings that get it.
    fn model(&self, building: &Building) -> Option<(&String, &Original)> {
        let chance = |name: &str| {
            let letters = name
                .bytes()
                .fold(0xCBF2_9CE4_8422_2325_u64, |hash, letter| {
                    (hash ^ u64::from(letter)).wrapping_mul(0x0100_0000_01B3)
                });
            Rng::new(letters ^ u64::from(building.whim)).fork(4).seed()
        };
        let names = self.names.iter().filter(|name| building.kind.has(name));
        names
            .filter_map(|name| Some((name, self.originals.get(name)?.as_ref()?)))
            .max_by_key(|(name, _)| chance(name))
    }

    pub fn shape(&self, building: &Building) -> Option<Shape> {
        Some(self.model(building)?.1.shape)
    }

    /// The meshes and materials for a building in some weather.
    pub fn dress(
        &mut self,
        building: &Building,
        biome: Biome,
        viewpoint: &Viewpoint,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<ModelMaterial>,
    ) -> Option<(Aabb, Dressed)> {
        let dress = Dress::of(building, biome);
        let (name, original) = self.model(building)?;
        let bounds = Aabb::from_min_max(original.shape.min, original.shape.max);
        let key = (name.clone(), dress);
        if let Some(dressed) = self.dressed.get(&key) {
            return Some((bounds, dressed.clone()));
        }
        let known = &self.materials;
        let new = |piece: &Piece| {
            let snow = if dress.is_snowy { 1.0 } else { 0.0 };
            ModelMaterial {
                base: piece.material.clone(),
                extension: Outside::new(viewpoint, snow),
            }
        };
        let pieces = original.pieces.iter().map(|piece| {
            let surface = (piece.finish, dress.is_snowy);
            let material = known.get(&surface).cloned();
            let material = material.unwrap_or_else(|| materials.add(new(piece)));
            (
                surface,
                meshes.add(piece.mesh(|part| dress.tint(part))),
                material,
            )
        });
        let mut dressed = Dressed::new();
        for (surface, mesh, material) in pieces.collect::<Vec<_>>() {
            self.materials.insert(surface, material.clone());
            dressed.push((mesh, material));
        }
        self.dressed.insert(key, dressed.clone());
        Some((bounds, dressed))
    }

    /// What there is of a building in a flat city.
    pub fn roof(&self, building: &Building, biome: Biome) -> Option<Roof> {
        let (_, original) = self.model(building)?;
        Some(original.simple.flat(building, Dress::of(building, biome)))
    }

    /// The material for simple shapes.
    pub fn plain(
        &mut self,
        viewpoint: &Viewpoint,
        materials: &mut Assets<ModelMaterial>,
    ) -> Handle<ModelMaterial> {
        let add = || {
            materials.add(ModelMaterial {
                base: StandardMaterial {
                    perceptual_roughness: 0.85,
                    ..default()
                },
                extension: Outside::new(viewpoint, 0.0),
            })
        };
        self.plain.get_or_insert_with(add).clone()
    }

    /// Adds the simple shape of a building that stands at some place.
    pub fn simplify(
        &self,
        building: &Building,
        biome: Biome,
        place: Affine3A,
        shapes: &mut SimpleShapes,
    ) {
        if let Some((_, original)) = self.model(building) {
            shapes.add(&original.simple, Dress::of(building, biome), place);
        }
    }
}

/// A house with nothing but walls and a roof.
#[derive(Clone, Copy, Debug)]
struct Simple {
    /// The walls, from north-west to south-east.
    base: Rect,
    bottom: f32,
    /// How high the lowest and the highest part of the roof is.
    eaves: f32,
    ridge: f32,
    /// Whether the ridge goes from east to west.
    is_wide: bool,
    walls: Vec3,
    roof: Vec3,
}

impl Simple {
    fn roof_color(&self, dress: Dress) -> Vec3 {
        if dress.is_snowy {
            SNOW
        } else {
            self.roof * dress.tint(Part::Roof)
        }
    }

    /// The roof on the ground below it.
    fn flat(&self, building: &Building, dress: Dress) -> Roof {
        let size = self.base.size();
        let ground = Quad {
            middle: building.place,
            heading: building.heading,
            size,
        };
        let middle = ground.at(self.base.center());
        Roof {
            ground: if self.is_wide {
                Quad { middle, ..ground }
            } else {
                Quad {
                    middle,
                    heading: building.heading + FRAC_PI_2,
                    size: size.yx(),
                }
            },
            color: self.roof_color(dress),
        }
    }
}

/// Adds up what the surface of a building is like. What is large counts more.
#[derive(Default)]
struct Surface {
    walls: Side,
    roof: Side,
    /// The heights of the roof and their squares, times its area.
    heights: (f32, f32),
    /// How much of the roof faces east or west, and how much north or south.
    facing: Vec2,
}

#[derive(Default)]
struct Side {
    area: f32,
    color: Vec3,
}

impl Side {
    fn average(&self) -> Vec3 {
        self.color / self.area.max(1e-6)
    }
}

impl Surface {
    fn add(&mut self, corners: &[Corner], indices: &[u32], picture: Option<&Image>) {
        for triangle in indices.as_chunks::<3>().0 {
            let [a, b, c] = triangle.map(|index| &corners[index as usize]);
            let across = (b.position - a.position).cross(c.position - a.position);
            let area = across.length() / 2.0;
            let up = a.up.y;
            if area < 1e-6 || up < -0.3 {
                continue;
            }
            let side = if up > 0.3 {
                &mut self.roof
            } else {
                &mut self.walls
            };
            side.area += area;
            side.color += area * color_of(a, b, c, picture);
            if up > 0.3 {
                let [a, b, c] = [a, b, c].map(|corner| corner.position.y);
                let squares = a * a + b * b + c * c + a * b + b * c + c * a;
                self.heights.0 += area * (a + b + c) / 3.0;
                self.heights.1 += area * squares / 6.0;
                self.facing += across.xz().abs() / 2.0;
            }
        }
    }

    fn simplify(&self, shape: &Shape) -> Simple {
        let area = self.roof.area.max(1e-6);
        let middle = self.heights.0 / area;
        // The heights of a roof that rises evenly are spread this far around the one in the middle.
        let spread = (3.0 * (self.heights.1 / area - middle * middle).max(0.0)).sqrt();
        let highest = shape.max.y;
        Simple {
            base: shape.base,
            bottom: shape.min.y,
            eaves: (middle - spread).clamp(0.2 * highest, highest),
            ridge: (middle + spread).clamp(0.2 * highest, highest),
            is_wide: self.facing.y > self.facing.x,
            walls: self.walls.average(),
            roof: self.roof.average(),
        }
    }
}

/// The average color of a triangle.
fn color_of(a: &Corner, b: &Corner, c: &Corner, picture: Option<&Image>) -> Vec3 {
    let Some(picture) = picture else {
        return a.color;
    };
    let size = picture.size();
    let shares = [
        (0.34, 0.33, 0.33),
        (0.7, 0.15, 0.15),
        (0.15, 0.7, 0.15),
        (0.15, 0.15, 0.7),
    ];
    let colors = shares.map(|(at_a, at_b, at_c)| {
        let uv = at_a * a.uv + at_b * b.uv + at_c * c.uv;
        let pixel = ((uv - uv.floor()) * size.as_vec2()).as_uvec2();
        let pixel = pixel.min(size.saturating_sub(UVec2::ONE));
        let color = picture.get_color_at(pixel.x, pixel.y);
        color.map_or(Vec3::ONE, |color| color.to_linear().to_vec3())
    });
    a.color * colors.iter().sum::<Vec3>() / colors.len() as f32
}

/// The mesh for all buildings of a city that are too far away to see more than their shapes.
#[derive(Default)]
pub struct SimpleShapes {
    positions: Vec<[f32; 3]>,
    ups: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl SimpleShapes {
    pub fn is_empty(&self) -> bool {
        self.positions.is_empty()
    }

    pub fn into_mesh(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.ups)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
        .with_inserted_indices(Indices::U32(self.indices))
    }

    fn add(&mut self, simple: &Simple, dress: Dress, place: Affine3A) {
        let Simple {
            base, eaves, ridge, ..
        } = *simple;
        let walls = simple.walls * dress.tint(Part::Walls);
        let roof = simple.roof_color(dress);
        // As if the ridge went along x. `turn` puts it where it belongs.
        let half = base.half_size();
        let half = if simple.is_wide { half } else { half.yx() };
        let turn = |x: f32, y: f32, z: f32| {
            let offset = if simple.is_wide {
                Vec2::new(x, z)
            } else {
                Vec2::new(z, -x)
            };
            let place = base.center() + offset;
            Vec3::new(place.x, y, place.y)
        };
        let bottom = simple.bottom;
        let mut face = |corners: &[Vec3], color: Vec3| {
            let corners: Vec<Vec3> = corners
                .iter()
                .map(|it| place.transform_point3(*it))
                .collect();
            let up = (corners[1] - corners[0]).cross(corners[2] - corners[0]);
            let first = self.positions.len() as u32;
            for corner in &corners {
                self.positions.push(corner.to_array());
                self.ups.push(up.normalize_or(Vec3::Y).to_array());
                self.colors.push(color.extend(1.0).to_array());
            }
            for next in 1..corners.len() as u32 - 1 {
                self.indices.extend([first, first + next, first + next + 1]);
            }
        };
        let Vec2 { x, y: z } = half;
        for side in [1.0, -1.0] {
            let (x, z) = (side * x, side * z);
            let along = [
                turn(-x, bottom, z),
                turn(x, bottom, z),
                turn(x, eaves, z),
                turn(-x, eaves, z),
            ];
            face(&along, walls);
            let end = [
                turn(x, bottom, z),
                turn(x, bottom, -z),
                turn(x, eaves, -z),
                turn(x, ridge, 0.0),
                turn(x, eaves, z),
            ];
            face(&end, walls);
            let (x, z) = (x + side * EAVES, z + side * EAVES);
            // It also gets lower out there.
            let edge = eaves - (ridge - eaves) * EAVES / half.y;
            let roof_side = [
                turn(-x, edge, z),
                turn(x, edge, z),
                turn(x, ridge, 0.0),
                turn(-x, ridge, 0.0),
            ];
            face(&roof_side, roof);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;

    fn building(kind: Kind, whim: u32) -> Building {
        Building {
            kind,
            place: Vec2::ZERO,
            heading: 0.0,
            whim,
        }
    }

    /// Four walls and a gable roof, with the ridge from north to south.
    fn house() -> (Vec<Corner>, Vec<u32>) {
        let mut corners = Vec::new();
        let mut face = |places: [Vec3; 4], part| {
            let up = (places[1] - places[0])
                .cross(places[2] - places[0])
                .normalize();
            for number in [0, 1, 2, 0, 2, 3] {
                corners.push(Corner {
                    position: places[number],
                    up,
                    uv: Vec2::ZERO,
                    color: if part == Part::Roof { Vec3::X } else { Vec3::Y },
                    part,
                });
            }
        };
        for side in [1.0, -1.0] {
            let at = |x: f32, y, z: f32| Vec3::new(side * x, y, side * z);
            let wall = [
                at(-0.5, -0.3, 0.8),
                at(0.5, -0.3, 0.8),
                at(0.5, 1.0, 0.8),
                at(-0.5, 1.0, 0.8),
            ];
            face(wall, Part::Walls);
            let wall = [
                at(0.5, -0.3, 0.8),
                at(0.5, -0.3, -0.8),
                at(0.5, 1.0, -0.8),
                at(0.5, 1.0, 0.8),
            ];
            face(wall, Part::Walls);
            let roof = [
                at(0.5, 1.0, 0.8),
                at(0.5, 1.0, -0.8),
                at(0.0, 1.6, -0.8),
                at(0.0, 1.6, 0.8),
            ];
            face(roof, Part::Roof);
        }
        let indices = (0..corners.len() as u32).collect();
        (corners, indices)
    }

    fn original() -> Original {
        let (corners, indices) = house();
        let mut surface = Surface::default();
        surface.add(&corners, &indices, None);
        let places: Vec<Vec3> = corners.iter().map(|corner| corner.position).collect();
        let shape = Shape::around(&places).unwrap();
        Original {
            shape,
            pieces: Vec::new(),
            simple: surface.simplify(&shape),
        }
    }

    #[test]
    fn names_say_what_a_model_is_for() {
        assert!(Kind::Cottage.has("cottage_2") && Kind::Cottage.has("cottage"));
        assert!(!Kind::Cottage.has("cottages") && !Kind::Cottage.has("cottage_old"));
        assert!(!Kind::Townhouse.has("town_hall") && Kind::Block.has("city_block_12"));
    }

    #[test]
    fn a_new_model_leaves_the_other_houses_alone() {
        let mut models = CityModels::default();
        for number in 1..=4 {
            let name = format!("cottage_{number}");
            models.originals.insert(name.clone(), Some(original()));
            models.names.push(name);
        }
        let last = models.names.pop();
        let chosen = |models: &CityModels| -> Vec<String> {
            let houses = (0..400).map(|whim| building(Kind::Cottage, whim));
            houses
                .map(|it| models.model(&it).unwrap().0.clone())
                .collect()
        };
        let before = chosen(&models);
        for name in &models.names {
            let count = before.iter().filter(|it| *it == name).count();
            assert!((90..180).contains(&count), "{count}");
        }
        models.names.extend(last.clone());
        let after = chosen(&models);
        let others = after
            .iter()
            .zip(&before)
            .filter(|(after, before)| after != before);
        assert!(
            others
                .clone()
                .all(|(after, _)| Some(after) == last.as_ref())
        );
        assert!((60..140).contains(&others.count()));
        assert!(models.model(&building(Kind::Church, 0)).is_none());
    }

    #[test]
    fn simple_shapes_are_like_the_real_ones() {
        let simple = original().simple;
        assert!((simple.eaves - 1.0).abs() < 0.01, "{}", simple.eaves);
        assert!((simple.ridge - 1.6).abs() < 0.01, "{}", simple.ridge);
        assert!(!simple.is_wide);
        assert!(simple.walls.distance(Vec3::Y) < 1e-4);
        assert!(simple.roof.distance(Vec3::X) < 1e-4);
        assert_eq!(simple.bottom, -0.3);

        let mut shapes = SimpleShapes::default();
        assert!(shapes.is_empty());
        let dress = Dress::of(&building(Kind::Church, 0), Biome::Grassland);
        let place = Affine3A::from_translation(Vec3::new(5.0, 2.0, 7.0));
        shapes.add(&simple, dress, place);
        // All faces look out of the house, and it is as large as it should be.
        let middle = Vec3::new(5.0, 2.6, 7.0);
        for (position, up) in shapes.positions.iter().zip(&shapes.ups) {
            let [position, up] = [position, up].map(|it| Vec3::from(*it));
            assert!((position - middle).dot(up) > 0.0, "{position} {up}");
            assert!(
                (position - middle)
                    .abs()
                    .cmple(Vec3::new(0.6, 1.1, 0.9))
                    .all()
            );
        }
        let ridge = shapes.positions.iter().map(|it| it[1]).fold(0.0, f32::max);
        assert!((ridge - 3.6).abs() < 0.01);
    }

    #[test]
    fn roofs_lie_where_the_buildings_are() {
        // Its ridge goes from north to south as long as its front faces south.
        let house = Simple {
            base: Rect::new(-0.5, -0.8, 0.7, 0.8),
            ..original().simple
        };
        for (heading, middle, size) in [
            (PI, Vec2::new(5.1, 7.0), Vec2::new(1.2, 1.6)),
            (FRAC_PI_2, Vec2::new(5.0, 6.9), Vec2::new(1.6, 1.2)),
        ] {
            let building = Building {
                place: Vec2::new(5.0, 7.0),
                heading,
                ..building(Kind::Church, 0)
            };
            let dress = Dress::of(&building, Biome::Grassland);
            let Roof { ground, color } = house.flat(&building, dress);
            assert!(ground.middle.distance(middle) < 1e-4, "{}", ground.middle);
            let corners = ground.corners();
            let around = Rect::from_corners(corners[0], corners[2]);
            assert!(around.size().distance(size) < 1e-4, "{around:?}");
            let [ridge, _] = ground.axes();
            let along = if heading == PI { Vec2::Y } else { Vec2::X };
            assert!(ridge.dot(along).abs() > 0.999);
            assert!(color.distance(house.roof) < 1e-4);
        }
        let building = building(Kind::Cottage, 0);
        let dress = Dress::of(&building, Biome::Snow);
        assert_eq!(house.flat(&building, dress).color, SNOW);
    }

    #[test]
    fn only_houses_get_other_colors() {
        let colors = |kind, biome| {
            let looks = (0..60).map(|whim| Dress::of(&building(kind, whim), biome));
            looks.collect::<HashSet<_>>().len()
        };
        assert!(colors(Kind::Townhouse, Biome::Grassland) > 15);
        assert!(colors(Kind::Townhouse, Biome::Desert) > 8);
        assert_eq!(colors(Kind::Cathedral, Biome::Grassland), 1);
        assert!(Dress::of(&building(Kind::Church, 0), Biome::Snow).is_snowy);
    }
}
