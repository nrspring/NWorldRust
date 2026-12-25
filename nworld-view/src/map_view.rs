//! Everything needed to draw one map: [`MapView`].

use std::time::Duration;

use macroquad::models::{draw_mesh, Mesh};
use macroquad::prelude::*;
use nworld_map::regions::RegionId;
use nworld_map::world::World;

use crate::props::{PropKind, PropRenderer};
use crate::render::{self, RegionOverlay, TerrainRenderer};
use crate::render_data::RESOURCE_TEXTURES;
use crate::terrain_mesh::TerrainMesh;
use crate::{copper, forest, iron, oil, stone, sulphur};

/// How far you can see from the ground, in meters.
const BASE_VIEW_DISTANCE: f32 = 4000.0;

/// How far you can see from a camera at `height` meters, in meters. Higher up shows more.
/// A camera drawing a [`MapView`] should put its far plane at `view_distance(height) * 1.5`.
pub fn view_distance(height: f32) -> f32 {
    BASE_VIEW_DISTANCE + height.max(0.0) * 1.5
}

/// Time spent each frame building terrain meshes that are out of date or newly in range.
const MESH_BUDGET: Duration = Duration::from_millis(6);
/// What is behind a region that is drawn on its own.
const BEHIND_ONE_REGION: Color = Color::new(0.07, 0.08, 0.10, 1.0);

/// A map as something to look at. It holds the GPU meshes, textures and shaders of one map, so it
/// needs a window: create it after macroquad has started.
///
/// It draws the map as it was when the view was made. A program that edits the map keeps the
/// pieces in step itself, as the editor does.
pub struct MapView {
    mesh: TerrainMesh,
    terrain: TerrainRenderer,
    props: Vec<PropRenderer>,
    backdrop: Mesh,
    backdrop_material: Material,
    sky_material: Material,
    surface: Texture2D,
    resources: [Texture2D; RESOURCE_TEXTURES],
    regions: Texture2D,
    has_regions: bool,
    show_regions: bool,
    show_region_colors: bool,
    greyscale: bool,
}

impl MapView {
    /// A view of `world`, with its terrain built for a camera at `from`.
    pub fn new(world: &World, from: Vec3) -> Self {
        let mut mesh = TerrainMesh::new(world);
        mesh.update(world, from, Duration::from_secs(10));
        // In the order of `Resource::ALL`.
        let kinds: [PropKind; 6] = [forest::kind(), stone::kind(), iron::kind(), copper::kind(), sulphur::kind(), oil::kind()];
        Self {
            mesh,
            terrain: TerrainRenderer::new(),
            props: kinds.into_iter().map(PropRenderer::new).collect(),
            backdrop: render::backdrop_mesh(world.half_extents()),
            backdrop_material: render::load_backdrop_material(),
            sky_material: render::load_sky_material(),
            surface: render::surface_texture(world),
            resources: render::resources_texture(world),
            regions: render::regions_texture(world),
            has_regions: world.regions().iter().any(|&r| r != 0),
            show_regions: false,
            show_region_colors: true,
            greyscale: false,
        }
    }

    /// Whether the map has been divided into regions. Without them there is nothing to show.
    pub fn has_regions(&self) -> bool {
        self.has_regions
    }

    /// Shows the regions on the ground as thin lines between them, leaving the ground itself as it
    /// looks otherwise, or hides them again. A map with no regions shows nothing either way.
    pub fn set_show_regions(&mut self, show: bool) {
        self.show_regions = show;
    }

    /// Tints regions with colors, red, green and blue, which show on the map unless they are hidden (see
    /// [`set_show_region_colors`](Self::set_show_region_colors)). Replaces any colors given before; regions not given
    /// have none. Uploads the whole map's worth of colors, so call it when they change, not every frame.
    pub fn set_region_colors(&mut self, world: &World, colors: &[(RegionId, [u8; 3])]) {
        self.terrain.set_region_tints(render::region_tints_texture(world, colors));
    }

