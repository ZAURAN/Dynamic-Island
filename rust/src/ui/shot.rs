//! `--shot <file.png> <scene>`: the island of a demo scene rendered off screen (software rasterizer) into a PNG, the
//! way the C# `DemoTourTests` render theirs: 2× scale, backdrop #5B6B8C, the middle 640 DIP of the window.
//! `<scene>@<k>` renders at island size `k` (`islandScale`); `<scene>~<ms>,<ms>,…` settles the scene, opens the
//! panel the way a hover does and renders those moments of the transition, stacked top to bottom; `notch:<scene>` is
//! the same in the «монобровь» shape. `tour` and
//! `shape-tour` render every step, settled, stacked the same way.

use super::render::{error, render_to_bitmap, Rgba};
use super::stage::Stage;
use crate::app::args::AppArgs;
use crate::app::paths::AppPaths;
use crate::app::settings::{AppSettings, IslandShape, SettingsStore};
use crate::app::ui_thread::Poster;
use crate::demo;
use crate::features::{FeatureCtx, Registry};
use crate::island::layout;
use crate::island::Kind;
use std::path::Path;
use std::time::{Duration, Instant};

const BACKDROP: Rgba = (0x5B as f32 / 255.0, 0x6B as f32 / 255.0, 0x8C as f32 / 255.0, 1.0);
const SCALE: f64 = 2.0;
const SHOWN_W: f64 = 640.0;

/// Renders `scene`; returns the exit code. A relative `path` is taken from the current folder, missing folders are
/// created.
pub fn run(path: &Path, scene: &str) -> i32 {
    let path = match std::path::absolute(path) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("--shot {}: {e}", path.display());
            return 1;
        }
    };
    if let Some(dir) = path.parent() {
        _ = std::fs::create_dir_all(dir);
    }
    let path = path.as_path();
    if let Some(code) = crate::settings_ui::shot(path, scene) {
        return code;
    }
    match shot(path, scene) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("--shot {scene}: {e}");
            1
        }
    }
}

/// `scene[@k][~ms,…]` → (scene, island scale, moments of the opening).
fn parse(spec: &str) -> (&str, f64, Vec<u32>) {
    let (rest, times) = spec.split_once('~').unwrap_or((spec, ""));
    let (scene, k) = rest.split_once('@').unwrap_or((rest, "1"));
    let times = times.split(',').filter_map(|t| t.trim().parse().ok()).collect();
    (scene, layout::clamp_scale(k.parse().unwrap_or(1.0)), times)
}

fn shot(path: &Path, spec: &str) -> windows::core::Result<()> {
    let (shape, spec) = match spec.strip_prefix("notch:") {
        Some(rest) => (IslandShape::Notch, rest),
        None => (IslandShape::Island, spec),
    };
    let (scene, k, times) = parse(spec);
    let dir = std::env::temp_dir().join(format!("DynamicIsland-shot-{}", std::process::id()));
    let paths = AppPaths::new(Some(&dir), Some(&dir.join("claude.json")), Some(&dir.join("codex")));
    let mut settings = AppSettings::default();
    demo::prepare_settings(scene, &mut settings);
    settings.island_shape = shape;
    let args = AppArgs { shot: Some((path.to_path_buf(), scene.to_string())), ..Default::default() };
    let (poster, _jobs) = Poster::channel();
    let ctx = FeatureCtx::new(paths, args, settings.clone(), SettingsStore::new(dir.join("settings.json")), poster);
    let mut reg = Registry::new(&ctx);
    demo::still(&mut reg, &ctx, scene);

    // the first layout snaps; then let springs, the content swap and the fades finish
    let mut stage = Stage::new(false);
    stage.set_idle_style(settings.idle_style);
    stage.set_scale(k);
    stage.set_shape(shape);
    let mut now = Instant::now();
    stage.sync(&mut reg, &ctx, false, now);
    ctx.set_visual(stage.visual());
    // at least `min` frames: features and the peek queue run on the same clock (a peek waits 0.8 s after the last one).
    // A peek with a duration started on the real clock, which this one has long passed: `queue` false keeps it.
    let settle = |stage: &mut Stage, reg: &mut Registry, now: &mut Instant, min: usize, queue: bool| {
        for i in 0..600 {
            *now += Duration::from_millis(16);
            for f in reg.active() {
                f.tick(*now);
            }
            if queue {
                ctx.hub().tick(*now);
            }
            stage.sync(reg, &ctx, false, *now);
            if !stage.step(1.0 / 60.0, *now) && i >= min {
                break;
            }
        }
    };
    settle(&mut stage, &mut reg, &mut now, 0, true);

    // the window at island size k: a unit is k DIP, SCALE px per DIP; the crop is 640 DIP, wider for a large island
    let (ww, wh) = layout::window(k);
    let (w, h) = ((ww * SCALE).round() as u32, (wh * SCALE).round() as u32);
    let shown = SHOWN_W * k.max(1.0);
    let (x0, cw) = (((ww - shown) / 2.0 * SCALE).max(0.0) as usize, ((shown * SCALE) as usize).min(w as usize));
    let render = |stage: &mut Stage, reg: &mut Registry, now: Instant| -> windows::core::Result<Vec<u8>> {
        let pixels = render_to_bitmap(w, h, SCALE * k, |p| p.frame(BACKDROP, 0.7, |d| stage.paint(d, reg, now)))?;
        Ok(pixels.chunks_exact(w as usize * 4).flat_map(|row| row[x0 * 4..(x0 + cw) * 4].iter().copied()).collect())
    };
    let stacked = |frames: Vec<Vec<u8>>| std::fs::write(path, stack(&frames, cw, h as usize)).map_err(|e| error(e.to_string()));
    if matches!(scene, "tour" | "shape-tour") {
        let steps = if scene == "tour" { demo::tour_steps().len() } else { demo::SHAPE_STEPS };
        let mut frames = Vec::new();
        for i in 0..steps {
            if scene == "tour" {
                let step = demo::tour_steps()[i];
                demo::reset(&mut reg, &ctx);
                stage.set_idle_style(demo::idle_style(step));
                stage.sync(&mut reg, &ctx, false, now);
                demo::still(&mut reg, &ctx, step);
            } else {
                demo::shape_step(&mut reg, &ctx, i);
                if i == 5 {
                    stage.sync(&mut reg, &ctx, false, now);
                    demo::track_peek(&ctx);
                }
            }
            stage.sync(&mut reg, &ctx, false, now);
            ctx.set_visual(stage.visual());
            settle(&mut stage, &mut reg, &mut now, 90, scene == "tour" || i != 2);
            frames.push(render(&mut stage, &mut reg, now)?);
        }
        return stacked(frames);
    }
    if times.is_empty() {
        let image = render(&mut stage, &mut reg, now)?;
        return std::fs::write(path, png(cw as u32, h, &image)).map_err(|e| error(e.to_string()));
    }

    // the opening, frame by frame at 60 Hz
    let kind = stage.visual().content.unwrap_or(Kind::Media);
    stage.expand_to(kind, now);
    stage.recompute(&mut reg, &ctx, false, now);
    let (mut frames, mut at) = (Vec::new(), 0u32);
    for t in times {
        while at + 16 <= t {
            at += 16;
            now += Duration::from_millis(16);
            stage.step(0.016, now);
        }
        frames.push(render(&mut stage, &mut reg, now)?);
    }
    stacked(frames)
}

