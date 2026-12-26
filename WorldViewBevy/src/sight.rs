//! Finds out how high the ground is somewhere, and what someone sees who looks at it.
//!
//! Places are in map pixels from the north-west corner of the map at sea level: x is to the
//! east, y is up and z is to the south.

use bevy::prelude::*;

use crate::map::{ELEVATIONS_PER_PIXEL, WorldMap};

/// How far apart the places are where a line of sight is compared to the ground, in map pixels.
const STEP: f32 = 0.5;

/// How often the place where a line of sight goes into the ground is narrowed down to half.
const HALVINGS: usize = 16;

/// A line of sight. The direction can have any length.
#[derive(Clone, Copy, Debug)]
pub struct Sight {
    pub from: Vec3,
    pub direction: Vec3,
}

impl Sight {
    fn at(&self, distance: f32) -> Vec3 {
        self.from + self.direction * distance
    }
}

/// How high the ground is at a map position, in map pixels. Around the map there is only sea.
///
/// The height of a pixel is right in its middle, and in between it rises evenly.
pub fn height_at(map: &WorldMap, position: Vec2) -> f32 {
    if !Rect::from_corners(Vec2::ZERO, map.size()).contains(position) {
        return 0.0;
    }
    let place = position - 0.5;
    let share = place - place.floor();
    let last = map.area().max.as_ivec2() - 1;
    let height = |x: i32, y: i32| {
        let pixel = (place.floor().as_ivec2() + IVec2::new(x, y)).clamp(IVec2::ZERO, last);
        f32::from(map.elevations()[map.index(pixel.x as u32, pixel.y as u32)])
    };
    let north = height(0, 0).lerp(height(1, 0), share.x);
    let south = height(0, 1).lerp(height(1, 1), share.x);
    north.lerp(south, share.y) / ELEVATIONS_PER_PIXEL
}

/// Where a line of sight first meets the ground or the sea, which goes on forever around the
/// map. There is no such place if it ends in the sky.
pub fn meet(map: &WorldMap, sight: Sight) -> Option<Vec3> {
    let Sight { from, direction } = sight;
    let sea = (direction.y < 0.0).then(|| (-from.y / direction.y).max(0.0));

    // Only the part over the map can meet land.
    let mut start = 0.0_f32;
    let mut end = sea.unwrap_or(f32::INFINITY);
    for (from, direction, size) in [
        (from.x, direction.x, map.size().x),
        (from.z, direction.z, map.size().y),
    ] {
        if direction == 0.0 {
            if !(0.0..=size).contains(&from) {
                end = f32::NEG_INFINITY;
            }
            continue;
        }
        let edges = [-from / direction, (size - from) / direction];
        start = start.max(edges[0].min(edges[1]));
        end = end.min(edges[0].max(edges[1]));
    }

    if start < end && end.is_finite() {
        let steps = ((end - start) * direction.xz().length() / STEP)
            .ceil()
            .max(1.0);
        let place = meet_between(map, sight, (start, end), steps as usize);
        if place.is_some() {
            return place;
        }
    }
    sea.map(|distance| sight.at(distance))
}

/// Where a line of sight first meets the ground or the sea on a part of it, from one distance to
/// another. Those are in lengths of its direction. It is compared to the ground in so many steps.
pub fn meet_between(
    map: &WorldMap,
    sight: Sight,
    (start, end): (f32, f32),
    steps: usize,
) -> Option<Vec3> {
    let is_under = |distance: f32| {
        let place = sight.at(distance);
        place.y <= height_at(map, place.xz())
    };
    let step = (end - start) / steps as f32;
    let mut before = start;
    for number in 0..=steps {
        let mut after = start + number as f32 * step;
        if is_under(after) {
            for _ in 0..HALVINGS {
                let middle = f32::midpoint(before, after);
                if is_under(middle) {
                    after = middle;
                } else {
                    before = middle;
                }
            }
            return Some(sight.at(after));
        }
        before = after;
    }
    None
}

