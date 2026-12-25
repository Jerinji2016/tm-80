//! Turns key inputs into words, following Backspace and corrections.

use crate::words::Verdict;

#[derive(Clone, Debug, PartialEq)]
pub struct TrackedWord {
    pub text: String,
    /// `None` while the word is still being typed.
    pub verdict: Option<Verdict>,
}
