//! Turns key inputs into words, following Backspace and corrections.

use std::collections::VecDeque;

use crate::words::Verdict;

#[derive(Clone, Debug, PartialEq)]
pub struct TrackedWord {
    pub text: String,
    /// `None` while the word is still being typed.
    pub verdict: Option<Verdict>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KeyInput {
    Character(char),
    DeleteCharacter,
    DeleteWord,
    /// Deletes back to the start of the line.
    DeleteLine,
    /// The text cursor may have moved, so the unfinished word is abandoned.
    BreakWord,
    /// The next letters continue a word whose start was not seen, so it is
    /// shown but not scored.
    MissedStart,
}

impl KeyInput {
    /// Whether the text cursor is inside a word after this input, given
    /// whether it was before.
    pub fn is_mid_word(self, before: bool) -> bool {
        match self {
            Self::Character(c) => !c.is_whitespace(),
            Self::DeleteCharacter => before,
            Self::DeleteWord | Self::DeleteLine | Self::BreakWord => false,
            Self::MissedStart => true,
        }
    }
}

/// A word and the separators typed after it. It is open while it has none.
#[derive(Default)]
struct Word {
    letters: Vec<(char, f64)>,
    separators: Vec<(char, f64)>,
    verdict: Option<Verdict>,
    /// Backspace can no longer reach it.
    sealed: bool,
    missed_start: bool,
}

impl Word {
    fn is_open(&self) -> bool {
        self.separators.is_empty()
    }

    fn text(&self) -> String {
        self.letters.iter().map(|&(c, _)| c).collect()
    }
}

pub struct WordTracker {
    limit: usize,
    check: fn(&str) -> Verdict,
    words: VecDeque<Word>,
    /// Scores of words whose text has already been dropped, oldest first.
    /// `true` is correct.
    earlier: VecDeque<bool>,
    /// The next word's start was not seen.
    missed_start: bool,
}

impl WordTracker {
    pub fn new(limit: usize, check: fn(&str) -> Verdict) -> Self {
        Self { limit, check, words: VecDeque::new(), earlier: VecDeque::new(), missed_start: false }
    }

    /// `stamp` is the time shown on the caller's clock of active typing.
    pub fn apply(&mut self, input: KeyInput, stamp: f64) {
        match input {
            KeyInput::Character(c) if c.is_whitespace() => self.separate(c, stamp),
            KeyInput::Character(c) => self.append(c, stamp),
            KeyInput::DeleteCharacter => self.delete_character(),
            KeyInput::DeleteWord => self.pop_editable(),
            KeyInput::DeleteLine => self.delete_line(),
            KeyInput::BreakWord | KeyInput::MissedStart => self.break_word(),
        }
        self.missed_start = match input {
            KeyInput::MissedStart => true,
            KeyInput::DeleteCharacter => self.missed_start,
            _ => false,
        };
    }

    /// Oldest first.
    pub fn words(&self) -> Vec<TrackedWord> {
        self.words.iter().map(|w| TrackedWord { text: w.text(), verdict: w.verdict }).collect()
    }

    pub fn is_word_open(&self) -> bool {
        self.words.back().is_some_and(Word::is_open)
    }

    /// Percentage of the latest scored words that are spelled correctly.
    pub fn accuracy(&self) -> Option<u32> {
        let recent = self.words.iter().rev().filter_map(|w| match w.verdict? {
            Verdict::Correct => Some(true),
            Verdict::Misspelled => Some(false),
            Verdict::NotScored => None,
        });
        let scores: Vec<bool> =
            recent.chain(self.earlier.iter().rev().copied()).take(self.limit).collect();
        let correct = scores.iter().filter(|&&ok| ok).count();
        (!scores.is_empty()).then(|| (100.0 * correct as f64 / scores.len() as f64).round() as u32)
    }

    /// How many characters typed after `stamp` have not been deleted.
    pub fn characters_after(&self, stamp: f64) -> usize {
        self.words
            .iter()
            .flat_map(|w| w.letters.iter().chain(&w.separators))
            .filter(|&&(_, typed)| typed > stamp)
            .count()
    }

    fn append(&mut self, c: char, stamp: f64) {
        if !self.is_word_open() {
            self.words.push_back(Word { missed_start: self.missed_start, ..Word::default() });
            self.drop_oldest();
        }
        if let Some(word) = self.words.back_mut() {
            word.letters.push((c, stamp));
        }
    }

    fn separate(&mut self, c: char, stamp: f64) {
        let check = self.check;
        if let Some(word) = self.editable() {
            if word.is_open() {
                let verdict = if word.missed_start { Verdict::NotScored } else { check(&word.text()) };
                word.verdict = Some(verdict);
            }
            word.separators.push((c, stamp));
        }
    }

    fn delete_character(&mut self) {
        let Some(word) = self.editable() else { return };
        if word.separators.pop().is_some() {
            if word.is_open() {
                word.verdict = None;
            }
        } else {
            word.letters.pop();
            if word.letters.is_empty() {
                self.words.pop_back();
            }
        }
    }

    fn delete_line(&mut self) {
        while let Some(word) = self.editable() {
            if let Some(end) = word.separators.iter().rposition(|&(c, _)| c == '\n') {
                word.separators.truncate(end + 1);
                return;
            }
            self.words.pop_back();
        }
    }

    fn break_word(&mut self) {
        if self.is_word_open() {
            self.words.pop_back();
        }
        self.words.iter_mut().for_each(|w| w.sealed = true);
    }

