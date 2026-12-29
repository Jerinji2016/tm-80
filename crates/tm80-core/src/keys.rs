//! Translates each system's raw key presses into typing inputs.

use crate::tracker::KeyInput;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RawKey {
    /// Virtual key code, as numbered by the system it came from.
    pub code: u32,
    /// What the key types, if anything.
    pub text: String,
    /// Command on Mac, the Windows key on Windows.
    pub command: bool,
    pub control: bool,
    /// Option on Mac, Alt on Windows.
    pub option: bool,
    pub repeat: bool,
    /// Windows only: `text` is an accent waiting for the next key.
    pub dead: bool,
}

pub fn translate_mac(key: &RawKey) -> Vec<KeyInput> {
    let input = match key.code {
        51 if key.command => KeyInput::DeleteLine,
        51 if key.option => KeyInput::DeleteWord,
        51 => KeyInput::DeleteCharacter,
        // Arrows, Home, End, Page Up, Page Down.
        123..=126 | 115 | 119 | 116 | 121 => KeyInput::BreakWord,
        _ if key.repeat || key.control => return Vec::new(),
        // With Command, Return sends a message in many apps.
        36 | 76 => KeyInput::Character('\n'),
        // Select all, paste, cut, undo and redo.
        _ if key.command && matches!(key.text.as_str(), "a" | "v" | "x" | "z" | "Z") => {
            KeyInput::BreakWord
        }
        _ if key.command => return Vec::new(),
        48 => KeyInput::Character('\t'),
        _ => return typed_characters(&key.text),
    };
    vec![input]
}

/// Translates Windows keys, including accent keys that wait for the next one.
#[derive(Default)]
pub struct WindowsKeys {
    waiting: Option<char>,
}

impl WindowsKeys {
    pub fn translate(&mut self, key: &RawKey) -> Vec<KeyInput> {
        // Windows reports AltGr, which types characters, as Ctrl and Alt together.
        let alt_gr = key.control && key.option;
        let shortcut = key.command || (key.control != key.option);
        let control_only = key.control && !key.option && !key.command;
        let input = match key.code {
            8 if key.control => KeyInput::DeleteWord,
            8 => KeyInput::DeleteCharacter,
            // Page Up, Page Down, End, Home, arrows.
            33..=40 => KeyInput::BreakWord,
            _ if key.repeat => return Vec::new(),
            // Ctrl+Enter sends a message in many apps.
            13 if control_only => KeyInput::Character('\n'),
            // Ctrl with A, V, X, Y or Z: select all, paste, cut, redo and undo.
            65 | 86 | 88..=90 if control_only => KeyInput::BreakWord,
            _ if shortcut => return Vec::new(),
            13 if !alt_gr => KeyInput::Character('\n'),
            9 if !alt_gr => KeyInput::Character('\t'),
            _ => return self.typed(key),
        };
        self.waiting = None;
        vec![input]
    }

    fn typed(&mut self, key: &RawKey) -> Vec<KeyInput> {
        let Some(first) = key.text.chars().next() else { return Vec::new() };
        let Some(accent) = self.waiting.take() else {
            if key.dead {
                self.waiting = Some(first);
                return Vec::new();
            }
            return typed_characters(&key.text);
        };
        if first == ' ' {
            return typed_characters(&accent.to_string());
        }
        match with_accent(accent, first) {
            Some(letter) => vec![KeyInput::Character(letter)],
            None => typed_characters(&format!("{accent}{}", key.text)),
        }
    }
}

fn with_accent(accent: char, letter: char) -> Option<char> {
    let (plain, accented) = match accent {
        '\'' | '´' => ("aeiouycAEIOUYC", "áéíóúýçÁÉÍÓÚÝÇ"),
        '`' => ("aeiouAEIOU", "àèìòùÀÈÌÒÙ"),
        '^' => ("aeiouAEIOU", "âêîôûÂÊÎÔÛ"),
        '"' | '¨' => ("aeiouyAEIOU", "äëïöüÿÄËÏÖÜ"),
        '~' => ("anoANO", "ãñõÃÑÕ"),
        _ => return None,
    };
    let position = plain.chars().position(|c| c == letter)?;
    accented.chars().nth(position)
}

