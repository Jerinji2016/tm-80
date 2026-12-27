//! What the app does, apart from talking to the system.

use tm80_core::engine::{EngineConfig, TypingEngine};
use tm80_core::render::{Frame, Renderer, compact_scale};
use tm80_core::screen::{self, Afterglow, ScreenMode};
use tm80_core::tracker::KeyInput;
use tm80_core::words;

use crate::settings::Settings;

/// Why typing is not being counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    NoPermission,
    Secure,
    IgnoredApp,
    /// Finding out whether the focused field is a password field.
    #[cfg_attr(not(windows), allow(dead_code))]
    Checking,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tick {
    pub redraw: bool,
    /// When to call `tick` again, if nothing is typed before then.
    pub next: Option<f64>,
}

const FRAME: f64 = 1.0 / 30.0;
const BLINK: f64 = 0.45;
const KEY_LIGHT: f64 = 0.09;
/// Points per unit of the full display. Half keeps every dot of the screen on
/// whole pixels, which keeps it sharp.
const FULL_SIZE: f32 = 0.5;

pub struct App {
    engine: TypingEngine,
    afterglow: Afterglow,
    renderer: Renderer,
    compact: bool,
    block: Option<Block>,
    paused: bool,
    last_key: f64,
    /// Whether the last key was part of a word, counted or not.
    mid_word: bool,
    /// What the window currently shows.
    shown: Vec<f32>,
    shown_light: bool,
    stale: bool,
}

impl App {
    pub fn new(settings: &Settings, scale: f32) -> Self {
        Self {
            engine: TypingEngine::new(EngineConfig::default(), words::verdict),
            afterglow: Afterglow::new(),
            renderer: new_renderer(settings, scale),
            compact: settings.compact,
            block: None,
            paused: false,
            last_key: f64::NEG_INFINITY,
            mid_word: false,
            shown: Vec::new(),
            shown_light: false,
            stale: true,
        }
    }

    pub fn key(&mut self, input: KeyInput, time: f64) {
        self.mid_word = input.is_mid_word(self.mid_word);
        if self.paused || self.block.is_some() {
            return;
        }
        self.engine.handle(input, time);
        if input != KeyInput::BreakWord {
            self.last_key = time;
        }
    }

    pub fn set_blocked(&mut self, reason: Option<Block>) {
        if reason.is_some() && self.block.is_none() {
            self.engine.handle(KeyInput::BreakWord, self.last_key);
        }
        if reason.is_none() && self.block.is_some() && self.mid_word {
            // Some of this word went uncounted.
            self.engine.handle(KeyInput::MissedStart, self.last_key);
        }
        self.block = reason;
    }

