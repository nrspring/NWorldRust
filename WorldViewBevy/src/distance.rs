//! Measures how far every pixel of a map is from the nearest land.

use bevy::{
    prelude::*,
    tasks::{ComputeTaskPool, ParallelSliceMut, TaskPool},
};

/// Stands for every distance that is too far to matter.
pub const FAR: u16 = u16::MAX;

/// Measuring is split up between this many rows at a time.
const ROWS_PER_TASK: usize = 32;

/// Brings the distances up to date after land has come or gone inside an area.
///
/// `land` and `distances` have a value for each pixel, row by row in rows of the given width.
/// Distances run from the middle of one pixel to the middle of another, and are rounded up.
/// That makes a pixel lie within a whole number of pixels from land exactly if its distance
/// isn't above that number.
///
/// Everything above `farthest` becomes `FAR`. When that changes, the whole map has to be
/// measured again. The closer it is, the quicker this gets, and it can be at most 2000.
pub fn measure<T: Copy + Sync>(
    pixels: &[T],
    is_land: impl Fn(T) -> bool + Sync,
    width: u32,
    changed: URect,
    farthest: u16,
    distances: &mut [u16],
) {
    let map = URect::new(0, 0, width, (pixels.len() / width as usize) as u32);
    // Land that comes or goes matters to everything around it, up to the farthest distance.
    // How far that is from land now depends on everything around it in turn.
    let measured = inflate(changed, farthest.into()).intersect(map);
    if measured.is_empty() {
        return;
    }
    let seen = inflate(measured, farthest.into()).intersect(map);

    // First straight north and south, for each column by itself.
    let columns = seen.width() as usize;
    let row = |y: u32| {
        let start = y as usize * width as usize + seen.min.x as usize;
        &pixels[start..start + columns]
    };
    let mut straight = vec![FAR; columns * measured.height() as usize];
    let step = |nearest: &mut [u16], y| {
        for (distance, &pixel) in nearest.iter_mut().zip(row(y)) {
            *distance = if is_land(pixel) {
                0
            } else {
                distance.saturating_add(1)
            };
        }
    };
    let start_of = |y: u32| (y - measured.min.y) as usize * columns;
    let mut nearest = vec![FAR; columns];
    for y in seen.min.y..measured.max.y {
        step(&mut nearest, y);
        if y >= measured.min.y {
            straight[start_of(y)..][..columns].copy_from_slice(&nearest);
        }
    }
    nearest.fill(FAR);
    for y in (measured.min.y..seen.max.y).rev() {
        step(&mut nearest, y);
        if y < measured.max.y {
            for (distance, &other) in straight[start_of(y)..].iter_mut().zip(&nearest) {
                *distance = other.min(*distance);
            }
        }
    }

    // Then along the rows, which have everything they need in them now.
    let start = |y: u32| y as usize * width as usize;
    let mut rows = &mut distances[start(measured.min.y)..start(measured.max.y)];
    rows.par_chunk_map_mut(
        ComputeTaskPool::get_or_init(TaskPool::default),
        ROWS_PER_TASK * width as usize,
        |task, distances| {
            let first = task * ROWS_PER_TASK;
            let mut lows = Vec::new();
            for (y, distances) in distances.chunks_mut(width as usize).enumerate() {
                let straight = &straight[(first + y) * columns..][..columns];
                let distances = &mut distances[measured.min.x as usize..measured.max.x as usize];
                let offset = (measured.min.x - seen.min.x) as usize;
                measure_row(straight, offset, farthest, distances, &mut lows);
            }
        },
    );
}

/// A column that is the nearest way to land for a part of a row.
struct Low {
    column: i32,
    /// The square of the distance to land in that column.
    height: i32,
    /// Where in the row the part starts. It ends where the next one starts.
    from: i32,
}

impl Low {
    fn distance_squared(&self, column: i32) -> i32 {
        (column - self.column).pow(2) + self.height
    }
}

