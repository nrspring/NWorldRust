//! How far shallow water reaches from land, which can be different from place to place.

use bevy::{
    prelude::*,
    tasks::{ComputeTaskPool, ParallelSliceMut, TaskPool},
};

use crate::noise::Noise;

/// With full variability, shallows can become this many times wider or narrower than usual.
const MOST: f32 = 4.0;

/// Stretches of coast with wide or narrow shallows are about this long, as a share of the
/// shorter side of the map.
const STRETCH: f32 = 1.0 / 8.0;

/// How wide the smallest bumps in the edge of the shallows are, in map pixels.
const SMALLEST_BUMP: f32 = 6.0;

/// What `widths` returns for a place where shallows are as wide as usual.
pub const USUAL: u8 = 128;

/// Work is split up between this many rows of pixels at a time.
const ROWS_PER_TASK: usize = 32;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shallows {
    /// How far from land the water is usually shallow, in map pixels.
    pub reach: u32,
    /// From 0 for the same reach everywhere to 1 for the largest differences.
    pub variability: f32,
    /// Decides where the shallows are wide and where they are narrow.
    pub seed: u32,
}

impl Shallows {
    /// How far from land the water is shallow, for each of the numbers in `widths`. The last
    /// one is the farthest.
    pub fn reaches(&self) -> [u16; 256] {
        std::array::from_fn(|width| {
            let width = (width as f32 - f32::from(USUAL)) / f32::from(u8::MAX - USUAL);
            // Shallows are as often half as wide as usual as they are twice as wide.
            let factor = MOST.powf(self.variability * width.max(-1.0));
            (self.reach as f32 * factor).round() as u16
        })
    }
}

/// Says for every pixel how wide the shallows are there, compared to elsewhere on the map. It
/// is a number from 0 for the narrowest to 255 for the widest.
pub fn widths(size: UVec2, seed: u32) -> Vec<u8> {
    let stretch = STRETCH * size.min_element() as f32;
    let layers = 1 + (stretch / SMALLEST_BUMP).max(1.0).log2().round() as u32;
    let noise = Noise::new(seed);
    let columns = size.x as usize;

    let mut widths = vec![USUAL; columns * size.y as usize];
    widths.par_chunk_map_mut(
        ComputeTaskPool::get_or_init(TaskPool::default),
        ROWS_PER_TASK * columns,
        |task, widths| {
            for (index, width) in widths.iter_mut().enumerate() {
                let y = task * ROWS_PER_TASK + index / columns;
                let pixel = Vec2::new((index % columns) as f32, y as f32);
                // Noise is rarely near its limits, but the widest and narrowest shallows
                // should be somewhere on the map.
                let height = 1.6 * noise.layered(pixel / stretch, layers, 0.5);
                *width = (f32::from(USUAL) + 127.0 * height.clamp(-1.0, 1.0)).round() as u8;
            }
        },
    );
    widths
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shallows(reach: u32, variability: f32) -> Shallows {
        Shallows {
            reach,
            variability,
            seed: 0,
        }
    }

    #[test]
    fn without_variability_the_reach_is_the_same_everywhere() {
        assert_eq!(shallows(16, 0.0).reaches(), [16; 256]);
        assert_eq!(shallows(0, 1.0).reaches(), [0; 256]);
    }

    #[test]
    fn variability_makes_some_places_wider_and_others_narrower() {
        let reaches = shallows(16, 1.0).reaches();
        assert_eq!((reaches[0], reaches[255]), (4, 64));
        assert_eq!(reaches[usize::from(USUAL)], 16);
        assert!(reaches.is_sorted());

        let less = shallows(16, 0.5).reaches();
        assert_eq!((less[0], less[255]), (8, 32));
    }

    #[test]
    fn a_map_has_wide_and_narrow_places_that_depend_on_the_seed() {
        for size in [
            UVec2::new(300, 200),
            UVec2::splat(64),
            UVec2::new(2000, 700),
        ] {
            let here = widths(size, 1);
            assert_eq!(here.len() as u32, size.element_product());
            let share =
                |is: fn(&&u8) -> bool| here.iter().filter(is).count() as f32 / here.len() as f32;
            assert!(share(|width| **width < 90) > 0.1);
            assert!(share(|width| **width > 166) > 0.1);
            assert!(here != widths(size, 2));
        }
    }

    #[test]
    fn neighbors_have_almost_the_same_width() {
        let size = UVec2::new(1024, 768);
        let widths = widths(size, 7);
        for row in widths.chunks(size.x as usize) {
            assert!(row.windows(2).all(|pair| pair[0].abs_diff(pair[1]) < 25));
        }
    }
}
