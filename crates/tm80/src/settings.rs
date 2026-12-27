//! What TM-80 remembers between launches. Never anything that was typed.

use std::path::{Path, PathBuf};
use std::{env, fs, io};

use serde::{Deserialize, Serialize};
use tm80_core::render::{CaseStyle, Look, ScreenColor};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub color: ScreenColor,
    pub case: CaseStyle,
    pub size: Size,
    /// Whether the small two-line display is shown. `size` does not affect it.
    pub compact: bool,
    /// Window position, in the system's own coordinates.
    pub origin: Option<(f64, f64)>,
    /// Bundle identifiers on Mac, program names on Windows.
    pub ignored_apps: Vec<String>,
    pub seen_intro: bool,
}

/// Sizes that put every dot of the screen on whole pixels, which keeps the
/// display sharp.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Size {
    Small,
    #[default]
    Medium,
    Large,
}

impl Size {
    pub const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];

    /// How much of the full size this is.
    pub fn factor(self) -> f32 {
        match self {
            Self::Small => 0.5,
            Self::Medium => 0.75,
            Self::Large => 1.0,
        }
    }
}

impl Settings {
    pub fn look(&self) -> Look {
        Look { color: self.color, case: self.case, key_light: true, compact: self.compact }
    }

    pub fn toggle_ignored(&mut self, app: &str) {
        match self.ignored_apps.iter().position(|a| a == app) {
            Some(i) => drop(self.ignored_apps.remove(i)),
            None => self.ignored_apps.push(app.to_string()),
        }
    }

    pub fn load() -> Self {
        default_path().map(|p| Self::load_from(&p)).unwrap_or_default()
    }

    pub fn save(&self) -> io::Result<()> {
        default_path().map_or(Ok(()), |p| self.save_to(&p))
    }

    fn load_from(path: &Path) -> Self {
        fs::read(path).ok().and_then(|json| serde_json::from_slice(&json).ok()).unwrap_or_default()
    }

    fn save_to(&self, path: &Path) -> io::Result<()> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::write(path, serde_json::to_vec_pretty(self)?)
    }
}

