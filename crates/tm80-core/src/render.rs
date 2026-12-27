//! Draws the case, glass and dots into pixels.
//!
//! Measurements are in units; `scale` turns units into device pixels.
//! Everything that never changes is drawn once, in [`Renderer::new`].

use serde::{Deserialize, Serialize};
use std::ops::Range;

use crate::font::glyph;
use crate::screen::{COMPACT_HEIGHT, COMPACT_WIDTH, HEIGHT, WIDTH};

/// Color of the lit dots.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ScreenColor {
    #[default]
    Amber,
    Green,
    Ice,
}

impl ScreenColor {
    pub const ALL: [Self; 3] = [Self::Amber, Self::Green, Self::Ice];

    fn rgb(self) -> Rgb {
        match self {
            Self::Amber => [255.0, 166.0, 43.0],
            Self::Green => [120.0, 255.0, 120.0],
            Self::Ice => [150.0, 225.0, 255.0],
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum CaseStyle {
    #[default]
    Cream,
    Dark,
    /// The glass and its bezel, without a case.
    ScreenOnly,
}

impl CaseStyle {
    pub const ALL: [Self; 3] = [Self::Cream, Self::Dark, Self::ScreenOnly];

    fn plastic(self) -> Option<Plastic> {
        match self {
            Self::Cream => Some(Plastic {
                base: rgb(0xd8cfb8),
                highlight: rgb(0xf0e9d6),
                shadow: rgb(0xa39a82),
                lettering: rgb(0x5a5340),
            }),
            Self::Dark => Some(Plastic {
                base: rgb(0x35353a),
                highlight: rgb(0x5a5a62),
                shadow: rgb(0x1b1b1f),
                lettering: rgb(0xb9b9c0),
            }),
            Self::ScreenOnly => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub color: ScreenColor,
    pub case: CaseStyle,
    /// Whether the "keys" light may come on. If false it stays dark.
    pub key_light: bool,
    /// A small two-line screen in a plain case.
    pub compact: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            color: ScreenColor::default(),
            case: CaseStyle::default(),
            key_light: true,
            compact: false,
        }
    }
}

/// Premultiplied BGRA pixels, row by row from the top left, without padding.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

/// Red, green and blue, each 0 to 255.
type Rgb = [f32; 3];

struct Plastic {
    base: Rgb,
    highlight: Rgb,
    shadow: Rgb,
    lettering: Rgb,
}

const CASE_WIDTH: f32 = 580.0;
const CASE_HEIGHT: f32 = 222.0;
const CASE_RADIUS: f32 = 12.0;
const LIP: f32 = 5.0;
/// Centers of the strips above and below the bezel, and of the screws in them.
const TOP_STRIP_Y: f32 = 18.0;
const BOTTOM_STRIP_Y: f32 = 206.0;
const SCREW_X: f32 = 22.0;

/// Top left of the bezel inside the case.
const BEZEL_IN_CASE: (f32, f32) = (10.0, 34.0);
const BEZEL_WIDTH: f32 = 560.0;
const BEZEL_HEIGHT: f32 = 156.0;
const BEZEL_RADIUS: f32 = 10.0;
/// From the bezel's outer edge to the glass: a 3-unit edge, then 7 flat.
const GLASS_INSET: f32 = 10.0;
const GLASS_RADIUS: f32 = 8.0;
/// From the edge of the glass to the first dot.
const GLASS_PADDING: f32 = 6.0;

/// The compact display: a plain case around a bezel, glass and dots.
const COMPACT_BEZEL: (f32, f32) = (316.0, 104.0);
const COMPACT_BEZEL_RADIUS: f32 = 10.0;
const COMPACT_RIM: f32 = 10.0;
const COMPACT_LIP: f32 = 4.0;
const COMPACT_CASE_RADIUS: f32 = 16.0;
/// From the bezel's outer edge to the glass: a 2.5-unit edge, then flat.
const COMPACT_GLASS_INSET: f32 = 7.0;
const COMPACT_GLASS_RADIUS: f32 = 5.0;
const COMPACT_GLASS_PADDING: (f32, f32) = (9.0, 5.0);

const PITCH: f32 = 4.0;
const DOT: f32 = 3.0;
const UNLIT: f32 = 0.065;
const GLOW: f32 = 0.16;
const GLOW_REACH: f32 = 2.0;

const KEY_LIGHT: (f32, f32) = (44.0, BOTTOM_STRIP_Y);
const KEY_LIGHT_RADIUS: f32 = 3.5;
const KEY_LIGHT_REACH: f32 = 9.0;

/// Levels are stored with a border of two dark dots, so that the glow around
/// the outermost dots needs no special cases.
const BORDER: usize = 2;
/// The most columns any screen has, with border.
const MAX_COLUMNS: usize = WIDTH + 2 * BORDER;

/// The `scale` for a compact display on a screen with `pixels` device pixels
/// per point. It gives each dot a whole number of pixels, and at least two.
pub fn compact_scale(pixels: f32) -> f32 {
    (pixels * 1.5).ceil().max(2.0) / PITCH
}

pub struct Renderer {
    canvas: Canvas,
    color: Rgb,
    /// Dots across and down, without border.
    dots: (usize, usize),
    /// The dot area with every dot unlit. The fourth byte of each pixel is how
    /// much of a dot's light gets through the glass there.
    glass: Vec<u8>,
    across: Axis,
    down: Axis,
    /// Light above the unlit level that the frame currently shows, with border.
    shown: Vec<f32>,
    /// Dots whose cell must be redrawn, with border.
    stale: Vec<bool>,
    key_light: Option<KeyLight>,
}

impl Renderer {
    /// `scale` is device pixels per unit.
    pub fn new(look: Look, scale: f32) -> Self {
        if look.compact {
            return Self::new_compact(look, scale);
        }
        let plastic = look.case.plastic();
        let (size, bezel) = match plastic {
            Some(_) => ((CASE_WIDTH, CASE_HEIGHT + LIP), BEZEL_IN_CASE),
            None => ((BEZEL_WIDTH, BEZEL_HEIGHT), (0.0, 0.0)),
        };
        let mut canvas = Canvas::new(size, scale);
        if let Some(plastic) = &plastic {
            draw_case(&mut canvas, plastic);
        }

        let bezel = Rect::new(bezel.0, bezel.1, BEZEL_WIDTH, BEZEL_HEIGHT);
        canvas.panel(bezel, BEZEL_RADIUS, Some(bezel_edge(3.0)), |_, _| rgb(0x17171a));

        let area = bezel.inset(GLASS_INSET);
        let padding = (GLASS_PADDING, GLASS_PADDING);
        let glass = Glass { area, padding, corner: 0.55, scale };
        let key_light = (plastic.is_some() && look.key_light).then(|| KeyLight::new(&canvas));
        Self::finish(canvas, glass, GLASS_RADIUS, look.color, (WIDTH, HEIGHT), key_light)
    }

    fn new_compact(look: Look, scale: f32) -> Self {
        let (width, height) = COMPACT_BEZEL;
        let plastic = look.case.plastic();
        let (rim, lip) = plastic.as_ref().map_or((0.0, 0.0), |_| (COMPACT_RIM, COMPACT_LIP));
        let bezel = Rect::new(rim, rim, width, height);
        let case = bezel.inset(-rim);
        let mut canvas = Canvas::new((case.width, case.height + lip), scale);
        if let Some(plastic) = &plastic {
            draw_shell(&mut canvas, plastic, case, COMPACT_CASE_RADIUS, lip);
        }
        canvas.panel(bezel, COMPACT_BEZEL_RADIUS, Some(bezel_edge(2.5)), |_, _| rgb(0x17171a));
        // The dots reach nearer the corners here, so those are darkened less.
        let glass = Glass {
            area: bezel.inset(COMPACT_GLASS_INSET),
            padding: COMPACT_GLASS_PADDING,
            corner: 0.2,
            scale,
        };
        let dots = (COMPACT_WIDTH, COMPACT_HEIGHT);
        Self::finish(canvas, glass, COMPACT_GLASS_RADIUS, look.color, dots, None)
    }

    /// Adds the glass and its unlit dots.
    fn finish(
        mut canvas: Canvas,
        glass: Glass,
        radius: f32,
        color: ScreenColor,
        dots: (usize, usize),
        key_light: Option<KeyLight>,
    ) -> Self {
        let (area, scale) = (glass.area, glass.scale);
        canvas.panel(area, radius, None, |x, y| glass.shade(x, y, [0.0; 3]));
        let across = Axis::new(area.x + glass.padding.0, dots.0, scale);
        let down = Axis::new(area.y + glass.padding.1, dots.1, scale);
        let color = color.rgb();
        let unlit = draw_unlit_dots(&mut canvas, &glass, &across, &down, color);
        let with_border = (dots.0 + 2 * BORDER) * (dots.1 + 2 * BORDER);

        Self {
            canvas,
            color,
            dots,
            glass: unlit,
            across,
            down,
            shown: vec![0.0; with_border],
            stale: vec![false; with_border],
            key_light,
        }
    }

    /// Draws the dots at `levels`, each 0 to 1: as many as the screen has.
    /// Only what differs from the previous frame is redrawn.
    pub fn render(&mut self, levels: &[f32], key_light: bool) -> &Frame {
        assert_eq!(levels.len(), self.dots.0 * self.dots.1, "one level per dot");
        self.mark_stale(levels);
        for row in 0..self.dots.1 + 2 {
            self.draw_row(row);
        }
        if let Some(light) = &mut self.key_light {
            light.set(&mut self.canvas, key_light);
        }
        &self.canvas.frame
    }

    /// Stores the new levels and marks changed dots and their neighbors, which
    /// catch their glow.
    fn mark_stale(&mut self, levels: &[f32]) {
        self.stale.fill(false);
        let columns = self.dots.0 + 2 * BORDER;
        for (y, row) in levels.chunks_exact(self.dots.0).enumerate() {
            for (x, &level) in row.iter().enumerate() {
                let light = (level.min(1.0) - UNLIT).max(0.0);
                let i = (y + BORDER) * columns + x + BORDER;
                if self.shown[i] != light {
                    self.shown[i] = light;
                    for above in [i - columns, i, i + columns] {
                        self.stale[above - 1..=above + 1].fill(true);
                    }
                }
            }
        }
    }

    /// Redraws the stale cells in one row of dots. Row 0 is the glow above the
    /// first dots.
    fn draw_row(&mut self, row: usize) {
        let columns = self.dots.0 + 2 * BORDER;
        let stale = &self.stale[(row + 1) * columns..][..columns];
        if !stale.contains(&true) {
            return;
        }
        let width = self.canvas.frame.width;
        for y in self.down.cells[row].clone() {
            // Mix the three nearest rows of dots for this line of pixels.
            let weight = &self.down.weights[y];
            let mut dots = [0.0; MAX_COLUMNS];
            let mut glow = [0.0; MAX_COLUMNS];
            for near in 0..3 {
                let light = &self.shown[(row + near) * columns..][..columns];
                for (x, &light) in light.iter().enumerate() {
                    dots[x] += light * weight.dot[near];
                    glow[x] += light * weight.glow[near];
                }
            }

            let glass = &self.glass[y * self.across.len() * 4..][..self.across.len() * 4];
            let start = ((self.down.start + y) * width + self.across.start) * 4;
            let line = &mut self.canvas.frame.pixels[start..][..glass.len()];
            for (column, cell) in self.across.cells.iter().enumerate() {
                if !stale[column + 1] {
                    continue;
                }
                for x in cell.clone() {
                    let weight = &self.across.weights[x];
                    let mut light = 0.0;
                    for near in 0..3 {
                        // A dot's own glow makes up the rest of its light.
                        light += dots[column + near] * weight.dot[near] * (1.0 - GLOW)
                            + glow[column + near] * weight.glow[near] * GLOW;
                    }
                    let under = &glass[x * 4..][..4];
                    let light = light * f32::from(under[3]) / 255.0;
                    let pixel = &mut line[x * 4..][..4];
                    for (i, color) in self.color.into_iter().rev().enumerate() {
                        pixel[i] = to_byte(f32::from(under[i]) + color * light);
                    }
                }
            }
        }
    }
}

/// Where the dots fall along one side of the screen, in pixels.
struct Axis {
    /// First pixel, counted from the edge of the frame. The rest count from here.
    start: usize,
    /// Pixels of each dot's cell, plus a narrow empty cell at each end.
    cells: Vec<Range<usize>>,
    /// For each pixel, how much it gets from its own dot and those either side.
    weights: Vec<Weight>,
}

#[derive(Clone, Copy, Default)]
struct Weight {
    /// How much of the pixel each dot covers.
    dot: [f32; 3],
    /// How strongly each dot's glow reaches the pixel.
    glow: [f32; 3],
}

impl Axis {
    /// `first` is where the first dot starts, in units.
    fn new(first: f32, count: usize, scale: f32) -> Self {
        // Starting dots on a whole pixel keeps them crisp.
        let first = (first * scale).round();
        let pitch = PITCH * scale;
        // The end cells only hold glow. Any wider and they would cover the
        // glass's rounded corners.
        let screen = count as f32 * pitch;
        let boundary = |cell: usize| {
            let offset = (cell as f32 - 1.0) * pitch;
            let glow = GLOW_REACH * scale;
            (first + offset.clamp(-glow, screen + glow)).round() as usize
        };
        let start = boundary(0);

        let mut cells = Vec::with_capacity(count + 2);
        let mut weights = Vec::with_capacity(boundary(count + 2) - start);
        for cell in 0..count + 2 {
            let pixels = boundary(cell)..boundary(cell + 1);
            cells.push(pixels.start - start..pixels.end - start);
            for pixel in pixels {
                let mut weight = Weight::default();
                for near in 0..3 {
                    let from = first + (cell as f32 + near as f32 - 2.0) * pitch;
                    let to = from + DOT * scale;
                    let (left, right) = (pixel as f32, pixel as f32 + 1.0);
                    weight.dot[near] = (right.min(to) - left.max(from)).clamp(0.0, 1.0);
                    let center = left + 0.5;
                    let distance = (from - center).max(center - to).max(0.0) / scale;
                    weight.glow[near] = 1.0 - smoothstep(0.0, GLOW_REACH, distance);
                }
                weights.push(weight);
            }
        }
        Self {
            start,
            cells,
            weights,
        }
    }

    fn len(&self) -> usize {
        self.weights.len()
    }
}

/// The curved screen glass, with its scanlines, dark corners and reflection.
struct Glass {
    area: Rect,
    /// From the edge of the glass to the first dot, across and down.
    padding: (f32, f32),
    /// How much the corners are darkened, 0 to 1.
    corner: f32,
    scale: f32,
}

impl Glass {
    /// How much light gets through at a point, and how much white is reflected.
    fn effects(&self, x: f32, y: f32) -> (f32, f32) {
        let (x, y) = (x - self.area.x, y - self.area.y);

        // One dark line along the bottom third of each row of dots.
        let line = (y - self.padding.1).rem_euclid(PITCH) - (DOT - 0.5);
        let line = 0.22 * coverage(line.abs() - 0.5, self.scale);

        let across = x / self.area.width * 2.0 - 1.0;
        let down = y / self.area.height * 2.0 - 1.0;
        let from_center = (across * across + down * down).sqrt() / 2.0_f32.sqrt();
        let corner = self.corner * smoothstep(0.55, 1.0, from_center);

        // Crisp along its diagonal edge, fading away from the top left.
        let edge = x + y * 1.1 - 0.42 * self.area.width;
        let strength = 0.09 - 0.045 * (y / self.area.height);
        let reflection = strength * coverage(edge / 1.1_f32.hypot(1.0), self.scale);

        ((1.0 - line) * (1.0 - corner), reflection)
    }

    /// The glass color at a point where dots give off `light`.
    fn shade(&self, x: f32, y: f32, light: Rgb) -> Rgb {
        let (through, reflection) = self.effects(x, y);
        let glass = rgb(0x0c0803);
        std::array::from_fn(|i| {
            (glass[i] + light[i]) * through * (1.0 - reflection) + 255.0 * reflection
        })
    }
}

/// Draws the dot area with every dot unlit, and returns it for [`Renderer::glass`].
fn draw_unlit_dots(
    canvas: &mut Canvas,
    glass: &Glass,
    across: &Axis,
    down: &Axis,
    color: Rgb,
) -> Vec<u8> {
    let mut unlit = Vec::with_capacity(across.len() * down.len() * 4);
    for (row, down_weight) in down.weights.iter().enumerate() {
        // The empty cells at each end hold no dots.
        let in_rows = (down.cells[1].start..down.cells[down.cells.len() - 2].end).contains(&row);
        for (column, across_weight) in across.weights.iter().enumerate() {
            let in_columns = (across.cells[1].start..across.cells[across.cells.len() - 2].end).contains(&column);
            let covered = if in_rows && in_columns {
                down_weight.dot.iter().sum::<f32>() * across_weight.dot.iter().sum::<f32>()
            } else {
                0.0
            };
            let (pixel_x, pixel_y) = (across.start + column, down.start + row);
            let x = (pixel_x as f32 + 0.5) / canvas.scale;
            let y = (pixel_y as f32 + 0.5) / canvas.scale;
            let [r, g, b] = glass
                .shade(x, y, color.map(|c| c * UNLIT * covered))
                .map(to_byte);
            let (through, reflection) = glass.effects(x, y);
            unlit.extend([b, g, r, to_byte(through * (1.0 - reflection) * 255.0)]);

            let i = (pixel_y * canvas.frame.width + pixel_x) * 4;
            canvas.frame.pixels[i..i + 4].copy_from_slice(&[b, g, r, 255]);
        }
    }
    unlit
}

/// The case's molded plastic, with a lip of height `lip` showing below it.
fn draw_shell(canvas: &mut Canvas, plastic: &Plastic, case: Rect, radius: f32, lip: f32) {
    // The lip starts well below the top so its edges do not double up there.
    let half = case.height / 2.0;
    let under = Rect::new(case.x, case.y + half, case.width, half + lip);
    canvas.panel(under, radius, None, |_, _| plastic.shadow);
    let edge = Edge {
        width: 2.0,
        top_left: plastic.highlight,
        bottom_right: plastic.shadow,
    };
    canvas.panel(case, radius, Some(edge), |_, _| plastic.base);
}

/// Makes the bezel look sunken into the case.
fn bezel_edge(width: f32) -> Edge {
    Edge {
        width,
        top_left: rgb(0x08080a),
        bottom_right: rgb(0x3a3a40),
    }
}

/// The Mac menu bar icon, 18 × 18 points: a tiny display with the end of a word
/// and the cursor, in the colors of `look`. `scale` is pixels per point.
pub fn menu_icon(look: Look, scale: f32) -> Frame {
    let mut canvas = Canvas::new((18.0, 18.0), scale);
    let (rim, lip) = match look.case.plastic() {
        // A little lighter than the case, to stand out on a dark menu bar.
        Some(p) => (mix(p.base, p.highlight, 0.6), p.shadow),
        None => (rgb(0x3a3a40), rgb(0x17171a)),
    };
    canvas.panel(Rect::new(0.0, 3.0, 18.0, 14.5), 4.0, None, |_, _| lip);
    let case = Rect::new(0.0, 0.5, 18.0, 16.0);
    canvas.panel(case, 4.0, None, |_, _| rim);
    let glass = rgb(0x0c0803);
    canvas.panel(case.inset(1.5), 2.5, None, |_, _| glass);
    let color = look.color.rgb();
    for (x, y, width, height, level) in [
        (3.5, 7.5, 2.0, 2.5, 0.45),
        (6.5, 7.5, 2.0, 2.5, 0.75),
        (10.0, 4.5, 4.0, 8.0, 1.0),
    ] {
        let lit = mix(glass, color, level);
        canvas.panel(Rect::new(x, y, width, height), 0.0, None, |_, _| lit);
    }
    canvas.frame
}

fn draw_case(canvas: &mut Canvas, plastic: &Plastic) {
    let case = Rect::new(0.0, 0.0, CASE_WIDTH, CASE_HEIGHT);
    draw_shell(canvas, plastic, case, CASE_RADIUS, LIP);

    for (x, y, angle) in [
        (SCREW_X, TOP_STRIP_Y, 0.6),
        (CASE_WIDTH - SCREW_X, TOP_STRIP_Y, -0.35),
        (SCREW_X, BOTTOM_STRIP_Y, -0.9),
        (CASE_WIDTH - SCREW_X, BOTTOM_STRIP_Y, 0.25),
    ] {
        draw_screw(canvas, plastic, (x, y), angle);
    }

    let title = "TM-80 type monitor";
    let title_width = canvas.text_width(title);
    let title_x = (CASE_WIDTH - title_width) / 2.0;
    canvas.text(title, title_x, TOP_STRIP_Y, plastic.lettering);
    let vents_from = SCREW_X + 16.0;
    let vents_to = (title_x - 14.0).floor();
    for x in [vents_from, CASE_WIDTH - vents_to] {
        for slot in 0..3 {
            let y = TOP_STRIP_Y - 5.0 + slot as f32 * 4.0;
            let slot = Rect::new(x, y, vents_to - vents_from, 2.0);
            canvas.panel(slot, 1.0, None, |_, _| plastic.shadow);
        }
    }

    canvas.text(
        "keys",
        KEY_LIGHT.0 + 10.0,
        BOTTOM_STRIP_Y,
        plastic.lettering,
    );
    let language = "english";
    let x = CASE_WIDTH - SCREW_X - 16.0 - canvas.text_width(language);
    canvas.text(language, x, BOTTOM_STRIP_Y, plastic.lettering);
    draw_key_light(canvas, false);
}

fn draw_screw(canvas: &mut Canvas, plastic: &Plastic, center: (f32, f32), angle: f32) {
    let scale = canvas.scale;
    let (sin, cos) = angle.sin_cos();
    let slot = mix(plastic.shadow, [0.0; 3], 0.45);
    canvas.paint(Rect::around(center, 6.0), |x, y| {
        let (x, y) = (x - center.0, y - center.1);
        let distance = x.hypot(y);
        // Lit from the top left, with a dark rim where it sits in the case.
        let toward_light = (-x - y) / (6.0 * 2.0_f32.sqrt());
        let head = mix(plastic.shadow, plastic.highlight, 0.5 + 0.5 * toward_light);
        let color = mix(plastic.shadow, head, coverage(distance - 5.0, scale));
        let in_slot =
            coverage((x * sin - y * cos).abs() - 0.8, scale) * coverage(distance - 4.6, scale);
        (mix(color, slot, in_slot), coverage(distance - 6.0, scale))
    });
}

fn draw_key_light(canvas: &mut Canvas, on: bool) {
    let scale = canvas.scale;
    let (lit, unlit) = (rgb(0xff5a36), rgb(0x4a1b0c));
    canvas.paint(Rect::around(KEY_LIGHT, KEY_LIGHT_REACH), |x, y| {
        let (x, y) = (x - KEY_LIGHT.0, y - KEY_LIGHT.1);
        let distance = x.hypot(y);
        let inside = coverage(distance - KEY_LIGHT_RADIUS, scale);
        // A small shine toward the top left makes the lens look round.
        let shine = 1.0 - smoothstep(0.0, 2.0, (x + 1.1).hypot(y + 1.1));
        if on {
            let glow = 1.0 - smoothstep(KEY_LIGHT_RADIUS - 1.0, KEY_LIGHT_REACH, distance);
            (
                mix(lit, [255.0; 3], shine * 0.45),
                inside + (1.0 - inside) * glow * 0.45,
            )
        } else {
            (mix(unlit, [255.0; 3], shine * 0.22), inside)
        }
    });
}

/// The "keys" light and what lies under its glow.
struct KeyLight {
    on: bool,
    left: usize,
    top: usize,
    width: usize,
    /// Pixels around the light while it is off.
    off: Vec<u8>,
}

impl KeyLight {
    fn new(canvas: &Canvas) -> Self {
        let (columns, rows) = canvas.pixels_in(Rect::around(KEY_LIGHT, KEY_LIGHT_REACH));
        let mut off = Vec::with_capacity(columns.len() * rows.len() * 4);
        for y in rows.clone() {
            let row = y * canvas.frame.width;
            off.extend(&canvas.frame.pixels[(row + columns.start) * 4..(row + columns.end) * 4]);
        }
        Self {
            on: false,
            left: columns.start,
            top: rows.start,
            width: columns.len(),
            off,
        }
    }

    fn set(&mut self, canvas: &mut Canvas, on: bool) {
        if on == self.on {
            return;
        }
        self.on = on;
        if on {
            draw_key_light(canvas, true);
        } else {
            for (i, row) in self.off.chunks_exact(self.width * 4).enumerate() {
                let start = ((self.top + i) * canvas.frame.width + self.left) * 4;
                canvas.frame.pixels[start..start + row.len()].copy_from_slice(row);
            }
        }
    }
}

/// A rectangle in units.
#[derive(Clone, Copy)]
struct Rect {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

impl Rect {
    fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    fn around((x, y): (f32, f32), reach: f32) -> Self {
        Self::new(x - reach, y - reach, reach * 2.0, reach * 2.0)
    }

    fn inset(self, by: f32) -> Self {
        Self::new(
            self.x + by,
            self.y + by,
            self.width - by * 2.0,
            self.height - by * 2.0,
        )
    }

    /// Distance from a point to the edge of this rectangle with rounded
    /// corners (negative inside), and how far the nearest edge faces the bottom
    /// right: -1 for the top and left, 1 for the bottom and right.
    fn edge_distance(self, radius: f32, x: f32, y: f32) -> (f32, f32) {
        let (half_width, half_height) = (self.width / 2.0, self.height / 2.0);
        let (x, y) = (x - self.x - half_width, y - self.y - half_height);
        let (corner_x, corner_y) = (
            x.abs() - half_width + radius,
            y.abs() - half_height + radius,
        );
        if corner_x > 0.0 && corner_y > 0.0 {
            let distance = corner_x.hypot(corner_y);
            let facing = (corner_x.copysign(x) + corner_y.copysign(y)) / distance;
            (distance - radius, facing.clamp(-1.0, 1.0))
        } else if corner_x > corner_y {
            (corner_x - radius, x.signum())
        } else {
            (corner_y - radius, y.signum())
        }
    }
}

/// A raised or sunken border.
struct Edge {
    width: f32,
    top_left: Rgb,
    bottom_right: Rgb,
}

/// Draws shapes given in units, with smooth edges.
struct Canvas {
    frame: Frame,
    scale: f32,
}

impl Canvas {
    /// A transparent canvas.
    fn new((width, height): (f32, f32), scale: f32) -> Self {
        let (width, height) = (
            (width * scale).ceil() as usize,
            (height * scale).ceil() as usize,
        );
        Self {
            frame: Frame {
                width,
                height,
                pixels: vec![0; width * height * 4],
            },
            scale,
        }
    }

    /// Columns and rows of pixels that `area` touches.
    fn pixels_in(&self, area: Rect) -> (Range<usize>, Range<usize>) {
        let range = |from: f32, size: f32, limit: usize| {
            let from_pixel = (from * self.scale).floor().max(0.0) as usize;
            from_pixel..(((from + size) * self.scale).ceil() as usize).min(limit)
        };
        (
            range(area.x, area.width, self.frame.width),
            range(area.y, area.height, self.frame.height),
        )
    }

    /// Blends in the color and opacity that `shade` gives for each point in `area`.
    fn paint(&mut self, area: Rect, shade: impl Fn(f32, f32) -> (Rgb, f32)) {
        let (columns, rows) = self.pixels_in(area);
        for y in rows {
            for x in columns.clone() {
                let ([r, g, b], opacity) =
                    shade((x as f32 + 0.5) / self.scale, (y as f32 + 0.5) / self.scale);
                if opacity <= 0.0 {
                    continue;
                }
                let i = (y * self.frame.width + x) * 4;
                for (under, over) in self.frame.pixels[i..i + 4].iter_mut().zip([b, g, r, 255.0]) {
                    *under = to_byte(over * opacity + f32::from(*under) * (1.0 - opacity));
                }
            }
        }
    }

    fn panel(
        &mut self,
        area: Rect,
        radius: f32,
        edge: Option<Edge>,
        fill: impl Fn(f32, f32) -> Rgb,
    ) {
        let scale = self.scale;
        self.paint(area, |x, y| {
            let (distance, facing) = area.edge_distance(radius, x, y);
            let mut color = fill(x, y);
            if let Some(edge) = &edge {
                let edge_color = mix(edge.top_left, edge.bottom_right, facing / 2.0 + 0.5);
                color = mix(edge_color, color, coverage(distance + edge.width, scale));
            }
            (color, coverage(distance, scale))
        });
    }

    /// Whole pixels per dot of lettering, which keeps it crisp at any scale.
    fn text_dot(&self) -> usize {
        self.scale.round().max(1.0) as usize
    }

    /// In units.
    fn text_width(&self, text: &str) -> f32 {
        ((text.chars().count() * 6 - 1) * self.text_dot()) as f32 / self.scale
    }

    /// Draws `text` with its left edge at `x` and its middle at `y`, in units.
    fn text(&mut self, text: &str, x: f32, y: f32, [r, g, b]: Rgb) {
        let dot = self.text_dot();
        let left = (x * self.scale).round() as usize;
        let top = (y * self.scale - 3.5 * dot as f32).round() as usize;
        let color = [b, g, r, 255.0].map(to_byte);
        for (column, bits) in text
            .chars()
            .flat_map(|c| glyph(c).into_iter().chain([0]))
            .enumerate()
        {
            for row in (0..7).filter(|row| bits >> row & 1 == 1) {
                for pixel_y in top + row * dot..top + (row + 1) * dot {
                    let start = (pixel_y * self.frame.width + left + column * dot) * 4;
                    for pixel in self.frame.pixels[start..start + dot * 4].as_chunks_mut().0 {
                        *pixel = color;
                    }
                }
            }
        }
    }
}

fn rgb(hex: u32) -> Rgb {
    [hex >> 16, hex >> 8, hex].map(|channel| (channel & 0xff) as f32)
}

fn mix(from: Rgb, to: Rgb, amount: f32) -> Rgb {
    std::array::from_fn(|i| from[i] + (to[i] - from[i]) * amount)
}

/// How much of a pixel lies inside an edge `distance` units away (negative inside).
fn coverage(distance: f32, scale: f32) -> f32 {
    (0.5 - distance * scale).clamp(0.0, 1.0)
}

fn smoothstep(from: f32, to: f32, value: f32) -> f32 {
    let t = ((value - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Rounds to the nearest byte, limited to 0 to 255.
fn to_byte(value: f32) -> u8 {
    (value + 0.5) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::{HEIGHT, WIDTH};

    const DARK: [f32; WIDTH * HEIGHT] = [0.0; WIDTH * HEIGHT];
    /// Top left of the dots in the case, in units.
    const DOTS: (usize, usize) = (26, 50);

    fn look(color: ScreenColor, case: CaseStyle) -> Look {
        Look {
            color,
            case,
            ..Look::default()
        }
    }

    fn pixel(frame: &Frame, x: usize, y: usize) -> [u8; 4] {
        let i = (y * frame.width + x) * 4;
        frame.pixels[i..i + 4].try_into().unwrap()
    }

    /// Bounds (left, top, right, bottom) of pixels that differ.
    fn changed(a: &Frame, b: &Frame) -> Option<(usize, usize, usize, usize)> {
        let mut bounds = None;
        for y in 0..a.height {
            for x in 0..a.width {
                if pixel(a, x, y) != pixel(b, x, y) {
                    let (l, t, r, b) = bounds.unwrap_or((x, y, x, y));
                    bounds = Some((l.min(x), t.min(y), r.max(x), b.max(y)));
                }
            }
        }
        bounds
    }

    #[test]
    fn frame_size_follows_the_scale() {
        for (case, width, height) in [
            (CaseStyle::Cream, 580, 227),
            (CaseStyle::Dark, 580, 227),
            (CaseStyle::ScreenOnly, 560, 156),
        ] {
            for scale in [1, 2] {
                let mut renderer = Renderer::new(look(ScreenColor::Amber, case), scale as f32);
                let frame = renderer.render(&DARK, false);
                assert_eq!((frame.width, frame.height), (width * scale, height * scale));
                assert_eq!(frame.pixels.len(), frame.width * frame.height * 4);
            }
        }
    }

    #[test]
    fn corners_are_transparent_and_the_middle_is_solid() {
        for case in CaseStyle::ALL {
            for scale in [1.0, 1.5, 2.0] {
                let mut renderer = Renderer::new(look(ScreenColor::Amber, case), scale);
                let frame = renderer.render(&DARK, false);
                let (right, bottom) = (frame.width - 1, frame.height - 1);
                for (x, y) in [(0, 0), (right, 0), (0, bottom), (right, bottom)] {
                    assert_eq!(pixel(frame, x, y), [0; 4], "{case:?} at {scale}");
                }
                assert_eq!(pixel(frame, right / 2, bottom / 2)[3], 255);
                assert_eq!(pixel(frame, right / 2, 4)[3], 255);
            }
        }
    }

    #[test]
    fn pixels_are_premultiplied() {
        for case in CaseStyle::ALL {
            let mut renderer = Renderer::new(look(ScreenColor::Ice, case), 1.5);
            let frame = renderer.render(&[1.0; WIDTH * HEIGHT], true);
            for p in frame.pixels.as_chunks::<4>().0 {
                assert!(p[..3].iter().all(|&channel| channel <= p[3]), "{p:?}");
            }
        }
    }

    #[test]
    fn a_lit_dot_shows_its_color_as_bgra() {
        for (color, [r, g, b]) in [
            (ScreenColor::Amber, [255, 166, 43]),
            (ScreenColor::Green, [120, 255, 120]),
            (ScreenColor::Ice, [150, 225, 255]),
        ] {
            let mut levels = DARK;
            levels[15 * WIDTH + 80] = 1.0;
            let mut renderer = Renderer::new(look(color, CaseStyle::Cream), 1.0);
            let frame = renderer.render(&levels, false);
            let p = pixel(frame, DOTS.0 + 80 * 4 + 1, DOTS.1 + 15 * 4);
            for (actual, expected) in p.into_iter().zip([b, g, r, 255_u8]) {
                // Up to 12 brighter, because the light adds to the glass's own color.
                assert!(
                    (expected..=expected.saturating_add(12)).contains(&actual),
                    "{color:?}: {p:?}"
                );
            }
        }
    }

    #[test]
    fn unlit_dots_are_faintly_visible() {
        let mut renderer = Renderer::new(Look::default(), 1.0);
        let frame = renderer.render(&DARK, false);
        let (x, y) = (DOTS.0 + 80 * 4, DOTS.1 + 15 * 4);
        let (dot, gap) = (pixel(frame, x + 1, y)[2], pixel(frame, x + 3, y)[2]);
        assert!(dot > gap && dot < 50, "dot {dot}, gap {gap}");
    }

    #[test]
    fn the_glass_has_rounded_corners() {
        // The glass ends at 560, 180 units. This pixel, on the curve of its
        // corner, is mostly bezel; the glass beside it is nearly black.
        let mut renderer = Renderer::new(Look::default(), 2.0);
        let frame = renderer.render(&DARK, false);
        let (x, y) = (560 * 2 - 5, 180 * 2 - 5);
        assert!(pixel(frame, x, y)[2] > 0x10);
        assert!(pixel(frame, x - 8, y)[2] < 0x08);
    }

    #[test]
    fn a_dot_glows_two_units_past_its_edge() {
        let mut renderer = Renderer::new(Look::default(), 2.0);
        let before = renderer.render(&DARK, false).clone();
        let mut levels = DARK;
        levels[15 * WIDTH + 80] = 1.0;
        let after = renderer.render(&levels, false);
        let (x, y) = ((DOTS.0 + 80 * 4) * 2, (DOTS.1 + 15 * 4) * 2);
        let (left, top, right, bottom) = changed(&before, after).unwrap();
        assert!(left < x && left >= x - 4, "{left} from {x}");
        assert!(top < y && top >= y - 4);
        assert!(right > x + 5 && right <= x + 9);
        assert!(bottom > y + 5 && bottom <= y + 9);
    }

    #[test]
    fn redrawing_over_an_old_frame_matches_drawing_fresh() {
        let first: Vec<f32> = (0..WIDTH * HEIGHT)
            .map(|i| (i * 7 % 11) as f32 / 10.0)
            .collect();
        let mut second = first.clone();
        for (i, level) in second.iter_mut().enumerate() {
            if i % 5 == 0 {
                *level = (i * 3 % 7) as f32 / 6.0;
            }
        }
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for case in CaseStyle::ALL {
                let mut reused = Renderer::new(look(ScreenColor::Green, case), scale);
                reused.render(&first, true);
                let mut fresh = Renderer::new(look(ScreenColor::Green, case), scale);
                assert!(reused.render(&second, false) == fresh.render(&second, false));
            }
        }
    }

    #[test]
    fn the_key_light_changes_only_the_bottom_strip() {
        let mut renderer = Renderer::new(Look::default(), 1.0);
        let off = renderer.render(&DARK, false).clone();
        let on = renderer.render(&DARK, true);
        let (left, top, right, bottom) = changed(&off, on).unwrap();
        assert!(top > 196 && bottom < 222, "{top} to {bottom}");
        assert!(right - left <= 24);
        assert_eq!(pixel(on, (left + right) / 2, (top + bottom) / 2)[2], 255);
    }

    #[test]
    fn the_key_light_can_be_absent_or_switched_off() {
        let dark = Look {
            key_light: false,
            ..Look::default()
        };
        for look in [dark, look(ScreenColor::Amber, CaseStyle::ScreenOnly)] {
            let mut renderer = Renderer::new(look, 1.0);
            let off = renderer.render(&DARK, false).clone();
            assert!(renderer.render(&DARK, true) == &off);
        }
    }

    #[test]
    fn compact_is_small_and_keeps_dots_on_whole_pixels() {
        for (pixels, width, height) in [(1.0, 168, 64), (1.5, 252, 96), (2.0, 252, 96), (3.0, 420, 160)] {
            let scale = compact_scale(pixels);
            assert_eq!((scale * PITCH).fract(), 0.0);
            let look = Look { compact: true, ..Look::default() };
            let mut renderer = Renderer::new(look, scale);
            let frame = renderer.render(&[0.0; COMPACT_WIDTH * COMPACT_HEIGHT], true);
            assert_eq!((frame.width, frame.height), (width, height), "{pixels}");
        }
    }

    #[test]
    fn compact_redraws_cleanly_and_stays_inside_its_corners() {
        let first: Vec<f32> =
            (0..COMPACT_WIDTH * COMPACT_HEIGHT).map(|i| (i * 7 % 11) as f32 / 10.0).collect();
        let full = [1.0; COMPACT_WIDTH * COMPACT_HEIGHT];
        for case in CaseStyle::ALL {
            for scale in [0.5, 0.75, 1.25] {
                let look = Look { compact: true, ..look(ScreenColor::Green, case) };
                let mut reused = Renderer::new(look, scale);
                reused.render(&first, true);
                let mut fresh = Renderer::new(look, scale);
                let frame = fresh.render(&full, false);
                assert!(reused.render(&full, false) == frame);
                let (right, bottom) = (frame.width - 1, frame.height - 1);
                for (x, y) in [(0, 0), (right, 0), (0, bottom), (right, bottom)] {
                    assert_eq!(pixel(frame, x, y), [0; 4], "{case:?} at {scale}");
                }
                assert!(frame.pixels.as_chunks::<4>().0.iter().all(|p| p[..3].iter().all(|c| c <= &p[3])));
            }
        }
    }

    #[test]
    fn the_menu_icon_follows_the_look() {
        for color in ScreenColor::ALL {
            for case in CaseStyle::ALL {
                let icon = menu_icon(look(color, case), 2.0);
                assert_eq!((icon.width, icon.height), (36, 36));
                assert_eq!(pixel(&icon, 0, 0), [0; 4]);
                let [r, g, b] = color.rgb().map(to_byte);
                // The cursor covers whole pixels: 10 to 14 points across, 4.5 to 12.5 down.
                for (x, y) in [(20, 9), (27, 24)] {
                    assert_eq!(pixel(&icon, x, y), [b, g, r, 255], "{color:?} {case:?}");
                }
                assert_ne!(pixel(&icon, 19, 9), pixel(&icon, 20, 9));
            }
        }
    }

    #[test]
    fn dots_are_even_at_one_and_a_half_scale() {
        let mut renderer = Renderer::new(Look::default(), 1.5);
        let before = renderer.render(&DARK, false).clone();
        assert_eq!((before.width, before.height), (870, 341));
        let frame = renderer.render(&[0.5; WIDTH * HEIGHT], false);
        // Near the middle, where the glass effects barely vary from dot to dot.
        let y = 75 + 15 * 6;
        for x in 0..6 {
            let a = pixel(frame, 39 + 80 * 6 + x, y)[2];
            let b = pixel(frame, 39 + 81 * 6 + x, y)[2];
            assert!(a.abs_diff(b) <= 1);
        }
    }
}
