//! What the buildings of cities look like. They are models like all others, and the names of
//! their files say what they are for: there can be any number of cottages, for example, as
//! `cottage_1`, `cottage_2` and so on.
//!
//! No two houses next to each other should look the same, so their walls and roofs get slightly
//! different colors. For that, the materials in the files have to be called `Walls` and `Roof`.
//! From afar, there is only a simple shape for each house, which this works out from its model.

use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
};

use bevy::{
    asset::RenderAssetUsages,
    camera::primitives::Aabb,
    ecs::system::SystemParam,
    gltf::{Gltf, GltfMaterial, GltfMesh, GltfNode},
    math::Affine3A,
    mesh::{Indices, PrimitiveTopology, VertexAttributeValues},
    pbr::gltf::standard_material_from_gltf_material,
    prelude::*,
};

use crate::{
    camera::Viewpoint,
    city_plan::{Building, Kind},
    map::Biome,
    mipmaps::with_mipmaps,
    model_files::ModelFiles,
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

/// What a part of a building is made of, as far as that matters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Walls,
    Roof,
    Other,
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

/// A corner of a building, as it is in the file.
#[derive(Clone, Copy, Debug)]
struct Corner {
    position: Vec3,
    up: Vec3,
    uv: Vec2,
    color: Vec3,
    part: Part,
}

/// Everything in a building that has the same surface.
struct Piece {
    material: StandardMaterial,
    finish: Finish,
    corners: Vec<Corner>,
    indices: Vec<u32>,
}

/// What tells materials apart. Their colors don't count, because those are in the meshes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Finish {
    picture: Option<AssetId<Image>>,
    roughness: u32,
    metallic: u32,
}

/// A building from a file.
struct Original {
    shape: Shape,
    pieces: Vec<Piece>,
    simple: Simple,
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
    /// The pictures by what they show. Many files bring the same one along.
    pictures: HashMap<u64, Handle<Image>>,
    /// The one for simple shapes.
    plain: Option<Handle<ModelMaterial>>,
    /// Changes when buildings look different from before. It is 0 until all models are loaded.
    pub version: u32,
}

/// Everything that is in the files.
#[derive(SystemParam)]
pub struct Contents<'w> {
    server: Res<'w, AssetServer>,
    files: Res<'w, Assets<Gltf>>,
    nodes: Res<'w, Assets<GltfNode>>,
    parts: Res<'w, Assets<GltfMesh>>,
    materials: Res<'w, Assets<GltfMaterial>>,
    meshes: ResMut<'w, Assets<Mesh>>,
    pictures: ResMut<'w, Assets<Image>>,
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
            read(file, &mut contents, &mut models.pictures)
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
            (surface, meshes.add(piece.mesh(dress)), material)
        });
        let mut dressed = Dressed::new();
        for (surface, mesh, material) in pieces.collect::<Vec<_>>() {
            self.materials.insert(surface, material.clone());
            dressed.push((mesh, material));
        }
        self.dressed.insert(key, dressed.clone());
        Some((bounds, dressed))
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

impl Piece {
    fn mesh(&self, dress: Dress) -> Mesh {
        let corners = || self.corners.iter();
        let colors = corners().map(|corner| {
            let color = corner.color * dress.tint(corner.part);
            color.extend(1.0).to_array()
        });
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_POSITION,
            corners()
                .map(|it| it.position.to_array())
                .collect::<Vec<_>>(),
        )
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_NORMAL,
            corners().map(|it| it.up.to_array()).collect::<Vec<_>>(),
        )
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_UV_0,
            corners().map(|it| it.uv.to_array()).collect::<Vec<_>>(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors.collect::<Vec<_>>())
        .with_inserted_indices(Indices::U32(self.indices.clone()))
    }
}

