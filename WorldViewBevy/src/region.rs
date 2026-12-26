//! The regions that a map can be divided into.

use std::{collections::HashSet, num::NonZeroU16};

use bevy::math::UVec2;

use crate::numbers;

/// What a region consists of. No region has more than one kind of ground.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RegionKind {
    #[default]
    DeepWater,
    ShallowWater,
    Mountains,
    /// Everything that can be crossed on foot. Lakes and rivers belong to the land around them.
    Land,
}

impl RegionKind {
    pub const ALL: [Self; 4] = [
        Self::DeepWater,
        Self::ShallowWater,
        Self::Mountains,
        Self::Land,
    ];
}

/// Which region a pixel belongs to. The two highest bits are for the kind of the region, and the
/// others for its number. The numbers start at 1, and no two regions on a map have the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RegionId(NonZeroU16);

impl RegionId {
    /// `regions.wesl` has the same number.
    const NUMBER_BITS: u32 = 14;

    /// How many regions there can be on a map.
    pub const MOST: usize = (1 << Self::NUMBER_BITS) - 1;

    pub fn new(kind: RegionKind, number: usize) -> Self {
        assert!((1..=Self::MOST).contains(&number));
        let raw = (kind as u16) << Self::NUMBER_BITS | number as u16;
        Self(NonZeroU16::new(raw).expect("the number isn't 0"))
    }

    /// The region that `raw` stands for, if any does.
    pub fn from_raw(raw: u16) -> Option<Self> {
        let number = usize::from(raw) & Self::MOST;
        (number > 0).then_some(Self(NonZeroU16::new(raw)?))
    }

    pub fn raw(self) -> u16 {
        self.0.get()
    }

    pub fn kind(self) -> RegionKind {
        RegionKind::ALL[usize::from(self.raw() >> Self::NUMBER_BITS)]
    }

    /// No other region on the map has the same number, whatever its kind is.
    pub fn number(self) -> usize {
        usize::from(self.raw()) & Self::MOST
    }
}

/// The regions of a whole map, or none at all.
#[derive(Debug, Default, PartialEq)]
pub struct RegionMap {
    /// Which region each pixel belongs to. This is empty if there are none.
    ids: Vec<RegionId>,
    /// How many regions there are of each kind, and how many pixels they have together.
    counts: [usize; RegionKind::ALL.len()],
    areas: [usize; RegionKind::ALL.len()],
}

impl RegionMap {
    pub fn new(ids: Vec<RegionId>) -> Self {
        let mut counts = [0; RegionKind::ALL.len()];
        let mut areas = [0; RegionKind::ALL.len()];
        let mut found = HashSet::new();
        for row in ids.chunk_by(PartialEq::eq) {
            let kind = row[0].kind() as usize;
            areas[kind] += row.len();
            if found.insert(row[0]) {
                counts[kind] += 1;
            }
        }
        Self { ids, counts, areas }
    }

    /// The regions as they are in a file. `numbers.rs` explains that.
    pub fn pack(&self, width: u32) -> String {
        let numbers = self.ids.iter().map(|id| id.raw().cast_signed());
        numbers::pack(&numbers.collect::<Vec<i16>>(), width as usize)
    }

    /// The opposite of `pack`. Fails if they don't belong to a map of this size.
    pub fn unpack(text: &str, size: UVec2) -> Option<Self> {
        let pixels = size.element_product() as usize;
        let numbers = numbers::unpack(text, size.x as usize, pixels)?.into_iter();
        let ids = numbers.map(|number| RegionId::from_raw(number.cast_unsigned()));
        Some(Self::new(ids.collect::<Option<_>>()?))
    }

    /// The region of every pixel, row by row from the north-west corner.
    pub fn ids(&self) -> &[RegionId] {
        &self.ids
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// How many regions there are of a kind.
    pub fn count(&self, kind: RegionKind) -> usize {
        self.counts[kind as usize]
    }

    /// How wide the regions of a kind are on average, in map pixels.
    pub fn width(&self, kind: RegionKind) -> f32 {
        let area = self.areas[kind as usize] as f32;
        (area / self.count(kind).max(1) as f32).sqrt()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_say_what_kind_a_region_is() {
        for kind in RegionKind::ALL {
            for number in [1, 77, RegionId::MOST] {
                let id = RegionId::new(kind, number);
                assert_eq!((id.kind(), id.number()), (kind, number));
                assert_eq!(RegionId::from_raw(id.raw()), Some(id));
            }
        }
        // The number is missing in these.
        assert_eq!(RegionId::from_raw(0), None);
        assert_eq!(RegionId::from_raw(3 << 14), None);
    }

    #[test]
    fn regions_are_counted_and_measured() {
        let land = |number| RegionId::new(RegionKind::Land, number);
        let water = RegionId::new(RegionKind::DeepWater, 3);
        // The first one comes back in the next row.
        let ids = [land(1), land(1), land(2), land(1), land(1), water];
        let regions = RegionMap::new(ids.to_vec());
        assert_eq!(regions.count(RegionKind::Land), 2);
        assert_eq!(regions.count(RegionKind::DeepWater), 1);
        assert_eq!(regions.count(RegionKind::Mountains), 0);
        assert_eq!(regions.width(RegionKind::Land), 2.5_f32.sqrt());
        assert_eq!(regions.width(RegionKind::Mountains), 0.0);

        assert!(RegionMap::default().is_empty() && !regions.is_empty());

        let packed = regions.pack(3);
        assert_eq!(RegionMap::unpack(&packed, UVec2::new(3, 2)), Some(regions));
        assert_eq!(RegionMap::unpack(&packed, UVec2::new(3, 3)), None);
    }
}
