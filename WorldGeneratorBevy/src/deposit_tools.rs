//! Placing and removing deposits by hand, with clicks on the map.

use bevy::prelude::*;
use world_view_bevy::{
    Step,
    camera::Viewpoint,
    controls::Clicks,
    deeds::Deed,
    map::{Amount, Deposit, Mineral, WorldMap},
    sight::height_at,
};

use crate::ground::{EditGround, GroundWork};

/// How close to a deposit the cursor has to be to mean it, in window pixels. The marker of a
/// deposit can be a bit above it.
const NEAR: f32 = 26.0;

pub struct DepositToolsPlugin;

impl Plugin for DepositToolsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DepositTools>().add_systems(
            Update,
            use_tools
                .after(Step::Navigate)
                .run_if(resource_exists::<WorldMap>),
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DepositTool {
    Place(Mineral),
    Remove,
}

#[derive(Resource)]
pub struct DepositTools {
    /// Whether clicks on the map are for these tools.
    pub active: bool,
    pub tool: DepositTool,
    /// How much there is in new deposits.
    pub amount: Amount,
}

impl Default for DepositTools {
    fn default() -> Self {
        Self {
            active: false,
            tool: DepositTool::Place(Mineral::Stone),
            amount: Amount::Medium,
        }
    }
}

/// The deposit that is meant by a cursor position.
pub fn deposit_at(map: &WorldMap, viewpoint: &Viewpoint, cursor: Vec2) -> Option<Deposit> {
    let distance = |deposit: &Deposit| {
        let Vec2 { x, y } = deposit.center();
        let place = Vec3::new(x, height_at(map, deposit.center()), y);
        let is_ahead = viewpoint.is_ahead(place);
        is_ahead.then(|| viewpoint.cursor_at(place).distance(cursor))
    };
    let near = map.deposits().filter_map(|deposit| {
        // Up close, all that belongs to it counts.
        let reach = NEAR.max(deposit.amount.reach() * viewpoint.scale());
        distance(deposit)
            .filter(|it| *it < reach)
            .map(|it| (deposit, it))
    });
    let nearest = near.min_by(|(_, a), (_, b)| a.total_cmp(b));
    nearest.map(|(deposit, _)| *deposit)
}

fn use_tools(
    tools: Res<DepositTools>,
    viewpoint: Res<Viewpoint>,
    mut clicks: Clicks,
    mut edit: EditGround,
    work: Res<GroundWork>,
    map: Res<WorldMap>,
) {
    let Some(cursor) = clicks.next(tools.active) else {
        return;
    };
    match tools.tool {
        DepositTool::Place(mineral) => {
            let Some(pixel) = clicks.pixel(&viewpoint, &map) else {
                return;
            };
            if map.can_hold(mineral, map.index(pixel.x, pixel.y)) {
                let new = Deed::Place(Deposit {
                    mineral,
                    amount: tools.amount,
                    x: pixel.x,
                    y: pixel.y,
                });
                edit.deposits(None, |deposits| deposits.by_hand.push(new));
            }
        }
        DepositTool::Remove => {
            if let Some(deposit) = deposit_at(&map, &viewpoint, cursor) {
                let found = work.found();
                edit.deposits(None, |deposits| deposits.remove(&deposit, found));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use world_view_bevy::map::Surface;

    use super::*;
    use crate::{
        deposits::Deposits,
        testing::{app, click, create_map, deposits, drag, paint},
    };

    const SIZE: UVec2 = UVec2::new(200, 150);

    fn app_with_land() -> App {
        let mut app = app();
        create_map(&mut app, SIZE);
        let row = SIZE.x as usize;
        paint(&mut app, row * 20..row * 130, Surface::Land);
        app.world_mut().resource_mut::<DepositTools>().active = true;
        app
    }

    fn choose(app: &mut App, tool: DepositTool, amount: Amount) {
        let mut tools = app.world_mut().resource_mut::<DepositTools>();
        (tools.tool, tools.amount) = (tool, amount);
    }

    #[test]
    fn a_click_places_a_deposit_where_there_can_be_one() {
        let mut app = app_with_land();
        let (land, sea) = (Vec2::new(100.5, 70.5), Vec2::new(100.5, 10.5));
        let mut expected = Vec::new();
        for (step, mineral) in Mineral::ALL.into_iter().enumerate() {
            let amount = Amount::ALL[step % 3];
            choose(&mut app, DepositTool::Place(mineral), amount);
            let aside = Vec2::X * 20.0 * step as f32;
            for place in [land + aside, sea + aside] {
                click(&mut app, place);
                if place.y > 20.0 || mineral == Mineral::Oil {
                    let (x, y) = (place.x as u32, place.y as u32);
                    expected.push(Deposit {
                        mineral,
                        amount,
                        x,
                        y,
                    });
                }
            }
        }
        assert_eq!(deposits(&app), expected);

        // Dragging moves the map, and other tools have clicks of their own.
        drag(&mut app, Vec2::new(60.5, 100.5), Vec2::new(90.5, 100.5));
        app.world_mut().resource_mut::<DepositTools>().active = false;
        click(&mut app, Vec2::new(60.5, 100.5));
        assert_eq!(deposits(&app), expected);
    }

    #[test]
    fn a_click_removes_the_nearest_deposit() {
        let mut app = app_with_land();
        choose(&mut app, DepositTool::Place(Mineral::Iron), Amount::Small);
        for x in [60.5, 72.5] {
            click(&mut app, Vec2::new(x, 70.5));
        }
        choose(&mut app, DepositTool::Remove, Amount::Small);
        // There is nothing here.
        click(&mut app, Vec2::new(150.5, 70.5));
        assert_eq!(deposits(&app).len(), 2);
        click(&mut app, Vec2::new(68.5, 71.5));
        let left = deposits(&app);
        assert_eq!((left.len(), left[0].x), (1, 60));
        click(&mut app, Vec2::new(61.5, 70.5));
        assert!(app.world().resource::<Deposits>().by_hand.is_empty());
    }
}
