//! Shows the regions that the map is divided into, with lines between them and with colors, and who
//! they belong to.

import package::land::{look, regions, owners};

/// How many bits of the number of a region aren't for its kind, as in `region.rs`.
const NUMBER_BITS: u32 = 14u;

/// Half of how wide the lines are at least, in map pixels and in pixels of the window.
const LINE: f32 = 0.16;
const LINE_IN_WINDOW: f32 = 0.75;

/// How far the glow reaches that lines turn into from close up, in map pixels, and how much of
/// the line is left. It would look like a road otherwise.
const GLOW: f32 = 1.3;
const LEFT_OF_LINE: f32 = 0.35;

const LINE_COLOR: vec3<f32> = vec3(0.93, 0.88, 0.74);

/// How much of that a line has between two kinds of ground. One can see that border anyway.
const BETWEEN_KINDS: f32 = 0.4;

/// How many pixels of the window regions have to measure for their lines to show at all, and for
/// them to be as strong as they can. Far away, there would be nothing but lines otherwise.
const HIDDEN: f32 = 1.5;
const CLEAR: f32 = 6.0;

/// How many pixels there are along each side of the picture of the owners, as in
/// `region_view.rs`.
const OWNERS_SIDE: u32 = 128u;

/// How much of the land the color of its owner hides, and how much more that is where their land
/// ends. Both are for places that are close up, and for those far away.
const OWNED: vec2<f32> = vec2(0.07, 0.24);
const AT_EDGE: vec2<f32> = vec2(0.2, 0.34);

/// It gets more over about this many map pixels.
const TOWARD_EDGE: i32 = 4;

/// The line around somebody's land: how much wider it is than others, and how much it hides.
const WIDER: f32 = 2.2;
const EDGE_LINE: f32 = 0.9;

/// How much a region that somebody could get has of their color, how much brighter than that the
/// line around it is, and how wide that is from close up, compared to others.
const OFFERED: f32 = 0.32;
const BRIGHTER: f32 = 0.6;
const THINNER: f32 = 0.35;

/// A place on the map, and the nearest border between two regions.
struct Place {
    region: u32,
    /// How far away the border is, in map pixels. This is only right close to it.
    inside: f32,
    /// The direction that leads away from it.
    way: vec2<f32>,
    /// The region on the other side.
    other: u32,
}

/// The region of the pixel at a map position.
fn region_at(position: vec2<f32>) -> u32 {
    return textureLoad(regions, vec2<i32>(position), 0).r;
}

/// From afar, only every second pixel counts, or every fourth, and so on. All of them would
/// flicker. `footprint` is how many map pixels there are in a pixel of the window.
fn cell_for(footprint: f32) -> i32 {
    return 1 << u32(clamp(round(log2(max(footprint, 1.0))), 0.0, 6.0));
}

/// The region at a map position, and the border next to it.
fn place_at(position: vec2<f32>, footprint: f32) -> Place {
    let cell = f32(cell_for(footprint));
    let place = position / cell;
    let share = fract(place) - 0.5;
    let first = (vec2<i32>(floor(place)) - 1) * i32(cell) + i32(cell) / 2;

    var found: array<u32, 9>;
    var is_same = true;
    for (var index = 0; index < 9; index++) {
        let pixel = first + vec2(index % 3, index / 3) * i32(cell);
        found[index] = textureLoad(regions, clamp(pixel, vec2(0), vec2<i32>(look.size) - 1), 0).r;
        is_same &= found[index] == found[0];
    }
    if is_same {
        return Place(found[4], 1e6, vec2(0.0), found[4]);
    }

    // How much each of these pixels counts, which changes smoothly from place to place. The
    // border is where two regions count for the same.
    let weights = array<vec2<f32>, 3>(
        0.5 * (0.5 - share) * (0.5 - share),
        0.75 - share * share,
        0.5 * (0.5 + share) * (0.5 + share),
    );
    let changes = array<vec2<f32>, 3>(share - 0.5, -2.0 * share, share + 0.5);
    var most = vec3(0.0);
    var second = vec3(0.0);
    var region = 0u;
    var other = 0u;
    for (var index = 0; index < 9; index++) {
        var sum = vec3(0.0);
        var is_first = true;
        for (var same = 0; same < 9; same++) {
            if found[same] == found[index] {
                is_first &= same >= index;
                let column = same % 3;
                let row = same / 3;
                sum += vec3(
                    weights[column].x * weights[row].y,
                    changes[column].x * weights[row].y,
                    weights[column].x * changes[row].y,
                );
            }
        }
        if !is_first {
            continue;
        }
        if sum.x > most.x {
            second = most;
            other = region;
            most = sum;
            region = found[index];
        } else if sum.x > second.x {
            second = sum;
            other = found[index];
        }
    }
    let lead = most - second;
    let steepness = max(length(lead.yz), 1e-3);
    return Place(region, lead.x / steepness * cell, lead.yz / steepness, other);
}

