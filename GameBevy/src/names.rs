//! The rules for the names that the player types.

/// How long the shorter ones and the longer ones can be, in letters.
pub const SHORT: usize = 32;
pub const LONG: usize = 40;

/// Whether a name can have a letter in it, or whatever else that is.
pub fn is_allowed(letter: char) -> bool {
    letter.is_alphanumeric() || matches!(letter, ' ' | '\'' | '-' | '.')
}

/// The name without spaces around it, and with single ones in it. Otherwise, it is what's wrong
/// with it. `what` says what it is for.
pub fn tidy(typed: &str, most: usize, what: &str) -> Result<String, String> {
    let name = typed.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        Err(format!("Enter {what}."))
    } else if name.chars().count() > most {
        Err(format!("That is too long. Use up to {most} letters."))
    } else if !name.chars().all(is_allowed) {
        Err("Use only letters, numbers, spaces, hyphens, apostrophes and periods.".into())
    } else if !name.chars().any(char::is_alphanumeric) {
        Err("Use at least one letter or number.".into())
    } else {
        Ok(name)
    }
}

/// The same for the words on a label. They can have any sign that is on a keyboard.
pub fn tidy_label(typed: &str) -> Result<String, String> {
    let words = typed.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.is_empty() {
        Err("Enter what it should say.".into())
    } else if words.chars().count() > LONG {
        Err(format!("That is too long. Use up to {LONG} letters."))
    } else if !words.chars().all(is_allowed_on_label) {
        Err("Use only letters, numbers and the usual signs.".into())
    } else {
        Ok(words)
    }
}

pub fn is_allowed_on_label(letter: char) -> bool {
    letter == ' ' || letter.is_alphanumeric() || letter.is_ascii_graphic()
}

/// The first letters of the first and the last part of a name.
pub fn initials(name: &str) -> String {
    let mut letters = name
        .split_whitespace()
        .filter_map(|part| part.chars().find(|it| it.is_alphanumeric()));
    let first = letters.next();
    let both = first.into_iter().chain(letters.next_back());
    both.flat_map(char::to_uppercase).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_are_the_first_letters() {
        assert_eq!(initials("Mara Voss"), "MV");
        assert_eq!(initials("mara de la \u{e9}toile"), "M\u{c9}");
        assert_eq!(initials(" Mara "), "M");
        assert_eq!(initials(" - "), "");
    }

    #[test]
    fn labels_can_say_almost_anything() {
        let words = tidy_label("  King's  Road (north) #1! ").unwrap();
        assert_eq!(words, "King's Road (north) #1!");
        assert!(tidy_label(" ").is_err() && tidy_label("a\u{7}").is_err());
        assert!(tidy_label(&"é".repeat(LONG + 1)).is_err());
    }

    #[test]
    fn names_get_tidied_up() {
        let tidy = |typed: &str| tidy(typed, SHORT, "a name");
        assert_eq!(tidy("  Old   Aldoria ").unwrap(), "Old Aldoria");
        assert_eq!(tidy("St. John's-on-Sea").unwrap(), "St. John's-on-Sea");
        assert_eq!(tidy("Málaga 2").unwrap(), "Málaga 2");
        assert_eq!(tidy("   ").unwrap_err(), "Enter a name.");
        assert!(tidy(&"é".repeat(SHORT)).is_ok());
        assert!(tidy(&"é".repeat(SHORT + 1)).is_err());
        assert!(tidy("Aldoria!").is_err() && tidy("a/b").is_err() && tidy(" - ").is_err());
    }
}
