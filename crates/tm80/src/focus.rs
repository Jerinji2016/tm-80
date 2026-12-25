//! Keeps Windows password fields off the display.
//!
//! Windows does not hide key presses in password fields, so TM-80 asks about
//! each field that gets focus and counts nothing until it has the answer.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Checking,
    Ordinary,
    Password,
}

/// How long to wait before asking again about a field, in milliseconds.
const FIRST_WAIT: u32 = 250;
const LONGEST_WAIT: u32 = 4000;

pub struct FocusGate {
    field: Field,
    latest: usize,
    wait: u32,
}

impl FocusGate {
    pub fn new() -> Self {
        Self { field: Field::Ordinary, latest: 0, wait: FIRST_WAIT }
    }

    /// Focus may have moved. Returns the number to send with the question.
    pub fn moved(&mut self) -> usize {
        self.field = Field::Checking;
        self.wait = FIRST_WAIT;
        self.ask_again()
    }

    /// The number to send when asking about the same field again.
    pub fn ask_again(&mut self) -> usize {
        self.latest += 1;
        self.latest
    }

    /// `is_password` is `None` if the app could not say. Counting then stays
    /// off, and the result is how many milliseconds to wait before `ask_again`.
    pub fn answered(&mut self, question: usize, is_password: Option<bool>) -> Option<u32> {
        if question != self.latest {
            return None;
        }
        self.field = match is_password {
            Some(true) => Field::Password,
            Some(false) => Field::Ordinary,
            None => {
                let wait = self.wait;
                self.wait = (wait * 2).min(LONGEST_WAIT);
                return Some(wait);
            }
        };
        None
    }

    pub fn field(&self) -> Field {
        self.field
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_nothing_until_the_field_is_known() {
        let mut gate = FocusGate::new();
        gate.moved();
        assert_eq!(gate.field(), Field::Checking);
    }

    #[test]
    fn follows_the_answer() {
        for (answer, field) in [
            (Some(true), Field::Password),
            (Some(false), Field::Ordinary),
            // Not knowing is never taken to mean "not a password".
            (None, Field::Checking),
        ] {
            let mut gate = FocusGate::new();
            let question = gate.moved();
            gate.answered(question, answer);
            assert_eq!(gate.field(), field);
        }
    }

    #[test]
    fn ignores_answers_about_earlier_fields() {
        let mut gate = FocusGate::new();
        let first = gate.moved();
        let second = gate.moved();
        gate.answered(first, Some(false));
        assert_eq!(gate.field(), Field::Checking);
        gate.answered(second, Some(true));
        gate.answered(first, Some(false));
        assert_eq!(gate.field(), Field::Password);
    }

    #[test]
    fn asks_again_until_it_knows_waiting_longer_each_time() {
        let mut gate = FocusGate::new();
        let mut question = gate.moved();
        for wait in [250, 500, 1000, 2000, 4000, 4000] {
            assert_eq!(gate.answered(question, None), Some(wait));
            assert_eq!(gate.field(), Field::Checking);
            question = gate.ask_again();
        }
        assert_eq!(gate.answered(question, Some(true)), None);
        assert_eq!(gate.field(), Field::Password);
        let question = gate.moved();
        assert_eq!(gate.answered(question, None), Some(250), "a new field starts over");
    }

    #[test]
    fn does_not_ask_again_about_earlier_fields() {
        let mut gate = FocusGate::new();
        let first = gate.moved();
        gate.moved();
        assert_eq!(gate.answered(first, None), None);
    }
}
