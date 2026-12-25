//! Writes a grid of numbers down as a short text.
//!
//! Neighboring numbers are usually similar. So each one is guessed from those to the west, the
//! north and the north-west, and only the difference is kept. Most differences fit into a byte,
//! and rows of zeros become a zero and their count. The bytes are then written in base 64.

const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn pack(numbers: &[i16], width: usize) -> String {
    let mut bytes = Vec::new();
    let mut zeros = 0;
    for (index, &number) in numbers.iter().enumerate() {
        let difference = i32::from(number) - guess(numbers, index, width);
        if difference == 0 {
            zeros += 1;
            continue;
        }
        push_zeros(&mut bytes, &mut zeros);
        // Small numbers for small differences, whether they are above or below zero.
        push(&mut bytes, ((difference << 1) ^ (difference >> 31)) as u32);
    }
    push_zeros(&mut bytes, &mut zeros);
    to_text(&bytes)
}

/// The opposite of `pack`, unless the text is something else or there would be more or fewer
/// numbers than there should be.
pub fn unpack(text: &str, width: usize, count: usize) -> Option<Vec<i16>> {
    let bytes = to_bytes(text)?;
    let mut bytes = bytes.into_iter();
    let mut numbers = Vec::with_capacity(count);
    while bytes.len() > 0 {
        let code = pull(&mut bytes)?;
        let (repeats, difference) = match code {
            0 => (pull(&mut bytes)?, 0),
            code => (1, (code >> 1) as i32 ^ -((code & 1) as i32)),
        };
        if repeats as usize > count - numbers.len() {
            return None;
        }
        for _ in 0..repeats {
            let number = guess(&numbers, numbers.len(), width).checked_add(difference)?;
            numbers.push(number.try_into().ok()?);
        }
    }
    (numbers.len() == count).then_some(numbers)
}

/// Writes down by how much some numbers have changed.
pub fn pack_changes(before: &[i16], after: &[i16], width: usize) -> String {
    let changes = before.iter().zip(after);
    let changes: Vec<i16> = changes.map(|(before, after)| after - before).collect();
    pack(&changes, width)
}

/// Changes the numbers from before into those from after. Fails if they are other ones.
pub fn apply_changes(text: &str, numbers: &mut [i16], width: usize) -> Option<()> {
    let changes = unpack(text, width, numbers.len())?;
    for (number, change) in numbers.iter_mut().zip(changes) {
        *number = number.checked_add(change)?;
    }
    Some(())
}

/// What a number probably is, going by the ones before it.
fn guess(numbers: &[i16], index: usize, width: usize) -> i32 {
    let at = |index: usize| i32::from(numbers[index]);
    match (!index.is_multiple_of(width), index >= width) {
        (true, true) => at(index - 1) + at(index - width) - at(index - width - 1),
        (true, false) => at(index - 1),
        (false, true) => at(index - width),
        (false, false) => 0,
    }
}

fn push_zeros(bytes: &mut Vec<u8>, count: &mut u32) {
    if *count > 0 {
        bytes.push(0);
        push(bytes, std::mem::take(count));
    }
}

/// Uses seven bits of each byte. The eighth says whether there are more.
fn push(bytes: &mut Vec<u8>, mut number: u32) {
    while number >= 0x80 {
        bytes.push(number as u8 | 0x80);
        number >>= 7;
    }
    bytes.push(number as u8);
}

fn pull(bytes: &mut impl Iterator<Item = u8>) -> Option<u32> {
    let mut number = 0;
    for shift in [0, 7, 14, 21, 28] {
        let byte = bytes.next()?;
        number |= u32::from(byte & 0x7F) << shift;
        if byte < 0x80 {
            return Some(number);
        }
    }
    None
}

/// Every three bytes become four digits. The last ones can be fewer.
fn to_text(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for part in bytes.chunks(3) {
        let bits = (0..3).fold(0, |bits, index| {
            bits << 8 | u32::from(part.get(index).copied().unwrap_or(0))
        });
        for digit in 0..=part.len() {
            let value = bits >> (18 - 6 * digit) & 63;
            text.push(DIGITS[value as usize].into());
        }
    }
    text
}

fn to_bytes(text: &str) -> Option<Vec<u8>> {
    let mut values = [None; 256];
    for (value, &digit) in DIGITS.iter().enumerate() {
        values[usize::from(digit)] = Some(value as u32);
    }
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3 + 2);
    for part in text.as_bytes().chunks(4) {
        let mut bits = 0;
        for (index, &digit) in part.iter().enumerate() {
            bits |= values[usize::from(digit)]? << (18 - 6 * index);
        }
        for index in 1..part.len() {
            bytes.push((bits >> (24 - 8 * index)) as u8);
        }
        if part.len() == 1 {
            return None;
        }
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::noise::Rng;

    #[test]
    fn numbers_survive_being_packed() {
        let mut random = Rng::new(1);
        let wild: Vec<i16> = (0..1000).map(|_| random.seed() as i16).collect();
        let lists = [
            vec![],
            vec![0],
            vec![0; 1000],
            vec![i16::MAX, i16::MIN, i16::MAX, i16::MIN],
            (0..999).map(|number| number * 3).collect(),
            wild,
        ];
        for numbers in lists {
            for width in [1, 7, 1000] {
                let text = pack(&numbers, width);
                assert_eq!(unpack(&text, width, numbers.len()), Some(numbers.clone()));
            }
        }
    }

    #[test]
    fn slopes_and_seas_are_short() {
        // A plane that rises toward the south-east, with sea in the north.
        let numbers: Vec<i16> = (0..100 * 100)
            .map(|index| match index / 100 {
                0..50 => 0,
                y => (y * 20 + index % 100 * 7) as i16,
            })
            .collect();
        assert!(pack(&numbers, 100).len() < 400);
    }

    #[test]
    fn a_text_that_makes_no_sense_is_noticed() {
        let text = pack(&[1, 2, 3, 500, 7], 5);
        assert_eq!(unpack(&text, 5, 4), None);
        assert_eq!(unpack(&text, 5, 6), None);
        assert_eq!(unpack(&text[..text.len() - 1], 5, 5), None);
        assert_eq!(unpack("not base 64", 5, 5), None);
        assert_eq!(unpack("/////////////", 5, 5), None);
        // Differences that lead out of range.
        assert_eq!(unpack(&to_text(&[0xFE, 0xFF, 0xFF, 0x7F]), 5, 1), None);
    }
}