/// The only region that shows is clear up to its borders. Outside, the land disappears in mist
/// over about one and a half times as many map pixels as this.
const INTO_MIST: i32 = 6;

/// How much of the land shows at a map position, from 0 to 1.
fn clearness(position: vec2<f32>) -> f32 {
    if look.only_region == 0u {
        return 1.0;
    }
    let place = position / f32(INTO_MIST);
    let share = fract(place) - 0.5;
    let first = (vec2<i32>(floor(place)) - 1) * INTO_MIST + INTO_MIST / 2;
    let weights = array<vec2<f32>, 3>(
        0.5 * (0.5 - share) * (0.5 - share),
        0.75 - share * share,
        0.5 * (0.5 + share) * (0.5 + share),
    );
    var inside = 0.0;
    for (var index = 0; index < 9; index++) {
        let near = vec2(index % 3, index / 3);
        let pixel = clamp(first + near * INTO_MIST, vec2(0), vec2<i32>(look.size) - 1);
        let is_inside = textureLoad(regions, pixel, 0).r == look.only_region;
        inside += select(0.0, weights[near.x].x * weights[near.y].y, is_inside);
    }
    return smoothstep(0.0, 0.45, inside);
}

/// Whether there is anything to see of the regions.
fn are_shown() -> bool {
    return look.region_borders > 0.0 || look.region_owners > 0.0 || look.offered_region != 0u;
}

fn is_marked(region: u32) -> bool {
    return region == look.marked_region;
}

fn is_offered(region: u32) -> bool {
    return region == look.offered_region;
}

/// The color of the line around the one that somebody could get.
fn offer_line() -> vec3<f32> {
    return mix(look.offer_color, vec3(1.0), BRIGHTER);
}

/// A tint for something that has a color already. What is dark, such as a forest, stays that way.
fn tint_for(color: vec3<f32>, tint: vec3<f32>) -> vec3<f32> {
    let brightness = dot(color, vec3(0.2126, 0.7152, 0.0722));
    return tint * min(0.25 + 3.5 * brightness, 1.0);
}

/// The color of a region instead of what is there, for as much as it hides.
fn with_region_color(color: vec3<f32>, region: u32) -> vec3<f32> {
    let tint = look.region_colors[region >> NUMBER_BITS];
    // Neighbors of the same kind are a bit different.
    let shade = 0.8 + 0.3 * fract(f32(region & ((1u << NUMBER_BITS) - 1u)) * 0.618034);
    let tinted = mix(color, tint.rgb * shade, tint.a);
    let marked = mix(tinted, LINE_COLOR, select(0.0, 0.35, is_marked(region)));
    let offer = tint_for(marked, look.offer_color);
    return mix(marked, offer, select(0.0, OFFERED, is_offered(region)));
}

/// The color of the owner of a region, and their number as a share of 255. That is 0 if there is
/// none, or if owners don't show.
fn owner_of(region: u32) -> vec4<f32> {
    if look.region_owners <= 0.0 {
        return vec4(0.0);
    }
    let number = region & ((1u << NUMBER_BITS) - 1u);
    return textureLoad(owners, vec2(number % OWNERS_SIDE, number / OWNERS_SIDE), 0);
}

/// How close a place in somebody's land is to where that ends, from 0 to 1.
fn closeness_to_edge(position: vec2<f32>, owner: vec4<f32>, footprint: f32) -> f32 {
    let cell = TOWARD_EDGE * cell_for(footprint);
    let place = position / f32(cell);
    let share = fract(place) - 0.5;
    let first = (vec2<i32>(floor(place)) - 1) * cell + cell / 2;
    let weights = array<vec2<f32>, 3>(
        0.5 * (0.5 - share) * (0.5 - share),
        0.75 - share * share,
        0.5 * (0.5 + share) * (0.5 + share),
    );
    // How much of what is around it belongs to others.
    var others = 0.0;
    for (var index = 0; index < 9; index++) {
        let near = vec2(index % 3, index / 3);
        let pixel = clamp(first + near * cell, vec2(0), vec2<i32>(look.size) - 1);
        let is_other = owner_of(textureLoad(regions, pixel, 0).r).a != owner.a;
        others += select(0.0, weights[near.x].x * weights[near.y].y, is_other);
    }
    return smoothstep(0.0, 0.5, others);
}