fn default_path() -> Option<PathBuf> {
    let folder = if cfg!(windows) {
        PathBuf::from(env::var_os("APPDATA")?)
    } else {
        PathBuf::from(env::var_os("HOME")?).join("Library/Application Support")
    };
    Some(folder.join("TM-80").join("settings.json"))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Where to put a window so that all of it is visible, moving it as little as
/// possible.
pub fn fit_on_screen(window: Rect, screens: &[Rect]) -> (f64, f64) {
    // Screens do not overlap, so a window is fully visible when the parts of it
    // on each screen add up to the whole.
    let visible: f64 = screens.iter().map(|s| overlap(window, *s)).sum();
    if visible >= window.width * window.height - 1.0 {
        return (window.x, window.y);
    }
    screens
        .iter()
        .map(|s| {
            let x = window.x.min(s.x + s.width - window.width).max(s.x);
            let y = window.y.min(s.y + s.height - window.height).max(s.y);
            (x, y)
        })
        .min_by(|a, b| {
            let distance = |p: &(f64, f64)| (p.0 - window.x).hypot(p.1 - window.y);
            distance(a).total_cmp(&distance(b))
        })
        .unwrap_or((window.x, window.y))
}

/// Where to put a window that changes size, so that it keeps the corner nearest
/// to a corner of its screen.
pub fn keep_corner(window: Rect, width: f64, height: f64, screens: &[Rect]) -> (f64, f64) {
    let screen = screens
        .iter()
        .max_by(|a, b| overlap(window, **a).total_cmp(&overlap(window, **b)))
        .copied()
        .unwrap_or(window);
    // Works whether `y` runs up, as on Mac, or down, as on Windows.
    let keep = |start: f64, old: f64, new: f64, screen_start: f64, screen_size: f64| {
        let past_middle = start + old / 2.0 > screen_start + screen_size / 2.0;
        if past_middle { start + old - new } else { start }
    };
    (
        keep(window.x, window.width, width, screen.x, screen.width),
        keep(window.y, window.height, height, screen.y, screen.height),
    )
}

fn overlap(a: Rect, b: Rect) -> f64 {
    let width = (a.x + a.width).min(b.x + b.width) - a.x.max(b.x);
    let height = (a.y + a.height).min(b.y + b.height) - a.y.max(b.y);
    width.max(0.0) * height.max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        env::temp_dir().join(format!("tm80-test-{}-{name}", std::process::id())).join("settings.json")
    }

    #[test]
    fn survives_saving_and_loading() {
        let settings = Settings {
            color: ScreenColor::Ice,
            case: CaseStyle::ScreenOnly,
            size: Size::Small,
            compact: true,
            origin: Some((-120.0, 40.5)),
            ignored_apps: vec!["com.example.editor".into()],
            seen_intro: true,
        };
        let path = temp("roundtrip");
        settings.save_to(&path).unwrap();
        assert_eq!(Settings::load_from(&path), settings);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn missing_or_damaged_files_give_defaults() {
        assert_eq!(Settings::load_from(&temp("missing")), Settings::default());
        let path = temp("damaged");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "{ not json").unwrap();
        assert_eq!(Settings::load_from(&path), Settings::default());
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn settings_saved_before_sizes_existed_still_load() {
        let path = temp("no-size");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, r#"{"color":"ice","case":"dark","origin":[5.0,6.0]}"#).unwrap();
        let settings = Settings::load_from(&path);
        assert_eq!((settings.color, settings.size), (ScreenColor::Ice, Size::Medium));
        assert!(!settings.compact);
        assert_eq!(settings.origin, Some((5.0, 6.0)));
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn toggles_ignored_apps() {
        let mut s = Settings::default();
        s.toggle_ignored("a");
        assert_eq!(s.ignored_apps, ["a"]);
        s.toggle_ignored("a");
        assert!(s.ignored_apps.is_empty());
    }

    const SCREENS: [Rect; 2] = [
        Rect { x: 0.0, y: 0.0, width: 1000.0, height: 800.0 },
        Rect { x: 1000.0, y: 0.0, width: 1000.0, height: 800.0 },
    ];

    fn at(x: f64, y: f64) -> Rect {
        Rect { x, y, width: 200.0, height: 100.0 }
    }

    #[test]
    fn visible_windows_stay_put() {
        assert_eq!(fit_on_screen(at(300.0, 300.0), &SCREENS), (300.0, 300.0));
        // Straddling two side-by-side screens is still fully visible.
        assert_eq!(fit_on_screen(at(900.0, 300.0), &SCREENS), (900.0, 300.0));
        assert_eq!(fit_on_screen(at(300.0, 300.0), &[]), (300.0, 300.0));
    }

    #[test]
    fn resizing_keeps_the_corner_nearest_the_edge_of_the_screen() {
        for (x, y, small) in [
            (10.0, 20.0, (10.0, 20.0)),
            (790.0, 20.0, (940.0, 20.0)),
            (10.0, 690.0, (10.0, 770.0)),
            (1790.0, 690.0, (1940.0, 770.0)),
        ] {
            assert_eq!(keep_corner(at(x, y), 50.0, 20.0, &SCREENS), small);
            // Growing again brings it back to where it was.
            let window = Rect { x: small.0, y: small.1, width: 50.0, height: 20.0 };
            assert_eq!(keep_corner(window, 200.0, 100.0, &SCREENS), (x, y));
        }
        assert_eq!(keep_corner(at(5.0, 6.0), 50.0, 20.0, &[]), (5.0, 6.0));
    }

    #[test]
    fn hidden_windows_move_to_the_nearest_screen() {
        assert_eq!(fit_on_screen(at(2500.0, 300.0), &SCREENS), (1800.0, 300.0));
        assert_eq!(fit_on_screen(at(-150.0, 750.0), &SCREENS), (0.0, 700.0));
        assert_eq!(fit_on_screen(at(300.0, 5000.0), &SCREENS), (300.0, 700.0));
    }
}