/// Whether there is a mountain in front of something that is on the ground, or only a bit higher.
pub fn is_behind_land(map: &WorldMap, eye: Vec3, place: Vec3) -> bool {
    let sight = Sight {
        from: eye,
        direction: place - eye,
    };
    // One step for each map pixel is enough for mountains.
    let steps = sight.direction.xz().length().ceil().max(1.0);
    // The ground right in front of it would often count otherwise.
    let end = 1.0 - (2.0 / sight.direction.length()).min(1.0);
    meet_between(map, sight, (0.0, end), steps as usize).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::Relief;

    /// Flat land with a ridge from north to south in the middle that is 20 pixels high.
    fn ridge() -> WorldMap {
        let mut map = WorldMap::new(100, 40);
        let mut relief = Relief::flat(4000);
        for (index, elevation) in relief.elevations.iter_mut().enumerate() {
            let from_ridge = (index as i32 % 100 - 50).abs();
            *elevation = (2000 - 200 * from_ridge).max(0) as i16;
        }
        map.set_land(vec![true; 4000], relief);
        map
    }

    #[test]
    fn heights_rise_evenly_between_pixels() {
        let map = ridge();
        let height = |x: f32| height_at(&map, Vec2::new(x, 20.0));
        assert!((height(50.5) - 20.0).abs() < 1e-4);
        assert!((height(50.0) - 19.0).abs() < 1e-4);
        assert!((height(45.25) - 9.5).abs() < 1e-4);
        assert!(height(0.0) < 0.02 && height(100.0) < 0.02);
        assert_eq!(height(-1.0), 0.0);
    }

    #[test]
    fn sight_ends_at_the_first_ground_it_meets() {
        let map = ridge();
        let look = |from: Vec3, to: Vec3| {
            let direction = to - from;
            meet(&map, Sight { from, direction })
        };
        // Straight down, on the ridge and beside it.
        for x in [50.5, 45.0, 20.0] {
            let place = look(Vec3::new(x, 90.0, 20.0), Vec3::new(x, 0.0, 20.0)).unwrap();
            let expected = Vec3::new(x, height_at(&map, Vec2::new(x, 20.0)), 20.0);
            assert!(place.distance(expected) < 0.05, "{place} at {x}");
        }

        // The ridge is in the way of what lies behind it, but not from higher up.
        let behind = Vec3::new(80.0, 0.0, 20.0);
        let blocked = look(Vec3::new(5.0, 10.0, 20.0), behind).unwrap();
        assert!((40.0..50.0).contains(&blocked.x), "{blocked}");
        let free = look(Vec3::new(5.0, 90.0, 20.0), behind).unwrap();
        assert!(free.distance(behind) < 0.2, "{free}");

        // Level with the ridge or above it.
        let along = |height: f32| {
            let from = Vec3::new(5.0, height, 20.0);
            look(from, from + Vec3::X)
        };
        assert!(along(15.0).is_some_and(|place| place.x < 50.0));
        assert_eq!(along(25.0), None);
    }

    #[test]
    fn mountains_hide_what_is_behind_them() {
        let map = ridge();
        let place = Vec3::new(20.0, 0.6, 20.0);
        let is_hidden = |x: f32, y: f32| is_behind_land(&map, Vec3::new(x, y, 20.0), place);
        assert!(is_hidden(80.0, 10.0));
        assert!(!is_hidden(80.0, 60.0));
        assert!(!is_hidden(22.0, 10.0));
    }

    #[test]
    fn there_is_sea_around_the_map() {
        let map = ridge();
        let down = |x: f32| {
            let sight = Sight {
                from: Vec3::new(x, 50.0, -30.0),
                direction: Vec3::new(0.1, -1.0, 0.0),
            };
            meet(&map, sight)
        };
        assert_eq!(down(20.0), Some(Vec3::new(25.0, 0.0, -30.0)));

        // From outside of the map, across it.
        let sight = Sight {
            from: Vec3::new(-50.0, 30.0, 20.0),
            direction: Vec3::new(1.0, -0.2, 0.0),
        };
        let place = meet(&map, sight).unwrap();
        assert!((41.0..51.0).contains(&place.x), "{place}");
    }
}
