//! Notices continuous typing and measures speed and accuracy.

use crate::tracker::{KeyInput, TrackedWord, WordTracker};
use crate::words::Verdict;

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    /// Oldest first. Empty while idle.
    pub words: Vec<TrackedWord>,
    pub word_open: bool,
    pub wpm: Option<u32>,
    pub accuracy: Option<u32>,
    pub idle: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EngineConfig {
    /// Characters of continuous typing needed to wake the display.
    pub wake_characters: usize,
    /// A longer pause than this, in seconds, is not counted as typing.
    pub gap: f64,
    /// Seconds without typing before the display dims.
    pub idle: f64,
    /// Seconds of active typing that speed is measured over.
    pub speed_window: f64,
    /// Words kept, and scored words that accuracy covers.
    pub word_limit: usize,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self { wake_characters: 5, gap: 2.0, idle: 3.0, speed_window: 15.0, word_limit: 50 }
    }
}

pub struct TypingEngine {
    config: EngineConfig,
    check: fn(&str) -> Verdict,
    tracker: WordTracker,
    /// Seconds spent typing so far, leaving out pauses.
    active: f64,
    last_key: Option<f64>,
    awake: bool,
    /// Inputs seen since going idle, each with the active time it adds. They
    /// only count once there are enough of them to look like real typing.
    pending: Vec<(KeyInput, f64)>,
}

impl TypingEngine {
    pub fn new(config: EngineConfig, check: fn(&str) -> Verdict) -> Self {
        Self {
            config,
            check,
            tracker: WordTracker::new(config.word_limit, check),
            active: 0.0,
            last_key: None,
            awake: false,
            pending: Vec::new(),
        }
    }

    pub fn handle(&mut self, input: KeyInput, time: f64) {
        // Clicks and cursor moves are not typing, so they do not keep it awake.
        if matches!(input, KeyInput::BreakWord | KeyInput::MissedStart) {
            if self.pending.is_empty() {
                self.tracker.apply(input, self.active);
            } else if self.pending.last() != Some(&(input, 0.0)) {
                self.pending.push((input, 0.0));
            }
            return;
        }

        let pause = self.last_key.map_or(f64::INFINITY, |last| time - last);
        self.last_key = Some(time);
        let added = if pause <= self.config.gap { pause } else { 0.0 };
        if pause > self.config.idle {
            self.awake = false;
        }
        if self.awake {
            self.count(input, added);
            return;
        }

        if pause > self.config.gap && !self.pending.is_empty() {
            let mid_word = self.pending.drain(..).fold(false, |mid, (i, _)| i.is_mid_word(mid));
            let gap = if mid_word { KeyInput::MissedStart } else { KeyInput::BreakWord };
            self.tracker.apply(gap, self.active);
        }
        if self.pending.is_empty() && !matches!(input, KeyInput::Character(_)) {
            self.tracker.apply(input, self.active);
            return;
        }
        self.pending.push((input, added));
        let characters =
            self.pending.iter().filter(|(i, _)| matches!(i, KeyInput::Character(_))).count();
        if characters >= self.config.wake_characters {
            self.awake = true;
            for (input, added) in std::mem::take(&mut self.pending) {
                self.count(input, added);
            }
        }
    }

