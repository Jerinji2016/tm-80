//! Lays out words and scores on the dot screen, and fades dots that switch off.

use crate::engine::Snapshot;
use crate::font::glyph;
use crate::tracker::TrackedWord;
use crate::words::Verdict;

pub const WIDTH: usize = 132;
pub const HEIGHT: usize = 31;

/// Dots from one character to the next.
const ADVANCE: i32 = 6;
const GLYPH_WIDTH: i32 = 5;
const GLYPH_HEIGHT: i32 = 7;

const WORD_Y: i32 = 5;
const CURSOR_X: i32 = 122;
/// Brightness of the newest word, then of each older one; the last value repeats.
const AGE_LEVELS: [f32; 7] = [1.0, 0.72, 0.48, 0.32, 0.2, 0.13, 0.09];

const DIVIDER_Y: i32 = 16;

const STATS_Y: i32 = 20;
const SPEED_X: i32 = 4;
const SPEED_LABEL_X: i32 = 25;
const METER_X: i32 = 46;
const METER_SEGMENTS: i32 = 14;
const WPM_PER_SEGMENT: f32 = 8.0;
/// Last dot column of the accuracy.
const ACCURACY_END_X: i32 = 106;
const ACCURACY_LABEL_X: i32 = 110;

/// Dots of the compact screen: the word on top, the scores below.
pub const COMPACT_WIDTH: usize = 71;
pub const COMPACT_HEIGHT: usize = 20;

const COMPACT_WORD_X: i32 = 11;
const COMPACT_WORD_Y: i32 = 1;
/// Letters that fit beside the marker, leaving room for the cursor.
const COMPACT_LETTERS: usize = 9;
const COMPACT_STATS_Y: i32 = 12;

const FADE: f32 = 0.86;
const FADED_OUT: f32 = 0.03;

#[derive(Clone, Debug, PartialEq)]
pub enum ScreenMode {
    Live(Snapshot),
    NoSignal,
    Secure,
    Paused,
}

/// Brightness of every dot, row by row, each 0 to 1.
pub fn compose(mode: &ScreenMode, cursor_on: bool) -> Vec<f32> {
    let mut dots = Dots::new(WIDTH, HEIGHT);
    match mode {
        ScreenMode::Live(snapshot) => {
            if !snapshot.idle {
                dots.words(&snapshot.words, snapshot.word_open);
                if cursor_on {
                    dots.fill(CURSOR_X, WORD_Y, GLYPH_WIDTH, GLYPH_HEIGHT, 1.0);
                }
            }
            dots.scores(snapshot);
        }
        ScreenMode::NoSignal => dots.message("NO SIGNAL"),
        ScreenMode::Secure => dots.message("SECURE"),
        ScreenMode::Paused => dots.message("PAUSED"),
    }
    dots.levels
}

/// Like [`compose`], for the compact screen.
pub fn compose_compact(mode: &ScreenMode, cursor_on: bool) -> Vec<f32> {
    let mut dots = Dots::new(COMPACT_WIDTH, COMPACT_HEIGHT);
    match mode {
        ScreenMode::Live(snapshot) => {
            if !snapshot.idle {
                dots.compact_word(&snapshot.words, snapshot.word_open, cursor_on);
            }
            dots.compact_scores(snapshot);
        }
        ScreenMode::NoSignal => dots.message("NO SIGNAL"),
        ScreenMode::Secure => dots.message("SECURE"),
        ScreenMode::Paused => dots.message("PAUSED"),
    }
    dots.levels
}

struct Dots {
    width: usize,
    height: usize,
    levels: Vec<f32>,
}

impl Dots {
    fn new(width: usize, height: usize) -> Self {
        Self { width, height, levels: vec![0.0; width * height] }
    }

    /// Sets one dot. Dots outside the screen are ignored.
    fn set(&mut self, x: i32, y: i32, level: f32) {
        if (0..self.width as i32).contains(&x) && (0..self.height as i32).contains(&y) {
            self.levels[y as usize * self.width + x as usize] = level;
        }
    }

    fn fill(&mut self, x: i32, y: i32, width: i32, height: i32, level: f32) {
        for dot_y in y..y + height {
            for dot_x in x..x + width {
                self.set(dot_x, dot_y, level);
            }
        }
    }

    fn text(&mut self, text: &str, mut x: i32, y: i32, level: f32) {
        for c in text.chars() {
            self.picture(glyph(c), x, y, level);
            x += ADVANCE;
        }
    }

