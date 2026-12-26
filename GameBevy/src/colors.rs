//! The colors of countries.

use bevy::color::{Color, Srgba};
use serde::{Deserialize, Serialize};

/// A color as it is in the saved game, such as `#3e63dd`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CountryColor([u8; 3]);

impl CountryColor {
    /// Those that the player can choose from. All of them stand out against land and water, and
    /// against each other.
    pub const ALL: [Self; 10] = [
        Self([0xe5, 0x48, 0x4d]),
        Self([0xf7, 0x6b, 0x15]),
        Self([0xf5, 0xd9, 0x0a]),
        Self([0x30, 0xa4, 0x6c]),
        Self([0x12, 0xa5, 0x94]),
        Self([0x3e, 0x63, 0xdd]),
        Self([0x8e, 0x4e, 0xc6]),
        Self([0xd6, 0x40, 0x9f]),
        Self([0xa1, 0x80, 0x72]),
        Self([0x8b, 0x8d, 0x98]),
    ];

    /// One of them for each number.
    pub fn numbered(number: u32) -> Self {
        Self::ALL[number as usize % Self::ALL.len()]
    }
}

impl From<CountryColor> for Color {
    fn from(CountryColor([red, green, blue]): CountryColor) -> Self {
        Self::srgb_u8(red, green, blue)
    }
}

impl From<CountryColor> for String {
    fn from(CountryColor([red, green, blue]): CountryColor) -> Self {
        format!("#{red:02x}{green:02x}{blue:02x}")
    }
}

impl TryFrom<String> for CountryColor {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let color = Srgba::hex(&text).map_err(|_| format!("{text:?} isn't a color"))?;
        let parts = [color.red, color.green, color.blue];
        Ok(Self(parts.map(|part| (part * 255.0).round() as u8)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_saved_as_text() {
        for color in CountryColor::ALL {
            let text = serde_json::to_string(&color).unwrap();
            assert_eq!(text.len(), "\"#3e63dd\"".len());
            assert_eq!(serde_json::from_str::<CountryColor>(&text).unwrap(), color);
        }
        let blue = CountryColor::numbered(15);
        assert_eq!(serde_json::to_string(&blue).unwrap(), "\"#3e63dd\"");
        assert!(serde_json::from_str::<CountryColor>("\"blue\"").is_err());
    }
}
