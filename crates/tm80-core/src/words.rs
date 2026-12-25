//! Decides whether a typed token is a correctly spelled English word.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Correct,
    Misspelled,
    NotScored,
}
