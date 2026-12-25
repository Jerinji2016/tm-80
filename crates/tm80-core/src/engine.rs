//! Notices continuous typing and measures speed and accuracy.

use crate::tracker::TrackedWord;

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    /// Oldest first. Empty while idle.
    pub words: Vec<TrackedWord>,
    pub word_open: bool,
    pub wpm: Option<u32>,
    pub accuracy: Option<u32>,
    pub idle: bool,
}