    /// Draws dot columns, left to right; bit 0 is the top row.
    fn picture(&mut self, columns: [u8; 5], x: i32, y: i32, level: f32) {
        for (column, bits) in (x..).zip(columns) {
            for row in 0..GLYPH_HEIGHT {
                if bits >> row & 1 == 1 {
                    self.set(column, y + row, level);
                }
            }
        }
    }

    fn message(&mut self, text: &str) {
        let x = (self.width as i32 - text_width(text)) / 2;
        self.text(text, x, (self.height as i32 - GLYPH_HEIGHT) / 2, 1.0);
    }

    /// Draws how the previous word was scored, then the word being typed. A
    /// finished word stays, dimmed and with its own score, until the next one.
    fn compact_word(&mut self, words: &[TrackedWord], word_open: bool, cursor_on: bool) {
        let mut shown = words.iter().rev().filter(|word| !word.text.is_empty());
        let word = shown.next();
        let scored = if word_open { shown.next() } else { word };
        match scored.and_then(|word| word.verdict) {
            Some(Verdict::Correct) => self.picture(TICK, 1, COMPACT_WORD_Y, 1.0),
            Some(Verdict::Misspelled) => {
                self.fill(0, COMPACT_WORD_Y - 1, GLYPH_WIDTH + 2, GLYPH_HEIGHT + 2, 1.0);
                self.picture(CROSS, 1, COMPACT_WORD_Y, 0.0);
            }
            Some(Verdict::NotScored) => self.text("-", 1, COMPACT_WORD_Y, 0.4),
            None => {}
        }

        let letters: Vec<char> = word.map_or(vec![], |word| word.text.chars().collect());
        let end = &letters[letters.len().saturating_sub(COMPACT_LETTERS)..];
        let level = if word_open { 1.0 } else { 0.48 };
        self.text(&end.iter().collect::<String>(), COMPACT_WORD_X, COMPACT_WORD_Y, level);
        if cursor_on {
            let x = COMPACT_WORD_X + end.len() as i32 * ADVANCE;
            self.fill(x, COMPACT_WORD_Y, GLYPH_WIDTH, GLYPH_HEIGHT, 1.0);
        }
    }

    fn compact_scores(&mut self, snapshot: &Snapshot) {
        let (score, label) = if snapshot.idle { (0.35, 0.21) } else { (1.0, 0.48) };
        let speed = snapshot.wpm.map_or("--".into(), |wpm| wpm.min(999).to_string());
        self.text(&speed, 1, COMPACT_STATS_Y, score);
        self.text("wpm", 1 + text_width(&speed) + 3, COMPACT_STATS_Y, label);
        let accuracy = snapshot.accuracy.map_or("--".into(), |percent| format!("{percent}%"));
        let x = self.width as i32 - 1 - text_width(&accuracy);
        self.text(&accuracy, x, COMPACT_STATS_Y, score);
    }

    /// Draws words from the newest, beside the cursor, back to the left edge.
    fn words(&mut self, words: &[TrackedWord], word_open: bool) {
        let mut end = if word_open {
            CURSOR_X
        } else {
            CURSOR_X - ADVANCE
        };
        let shown = words.iter().rev().filter(|word| !word.text.is_empty());
        for (age, word) in shown.enumerate() {
            if end <= 0 {
                break;
            }
            let level = AGE_LEVELS[age.min(AGE_LEVELS.len() - 1)];
            let x = end - word.text.chars().count() as i32 * ADVANCE;
            if word.verdict == Some(Verdict::Misspelled) {
                // `end` already includes the one-dot gap after the last letter.
                self.fill(x - 1, WORD_Y - 1, end - x + 1, GLYPH_HEIGHT + 2, level);
                self.text(&word.text, x, WORD_Y, 0.0);
            } else {
                self.text(&word.text, x, WORD_Y, level);
            }
            end = x - ADVANCE;
        }
    }

