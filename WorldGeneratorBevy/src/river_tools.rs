//! Making lakes and rivers by hand, with clicks on the map.

use bevy::prelude::*;
use world_view_bevy::{
    Step,
    camera::Viewpoint,
    controls::Clicks,
    map::{SHORE, WorldMap},
};

use crate::{
    by_hand::{ByHand, What, reach},
    ground::EditGround,
};

pub struct RiverToolsPlugin;

impl Plugin for RiverToolsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RiverTools>().add_systems(
            Update,
            use_tools
                .after(Step::Navigate)
                .run_if(resource_exists::<WorldMap>),
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    /// Lets a river start at the place that is clicked.
    Spring,
    /// Floods the valley there.
    Lake,
    /// Removes the lake or river there.
    Remove,
}

#[derive(Resource)]
pub struct RiverTools {
    /// Whether clicks on the map are for these tools.
    pub active: bool,
    pub tool: Tool,
    /// How wide lakes are, in map pixels.
    pub lake_width: u32,
}

impl Default for RiverTools {
    fn default() -> Self {
        Self {
            active: false,
            tool: Tool::Spring,
            lake_width: 60,
        }
    }
}

fn use_tools(
    tools: Res<RiverTools>,
    viewpoint: Res<Viewpoint>,
    mut clicks: Clicks,
    mut edit: EditGround,
    map: Res<WorldMap>,
) {
    if clicks.next(tools.active).is_none() {
        return;
    }
    let Some(UVec2 { x, y }) = clicks.pixel(&viewpoint, &map) else {
        return;
    };
    let index = map.index(x, y);
    let what = match tools.tool {
        Tool::Spring => What::Spring,
        Tool::Lake => What::Lake {
            width: tools.lake_width,
        },
        Tool::Remove => What::Dry,
    };
    let is_possible = match what {
        What::Dry => has_fresh_water(&map, UVec2::new(x, y)),
        What::Spring | What::Lake { .. } => map.is_land(index),
    };
    if is_possible {
        edit.rivers(None, |rivers| rivers.by_hand.push(ByHand { x, y, what }));
    }
}

/// Whether there is a lake or river close enough to a place to be meant by a click there.
fn has_fresh_water(map: &WorldMap, place: UVec2) -> bool {
    let reach = reach(map.area().size());
    let around = URect::from_center_half_size(place, UVec2::splat(reach as u32));
    let around = around.intersect(map.area());
    (around.min.y..around.max.y).any(|y| {
        (around.min.x..around.max.x).any(|x| {
            let index = map.index(x, y);
            let is_near = || UVec2::new(x, y).as_vec2().distance(place.as_vec2()) < reach;
            map.is_land(index) && map.fresh_at(index) >= SHORE && is_near()
        })
    })
}

#[cfg(test)]
mod tests {
    use world_view_bevy::map::{Surface, Terrain};

    use super::*;
    use crate::{
        rivers::Rivers,
        testing::{app, click, create_map, drag, paint, terrain},
    };

    const SIZE: UVec2 = UVec2::new(200, 150);

    fn by_hand(app: &App) -> Vec<ByHand> {
        app.world().resource::<Rivers>().by_hand.clone()
    }

    #[test]
    fn a_click_on_land_does_what_the_tool_is_for() {
        let mut app = app();
        create_map(&mut app, SIZE);
        let row = SIZE.x as usize;
        paint(&mut app, row * 20..row * 130, Surface::Land);
        let place = Vec2::new(100.5, 70.5);
        click(&mut app, place);
        assert!(by_hand(&app).is_empty());

        app.world_mut().resource_mut::<RiverTools>().active = true;
        // The sea is no place for a river, and there is nothing to remove yet.
        click(&mut app, Vec2::new(100.5, 10.5));
        app.world_mut().resource_mut::<RiverTools>().tool = Tool::Remove;
        click(&mut app, place);
        assert!(by_hand(&app).is_empty());

        for (tool, what) in [
            (Tool::Spring, What::Spring),
            (Tool::Lake, What::Lake { width: 25 }),
            (Tool::Remove, What::Dry),
        ] {
            let mut tools = app.world_mut().resource_mut::<RiverTools>();
            (tools.tool, tools.lake_width) = (tool, 25);
            click(&mut app, place);
            let expected = ByHand {
                x: 100,
                y: 70,
                what,
            };
            assert_eq!(by_hand(&app).last(), Some(&expected));
        }
        assert_eq!(by_hand(&app).len(), 3);
        assert!(terrain(&app).contains(&Terrain::FreshWater));
    }

    #[test]
    fn dragging_moves_the_map_instead() {
        let mut app = app();
        create_map(&mut app, SIZE);
        let pixels = SIZE.element_product() as usize;
        paint(&mut app, 0..pixels, Surface::Land);
        app.world_mut().resource_mut::<RiverTools>().active = true;
        drag(&mut app, Vec2::new(60.5, 70.5), Vec2::new(90.5, 70.5));
        assert!(by_hand(&app).is_empty());
    }
}
