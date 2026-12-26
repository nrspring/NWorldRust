//! Tiles with a picture and a few words below it, for the dialogs that show several things to
//! choose from.

use bevy::{
    asset::RenderAssetUsages,
    image::{CompressedImageFormats, ImageSampler, ImageType},
    prelude::*,
};
use world_view_bevy::widgets::{MUTED, PAPER, bold, text};

use crate::cards::column;

/// How wide the pictures are, compared to how high.
pub const SHAPE: f32 = 16.0 / 9.0;

/// Loads pictures that are part of the program. In tests, there may be none.
pub fn load<const COUNT: usize>(
    world: &mut World,
    files: [&[u8]; COUNT],
) -> [Handle<Image>; COUNT] {
    match world.get_resource_mut::<Assets<Image>>() {
        Some(mut images) => files.map(|file| images.add(read(file))),
        None => files.map(|_| Handle::default()),
    }
}

/// Reads a PNG file.
pub fn read(file: &[u8]) -> Image {
    let image = Image::from_buffer(
        file,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::linear(),
        RenderAssetUsages::RENDER_WORLD,
    );
    image.expect("the pictures are part of the program")
}

/// What tiles are in. They are at least this wide, with a gap between them, both in window pixels,
/// and they share what is left.
pub fn grid(narrowest: f32, gap: f32) -> Node {
    Node {
        display: Display::Grid,
        flex_shrink: 0.0,
        grid_template_columns: vec![RepeatedGridTrack::minmax(
            GridTrackRepetition::AutoFill,
            MinTrackSizingFunction::Px(narrowest),
            MaxTrackSizingFunction::Fraction(1.0),
        )],
        column_gap: px(gap),
        row_gap: px(gap),
        ..default()
    }
}

/// The tile itself.
pub fn tile() -> Node {
    Node {
        min_width: px(0),
        border: UiRect::all(px(1)),
        border_radius: BorderRadius::all(px(9)),
        ..column(0.0)
    }
}

/// What is on it: a picture, a name, and what there is to say about that. The tags are for whoever
/// wants to change the picture or the words later.
pub fn fill(
    tile: &mut ChildSpawnerCommands,
    (picture, picture_tag): (Handle<Image>, impl Bundle),
    name: &str,
    (about, about_tag): (&str, impl Bundle),
) {
    let image = Node {
        width: percent(100),
        aspect_ratio: Some(SHAPE),
        border_radius: BorderRadius::top(px(8)),
        ..default()
    };
    let words = Node {
        padding: UiRect::axes(px(11), px(9)),
        ..column(2.0)
    };
    tile.spawn((ImageNode::new(picture), image, picture_tag));
    tile.spawn(words).with_children(|words| {
        words.spawn(bold(name, 15.0, PAPER));
        words.spawn((text(about, 12.0, MUTED), about_tag));
    });
}