/// Puts everything in a file together that has the same surface. There is nothing if the file is
/// empty.
fn read(
    file: &Handle<Gltf>,
    contents: &mut Contents,
    known: &mut HashMap<u64, Handle<Image>>,
) -> Option<Original> {
    let content = contents.files.get(file)?;
    let part_of = |material: &Handle<GltfMaterial>| {
        let is = |name: &str| content.named_materials.get(name) == Some(material);
        if is("Walls") {
            Part::Walls
        } else if is("Roof") {
            Part::Roof
        } else {
            Part::Other
        }
    };
    let nodes = |handles: &[Handle<GltfNode>]| -> Vec<&GltfNode> {
        let nodes = handles.iter();
        nodes.filter_map(|node| contents.nodes.get(node)).collect()
    };
    let children: HashSet<_> = nodes(&content.nodes)
        .into_iter()
        .flat_map(|node| node.children.iter().map(Handle::id))
        .collect();
    let roots = content
        .nodes
        .iter()
        .filter(|node| !children.contains(&node.id()));
    let mut left: Vec<(&GltfNode, Affine3A)> = roots
        .filter_map(|node| Some((contents.nodes.get(node)?, Affine3A::IDENTITY)))
        .collect();

    let mut pieces: Vec<Piece> = Vec::new();
    let mut surface = Surface::default();
    while let Some((node, place)) = left.pop() {
        let place = place * node.transform.compute_affine();
        left.extend(
            nodes(&node.children)
                .into_iter()
                .map(|child| (child, place)),
        );
        let mesh = node.mesh.as_ref().and_then(|mesh| contents.parts.get(mesh));
        for primitive in mesh.into_iter().flat_map(|mesh| &mesh.primitives) {
            let Some(mesh) = contents.meshes.get(&primitive.mesh) else {
                continue;
            };
            let material = primitive.material.as_ref();
            let part = material.map_or(Part::Other, part_of);
            let material = material.and_then(|material| contents.materials.get(material));
            let mut material = material.map_or_else(default, standard_material_from_gltf_material);
            let color = material.base_color.to_linear().to_vec3();
            material.base_color = Color::WHITE;
            let corners = corners(mesh, place, color, part);
            let indices = indices(mesh, corners.len(), place);

            let picture = material.base_color_texture.as_ref();
            surface.add(
                &corners,
                &indices,
                picture.and_then(|it| contents.pictures.get(it)),
            );
            if let Some(picture) = picture
                && let Some(smooth) = smooth_copy(picture, &mut contents.pictures, known)
            {
                material.base_color_texture = Some(smooth);
            }
            let finish = Finish {
                picture: material.base_color_texture.as_ref().map(Handle::id),
                roughness: material.perceptual_roughness.to_bits(),
                metallic: material.metallic.to_bits(),
            };
            let same = pieces.iter().position(|piece| piece.finish == finish);
            let piece = same.unwrap_or_else(|| {
                pieces.push(Piece {
                    material,
                    finish,
                    corners: Vec::new(),
                    indices: Vec::new(),
                });
                pieces.len() - 1
            });
            let piece = &mut pieces[piece];
            let first = piece.corners.len() as u32;
            piece.corners.extend(corners);
            piece
                .indices
                .extend(indices.iter().map(|index| first + index));
        }
    }
    let all = pieces.iter().flat_map(|piece| &piece.corners);
    let shape = Shape::around(&all.map(|corner| corner.position).collect::<Vec<_>>())?;
    Some(Original {
        shape,
        pieces,
        simple: surface.simplify(&shape),
    })
}

/// The same picture with smaller copies of it. There is only one for all files that have it.
fn smooth_copy(
    picture: &Handle<Image>,
    pictures: &mut Assets<Image>,
    known: &mut HashMap<u64, Handle<Image>>,
) -> Option<Handle<Image>> {
    let original = pictures.get(picture)?;
    let mut hasher = DefaultHasher::new();
    original.data.hash(&mut hasher);
    let number = hasher.finish();
    if let Some(known) = known.get(&number) {
        return Some(known.clone());
    }
    let copy = with_mipmaps(original)?;
    let copy = pictures.add(copy);
    known.insert(number, copy.clone());
    Some(copy)
}

/// The corners of a mesh, the way they are in the whole building.
fn corners(mesh: &Mesh, place: Affine3A, color: Vec3, part: Part) -> Vec<Corner> {
    let vectors = |attribute| mesh.attribute(attribute).and_then(|it| it.as_float3());
    let ups = vectors(Mesh::ATTRIBUTE_NORMAL).unwrap_or_default();
    let uvs = match mesh.attribute(Mesh::ATTRIBUTE_UV_0) {
        Some(VertexAttributeValues::Float32x2(uvs)) => uvs.as_slice(),
        _ => &[],
    };
    let colors = match mesh.attribute(Mesh::ATTRIBUTE_COLOR) {
        Some(VertexAttributeValues::Float32x4(colors)) => colors.as_slice(),
        _ => &[],
    };
    let turn = place.matrix3.inverse().transpose();
    let positions = vectors(Mesh::ATTRIBUTE_POSITION).unwrap_or_default();
    let corners = positions.iter().enumerate().map(|(number, position)| {
        let up = ups.get(number).map_or(Vec3::Y, |up| Vec3::from(*up));
        let painted = colors.get(number);
        Corner {
            position: place.transform_point3(Vec3::from(*position)),
            up: (turn * up).normalize_or(Vec3::Y),
            uv: uvs.get(number).copied().map_or(Vec2::ZERO, Vec2::from),
            color: painted.map_or(color, |it| color * Vec3::new(it[0], it[1], it[2])),
            part,
        }
    });
    corners.collect()
}

fn indices(mesh: &Mesh, corners: usize, place: Affine3A) -> Vec<u32> {
    let mut indices: Vec<u32> = match mesh.indices() {
        Some(indices) => indices.iter().map(|index| index as u32).collect(),
        None => (0..corners as u32).collect(),
    };
    if place.matrix3.determinant() < 0.0 {
        // The front of a triangle in a mirror is its back.
        for triangle in indices.as_chunks_mut::<3>().0 {
            triangle.swap(0, 1);
        }
    }
    indices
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
        let roof = match dress.is_snowy {
            true => SNOW,
            false => simple.roof * dress.tint(Part::Roof),
        };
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