    /// The latest word, if Backspace can still reach it.
    fn editable(&mut self) -> Option<&mut Word> {
        self.words.back_mut().filter(|w| !w.sealed)
    }

    fn pop_editable(&mut self) {
        if self.editable().is_some() {
            self.words.pop_back();
        }
    }

    fn drop_oldest(&mut self) {
        while self.words.len() > self.limit {
            match self.words.pop_front().and_then(|w| w.verdict) {
                Some(Verdict::Correct) => self.earlier.push_back(true),
                Some(Verdict::Misspelled) => self.earlier.push_back(false),
                _ => {}
            }
        }
        while self.earlier.len() > self.limit {
            self.earlier.pop_front();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::KeyInput::*;
    use super::*;

    fn check(word: &str) -> Verdict {
        match word {
            "teh" => Verdict::Misspelled,
            "x" => Verdict::NotScored,
            _ => Verdict::Correct,
        }
    }

    fn typed(text: &str) -> WordTracker {
        let mut t = WordTracker::new(50, check);
        more(&mut t, text);
        t
    }

    fn more(t: &mut WordTracker, text: &str) {
        text.chars().for_each(|c| t.apply(Character(c), 1.0));
    }

    fn texts(t: &WordTracker) -> Vec<String> {
        t.words().into_iter().map(|w| w.text).collect()
    }

    #[test]
    fn a_space_finishes_and_scores_a_word() {
        let t = typed("the teh ");
        let verdicts: Vec<_> = t.words().iter().map(|w| w.verdict).collect();
        assert_eq!(verdicts, [Some(Verdict::Correct), Some(Verdict::Misspelled)]);
        assert_eq!(t.accuracy(), Some(50));
        assert!(!t.is_word_open());
    }

    #[test]
    fn an_unfinished_word_is_not_scored() {
        let t = typed("teh");
        assert_eq!(t.words(), [TrackedWord { text: "teh".into(), verdict: None }]);
        assert_eq!(t.accuracy(), None);
        assert!(t.is_word_open());
    }

    #[test]
    fn a_fixed_typo_does_not_count() {
        let mut t = typed("teh");
        t.apply(DeleteCharacter, 1.0);
        t.apply(DeleteCharacter, 1.0);
        more(&mut t, "he ");
        assert_eq!(texts(&t), ["the"]);
        assert_eq!(t.accuracy(), Some(100));
    }

    #[test]
    fn backspacing_into_a_finished_word_reopens_it() {
        let mut t = typed("teh ");
        t.apply(DeleteCharacter, 1.0);
        assert!(t.is_word_open());
        assert_eq!(t.accuracy(), None);
        assert_eq!(texts(&t), ["teh"]);
    }

    #[test]
    fn double_spaces_make_no_empty_words() {
        let mut t = typed("the  ");
        assert_eq!(texts(&t), ["the"]);
        t.apply(DeleteCharacter, 1.0);
        assert!(!t.is_word_open());
        t.apply(DeleteCharacter, 1.0);
        assert!(t.is_word_open());
    }

    #[test]
    fn deleting_nothing_is_harmless() {
        for input in [DeleteCharacter, DeleteWord, DeleteLine, BreakWord] {
            let mut t = typed("");
            t.apply(input, 1.0);
            assert!(t.words().is_empty());
        }
    }

    #[test]
    fn delete_word_removes_only_the_last_word() {
        let mut t = typed("the quick");
        t.apply(DeleteWord, 1.0);
        assert_eq!(texts(&t), ["the"]);
        assert!(!t.is_word_open());
        t.apply(DeleteWord, 1.0);
        assert!(t.words().is_empty());
    }

    #[test]
    fn delete_line_stops_at_the_last_return() {
        let mut t = typed("one\nteh quick");
        t.apply(DeleteLine, 1.0);
        assert_eq!(texts(&t), ["one"]);
        assert_eq!(t.accuracy(), Some(100));
    }

    #[test]
    fn breaking_drops_the_open_word_and_protects_earlier_ones() {
        let mut t = typed("the qui");
        t.apply(BreakWord, 1.0);
        t.apply(DeleteCharacter, 1.0);
        t.apply(DeleteWord, 1.0);
        t.apply(DeleteLine, 1.0);
        assert_eq!(texts(&t), ["the"]);
        assert!(!t.is_word_open());
    }

    #[test]
    fn unscored_words_do_not_affect_accuracy() {
        assert_eq!(typed("x the ").accuracy(), Some(100));
    }

    #[test]
    fn keeps_only_the_latest_words() {
        assert_eq!(typed(&"the ".repeat(60)).words().len(), 50);
    }

    #[test]
    fn accuracy_covers_the_last_fifty_scored_words() {
        // 40 unscored words push the misspelled one out of view, not out of the score.
        let t = typed(&format!("teh {}{}", "the ".repeat(30), "x ".repeat(40)));
        assert_eq!(t.accuracy(), Some(97));
        assert_eq!(typed(&format!("teh {}", "the ".repeat(50))).accuracy(), Some(100));
    }

    #[test]
    fn counts_characters_that_survived() {
        let mut t = WordTracker::new(50, check);
        for (c, stamp) in [('a', 1.0), ('b', 2.0), ('c', 3.0)] {
            t.apply(Character(c), stamp);
        }
        t.apply(DeleteCharacter, 4.0);
        assert_eq!(t.characters_after(1.0), 1);
    }
}