/// Frames of `cw`×`h` stacked top to bottom into a PNG, each cut below the lowest island pixel of any frame, a dark
/// line between.
fn stack(frames: &[Vec<u8>], cw: usize, h: usize) -> Vec<u8> {
    let row = cw * 4;
    let bottom = frames.iter().flat_map(|f| f.chunks_exact(row).enumerate().filter(|(_, r)| r.chunks_exact(4).any(|p| p[0] != r[0] || p[1] != r[1] || p[2] != r[2])).map(|(y, _)| y)).max().unwrap_or(0);
    let rows = (bottom + 16).min(h);
    let mut strip = Vec::new();
    for f in frames {
        strip.extend_from_slice(&f[..rows * row]);
        strip.extend(std::iter::repeat_n([0x20, 0x20, 0x20, 0xFF], cw * 4).flatten());
    }
    png(cw as u32, (strip.len() / row) as u32, &strip)
}

fn crc32(chunks: &[&[u8]]) -> u32 {
    let mut table = [0u32; 256];
    for (i, t) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *t = c;
    }
    let mut c = !0u32;
    for b in chunks.iter().flat_map(|s| s.iter()) {
        c = table[((c ^ *b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    !c
}

/// An uncompressed (stored-deflate) RGBA PNG from top-down, opaque BGRA pixels.
pub fn png(w: u32, h: u32, bgra: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity((w * h * 4 + h) as usize);
    for row in bgra.chunks_exact(w as usize * 4) {
        raw.push(0); // filter: none
        for p in row.chunks_exact(4) {
            raw.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (i, block) in blocks.iter().enumerate() {
        let len = block.len() as u16;
        z.push((i + 1 == blocks.len()) as u8);
        z.extend_from_slice(&len.to_le_bytes());
        z.extend_from_slice(&(!len).to_le_bytes());
        z.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for byte in &raw {
        a = (a + *byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());

    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |kind: &[u8], data: &[u8]| {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        out.extend_from_slice(&crc32(&[kind, data]).to_be_bytes());
    };
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(b"IHDR", &ihdr);
    chunk(b"IDAT", &z);
    chunk(b"IEND", &[]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_spec_takes_a_scale_and_moments() {
        assert_eq!(parse("media"), ("media", 1.0, vec![]));
        assert_eq!(parse("media-expanded@1.2"), ("media-expanded", 1.2, vec![]));
        assert_eq!(parse("media@0.85~0,50,100"), ("media", 0.85, vec![0, 50, 100]));
        assert_eq!(parse("media@9"), ("media", 1.4, vec![]));
    }

    #[test]
    fn a_shot_into_a_missing_folder_creates_it() {
        let dir = std::env::temp_dir().join(format!("di-shot-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("new").join("idle.png");
        assert_eq!(run(&file, "idle"), 0);
        assert!(std::fs::read(&file).unwrap().starts_with(b"\x89PNG"));
        _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn png_has_the_signature_and_valid_crcs() {
        assert_eq!(crc32(&[b"IEND"]), 0xAE42_6082); // the well-known IEND CRC
        let p = png(2, 1, &[255, 0, 0, 255, 0, 255, 0, 255]);
        assert!(p.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(p.ends_with(&[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82]));
    }
}