    fn scores(&mut self, snapshot: &Snapshot) {
        let pick = |live: f32, idle: f32| if snapshot.idle { idle } else { live };
        let (score, label) = (pick(1.0, 0.35), pick(0.48, 0.21));

        // Starting at 1 leaves the same margin at both ends.
        for x in (1..WIDTH as i32).step_by(3) {
            self.set(x, DIVIDER_Y, pick(0.36, 0.16));
        }

        let speed = snapshot
            .wpm
            .map_or("--".into(), |wpm| wpm.min(999).to_string());
        self.text(&speed, SPEED_X, STATS_Y, score);
        self.text("WPM", SPEED_LABEL_X, STATS_Y, label);

        let lit = if snapshot.idle {
            0.0
        } else {
            snapshot.wpm.unwrap_or(0) as f32
        };
        let lit = (lit / WPM_PER_SEGMENT).round() as i32;
        for segment in 0..METER_SEGMENTS {
            let x = METER_X + segment * 3;
            if segment < lit {
                self.fill(x, STATS_Y, 2, GLYPH_HEIGHT, 0.9);
            } else {
                self.fill(x, STATS_Y + GLYPH_HEIGHT - 1, 2, 1, pick(0.28, 0.12));
            }
        }

        // "100%" would run into the end of the meter, so 100 has no sign.
        let accuracy = match snapshot.accuracy {
            None => "--".into(),
            Some(percent @ 0..100) => format!("{percent}%"),
            Some(_) => "100".into(),
        };
        self.text(
            &accuracy,
            ACCURACY_END_X + 1 - text_width(&accuracy),
            STATS_Y,
            score,
        );
        self.text("ACC", ACCURACY_LABEL_X, STATS_Y, label);
    }
}

/// Pictures in the same form as the letters in [`crate::font`].
const TICK: [u8; 5] = [0x18, 0x30, 0x1C, 0x0E, 0x06];
const CROSS: [u8; 5] = [0x22, 0x14, 0x08, 0x14, 0x22];

/// Dots from the first column of `text` to its last.
fn text_width(text: &str) -> i32 {
    text.chars().count() as i32 * ADVANCE - (ADVANCE - GLYPH_WIDTH)
}

/// Dot levels that switch on at once and fade out over several frames.
#[derive(Clone, Debug)]
pub struct Afterglow {
    levels: Vec<f32>,
}

impl Default for Afterglow {
    fn default() -> Self {
        Self::new()
    }
}

impl Afterglow {
    /// Starts with every dot dark.
    pub fn new() -> Self {
        Self {
            levels: vec![0.0; WIDTH * HEIGHT],
        }
    }

    /// Moves one frame toward `target`. Returns true while anything is changing.
    /// Without `enabled`, dots go straight to their target. A target of another
    /// size starts from dark.
    pub fn step(&mut self, target: &[f32], enabled: bool) -> bool {
        if self.levels.len() != target.len() {
            self.levels = vec![0.0; target.len()];
        }
        let mut changing = false;
        for (level, &target) in self.levels.iter_mut().zip(target) {
            let faded = *level * FADE;
            let next = if enabled && faded > target && faded >= FADED_OUT {
                faded
            } else {
                target
            };
            changing |= next != *level;
            *level = next;
        }
        changing
    }

