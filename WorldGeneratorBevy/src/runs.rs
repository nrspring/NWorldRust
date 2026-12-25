//! Writes long lists of flags down in short: how many in a row are *not* set, how many after
//! that are, how many after that are not, and so on. Whole layers of a map become small that
//! way, because neighboring pixels are usually the same.

pub fn pack(flags: impl Iterator<Item = bool>) -> Vec<u32> {
    let mut lengths = Vec::new();
    let mut current = false;
    let mut length = 0;
    for flag in flags {
        if flag != current {
            lengths.push(length);
            current = flag;
            length = 0;
        }
        length += 1;
    }
    lengths.push(length);
    lengths
}

/// The opposite of `pack`, unless there would be more or fewer flags than there should be.
pub fn unpack(lengths: &[u32], count: usize) -> Option<Vec<bool>> {
    let mut flags = Vec::with_capacity(count);
    let mut current = false;
    for &length in lengths {
        let end = flags.len() + length as usize;
        if end > count {
            return None;
        }
        flags.resize(end, current);
        current = !current;
    }
    (flags.len() == count).then_some(flags)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_survive_being_packed() {
        for text in ["", "0", "1", "0011101", "1100"] {
            let original: Vec<bool> = text.chars().map(|digit| digit == '1').collect();
            let packed = pack(original.iter().copied());
            assert_eq!(unpack(&packed, original.len()), Some(original));
        }
        assert_eq!(pack([true, true, false].into_iter()), [0, 2, 1]);
    }

    #[test]
    fn a_wrong_number_of_flags_is_noticed() {
        assert_eq!(unpack(&[3, 2], 4), None);
        assert_eq!(unpack(&[3, 2], 6), None);
        assert_eq!(unpack(&[u32::MAX, u32::MAX], 6), None);
    }
}
