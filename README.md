<img src="assets/icon.png" width="128" alt="TM-80 icon">

# TM-80

[![Release workflow status](https://img.shields.io/github/actions/workflow/status/Jerinji2016/tm-80/release.yml?branch=main&label=release&logo=githubactions&logoColor=white)](https://github.com/Jerinji2016/tm-80/actions/workflows/release.yml)
[![Latest Mac version](https://img.shields.io/github/v/release/Jerinji2016/tm-80?label=Mac&logo=apple&color=ffb000)](https://github.com/Jerinji2016/tm-80/releases/latest)
[![Latest Windows version](https://img.shields.io/github/v/release/Jerinji2016/tm-80?label=Windows&color=ffb000)](https://github.com/Jerinji2016/tm-80/releases/latest)

[![Rust, edition 2024](https://img.shields.io/badge/Rust-edition_2024-b7410e?logo=rust)](https://www.rust-lang.org)
![Mac 14 or later](https://img.shields.io/badge/macOS-14%2B-555?logo=apple)
![Windows 10 22H2 or later](https://img.shields.io/badge/Windows-10_22H2%2B-0078d4)
[![Releases by release-please](https://img.shields.io/badge/releases-release--please-4285f4?logo=google&logoColor=white)](https://github.com/googleapis/release-please)

A small retro display that floats on your desktop and shows how fast and how accurately you type, in almost any app. It runs on Mac and Windows.

<img src="docs/images/full-amber.png" width="580" alt="The full display: a cream case around an amber dot screen showing the words the quick brown fox, 72 WPM and 96% accuracy">

- **Words:** the word you are typing is at the right, and earlier words fade out to the left. Misspelled words show as dark letters on a lit block, like "recieve" below.
- **Speed:** words per minute over your last 15 seconds of typing. Pauses do not lower it.
- **Accuracy:** how many of your last 50 words are spelled correctly, in US or British English. Typos you fix do not count. Names, initials, web addresses and code are left out.

<img src="docs/images/full-misspelled.png" width="580" alt="The full display with the misspelled word recieve shown as dark letters on a lit block">

## Installing

Download the latest version from [Releases](https://github.com/Jerinji2016/tm-80/releases) and unzip it.

- **Mac 14 or later:** move TM-80 to Applications and open it. macOS blocks it the first time, because Apple has not notarized it: go to System Settings > Privacy & Security and choose Open Anyway. Then allow TM-80 under Input Monitoring. After an update, you may need to remove it from that list and allow it again.
- **Windows 10 22H2 or later:** run `TM-80.exe`. If Windows warns about an unknown publisher, choose More info, then Run anyway.

## Using it

Drag the display anywhere. Right-click it, or use its icon in the menu bar (Mac) or notification area (Windows), to pause, reset, make it compact, change its colors, hide the case, ignore an app or quit.

### Compact

<img src="docs/images/compact-amber.png" width="252" alt="The compact display: a tick, the word fox, 72 wpm and 96%"> <img src="docs/images/compact-misspelled.png" width="252" alt="The compact display with a cross beside the word my, 58 wpm and 92%">

Double-click the display to switch between full and compact. Compact shows only the word you are typing, your speed and your accuracy. The mark beside the word is the score of the one before it: a tick if it was correct, a cross if it was misspelled, or a dash if it was not scored.

### Colors and cases

The screen can be amber, green or ice, and the case cream, dark or hidden. Any color works with any case.

| Green, dark case | Ice, no case |
|---|---|
| <img src="docs/images/full-green.png" width="400" alt="The full display in green with a dark case"> | <img src="docs/images/full-ice.png" width="400" alt="The full display in ice blue without a case"> |
| <img src="docs/images/compact-green.png" width="252" alt="The compact display in green with a dark case"> | <img src="docs/images/compact-ice.png" width="237" alt="The compact display in ice blue without a case"> |

## Privacy

TM-80 listens to key presses. It cannot change or block them. Your last 50 words are kept in memory while it runs, and nothing you type is saved or sent anywhere. The app has no networking code.

- **Mac:** macOS hides password fields from TM-80, which shows `SECURE` instead.
- **Windows:** TM-80 asks Windows whether each field is a password field, and ignores typing until it knows. If an app never answers, nothing typed there is counted. An app that does not mark its password fields correctly can still let a password appear on the display.
- **Terminals:** passwords typed in a terminal, for example for `sudo` or `ssh`, may be shown, because a terminal is not a password field. Pause TM-80 first, or ignore the terminal app.

## Building

You need [Rust](https://rustup.rs). On Windows, also accept its installer's offer to add the Visual Studio C++ Build Tools.

| To build for | On a | Run | Result |
|---|---|---|---|
| Mac 14 or later | Mac | `scripts/build-mac.sh` | `dist/TM-80.app` |
| Windows 10 22H2 or later | Windows PC | `scripts\build-windows.cmd` | `dist\TM-80.exe` |
| Windows 10 22H2 or later | Mac | `scripts/build-windows.sh` | `dist/TM-80.exe` |

Building for Windows on a Mac also needs `brew install mingw-w64` and `rustup target add x86_64-pc-windows-gnu`.

Run the tests with `cargo test`. Add `--demo` when starting the app to see it type by itself.

On first launch on a Mac, allow TM-80 under System Settings > Privacy & Security > Input Monitoring. Until then the display reads `NO SIGNAL`.

## Release flow

Changes go to `main` through pull requests, squash-merged, with titles that follow [Conventional Commits](https://www.conventionalcommits.org), such as `feat(app): add a blue screen`. Each one is tested and built for Mac and Windows, unless it only changes documentation.

release-please keeps a release PR open on `main` with the next version and its changelog. Merging it tags `vX.Y.Z`, creates the GitHub release and attaches both builds. Only `feat`, `fix` and breaking changes lead to a new version.

## Limits

- It sees keys, not text, so it misses autocorrect, paste and dictation.
- Clicking, moving the cursor, pasting, cutting, undoing or selecting all in the middle of a word drops that word.
- A word whose first letters were missed, for example just after a password field, is shown but not scored.
- On Windows it cannot see typing in apps run as administrator, and exclusive full-screen games cover it.
- It is not signed for public release, so Windows and antivirus tools may warn about it.

## How it is put together

- `crates/tm80-core`: all the rules and drawing, with no system calls.
- `crates/tm80`: the app, with a thin layer each for Mac (`src/mac`) and Windows (`src/win`).
- `crates/wordlist`: builds the embedded word list from [SCOWL](https://github.com/en-wl/wordlist). Its license is in `crates/tm80-core/data`.