    #[cfg(target_os = "macos")]
    pub fn block(&self) -> Option<Block> {
        self.block
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        self.reset();
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn set_look(&mut self, settings: &Settings, scale: f32) {
        self.renderer = new_renderer(settings, scale);
        self.compact = settings.compact;
        self.stale = true;
    }

    pub fn reset(&mut self) {
        self.engine.reset();
        self.last_key = f64::NEG_INFINITY;
    }

    /// Moves the display on to `time`. Call it after every change, and again
    /// whenever the returned `next` comes round.
    pub fn tick(&mut self, time: f64, reduce_motion: bool) -> Tick {
        let mode = self.mode(time);
        let since_key = time - self.last_key;
        let awake = matches!(&mode, ScreenMode::Live(s) if !s.idle);
        let cursor_on = reduce_motion || ((since_key / BLINK) as u64).is_multiple_of(2);
        let compose = if self.compact { screen::compose_compact } else { screen::compose };
        let target = compose(&mode, awake && cursor_on);
        let fading = self.afterglow.step(&target, !reduce_motion);
        let light = self.block.is_none() && since_key < KEY_LIGHT;

        let levels = self.afterglow.levels();
        let redraw = self.stale || light != self.shown_light || levels != self.shown;
        if redraw {
            self.shown.clear();
            self.shown.extend_from_slice(levels);
            self.shown_light = light;
            self.stale = false;
        }

        let idle = EngineConfig::default().idle;
        let mut next = f64::INFINITY;
        if fading {
            next = time + FRAME;
        }
        if light {
            next = next.min(self.last_key + KEY_LIGHT);
        }
        if awake {
            next = next.min(self.last_key + idle);
            if !reduce_motion {
                next = next.min(time + BLINK - since_key % BLINK);
            }
        }
        // Never due at once: rounding could otherwise ask for the same moment.
        Tick { redraw, next: next.is_finite().then(|| next.max(time) + 0.001) }
    }

    pub fn frame(&mut self) -> &Frame {
        self.renderer.render(&self.shown, self.shown_light)
    }

    fn mode(&self, time: f64) -> ScreenMode {
        if self.paused {
            return ScreenMode::Paused;
        }
        match self.block {
            Some(Block::NoPermission) => ScreenMode::NoSignal,
            Some(Block::Secure) => ScreenMode::Secure,
            // Scores stay faintly visible, as they do when nobody is typing.
            Some(Block::IgnoredApp) => ScreenMode::Live(self.engine.snapshot(f64::INFINITY)),
            Some(Block::Checking) | None => ScreenMode::Live(self.engine.snapshot(time)),
        }
    }
}

/// `scale` is the screen's own pixels per point.
fn new_renderer(settings: &Settings, scale: f32) -> Renderer {
    let scale = if settings.compact {
        compact_scale(scale)
    } else {
        scale * FULL_SIZE
    };
    Renderer::new(settings.look(), scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        App::new(&Settings::default(), 1.0)
    }

    fn text(app: &mut App, text: &str, start: f64) -> f64 {
        let mut now = start;
        for c in text.chars() {
            now += 0.1;
            app.key(KeyInput::Character(c), now);
        }
        now
    }

    /// Runs the animation clock and returns the time it settled, if it did.
    fn settle(app: &mut App, mut now: f64, reduce_motion: bool) -> Option<f64> {
        for _ in 0..1000 {
            match app.tick(now, reduce_motion).next {
                Some(next) => {
                    assert!(next > now, "the clock must move forward");
                    now = next;
                }
                None => return Some(now),
            }
        }
        None
    }

    fn live(app: &App, now: f64) -> tm80_core::engine::Snapshot {
        match app.mode(now) {
            ScreenMode::Live(s) => s,
            other => panic!("not live: {other:?}"),
        }
    }

    #[test]
    fn shows_typing() {
        let mut a = app();
        let now = text(&mut a, "hello the", 0.0);
        assert_eq!(live(&a, now).words.len(), 2);
        assert!(a.tick(now, false).redraw);
    }

    #[test]
    fn switching_to_compact_and_back_keeps_the_scores() {
        let mut a = app();
        let now = text(&mut a, "hello the ", 0.0);
        a.tick(now, false);
        let full = (a.frame().width, a.frame().height);
        let before = live(&a, now);
        for (compact, size) in [(true, (168, 64)), (false, full)] {
            let settings = Settings { compact, ..Settings::default() };
            a.set_look(&settings, 1.0);
            assert!(a.tick(now, false).redraw);
            assert_eq!((a.frame().width, a.frame().height), size);
            assert_eq!(live(&a, now), before);
        }
    }

    #[test]
    fn drops_keys_while_blocked_or_paused() {
        for reason in [Block::NoPermission, Block::Secure, Block::IgnoredApp, Block::Checking] {
            let mut a = app();
            a.set_blocked(Some(reason));
            let now = text(&mut a, "secret words ", 0.0);
            a.set_blocked(None);
            assert!(live(&a, now).words.is_empty(), "{reason:?}");
        }
        let mut a = app();
        a.set_paused(true);
        let now = text(&mut a, "secret words ", 0.0);
        a.set_paused(false);
        assert!(live(&a, now).words.is_empty());
    }

    #[test]
    fn blocking_drops_the_unfinished_word() {
        let mut a = app();
        let now = text(&mut a, "hello wor", 0.0);
        a.set_blocked(Some(Block::Secure));
        a.set_blocked(None);
        let words = live(&a, now).words;
        assert_eq!(words.len(), 1);
        assert_eq!(words[0].text, "hello");
    }

    #[test]
    fn a_word_that_lost_its_start_is_not_scored() {
        for reason in [Block::Secure, Block::Checking] {
            // The first letter is typed while blocked.
            let mut a = app();
            let now = text(&mut a, "hello the\n", 0.0);
            a.set_blocked(Some(reason));
            let now = text(&mut a, "w", now);
            a.set_blocked(None);
            let now = text(&mut a, "onderful ", now);
            assert_eq!(live(&a, now).accuracy, Some(100), "{reason:?}");
            // The block comes in the middle of a word.
            let now = text(&mut a, "won", now);
            a.set_blocked(Some(reason));
            a.set_blocked(None);
            let now = text(&mut a, "derful ", now);
            assert_eq!(live(&a, now).accuracy, Some(100), "{reason:?}");
            // Scoring carries on with the next word.
            let now = text(&mut a, "recieve ", now);
            assert_eq!(live(&a, now).accuracy, Some(67), "{reason:?}");
        }
    }

    #[test]
    fn a_whole_word_after_a_block_is_scored() {
        for typed in ["", "secret ", "secret\n"] {
            let mut a = app();
            let now = text(&mut a, "hello the\n", 0.0);
            a.set_blocked(Some(Block::Checking));
            let now = text(&mut a, typed, now);
            a.set_blocked(None);
            let now = text(&mut a, "recieve ", now);
            assert_eq!(live(&a, now).accuracy, Some(67), "{typed:?}");
        }
    }

    #[test]
    fn each_state_has_its_own_screen() {
        let mut a = app();
        let now = text(&mut a, "hello the ", 0.0);
        a.set_blocked(Some(Block::NoPermission));
        assert_eq!(a.mode(now), ScreenMode::NoSignal);
        a.set_blocked(Some(Block::Secure));
        assert_eq!(a.mode(now), ScreenMode::Secure);
        a.set_blocked(Some(Block::IgnoredApp));
        let s = live(&a, now);
        assert!(s.idle && s.words.is_empty());
        a.set_blocked(Some(Block::Checking));
        assert!(!live(&a, now).idle, "a brief check does not dim the display");
        a.set_paused(true);
        assert_eq!(a.mode(now), ScreenMode::Paused);
    }

    #[test]
    fn pausing_and_resetting_clear_scores() {
        let mut a = app();
        let now = text(&mut a, "hello the ", 0.0);
        assert!(live(&a, now).accuracy.is_some());
        a.reset();
        assert_eq!(live(&a, now).accuracy, None);
        let now = text(&mut a, "hello the ", now);
        a.set_paused(true);
        a.set_paused(false);
        assert_eq!(live(&a, now).accuracy, None);
    }

    #[test]
    fn stops_drawing_when_nothing_changes() {
        for reduce_motion in [false, true] {
            let mut a = app();
            let now = text(&mut a, "hello the ", 0.0);
            let end = settle(&mut a, now, reduce_motion).expect("settles");
            assert!((3.0..8.0).contains(&(end - now)), "{}", end - now);
            assert_eq!(a.tick(end + 1.0, reduce_motion), Tick { redraw: false, next: None });
        }
    }

    #[test]
    fn redraws_after_a_change_of_look() {
        let mut a = app();
        let end = settle(&mut a, 0.0, false).unwrap();
        a.set_look(&Settings::default(), 2.0);
        assert!(a.tick(end + 1.0, false).redraw);
    }

    #[test]
    fn each_display_keeps_its_size_at_any_screen_scale() {
        for (compact, width) in [(false, 290.0), (true, 126.0)] {
            let settings = Settings { compact, ..Settings::default() };
            for scale in [2.0, 4.0] {
                let mut a = App::new(&Settings::default(), 1.0);
                a.set_look(&settings, scale);
                a.tick(0.0, false);
                assert_eq!(a.frame().width as f32 / scale, width);
                let mut b = App::new(&settings, scale);
                b.tick(0.0, false);
                assert_eq!(b.frame().width, a.frame().width);
            }
        }
    }

    #[test]
    fn key_light_flickers() {
        let mut a = app();
        settle(&mut a, 0.0, false);
        a.key(KeyInput::Character('a'), 50.0);
        let t = a.tick(50.0, false);
        assert!(t.redraw);
        assert!(a.tick(t.next.unwrap() + 0.1, false).redraw, "goes out again");
    }
}