    /// Makes these regions glow round their borders, each in its color (red, green and blue), pulsing slowly, until it is called again.
    /// None at all stops it. Uploads the whole map's worth of regions, so call it when they change, not every frame.
    pub fn set_glowing_regions(&mut self, world: &World, regions: &[(RegionId, [u8; 3])]) {
        let glow = (!regions.is_empty()).then(|| render::region_tints_texture(world, regions));
        self.terrain.set_region_glow(glow);
    }

    /// Shows the map in shades of grey, except for the regions that glow (see [`set_glowing_regions`](Self::set_glowing_regions)),
    /// which keep their color, or all of it in color again. With no region glowing, all of the map is grey. The sky is left alone.
    pub fn set_greyscale(&mut self, greyscale: bool) {
        self.greyscale = greyscale;
        self.terrain.set_greyscale(greyscale);
    }

    /// Draws only this region, with its ground and what grows on it, against a plain dark background with no sky, or the whole
    /// map again with `None`. Uploads the whole map's worth of regions, so call it when it changes, not every frame.
    pub fn set_only_region(&mut self, world: &World, region: Option<RegionId>) {
        let texture = region.map(|r| {
            let texture = render::region_tints_texture(world, &[(r, [255, 255, 255])]);
            // Blended between samples, so that the edge runs straight rather than in steps a sample wide.
            texture.set_filter(FilterMode::Linear);
            texture
        });
        self.terrain.set_only_region(texture);
    }

    /// Presses the trees, rocks and ore flat on the ground, so that they hide nothing that stands among them, or stands them
    /// up again.
    pub fn set_flat_props(&mut self, flat: bool) {
        for kind in &mut self.props {
            kind.set_flat(flat);
        }
    }

    /// Shows the colors given by [`set_region_colors`](Self::set_region_colors), whether or not the lines of
    /// the regions are shown, or hides them. They show to begin with.
    pub fn set_show_region_colors(&mut self, show: bool) {
        self.show_region_colors = show;
        self.terrain.set_region_tints_visible(show);
    }

    /// The camera for looking at the map from `position` towards `target`, with the field of view
    /// and clip planes the view is made for.
    pub fn camera(position: Vec3, target: Vec3, up: Vec3, z_near: f32) -> Camera3D {
        Camera3D {
            position,
            target,
            up,
            fovy: crate::FOV_DEGREES.to_radians(),
            z_near,
            z_far: view_distance(position.y) * 1.5,
            ..Default::default()
        }
    }

    /// Draws the sky, the terrain and its props as seen by `camera`. `time` is in seconds and
    /// moves the water. The caller draws anything of its own over it with `camera` still set,
    /// then calls `set_default_camera` for its interface.
    pub fn draw(&mut self, world: &World, camera: &Camera3D, time: f32) {
        let pos = camera.position;
        let view_distance = view_distance(pos.y);
        self.mesh.update(world, pos, MESH_BUDGET);

        set_default_camera();
        let alone = self.terrain.only_texture().is_some();
        if alone {
            clear_background(BEHIND_ONE_REGION);
            set_camera(camera);
        } else {
            clear_background(render::background_color());
            render::draw_sky(&self.sky_material, camera.matrix(), pos, time);
            set_camera(camera);

            render::apply_backdrop_uniforms(&self.backdrop_material, pos, view_distance, world.half_extents());
            self.backdrop_material.set_uniform("greyscale", if self.greyscale { 1.0f32 } else { 0.0 });
            gl_use_material(&self.backdrop_material);
            draw_mesh(&self.backdrop);
        }

        self.terrain.draw(&mut self.mesh, world, &self.surface, &self.resources, &self.regions, if self.show_regions { RegionOverlay::Borders } else if self.show_region_colors { RegionOverlay::Colors } else { RegionOverlay::Off }, None, camera, pos, view_distance, time, false);
        let (scale, offset) = render::surface_mapping(world);
        let grey = self.greyscale.then(|| (self.terrain.glow_texture().clone(), scale, offset));
        let (scale, offset) = render::surface_mapping(world);
        let only = self.terrain.only_texture().map(|texture| (texture.clone(), scale, offset));
        for kind in &mut self.props {
            kind.set_only(only.clone());
            kind.set_greyscale(grey.clone());
            kind.draw(world, camera, pos, view_distance, time);
        }
        gl_use_default_material();
    }
}
