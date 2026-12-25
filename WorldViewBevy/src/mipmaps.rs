//! Smaller copies of pictures. Without them, what is far away would flicker whenever the camera
//! moves, because there is far more in a picture than the window has pixels for.

use bevy::{
    image::{Image, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    render::render_resource::TextureFormat,
};

/// How many there are, together with the original. Each one is half as wide and half as high as
/// the one before. In much smaller ones, things that are only next to each other in the picture
/// would run together.
const LEVELS: u32 = 5;

/// How many times longer than wide the part of a picture can be that a pixel of the window shows.
/// That is so for roofs and walls that one looks along.
const STRETCH: u16 = 8;

/// The same picture together with its smaller copies, unless it has some already or isn't made
/// of the usual kind of pixels.
pub fn with_mipmaps(picture: &Image) -> Option<Image> {
    let is_srgb = match picture.texture_descriptor.format {
        TextureFormat::Rgba8UnormSrgb => true,
        TextureFormat::Rgba8Unorm => false,
        _ => return None,
    };
    let size = picture.texture_descriptor.size;
    if picture.texture_descriptor.mip_level_count != 1 || size.depth_or_array_layers != 1 {
        return None;
    }
    let mut pixels = picture.data.clone()?;
    let mut last = 0;
    let (mut width, mut height) = (size.width as usize, size.height as usize);
    let mut levels = 1;
    while levels < LEVELS && width > 1 && height > 1 {
        let smaller = half(&pixels[last..], width, height, is_srgb);
        last = pixels.len();
        pixels.extend(smaller);
        (width, height) = (width / 2, height / 2);
        levels += 1;
    }
    let mut copy = picture.clone();
    copy.data = Some(pixels);
    copy.texture_descriptor.mip_level_count = levels;
    let sampler = match &picture.sampler {
        ImageSampler::Descriptor(sampler) => sampler.clone(),
        ImageSampler::Default => ImageSamplerDescriptor::linear(),
    };
    copy.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: STRETCH,
        ..sampler
    });
    Some(copy)
}

/// Makes one pixel out of four. The colors get mixed as light does, or dark ones would win.
fn half(pixels: &[u8], width: usize, height: usize, is_srgb: bool) -> Vec<u8> {
    let light: Vec<f32> = (0..=255)
        .map(|byte| {
            let share = byte as f32 / 255.0;
            if is_srgb { share.powf(2.2) } else { share }
        })
        .collect();
    let mut smaller = Vec::with_capacity(pixels.len() / 4);
    for y in 0..height / 2 {
        for x in 0..width / 2 {
            let first = 4 * (2 * y * width + 2 * x);
            for part in 0..4 {
                let four = [0, 4, 4 * width, 4 * width + 4].map(|step| pixels[first + step + part]);
                let is_color = part < 3;
                let value = if is_srgb && is_color {
                    let sum: f32 = four.iter().map(|byte| light[usize::from(*byte)]).sum();
                    255.0 * (sum / 4.0).powf(1.0 / 2.2)
                } else {
                    four.iter().map(|byte| f32::from(*byte)).sum::<f32>() / 4.0
                };
                smaller.push(value.round() as u8);
            }
        }
    }
    smaller
}

#[cfg(test)]
mod tests {
    use bevy::{
        asset::RenderAssetUsages,
        render::render_resource::{Extent3d, TextureDimension},
    };

    use super::*;

    fn picture(width: u32, height: u32, pixels: Vec<u8>) -> Image {
        let size = Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        Image::new(
            size,
            TextureDimension::D2,
            pixels,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        )
    }

    #[test]
    fn each_copy_is_half_as_large() {
        let copy = with_mipmaps(&picture(64, 16, vec![80; 64 * 16 * 4])).unwrap();
        // 64 x 16, 32 x 8, 16 x 4, 8 x 2 and 4 x 1.
        assert_eq!(copy.texture_descriptor.mip_level_count, 5);
        let pixels = copy.data.as_ref().unwrap();
        assert_eq!(pixels.len(), 4 * (1024 + 256 + 64 + 16 + 4));
        assert!(pixels.iter().all(|byte| byte.abs_diff(80) <= 1));
        // It has them already.
        assert!(with_mipmaps(&copy).is_none());
    }

    #[test]
    fn colors_get_mixed_like_light() {
        let [black, white] = [[0, 0, 0, 255], [255; 4]];
        let pixels = [black, white, white, black].concat();
        let copy = with_mipmaps(&picture(2, 2, pixels)).unwrap();
        assert_eq!(copy.data.unwrap()[16..], [186, 186, 186, 255]);
    }
}
