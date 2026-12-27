//! Writes sample images of the display to target/preview and times `render`.
//!
//! Run with `cargo run --release -p tm80-core --example preview`.

use std::hint::black_box;
use std::path::Path;
use std::time::Instant;
use std::{fs, io};

use tm80_core::engine::Snapshot;
use tm80_core::render::{CaseStyle, Frame, Look, Renderer, ScreenColor, compact_scale, menu_icon};
use tm80_core::screen::{HEIGHT, ScreenMode, WIDTH, compose, compose_compact};
use tm80_core::tracker::TrackedWord;
use tm80_core::words::Verdict::{Correct, Misspelled};

fn main() -> io::Result<()> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/preview");
    fs::create_dir_all(&folder)?;
    let folder = folder.canonicalize()?;

    let typing = live(
        &[("the", false), ("quick", false), ("brown", false)],
        "fox",
        72,
        96,
    );
    let misspelled = live(
        &[("please", false), ("recieve", true), ("my", false)],
        "gift",
        58,
        92,
    );
    let after_misspelled = live(&[("please", false), ("recieve", true)], "my", 58, 92);
    let perfect = live(
        &[("a", false), ("full", false), ("speed", false)],
        "burst",
        118,
        100,
    );
    let idle = ScreenMode::Live(Snapshot {
        words: vec![],
        word_open: false,
        wpm: Some(72),
        accuracy: Some(96),
        idle: true,
    });

    let look = |color, case| Look {
        color,
        case,
        ..Look::default()
    };
    let cream = look(ScreenColor::Amber, CaseStyle::Cream);
    for (name, look, mode, key_light, scale) in [
        ("amber-cream", cream, &typing, true, 2.0),
        (
            "green-dark",
            look(ScreenColor::Green, CaseStyle::Dark),
            &typing,
            true,
            2.0,
        ),
        (
            "ice-screen-only",
            look(ScreenColor::Ice, CaseStyle::ScreenOnly),
            &typing,
            false,
            2.0,
        ),
        ("misspelled", cream, &misspelled, false, 2.0),
        ("perfect", cream, &perfect, false, 2.0),
        ("idle", cream, &idle, false, 2.0),
        ("no-signal", cream, &ScreenMode::NoSignal, false, 2.0),
        ("scale-1", cream, &typing, true, 1.0),
        ("scale-1.5", cream, &misspelled, true, 1.5),
    ] {
        let mut renderer = Renderer::new(look, scale);
        let frame = renderer.render(&compose(mode, true), key_light);
        let path = folder.join(format!("{name}.png"));
        fs::write(&path, png(frame))?;
        println!("{} ({} x {})", path.display(), frame.width, frame.height);
    }

    let dark = look(ScreenColor::Green, CaseStyle::Dark);
    let bare = look(ScreenColor::Ice, CaseStyle::ScreenOnly);
    for (name, look, mode, pixels) in [
        ("compact", cream, &typing, 2.0),
        ("compact-dark", dark, &perfect, 2.0),
        ("compact-screen-only", bare, &typing, 2.0),
        ("compact-misspelled", cream, &after_misspelled, 2.0),
        ("compact-idle", cream, &idle, 2.0),
        ("compact-no-signal", cream, &ScreenMode::NoSignal, 2.0),
        ("compact-scale-1", cream, &typing, 1.0),
    ] {
        let mut renderer = Renderer::new(Look { compact: true, ..look }, compact_scale(pixels));
        let frame = renderer.render(&compose_compact(mode, true), false);
        let path = folder.join(format!("{name}.png"));
        fs::write(&path, png(frame))?;
        println!("{} ({} x {})", path.display(), frame.width, frame.height);
    }

    for (name, look) in [("icon", cream), ("icon-dark", dark), ("icon-screen-only", bare)] {
        let path = folder.join(format!("{name}.png"));
        fs::write(&path, png(&menu_icon(look, 2.0)))?;
        println!("{}", path.display());
    }

    let mut renderer = Renderer::new(cream, 2.0);
    let bright = [1.0; WIDTH * HEIGHT];
    let dim = [0.5; WIDTH * HEIGHT];
    time("every dot changing", &mut renderer, [&bright, &dim]);
    time(
        "cursor blinking",
        &mut renderer,
        [&compose(&typing, true), &compose(&typing, false)],
    );
    time("nothing changing", &mut renderer, [&bright, &bright]);
    Ok(())
}

fn live(finished: &[(&str, bool)], open: &str, wpm: u32, accuracy: u32) -> ScreenMode {
    let mut words: Vec<TrackedWord> = finished
        .iter()
        .map(|&(text, wrong)| TrackedWord {
            text: text.into(),
            verdict: Some(if wrong { Misspelled } else { Correct }),
        })
        .collect();
    words.push(TrackedWord {
        text: open.into(),
        verdict: None,
    });
    let (wpm, accuracy) = (Some(wpm), Some(accuracy));
    ScreenMode::Live(Snapshot {
        words,
        word_open: true,
        wpm,
        accuracy,
        idle: false,
    })
}

/// Prints the average time to render frames that alternate between two states.
fn time(name: &str, renderer: &mut Renderer, frames: [&[f32]; 2]) {
    const ROUNDS: u32 = 300;
    renderer.render(frames[1], false);
    let start = Instant::now();
    for _ in 0..ROUNDS {
        black_box(renderer.render(frames[0], true));
        black_box(renderer.render(frames[1], false));
    }
    println!(
        "render at scale 2, {name}: {:.3?}",
        start.elapsed() / (ROUNDS * 2)
    );
}

/// An uncompressed PNG.
fn png(frame: &Frame) -> Vec<u8> {
    let mut rows = Vec::with_capacity((frame.width * 4 + 1) * frame.height);
    for row in frame.pixels.chunks_exact(frame.width * 4) {
        rows.push(0);
        for &[b, g, r, a] in row.as_chunks().0 {
            // PNG colors are not premultiplied.
            let full = |c: u8| (u32::from(c) * 255 / u32::from(a.max(1))) as u8;
            rows.extend([full(r), full(g), full(b), a]);
        }
    }

    let mut zlib = vec![0x78, 0x01];
    let blocks = rows.chunks(65_535);
    let last = blocks.len() - 1;
    for (i, block) in blocks.enumerate() {
        let size = block.len() as u16;
        zlib.push(u8::from(i == last));
        zlib.extend(size.to_le_bytes());
        zlib.extend((!size).to_le_bytes());
        zlib.extend(block);
    }
    let (mut a, mut b) = (1_u32, 0_u32);
    for &byte in &rows {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    zlib.extend((b << 16 | a).to_be_bytes());

    let mut header = Vec::new();
    header.extend((frame.width as u32).to_be_bytes());
    header.extend((frame.height as u32).to_be_bytes());
    header.extend([8, 6, 0, 0, 0]);

    let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, data) in [(b"IHDR", &header), (b"IDAT", &zlib), (b"IEND", &Vec::new())] {
        file.extend((data.len() as u32).to_be_bytes());
        let start = file.len();
        file.extend(kind);
        file.extend(data);
        let check = crc(&file[start..]);
        file.extend(check.to_be_bytes());
    }
    file
}

fn crc(data: &[u8]) -> u32 {
    !data.iter().fold(!0, |crc, &byte| {
        (0..8).fold(crc ^ u32::from(byte), |crc, _| {
            if crc & 1 == 1 {
                crc >> 1 ^ 0xEDB8_8320
            } else {
                crc >> 1
            }
        })
    })
}
