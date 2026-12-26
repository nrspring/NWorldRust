//! For what lies flat on the land, such as streets. The graphics card has to know how high the
//! land is there, as it is drawn at the moment. `drape.rs` cuts such things along its triangles.

import package::land::{look, height_at};

// The same as in `surface.wesl`: how many squares a tile of the land has from one side to the
// other, how far away the smallest ones are used, and from where on they turn into larger ones.
const SQUARES: f32 = 32.0;
const NEAR: f32 = 200.0;
const CHANGING: f32 = 0.75;

/// The height of the land's mesh with squares of some size. It is flat within each triangle.
fn mesh_height(position: vec2<f32>, square: f32) -> f32 {
    let place = position / square;
    let first = floor(place);
    let share = place - first;
    let north_west = height_at(first * square);
    let south_east = height_at((first + 1.0) * square);
    let north_east = height_at((first + vec2(1.0, 0.0)) * square);
    let south_west = height_at((first + vec2(0.0, 1.0)) * square);
    // The squares are cut in turns along one diagonal and the other.
    if fract((first.x + first.y) / 2.0) < 0.25 {
        if share.x > share.y {
            return north_west + share.x * (north_east - north_west)
                + share.y * (south_east - north_east);
        }
        return north_west + share.y * (south_west - north_west)
            + share.x * (south_east - south_west);
    }
    if share.x + share.y < 1.0 {
        return north_west + share.x * (north_east - north_west)
            + share.y * (south_west - north_west);
    }
    return south_east + (1.0 - share.x) * (south_west - south_east)
        + (1.0 - share.y) * (north_east - south_east);
}

/// The height of the land as it is drawn at the moment. `surface.rs` decides how large the
/// squares are, and `surface.wesl` turns them into larger ones.
fn drawn_height(position: vec2<f32>, eye: vec3<f32>) -> f32 {
    var level = ceil(log2((max(look.size.x, look.size.y) + 1.0) / SQUARES));
    var square = 1.0;
    while level > 0.0 {
        square = exp2(level);
        let width = SQUARES * square;
        let corner = floor(position / width) * width;
        let nearest = clamp(eye.xz, corner, corner + width);
        if distance(eye, vec3(nearest.x, 0.0, nearest.y)) >= 0.5 * NEAR * square {
            break;
        }
        level -= 1.0;
        square = 1.0;
    }
    let near = NEAR * square;
    let distance = distance(eye, vec3(position.x, 0.0, position.y));
    let change = smoothstep(CHANGING * near, near, distance);
    let height = mesh_height(position, square);
    if change <= 0.0 {
        return height;
    }
    return mix(height, mesh_height(position, 2.0 * square), change);
}

/// A place a little closer to the eye than one on the land. What lies there has to win against
/// the land itself.
fn toward(eye: vec3<f32>, place: vec3<f32>) -> vec3<f32> {
    let way = eye - place;
    let nearer = 0.01 + 0.001 * length(way) + 0.00001 * dot(way, way);
    return place + normalize(way) * nearer;
}
