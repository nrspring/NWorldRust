//! Seeded randomness: the same seed always gives the same numbers, on any machine.

use bevy::math::Vec2;

/// A stream of random numbers.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// A separate stream for one purpose. What it is used for doesn't affect this stream or
    /// the others, so changing one part of a world leaves the rest of it alone.
    pub fn fork(&self, purpose: usize) -> Self {
        let mut fork = Self(self.0 ^ (purpose as u64 + 1).wrapping_mul(0xD6E8_FEB8_6659_FD93));
        Self(fork.next())
    }

    /// SplitMix64.
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut bits = self.0;
        bits = (bits ^ (bits >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        bits = (bits ^ (bits >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        bits ^ (bits >> 31)
    }

    pub fn seed(&mut self) -> u32 {
        (self.next() >> 32) as u32
    }

    pub fn range(&mut self, low: f32, high: f32) -> f32 {
        let unit = (self.next() >> 40) as f32 / (1u64 << 24) as f32;
        low + (high - low) * unit
    }

    /// A number below `count`, which must not be 0.
    pub fn index(&mut self, count: usize) -> usize {
        (self.next() % count as u64) as usize
    }

    pub fn chance(&mut self, probability: f32) -> bool {
        self.range(0.0, 1.0) < probability
    }

    /// Rounds up or down at random, so that the average is `value`.
    pub fn round(&mut self, value: f32) -> usize {
        (value + self.range(0.0, 1.0)).max(0.0) as usize
    }
}

/// Smooth random hills and valleys, mostly between -1 and 1. One hill is about one unit wide.
#[derive(Clone, Copy)]
pub struct Noise {
    seed: u32,
}

impl Noise {
    pub const fn new(seed: u32) -> Self {
        Self { seed }
    }

    /// Gradient noise.
    pub fn at(&self, position: Vec2) -> f32 {
        let cell = position.floor();
        let inside = position - cell;
        let (x, y) = (cell.x as i32, cell.y as i32);
        let corner = |dx: i32, dy: i32| {
            self.slope(x.wrapping_add(dx), y.wrapping_add(dy))
                .dot(inside - Vec2::new(dx as f32, dy as f32))
        };
        let ease = inside * inside * inside * (inside * (inside * 6.0 - 15.0) + 10.0);
        let (nw, ne) = (corner(0, 0), corner(1, 0));
        let (sw, se) = (corner(0, 1), corner(1, 1));
        let top = nw + (ne - nw) * ease.x;
        let bottom = sw + (se - sw) * ease.x;
        (top + (bottom - top) * ease.y) * 1.5
    }

    /// Layers of ever finer noise. Each layer is `gain` times as strong as the one before.
    pub fn layered(&self, position: Vec2, layers: u32, gain: f32) -> f32 {
        let mut position = position;
        let mut strength = 1.0;
        let mut sum = 0.0;
        for layer in 0..layers {
            sum += strength * Self::new(self.seed.wrapping_add(layer * 7919)).at(position);
            strength *= gain;
            // Twice as fine, and turned so the grids of the layers don't line up.
            position = Vec2::new(
                1.6 * position.x - 1.2 * position.y,
                1.2 * position.x + 1.6 * position.y,
            );
        }
        sum
    }

    /// The direction the noise rises in at a grid corner.
    fn slope(&self, x: i32, y: i32) -> Vec2 {
        let mut bits = self.seed
            ^ (x as u32).wrapping_mul(0x9E37_79B1)
            ^ (y as u32).wrapping_mul(0x85EB_CA77).rotate_left(13);
        bits = (bits ^ (bits >> 15)).wrapping_mul(0x2C1B_3C6D);
        bits = (bits ^ (bits >> 12)).wrapping_mul(0x297A_2D39);
        SLOPES[(bits >> 28) as usize]
    }
}

/// Sixteen directions, evenly spaced around a circle.
const SLOPES: [Vec2; 16] = {
    const A: f32 = 0.923_879_5;
    const B: f32 = 0.382_683_43;
    const C: f32 = std::f32::consts::FRAC_1_SQRT_2;
    [
        Vec2::new(1.0, 0.0),
        Vec2::new(A, B),
        Vec2::new(C, C),
        Vec2::new(B, A),
        Vec2::new(0.0, 1.0),
        Vec2::new(-B, A),
        Vec2::new(-C, C),
        Vec2::new(-A, B),
        Vec2::new(-1.0, 0.0),
        Vec2::new(-A, -B),
        Vec2::new(-C, -C),
        Vec2::new(-B, -A),
        Vec2::new(0.0, -1.0),
        Vec2::new(B, -A),
        Vec2::new(C, -C),
        Vec2::new(A, -B),
    ]
};