    pub fn levels(&self) -> &[f32] {
        &self.levels
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::glyph;
    use crate::tracker::TrackedWord;
    use crate::words::Verdict::{self, Correct, Misspelled};

    const CURSOR: usize = 122;

    fn snapshot(words: &[(&str, Option<Verdict>)]) -> Snapshot {
        Snapshot {
            words: words
                .iter()
                .map(|&(text, verdict)| TrackedWord {
                    text: text.into(),
                    verdict,
                })
                .collect(),
            word_open: words.last().is_some_and(|word| word.1.is_none()),
            wpm: None,
            accuracy: None,
            idle: false,
        }
    }

    fn live(words: &[(&str, Option<Verdict>)]) -> Vec<f32> {
        compose(&ScreenMode::Live(snapshot(words)), true)
    }

    fn at(dots: &[f32], x: usize, y: usize) -> f32 {
        dots[y * WIDTH + x]
    }

    /// Asserts the 5 × 7 cells from `x`, `y` show `text` at `on`, with other dots at `off`.
    fn assert_text(dots: &[f32], text: &str, x: usize, y: usize, on: f32, off: f32) {
        for (i, c) in text.chars().enumerate() {
            for (column, bits) in glyph(c).into_iter().enumerate() {
                for row in 0..7 {
                    let expected = if bits >> row & 1 == 1 { on } else { off };
                    let (dot_x, dot_y) = (x + i * 6 + column, y + row);
                    assert_eq!(
                        at(dots, dot_x, dot_y),
                        expected,
                        "{c:?} dot {dot_x},{dot_y}"
                    );
                }
            }
        }
    }

    fn lit_segments(dots: &[f32]) -> usize {
        (0..14).filter(|i| at(dots, 46 + i * 3, 20) > 0.0).count()
    }

    #[test]
    fn older_words_are_dimmer() {
        let dots = live(&[("the", Some(Correct)), ("quick", None)]);
        assert_text(&dots, "quick", CURSOR - 30, 5, 1.0, 0.0);
        assert_text(&dots, "the", CURSOR - 30 - 24, 5, 0.72, 0.0);
    }

    #[test]
    fn brightness_stops_falling_after_the_seventh_word() {
        let words = [("a", Some(Correct)); 9];
        let dots = live(&words);
        for (age, level) in [1.0, 0.72, 0.48, 0.32, 0.2, 0.13, 0.09, 0.09]
            .into_iter()
            .enumerate()
        {
            assert_text(&dots, "a", CURSOR - 12 - age * 12, 5, level, 0.0);
        }
    }

    #[test]
    fn a_finished_last_word_leaves_a_blank_before_the_cursor() {
        let dots = live(&[("the", Some(Correct))]);
        assert_text(&dots, "the ", CURSOR - 24, 5, 1.0, 0.0);
    }

    #[test]
    fn the_cursor_is_a_block_that_can_be_off() {
        let mode = ScreenMode::Live(snapshot(&[]));
        for (cursor_on, level) in [(true, 1.0), (false, 0.0)] {
            let dots = compose(&mode, cursor_on);
            for y in 5..12 {
                for x in CURSOR..CURSOR + 5 {
                    assert_eq!(at(&dots, x, y), level);
                }
                assert_eq!(at(&dots, CURSOR - 1, y), 0.0);
                assert_eq!(at(&dots, CURSOR + 5, y), 0.0);
            }
        }
    }

    #[test]
    fn a_long_word_keeps_its_end_beside_the_cursor() {
        let word = format!("{}k", "w".repeat(39));
        let dots = live(&[(&word, None)]);
        assert_text(&dots, "wk", CURSOR - 12, 5, 1.0, 0.0);
        // 20 whole characters fit; only the last column of the one before them shows.
        let clipped = glyph('w')[4];
        for row in 0..7 {
            assert_eq!(at(&dots, 0, 5 + row) == 1.0, clipped >> row & 1 == 1);
        }
    }

    #[test]
    fn a_finished_misspelled_word_is_dark_on_a_lit_block() {
        let dots = live(&[("teh", Some(Misspelled)), ("ok", None)]);
        let x = CURSOR - 12 - 24;
        assert_text(&dots, "teh", x, 5, 0.0, 0.72);
        for block_x in x - 1..=x + 17 {
            assert_eq!(at(&dots, block_x, 4), 0.72);
            assert_eq!(at(&dots, block_x, 12), 0.72);
            assert_eq!(at(&dots, block_x, 3), 0.0);
            assert_eq!(at(&dots, block_x, 13), 0.0);
        }
        for y in 4..=12 {
            assert_eq!(at(&dots, x - 1, y), 0.72);
            assert_eq!(at(&dots, x + 17, y), 0.72);
            assert_eq!(at(&dots, x - 2, y), 0.0);
            assert_eq!(at(&dots, x + 18, y), 0.0);
        }
    }

    #[test]
    fn an_open_misspelling_has_no_block() {
        let dots = live(&[("teh", None)]);
        assert_text(&dots, "teh", CURSOR - 18, 5, 1.0, 0.0);
        assert_eq!(at(&dots, CURSOR - 18, 4), 0.0);
    }

    #[test]
    fn scores_and_meter() {
        for (wpm, text, segments) in [
            (Some(72), "72", 9),
            (Some(500), "500", 14),
            (Some(0), "0", 0),
            (None, "--", 0),
        ] {
            let dots = compose(
                &ScreenMode::Live(Snapshot {
                    wpm,
                    ..snapshot(&[])
                }),
                true,
            );
            assert_text(&dots, text, 4, 20, 1.0, 0.0);
            assert_text(&dots, "WPM", 25, 20, 0.48, 0.0);
            assert_text(&dots, "ACC", 110, 20, 0.48, 0.0);
            assert_eq!(lit_segments(&dots), segments, "{wpm:?}");
        }
    }

    #[test]
    fn meter_segments_are_full_height_or_only_a_base() {
        let dots = compose(
            &ScreenMode::Live(Snapshot {
                wpm: Some(8),
                ..snapshot(&[])
            }),
            true,
        );
        for y in 20..27 {
            assert_eq!([46, 47, 48].map(|x| at(&dots, x, y)), [0.9, 0.9, 0.0]);
            let base = if y == 26 { 0.28 } else { 0.0 };
            assert_eq!([49, 50, 51].map(|x| at(&dots, x, y)), [base, base, 0.0]);
        }
    }

    #[test]
    fn accuracy_ends_at_the_same_place_and_clears_the_meter() {
        for (accuracy, text, x) in [
            (Some(96), "96%", 90),
            (Some(7), "7%", 96),
            (Some(100), "100", 90),
            (None, "--", 96),
        ] {
            let state = Snapshot {
                accuracy,
                wpm: Some(500),
                ..snapshot(&[])
            };
            let dots = compose(&ScreenMode::Live(state), true);
            assert_text(&dots, text, x, 20, 1.0, 0.0);
            assert!((20..27).all(|y| at(&dots, 87, y) == 0.0));
        }
    }

    #[test]
    fn idle_keeps_dim_scores_only() {
        let state = Snapshot {
            wpm: Some(72),
            accuracy: Some(96),
            idle: true,
            ..snapshot(&[])
        };
        let dots = compose(&ScreenMode::Live(state), true);
        assert!(dots[..16 * WIDTH].iter().all(|&level| level == 0.0));
        assert_text(&dots, "72", 4, 20, 0.35, 0.0);
        assert_text(&dots, "WPM", 25, 20, 0.21, 0.0);
        assert_text(&dots, "96%", 90, 20, 0.35, 0.0);
        assert_eq!(lit_segments(&dots), 0);
        assert_eq!(at(&dots, 46, 26), 0.12);
    }

    #[test]
    fn the_divider_lights_every_third_dot() {
        for (idle, level) in [(false, 0.36), (true, 0.16)] {
            let dots = compose(
                &ScreenMode::Live(Snapshot {
                    idle,
                    ..snapshot(&[])
                }),
                true,
            );
            let row = &dots[16 * WIDTH..17 * WIDTH];
            let lit: Vec<usize> = (0..WIDTH).filter(|&x| row[x] == level).collect();
            assert_eq!(lit.len(), 44);
            assert!(lit.windows(2).all(|pair| pair[1] - pair[0] == 3));
        }
    }

    #[test]
    fn messages_are_centered_without_scores() {
        for (mode, text) in [
            (ScreenMode::NoSignal, "NO SIGNAL"),
            (ScreenMode::Secure, "SECURE"),
            (ScreenMode::Paused, "PAUSED"),
        ] {
            let dots = compose(&mode, true);
            let x = (WIDTH - (text.len() * 6 - 1)) / 2;
            assert_text(&dots, text, x, 12, 1.0, 0.0);
            for (i, &level) in dots.iter().enumerate() {
                assert!(level == 0.0 || (12..19).contains(&(i / WIDTH)));
            }
        }
    }

    fn compact(words: &[(&str, Option<Verdict>)]) -> Vec<f32> {
        compose_compact(&ScreenMode::Live(snapshot(words)), true)
    }

    fn compact_at(dots: &[f32], x: usize, y: usize) -> f32 {
        dots[y * COMPACT_WIDTH + x]
    }

    fn assert_compact(dots: &[f32], columns: [u8; 5], x: usize, y: usize, on: f32, off: f32) {
        for (column, bits) in columns.into_iter().enumerate() {
            for row in 0..7 {
                let expected = if bits >> row & 1 == 1 { on } else { off };
                assert_eq!(compact_at(dots, x + column, y + row), expected, "{column},{row}");
            }
        }
    }

    fn assert_compact_text(dots: &[f32], text: &str, x: usize, y: usize, on: f32) {
        for (i, c) in text.chars().enumerate() {
            assert_compact(dots, glyph(c), x + i * 6, y, on, 0.0);
        }
    }

    #[test]
    fn compact_marks_the_previous_word_beside_the_one_being_typed() {
        let dots = compact(&[("the", Some(Correct)), ("quick", None)]);
        assert_compact(&dots, TICK, 1, 1, 1.0, 0.0);
        assert_compact_text(&dots, "quick", 11, 1, 1.0);
        let dots = compact(&[("teh", Some(Misspelled)), ("quick", None)]);
        assert_compact(&dots, CROSS, 1, 1, 0.0, 1.0);
        assert_eq!(compact_at(&dots, 0, 0), 1.0);
        let dots = compact(&[("Jerin", Some(Verdict::NotScored)), ("says", None)]);
        assert_compact(&dots, glyph('-'), 1, 1, 0.4, 0.0);
    }

    #[test]
    fn compact_has_no_marker_before_the_first_word_is_finished() {
        let dots = compact(&[("the", None)]);
        assert!((0..11).all(|x| (0..12).all(|y| compact_at(&dots, x, y) == 0.0)));
    }

    #[test]
    fn compact_dims_a_finished_word_and_shows_its_own_score() {
        let dots = compact(&[("the", Some(Correct)), ("teh", Some(Misspelled))]);
        assert_compact(&dots, CROSS, 1, 1, 0.0, 1.0);
        assert_compact_text(&dots, "teh", 11, 1, 0.48);
    }

    #[test]
    fn compact_keeps_the_end_of_a_long_word_and_the_cursor() {
        let dots = compact(&[("extraordinary", None)]);
        assert_compact_text(&dots, "aordinary", 11, 1, 1.0);
        assert_compact(&dots, [0x7F; 5], 11 + 54, 1, 1.0, 0.0);
    }

    #[test]
    fn compact_scores_fit_side_by_side() {
        for (wpm, accuracy, speed, label_x, percent, percent_x) in [
            (Some(72), Some(96), "72", 15, "96%", 53),
            (Some(1200), Some(100), "999", 21, "100%", 47),
            (None, None, "--", 15, "--", 59),
        ] {
            let state = Snapshot { wpm, accuracy, ..snapshot(&[]) };
            for (idle, score, label) in [(false, 1.0, 0.48), (true, 0.35, 0.21)] {
                let mode = ScreenMode::Live(Snapshot { idle, ..state.clone() });
                let dots = compose_compact(&mode, true);
                assert_compact_text(&dots, speed, 1, 12, score);
                assert_compact_text(&dots, "wpm", label_x, 12, label);
                assert_compact_text(&dots, percent, percent_x, 12, score);
                let word_line = &dots[..12 * COMPACT_WIDTH];
                assert_eq!(word_line.iter().all(|&level| level == 0.0), idle);
            }
        }
    }

    #[test]
    fn compact_messages_fit_whole() {
        for (mode, text) in [
            (ScreenMode::NoSignal, "NO SIGNAL"),
            (ScreenMode::Secure, "SECURE"),
            (ScreenMode::Paused, "PAUSED"),
        ] {
            let dots = compose_compact(&mode, true);
            assert_compact_text(&dots, text, (COMPACT_WIDTH - (text.len() * 6 - 1)) / 2, 6, 1.0);
        }
    }

    #[test]
    fn the_glow_follows_a_change_of_screen_size() {
        let mut glow = Afterglow::new();
        glow.step(&[1.0; WIDTH * HEIGHT], true);
        let target = [0.0; COMPACT_WIDTH * COMPACT_HEIGHT];
        assert!(!glow.step(&target, true));
        assert_eq!(glow.levels(), target);
    }

    #[test]
    fn dots_fade_then_settle() {
        let (on, off) = (vec![1.0; WIDTH * HEIGHT], vec![0.0; WIDTH * HEIGHT]);
        let mut glow = Afterglow::new();
        assert!(glow.levels().iter().all(|&level| level == 0.0));
        assert!(glow.step(&on, true));
        assert_eq!(glow.levels(), on);
        assert!(!glow.step(&on, true));
        assert!(glow.step(&off, true));
        assert_eq!(glow.levels()[0], 0.86);
        let mut steps = 1;
        while glow.step(&off, true) {
            steps += 1;
            assert!(steps < 100, "never settles");
        }
        // 0.86^23 is .0312 and 0.86^24 is .0268, which counts as off.
        assert_eq!(steps, 24);
        assert_eq!(glow.levels(), off);
    }

    #[test]
    fn fading_stops_at_a_dimmer_target() {
        let mut glow = Afterglow::new();
        glow.step(&[1.0; WIDTH * HEIGHT], true);
        let target = [0.72; WIDTH * HEIGHT];
        while glow.step(&target, true) {}
        assert_eq!(glow.levels(), target);
    }

    #[test]
    fn without_afterglow_dots_change_at_once() {
        let off = vec![0.0; WIDTH * HEIGHT];
        let mut glow = Afterglow::new();
        glow.step(&vec![1.0; WIDTH * HEIGHT], false);
        assert!(glow.step(&off, false));
        assert_eq!(glow.levels(), off);
        assert!(!glow.step(&off, false));
    }
}
