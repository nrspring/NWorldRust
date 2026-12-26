//! What things in the saved game are called, so that others can refer to them. It stays the same
//! when somebody changes their name, and no two of them have the same, whatever they are.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

macro_rules! ids {
    ($($name:ident),+ $(,)?) => {$(
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(Uuid);

        impl $name {
            /// One that nothing has yet.
            pub fn new() -> Self {
                Self(Uuid::new_v4())
            }
        }
    )+};
}

ids!(
    CountryId,
    TitleTypeId,
    PersonId,
    CityId,
    BridgeId,
    ExtractorId,
);

/// A number that is different every time.
pub fn random() -> u32 {
    let [a, b, c, d, ..] = Uuid::new_v4().into_bytes();
    u32::from_le_bytes([a, b, c, d])
}