/// Leaves out control codes and the private codes macOS uses for function keys.
fn typed_characters(text: &str) -> Vec<KeyInput> {
    text.chars()
        .filter(|c| !c.is_control() && !('\u{e000}'..='\u{f8ff}').contains(c))
        .map(KeyInput::Character)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::KeyInput::*;
    use super::*;

    fn key(code: u32, text: &str) -> RawKey {
        RawKey { code, text: text.into(), ..RawKey::default() }
    }

    fn windows(key: &RawKey) -> Vec<KeyInput> {
        WindowsKeys::default().translate(key)
    }

    /// Types keys on a layout where the ones marked `*` wait for the next key.
    fn typed(keys: &[&str]) -> String {
        let mut translator = WindowsKeys::default();
        let inputs = keys.iter().flat_map(|k| match k.strip_prefix('*') {
            Some(accent) => translator.translate(&RawKey { dead: true, ..key(222, accent) }),
            None => translator.translate(&key(0, k)),
        });
        inputs.map(|i| if let Character(c) = i { c } else { panic!("{i:?}") }).collect()
    }

    #[test]
    fn windows_waiting_accents() {
        assert_eq!(typed(&["i", "s", "n", "*'", "t"]), "isn't");
        assert_eq!(typed(&["c", "a", "f", "*'", "e"]), "café");
        assert_eq!(typed(&["*\"", "O"]), "Ö");
        assert_eq!(typed(&["*'", " ", "a"]), "'a", "space only finishes the accent");
        assert_eq!(typed(&["*'", "", "t"]), "'t", "Shift on its own changes nothing");
        assert_eq!(typed(&["*'", "*'", "t"]), "''t");
    }

    #[test]
    fn deleting_forgets_a_waiting_accent() {
        let mut keys = WindowsKeys::default();
        assert_eq!(keys.translate(&RawKey { dead: true, ..key(222, "'") }), vec![]);
        assert_eq!(keys.translate(&key(8, "\u{8}")), vec![DeleteCharacter]);
        assert_eq!(keys.translate(&key(84, "t")), vec![Character('t')]);
    }

    #[test]
    fn mac_keys_that_type_two_characters() {
        assert_eq!(translate_mac(&key(17, "'t")), vec![Character('\''), Character('t')]);
    }

    #[test]
    fn mac_characters_and_separators() {
        assert_eq!(translate_mac(&key(0, "a")), vec![Character('a')]);
        assert_eq!(translate_mac(&key(49, " ")), vec![Character(' ')]);
        assert_eq!(translate_mac(&key(36, "\r")), vec![Character('\n')]);
        assert_eq!(translate_mac(&key(76, "\u{3}")), vec![Character('\n')]);
        assert_eq!(translate_mac(&key(48, "\t")), vec![Character('\t')]);
        assert_eq!(translate_mac(&RawKey { option: true, ..key(14, "é") }), vec![Character('é')]);
    }

    #[test]
    fn mac_deletes() {
        let back = key(51, "\u{7f}");
        assert_eq!(translate_mac(&back), vec![DeleteCharacter]);
        assert_eq!(translate_mac(&RawKey { repeat: true, ..back.clone() }), vec![DeleteCharacter]);
        assert_eq!(translate_mac(&RawKey { option: true, ..back.clone() }), vec![DeleteWord]);
        assert_eq!(translate_mac(&RawKey { command: true, ..back }), vec![DeleteLine]);
    }

    #[test]
    fn mac_cursor_keys_break_the_word() {
        for code in [123, 124, 125, 126, 115, 119, 116, 121] {
            assert_eq!(translate_mac(&key(code, "\u{f702}")), vec![BreakWord], "{code}");
        }
    }

    #[test]
    fn mac_shortcuts_that_change_the_text_break_the_word() {
        for letter in ["a", "v", "x", "z", "Z"] {
            let shortcut = RawKey { command: true, ..key(0, letter) };
            assert_eq!(translate_mac(&shortcut), vec![BreakWord], "{letter}");
        }
    }

    #[test]
    fn mac_sending_with_command_return_finishes_the_word() {
        for code in [36, 76] {
            let send = RawKey { command: true, ..key(code, "\r") };
            assert_eq!(translate_mac(&send), vec![Character('\n')]);
            assert_eq!(translate_mac(&RawKey { repeat: true, ..send }), vec![]);
        }
    }

    #[test]
    fn mac_ignores_what_is_not_typing() {
        let ignored = [
            RawKey { command: true, ..key(8, "c") },
            RawKey { command: true, ..key(1, "s") },
            RawKey { command: true, ..key(48, "\t") },
            RawKey { control: true, ..key(0, "\u{1}") },
            RawKey { repeat: true, ..key(0, "a") },
            key(96, "\u{f708}"),
            key(53, "\u{1b}"),
            key(14, ""),
        ];
        for k in ignored {
            assert_eq!(translate_mac(&k), vec![], "{k:?}");
        }
    }

    #[test]
    fn windows_characters_and_separators() {
        assert_eq!(windows(&key(65, "a")), vec![Character('a')]);
        assert_eq!(windows(&key(32, " ")), vec![Character(' ')]);
        assert_eq!(windows(&key(13, "\r")), vec![Character('\n')]);
        assert_eq!(windows(&key(9, "\t")), vec![Character('\t')]);
        let alt_gr = RawKey { control: true, option: true, ..key(69, "é") };
        assert_eq!(windows(&alt_gr), vec![Character('é')]);
    }

    #[test]
    fn windows_deletes() {
        let back = key(8, "\u{8}");
        assert_eq!(windows(&back), vec![DeleteCharacter]);
        assert_eq!(windows(&RawKey { repeat: true, ..back.clone() }), vec![DeleteCharacter]);
        assert_eq!(windows(&RawKey { control: true, ..back }), vec![DeleteWord]);
    }

    #[test]
    fn windows_cursor_keys_break_the_word() {
        for code in 33..=40 {
            assert_eq!(windows(&key(code, "")), vec![BreakWord], "{code}");
        }
    }

    #[test]
    fn windows_shortcuts_that_change_the_text_break_the_word() {
        // Ctrl with A, V, X, Y and Z.
        for code in [65, 86, 88, 89, 90] {
            let shortcut = RawKey { control: true, ..key(code, "\u{1}") };
            assert_eq!(windows(&shortcut), vec![BreakWord], "{code}");
        }
    }

    #[test]
    fn windows_sending_with_control_enter_finishes_the_word() {
        let send = RawKey { control: true, ..key(13, "\n") };
        assert_eq!(windows(&send), vec![Character('\n')]);
        assert_eq!(windows(&RawKey { repeat: true, ..send }), vec![]);
    }

    #[test]
    fn windows_ignores_what_is_not_typing() {
        let ignored = [
            RawKey { control: true, ..key(67, "\u{3}") },
            RawKey { control: true, ..key(83, "\u{13}") },
            RawKey { command: true, ..key(86, "v") },
            RawKey { command: true, control: true, ..key(13, "\r") },
            RawKey { option: true, ..key(13, "\r") },
            RawKey { option: true, ..key(70, "f") },
            RawKey { option: true, ..key(9, "\t") },
            RawKey { command: true, ..key(69, "e") },
            RawKey { repeat: true, ..key(65, "a") },
            key(116, ""),
            key(27, "\u{1b}"),
        ];
        for k in ignored {
            assert_eq!(windows(&k), vec![], "{k:?}");
        }
    }
}