/// Something in somebody's land has a bit of their color, and more of it where that ends. From
/// close up, it is easier to see what it looks like otherwise.
fn with_owner(
    color: vec3<f32>,
    position: vec2<f32>,
    owner: vec4<f32>,
    footprint: f32,
) -> vec3<f32> {
    if owner.a <= 0.0 {
        return color;
    }
    let shares = mix(
        vec2(OWNED.x, AT_EDGE.x),
        vec2(OWNED.y, AT_EDGE.y),
        smoothstep(0.03, 0.35, footprint),
    );
    let share = shares.x + shares.y * closeness_to_edge(position, owner, footprint);
    return mix(color, tint_for(color, owner.rgb), share);
}

/// The color of the line between two regions of which only one belongs to an owner, or both to
/// different ones. Each has half of it then.
fn edge_color(owner: vec4<f32>, neighbor: vec4<f32>) -> vec3<f32> {
    return select(neighbor.rgb, owner.rgb, owner.a > 0.0);
}

/// Makes something lighter that stands on a border, because it hides the line.
fn with_glow(color: vec3<f32>, position: vec2<f32>) -> vec3<f32> {
    if !are_shown() {
        return color;
    }
    let region = region_at(position);
    let owner = owner_of(region);
    var glow = 0.0;
    for (var index = 0; index < 4; index++) {
        let way = vec2(f32(index % 2), f32(index / 2)) - 0.5;
        let other = region_at(clamp(position + 1.3 * way, vec2(0.0), look.size - 1.0));
        let neighbor = owner_of(other);
        if is_offered(other) != is_offered(region) {
            return mix(color, offer_line(), 0.5);
        }
        if neighbor.a != owner.a {
            return mix(color, edge_color(owner, neighbor), 0.35);
        }
        let is_border = other != region && other >> NUMBER_BITS == region >> NUMBER_BITS;
        glow = max(glow, select(0.0, 0.35, is_border));
    }
    return mix(color, LINE_COLOR, glow * look.region_borders);
}

/// `steps` says how the position changes to the next pixels of the window.
fn with_regions(
    color: vec3<f32>,
    position: vec2<f32>,
    footprint: f32,
    steps: mat2x2<f32>,
) -> vec3<f32> {
    if !are_shown() {
        return color;
    }
    let place = place_at(position, footprint);
    let owner = owner_of(place.region);
    let neighbor = owner_of(place.other);
    let is_offer_edge = is_offered(place.region) != is_offered(place.other);
    let is_edge = is_offer_edge || owner.a != neighbor.a;
    let pixel = length(place.way * steps);
    let least = LINE * select(1.0, THINNER, is_offer_edge);
    let width = max(least, LINE_IN_WINDOW * pixel) * select(1.0, WIDER, is_edge);
    let sharp = 1.0 - smoothstep(width - 0.5 * pixel, width + 0.5 * pixel, place.inside);
    let glow = 0.5 * pow(1.0 - smoothstep(0.0, GLOW, place.inside), 1.5);
    // On a topographic map, nobody would take it for a road, or around what somebody could get.
    let is_plain = is_offer_edge || look.contours > 0.0;
    let closeness = select(1.0 - smoothstep(0.06, 0.35, footprint), 0.0, is_plain);
    let line = mix(sharp, max(LEFT_OF_LINE * sharp, glow), closeness);
    let shade = (1.0 - closeness) * (1.0 - smoothstep(0.0, 3.5 * width, place.inside));
    let is_same_kind = place.region >> NUMBER_BITS == place.other >> NUMBER_BITS;
    let is_next_to_marked = is_marked(place.region) || is_marked(place.other);
    // Seen from the side, they measure less from front to back.
    let longest = max(length(steps[0]), length(steps[1]));
    let size = look.region_widths[place.region >> NUMBER_BITS] / max(longest, 1e-6);
    let usual_strength = look.region_borders
        * smoothstep(HIDDEN, CLEAR, size)
        * select(BETWEEN_KINDS, 1.0, is_same_kind || is_next_to_marked);
    let strength = select(usual_strength, EDGE_LINE, is_edge);
    var tinted = with_region_color(color, place.region);
    tinted = with_owner(tinted, position, owner, footprint);
    let dark = mix(tinted, vec3(0.0), 0.35 * shade * strength);
    let usual_color = select(LINE_COLOR, edge_color(owner, neighbor), is_edge);
    return mix(dark, select(usual_color, offer_line(), is_offer_edge), line * strength);
}