    pub fn snapshot(&self, time: f64) -> Snapshot {
        let resting = self.last_key.is_none_or(|last| time - last > self.config.idle);
        let idle = !self.awake || resting;
        Snapshot {
            words: if idle { Vec::new() } else { self.tracker.words() },
            word_open: !idle && self.tracker.is_word_open(),
            wpm: self.wpm(),
            accuracy: self.tracker.accuracy(),
            idle,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new(self.config, self.check);
    }

    fn count(&mut self, input: KeyInput, added: f64) {
        self.active += added;
        self.tracker.apply(input, self.active);
    }

    /// Surviving characters per minute of active typing, at five to a word.
    fn wpm(&self) -> Option<u32> {
        if self.active < 1.0 {
            return None;
        }
        let window = self.active.min(self.config.speed_window);
        let characters = self.tracker.characters_after(self.active - window);
        Some((characters as f64 / 5.0 / (window / 60.0)).round() as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(word: &str) -> Verdict {
        if word == "teh" { Verdict::Misspelled } else { Verdict::Correct }
    }

    /// An engine plus the time of its latest input.
    struct Typist {
        engine: TypingEngine,
        now: f64,
    }

    impl Typist {
        fn new() -> Self {
            Self { engine: TypingEngine::new(EngineConfig::default(), check), now: 100.0 }
        }

        fn press(&mut self, input: KeyInput, after: f64) {
            self.now += after;
            self.engine.handle(input, self.now);
        }

        fn text(&mut self, text: &str, every: f64) {
            text.chars().for_each(|c| self.press(KeyInput::Character(c), every));
        }

        fn see(&self, later: f64) -> Snapshot {
            self.engine.snapshot(self.now + later)
        }

        fn words(&self) -> Vec<String> {
            self.see(0.0).words.into_iter().map(|w| w.text).collect()
        }
    }

    #[test]
    fn wakes_on_the_fifth_character() {
        let mut t = Typist::new();
        t.text("quic", 0.2);
        assert!(t.see(0.0).idle);
        assert!(t.words().is_empty());
        t.text("k", 0.2);
        assert!(!t.see(0.0).idle);
        assert!(t.see(0.0).word_open);
        assert_eq!(t.words(), ["quick"]);
    }

    #[test]
    fn slow_characters_do_not_wake() {
        let mut t = Typist::new();
        t.text("quickly", 2.5);
        assert!(t.see(0.0).idle);
    }

    #[test]
    fn dims_after_three_seconds_and_keeps_scores() {
        let mut t = Typist::new();
        t.text("the quick ", 0.2);
        let awake = t.see(2.9);
        assert!(!awake.idle);
        let idle = t.see(3.1);
        assert!(idle.idle);
        assert!(idle.words.is_empty());
        assert!(idle.wpm.is_some());
        assert_eq!((idle.wpm, idle.accuracy), (awake.wpm, awake.accuracy));
    }

    #[test]
    fn measures_speed() {
        let mut t = Typist::new();
        t.text("abcdefghijk", 0.2);
        assert_eq!(t.see(0.0).wpm, Some(60));
    }

    #[test]
    fn speed_needs_a_second_of_typing() {
        let mut t = Typist::new();
        t.text("abcde", 0.2);
        assert_eq!(t.see(0.0).wpm, None);
    }

    #[test]
    fn a_pause_does_not_lower_speed() {
        let mut t = Typist::new();
        t.text("abcdefghijk", 0.2);
        t.now += 60.0;
        t.text("abcdefghij", 0.2);
        let wpm = t.see(0.0).wpm.unwrap();
        assert!((58..=66).contains(&wpm), "{wpm}");
    }

    #[test]
    fn corrections_lower_speed() {
        let mut t = Typist::new();
        t.text("abcdefghijk", 0.2);
        for _ in 0..5 {
            t.press(KeyInput::DeleteCharacter, 0.2);
        }
        assert_eq!(t.see(0.0).wpm, Some(20));
    }

    #[test]
    fn speed_follows_recent_typing() {
        let mut t = Typist::new();
        t.text(&"four ".repeat(10), 0.4);
        t.text(&"four ".repeat(32), 0.1);
        let wpm = t.see(0.0).wpm.unwrap();
        assert!((118..=122).contains(&wpm), "{wpm}");
    }

    #[test]
    fn a_short_burst_is_ignored() {
        let mut t = Typist::new();
        t.text("hello the ", 0.2);
        t.now += 10.0;
        t.text("teh ", 0.2);
        t.now += 10.0;
        t.text("hello ", 0.2);
        assert_eq!(t.words(), ["hello", "the", "hello"]);
        assert_eq!(t.see(0.0).accuracy, Some(100));
    }

    #[test]
    fn a_word_finished_after_a_pause_stays_whole() {
        let mut t = Typist::new();
        t.text("hello wond", 0.2);
        t.now += 10.0;
        t.text("erful ", 0.2);
        assert_eq!(t.words(), ["hello", "wonderful"]);
    }

    #[test]
    fn an_ignored_burst_does_not_join_the_next_word() {
        let mut t = Typist::new();
        t.text("hello won", 0.2);
        t.now += 10.0;
        t.text("d", 0.2);
        t.now += 10.0;
        t.text("quick ", 0.2);
        assert_eq!(t.words(), ["hello", "quick"]);
    }

    #[test]
    fn reset_clears_everything() {
        let mut t = Typist::new();
        t.text("hello the ", 0.2);
        t.engine.reset();
        let s = t.see(0.0);
        assert_eq!(s, Snapshot { words: vec![], word_open: false, wpm: None, accuracy: None, idle: true });
    }

    #[test]
    fn a_word_split_by_hesitating_after_a_rest_is_not_scored() {
        let mut e = TypingEngine::new(EngineConfig::default(), crate::words::verdict);
        let mut now = 0.0;
        let mut text = |e: &mut TypingEngine, text: &str, wait: f64| {
            now += wait;
            for c in text.chars() {
                now += 0.1;
                e.handle(KeyInput::Character(c), now);
            }
            now
        };
        text(&mut e, "hello the ", 0.0);
        text(&mut e, "won", 10.0);
        let now = text(&mut e, "derful ", 2.5);
        assert_eq!(e.snapshot(now).accuracy, Some(100));
        assert_eq!(e.snapshot(now).words.len(), 3, "it is still shown");
    }

    #[test]
    fn repeated_cursor_moves_take_no_room() {
        let mut e = TypingEngine::new(EngineConfig::default(), crate::words::verdict);
        e.handle(KeyInput::Character('a'), 1.0);
        for _ in 0..1000 {
            e.handle(KeyInput::BreakWord, 1.0);
        }
        assert_eq!(e.pending.len(), 2);
    }
}
