//! Reads what is in the file of a model. That is only for models that get changed before they are
//! drawn, or put together with others. Bevy shows all others by itself.

use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
};

use bevy::{
    asset::RenderAssetUsages,
    ecs::system::SystemParam,
    gltf::{Gltf, GltfMaterial, GltfMesh, GltfNode},
    math::Affine3A,
    mesh::{Indices, PrimitiveTopology, VertexAttributeValues},
    pbr::gltf::standard_material_from_gltf_material,
    prelude::*,
};

use crate::{mipmaps::with_mipmaps, models::Shape};

/// What a part of a model is made of, as far as that matters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Walls,
    Roof,
    Other,
}

/// A corner of a model, as it is in the file.
#[derive(Clone, Copy, Debug)]
pub struct Corner {
    pub position: Vec3,
    pub up: Vec3,
    pub uv: Vec2,
    pub color: Vec3,
    pub part: Part,
}

/// Everything in a model that has the same surface.
pub struct Piece {
    pub material: StandardMaterial,
    pub finish: Finish,
    pub corners: Vec<Corner>,
    pub indices: Vec<u32>,
}

/// What tells materials apart. Their colors don't count, because those are in the meshes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Finish {
    picture: Option<AssetId<Image>>,
    roughness: u32,
    metallic: u32,
}

/// Everything that is in the files.
#[derive(SystemParam)]
pub struct Contents<'w> {
    pub server: Res<'w, AssetServer>,
    pub files: Res<'w, Assets<Gltf>>,
    nodes: Res<'w, Assets<GltfNode>>,
    parts: Res<'w, Assets<GltfMesh>>,
    materials: Res<'w, Assets<GltfMaterial>>,
    meshes: ResMut<'w, Assets<Mesh>>,
    pub pictures: ResMut<'w, Assets<Image>>,
}

/// The pictures by what they show. Many files bring the same one along.
#[derive(Default)]
pub struct Pictures(HashMap<u64, Handle<Image>>);

impl Piece {
    /// Its mesh. The parts of it can get other colors.
    pub fn mesh(&self, tint: impl Fn(Part) -> Vec3) -> Mesh {
        let corners = || self.corners.iter();
        let colors = corners().map(|corner| {
            let color = corner.color * tint(corner.part);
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
pub fn read(
    file: &Handle<Gltf>,
    contents: &mut Contents,
    known: &mut Pictures,
) -> Option<(Shape, Vec<Piece>)> {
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

            if let Some(picture) = &material.base_color_texture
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
    Some((shape, pieces))
}

/// The same picture with smaller copies of it. There is only one for all files that have it.
fn smooth_copy(
    picture: &Handle<Image>,
    pictures: &mut Assets<Image>,
    known: &mut Pictures,
) -> Option<Handle<Image>> {
    let original = pictures.get(picture)?;
    let mut hasher = DefaultHasher::new();
    original.data.hash(&mut hasher);
    let number = hasher.finish();
    if let Some(known) = known.0.get(&number) {
        return Some(known.clone());
    }
    let copy = with_mipmaps(original)?;
    let copy = pictures.add(copy);
    known.0.insert(number, copy.clone());
    Some(copy)
}

/// The corners of a mesh, the way they are in the whole model.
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
