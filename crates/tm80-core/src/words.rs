//! Decides whether a typed token is a correctly spelled English word.

use std::sync::OnceLock;

use fst::Set;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Correct,
    Misspelled,
    NotScored,
}

/// Built by `crates/wordlist` from SCOWL. Names keep their capitals.
static WORDS: &[u8] = include_bytes!("../data/words.fst");

fn list() -> &'static Set<&'static [u8]> {
    static LIST: OnceLock<Set<&'static [u8]>> = OnceLock::new();
    LIST.get_or_init(|| Set::new(WORDS).expect("the built-in word list is valid"))
}

/// Whether the word is in the US or British list, in this form, in lowercase,
/// or without its accents. Hyphenated words are known if every part is.
pub fn is_known(word: &str) -> bool {
    let word = word.replace('\u{2019}', "'");
    let lower = word.to_lowercase();
    let list = list();
    if list.contains(&word) || list.contains(&lower) || list.contains(strip_accents(&lower)) {
        return true;
    }
    word.contains('-') && word.split('-').all(|part| !part.is_empty() && is_known(part))
}

/// Judges a whitespace-delimited token. Anything that is not plainly an English
/// word (addresses, code, initials, unknown names) is left out of the score.
pub fn verdict(token: &str) -> Verdict {
    let word = token.trim_matches(|c: char| !c.is_alphanumeric());
    let letters: Vec<char> = word.chars().collect();
    let allowed = |c: &char| c.is_alphabetic() || matches!(c, '\'' | '\u{2019}' | '-');
    let camel_case = letters.windows(2).any(|w| w[0].is_lowercase() && w[1].is_uppercase());
    let has_lowercase = letters.iter().any(|c| c.is_lowercase());
    if letters.len() < 2 || !letters.iter().all(allowed) || camel_case || !has_lowercase {
        return Verdict::NotScored;
    }
    if is_known(word) {
        Verdict::Correct
    } else if letters[0].is_uppercase() {
        Verdict::NotScored
    } else {
        Verdict::Misspelled
    }
}

/// Replaces accented Latin letters with plain ones, so "café" matches "cafe".
fn strip_accents(word: &str) -> String {
    word.chars()
        .map(|c| match c {
            'à'..='å' | 'ā' => 'a',
            'ç' | 'ć' | 'č' => 'c',
            'è'..='ë' | 'ē' => 'e',
            'ì'..='ï' | 'ī' => 'i',
            'ñ' => 'n',
            'ò'..='ö' | 'ø' | 'ō' => 'o',
            'ù'..='ü' | 'ū' => 'u',
            'ý' | 'ÿ' => 'y',
            c => c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn correct_words() {
        for w in ["the", "The", "colour", "color", "organise", "don't", "don’t", "well-known",
                  "hello,", "(hello)", "café", "London", "running", "emails", "wifi"] {
            assert_eq!(verdict(w), Verdict::Correct, "{w}");
        }
    }

    #[test]
    fn misspelled_words() {
        for w in ["recieve", "teh", "well-knwon", "teh.", "dont", "london"] {
            assert_eq!(verdict(w), Verdict::Misspelled, "{w}");
        }
    }

    #[test]
    fn tokens_that_are_not_scored() {
        for w in ["a", "I", "...", "", "example.com", "https://a.b/c", "me@site.com", "abc123",
                  "snake_case", "camelCase", "NASA", "Manesh", "and/or"] {
            assert_eq!(verdict(w), Verdict::NotScored, "{w}");
        }
    }
}
