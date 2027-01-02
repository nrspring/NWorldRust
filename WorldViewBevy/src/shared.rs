//! Values that shaders get to know, and that change while the player looks around, such as how thick
//! the haze is.
//!
//! They aren't in the materials themselves. Bevy prepares everything that has a material again
//! whenever something in that is different, and with a lot on the map, that takes longer than all the
//! rest of a frame. So there is a place of their own for them on the graphics card, which the
//! materials only know about.

use bevy::render::{
    render_resource::{
        ShaderType,
        encase::{StorageBuffer, internal::WriteInto},
    },
    storage::ShaderBuffer,
};

/// What is in such a place. As long as the size stays the same, so does the place, and materials
/// don't have to hear about a change.
pub(crate) fn buffer_with(value: &(impl ShaderType + WriteInto)) -> ShaderBuffer {
    let mut buffer = StorageBuffer::new(Vec::<u8>::new());
    // There is always enough memory for a few numbers.
    buffer.write(value).expect("it fits into memory");
    buffer.into_inner().into()
}

#[cfg(test)]
mod tests {
    use bevy::math::Vec3;

    use super::*;

    #[derive(ShaderType)]
    struct Values {
        color: Vec3,
        share: f32,
        more: Vec3,
    }

    #[test]
    fn values_always_take_the_same_space() {
        let size = |share| {
            let (color, more) = (Vec3::ONE, share * Vec3::ONE);
            buffer_with(&Values { color, share, more }).buffer_size()
        };
        assert_eq!(size(0.0), 32);
        assert_eq!(size(1.0), 32);
    }
}
