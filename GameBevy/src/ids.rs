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

        impl From<$name> for SomeId {
            fn from(id: $name) -> Self {
                Self(id.0)
            }
        }
    )+};
}

/// The id of anything. That is for what can be about all kinds of things, such as news.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SomeId(Uuid);

impl SomeId {
    /// The beginning of it, which is enough to tell a few things apart.
    pub fn short(self) -> String {
        let id = self.0.simple().to_string();
        id.chars().take(8).collect()
    }

    /// The same as the id of a troop. Whoever asks for it knows that it is about one.
    pub fn troop(self) -> TroopId {
        TroopId(self.0)
    }
}

ids!(
    CountryId,
    TitleTypeId,
    PersonId,
    CityId,
    BridgeId,
    BuildingId,
    TroopId,
    ArmyId,
    ShipId,
    LabelId,
);

/// A number that is different every time.
pub fn random() -> u32 {
    let [a, b, c, d, ..] = Uuid::new_v4().into_bytes();
    u32::from_le_bytes([a, b, c, d])
}
