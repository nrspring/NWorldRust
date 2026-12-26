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

#[cfg(test)]
mod tests {
    use super::*;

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