/// Finds the distances in a row from the distances straight north or south. The row of
/// distances starts at an offset in the other one.
///
/// Seen from a column, the squared distance to land by way of another column is a parabola,
/// and the lowest of them all is the one that counts. The method is from "A general algorithm
/// for computing distance transforms in linear time" by Meijster, Roerdink and Hesselink.
fn measure_row(
    straight: &[u16],
    offset: usize,
    farthest: u16,
    distances: &mut [u16],
    lows: &mut Vec<Low>,
) {
    lows.clear();
    for (column, &distance) in straight.iter().enumerate() {
        if distance > farthest {
            continue;
        }
        let (column, height) = (column as i32, i32::from(distance).pow(2));
        let mut new = Low {
            column,
            height,
            from: 0,
        };
        while let Some(last) = lows.last() {
            if last.distance_squared(last.from) > new.distance_squared(last.from) {
                // The new one is better for all of that part.
                lows.pop();
                continue;
            }
            let difference = column.pow(2) - last.column.pow(2) + height - last.height;
            new.from = 1 + difference / (2 * (column - last.column));
            break;
        }
        if (new.from as usize) < straight.len() {
            lows.push(new);
        }
    }

    distances.fill(FAR);
    let shown = offset as i32..(offset + distances.len()) as i32;
    for (index, low) in lows.iter().enumerate() {
        let end = lows.get(index + 1).map_or(shown.end, |next| next.from);
        for column in low.from.max(shown.start)..end.min(shown.end) {
            let distance = rounded_up_root(low.distance_squared(column));
            if distance <= farthest {
                distances[column as usize - offset] = distance;
            }
        }
    }
}

/// The square root of a number below 2^24, which `f32` can hold exactly.
fn rounded_up_root(square: i32) -> u16 {
    let root = (square as f32).sqrt() as i32;
    (root + i32::from(root * root < square)) as u16
}

/// Makes an area larger on all sides, but doesn't go below zero.
pub fn inflate(area: URect, by: u32) -> URect {
    if area.is_empty() {
        return area;
    }
    URect {
        min: area.min.saturating_sub(UVec2::splat(by)),
        max: area.max + by,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: u32 = 260;
    const HEIGHT: u32 = 230;
    const FARTHEST: u16 = 200;

    /// Measures by looking at every piece of land for every pixel.
    fn slowly(land: &[bool]) -> Vec<u16> {
        let position = |index: usize| {
            let index = index as i32;
            (index % WIDTH as i32, index / WIDTH as i32)
        };
        let coasts: Vec<_> = (0..land.len())
            .filter(|&index| land[index])
            .map(position)
            .collect();
        let distance = |(x, y): (i32, i32)| {
            let squares = coasts.iter().map(|(a, b)| (x - a).pow(2) + (y - b).pow(2));
            let distance = squares
                .min()
                .map_or(f64::MAX, |square| f64::from(square).sqrt());
            if distance > f64::from(FARTHEST) {
                FAR
            } else {
                distance.ceil() as u16
            }
        };
        (0..land.len()).map(position).map(distance).collect()
    }

    fn index(x: u32, y: u32) -> usize {
        (y * WIDTH + x) as usize
    }

    fn sea() -> Vec<bool> {
        vec![false; index(0, HEIGHT)]
    }

    fn measure_all(land: &[bool]) -> Vec<u16> {
        // Leftovers must not matter.
        let mut distances = vec![7; land.len()];
        let everything = URect::new(0, 0, WIDTH, HEIGHT);
        measure(
            land,
            |land| land,
            WIDTH,
            everything,
            FARTHEST,
            &mut distances,
        );
        distances
    }

    #[test]
    fn distances_are_exact() {
        let mut corner = sea();
        corner[0] = true;
        let mut scattered = sea();
        // Far enough apart to compete with each other in every direction.
        for number in 0..40 {
            scattered[(number * number * 7919 + number * 104_729) % index(0, HEIGHT)] = true;
        }
        for land in [sea(), corner, scattered] {
            assert!(measure_all(&land) == slowly(&land));
        }
    }

    #[test]
    fn land_within_a_distance_is_found_by_comparing() {
        let mut land = sea();
        land[index(100, 100)] = true;
        let distances = measure_all(&land);
        // Three steps along one side and four along the other are exactly five in a line.
        assert_eq!(distances[index(103, 104)], 5);
        assert_eq!(distances[index(104, 104)], 6);
        assert_eq!(distances[index(100, 100)], 0);
    }

    #[test]
    fn roots_are_rounded_up() {
        for root in 2..=4000 {
            assert_eq!(rounded_up_root(root * root - 1), root as u16);
            assert_eq!(rounded_up_root(root * root), root as u16);
            assert_eq!(rounded_up_root(root * root + 1), root as u16 + 1);
        }
    }

    #[test]
    fn only_the_changed_part_has_to_be_measured_again() {
        let mut land = sea();
        land[index(30, 40)] = true;
        land[index(130, 90)] = true;
        let mut distances = measure_all(&land);
        for changed in [
            URect::new(125, 85, 140, 95),
            URect::new(0, 0, 3, 2),
            URect::new(250, 220, WIDTH, HEIGHT),
        ] {
            for y in changed.min.y..changed.max.y {
                for x in changed.min.x..changed.max.x {
                    land[index(x, y)] ^= true;
                }
            }
            measure(&land, |land| land, WIDTH, changed, FARTHEST, &mut distances);
            assert!(distances == slowly(&land));
        }
    }
}
