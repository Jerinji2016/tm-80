<img src="assets/icon.png" width="128" alt="TM-80 icon">

# TM-80

A small retro display that floats on your desktop and shows how fast and how accurately you type, in almost any app. It runs on Mac and Windows.

- **Words:** the word you are typing is at the right, and earlier words fade out to the left. Misspelled words show as dark letters on a lit block.
- **Speed:** words per minute over your last 15 seconds of typing. Pauses do not lower it.
- **Accuracy:** how many of your last 50 words are spelled correctly, in US or British English. Typos you fix do not count. Names, initials, web addresses and code are left out.

Drag the display anywhere. Right-click it, or use its icon in the menu bar (Mac) or notification area (Windows), to pause, reset, make it compact, change its size (small, medium or large) or colors, hide the case, ignore an app or quit.

Double-click the display to switch between full and compact. Compact shows only the word you are typing, your speed and your accuracy. The mark beside the word is the score of the one before it: a tick if it was correct, a cross if it was misspelled, or a dash if it was not scored.

## Privacy

TM-80 listens to key presses. It cannot change or block them. Your last 50 words are kept in memory while it runs, and nothing you type is saved or sent anywhere. The app has no networking code.

- **Mac:** macOS hides password fields from TM-80, which shows `SECURE` instead.
- **Windows:** TM-80 asks Windows whether each field is a password field, and ignores typing until it knows. If an app never answers, nothing typed there is counted. An app that does not mark its password fields correctly can still let a password appear on the display.
- **Terminals:** passwords typed in a terminal, for example for `sudo` or `ssh`, may be shown, because a terminal is not a password field. Pause TM-80 first, or ignore the terminal app.

## Building

You need [Rust](https://rustup.rs).

| For | Run on a Mac | Result |
|---|---|---|
| Mac 14 or later | `scripts/build-mac.sh` | `dist/TM-80.app` |
| Windows 10 22H2 or later | `scripts/build-windows.sh` | `dist/TM-80.exe` |

On Windows, `cargo build --release -p tm80` also works. Run the tests with `cargo test`. Add `--demo` when starting the app to see it type by itself.

On first launch on a Mac, allow TM-80 under System Settings > Privacy & Security > Input Monitoring. Until then the display reads `NO SIGNAL`.

## Limits

- It sees keys, not text, so it misses autocorrect, paste and dictation.
- Clicking or moving the cursor in the middle of a word drops that word.
- A word whose first letters were missed, for example just after a password field, is shown but not scored.
- On Windows it cannot see typing in apps run as administrator, and exclusive full-screen games cover it.
- It is not signed for public release, so Windows and antivirus tools may warn about it.

## How it is put together

- `crates/tm80-core`: all the rules and drawing, with no system calls.
- `crates/tm80`: the app, with a thin layer each for Mac (`src/mac`) and Windows (`src/win`).
- `crates/wordlist`: builds the embedded word list from [SCOWL](https://github.com/en-wl/wordlist). Its license is in `crates/tm80-core/data`.
