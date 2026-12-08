//! `--shot <file.png> <scene>`: the island of a demo scene rendered off screen (software rasterizer) into a PNG, the
//! way the C# `DemoTourTests` render theirs: 2× scale, backdrop #5B6B8C, the middle 640 DIP of the window.

use super::render::{error, render_to_bitmap, Rgba};
use super::stage::Stage;
use crate::app::args::AppArgs;
use crate::app::paths::AppPaths;
use crate::app::settings::{AppSettings, SettingsStore};
use crate::app::ui_thread::Poster;
use crate::demo;
use crate::features::{FeatureCtx, Registry};
use crate::island::layout::{WINDOW_H, WINDOW_W};
use std::path::Path;
use std::time::{Duration, Instant};

const BACKDROP: Rgba = (0x5B as f32 / 255.0, 0x6B as f32 / 255.0, 0x8C as f32 / 255.0, 1.0);
const SCALE: f64 = 2.0;
const SHOWN_W: f64 = 640.0;

/// Renders `scene`; returns the exit code.
pub fn run(path: &Path, scene: &str) -> i32 {
    match shot(path, scene) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("--shot {scene}: {e}");
            1
        }
    }
}

fn shot(path: &Path, scene: &str) -> windows::core::Result<()> {
    let dir = std::env::temp_dir().join(format!("DynamicIsland-shot-{}", std::process::id()));
    let paths = AppPaths::new(Some(&dir), Some(&dir.join("claude.json")), Some(&dir.join("codex")));
    let mut settings = AppSettings::default();
    demo::prepare_settings(scene, &mut settings);
    let args = AppArgs { shot: Some((path.to_path_buf(), scene.to_string())), ..Default::default() };
    let (poster, _jobs) = Poster::channel();
    let ctx = FeatureCtx::new(paths, args, settings.clone(), SettingsStore::new(dir.join("settings.json")), poster);
    let mut reg = Registry::new(&ctx);
    demo::feed(&mut reg, &ctx, scene);

    // the first layout snaps; then let springs, the content swap and the fades finish
    let mut stage = Stage::new(false);
    stage.set_idle_style(settings.idle_style);
    let mut now = Instant::now();
    stage.sync(&mut reg, &ctx, false, now);
    ctx.set_visual(stage.visual());
    for _ in 0..600 {
        now += Duration::from_millis(16);
        if !stage.step(1.0 / 60.0, now) {
            break;
        }
    }

    let (w, h) = ((WINDOW_W * SCALE).round() as u32, (WINDOW_H * SCALE).round() as u32);
    let pixels = render_to_bitmap(w, h, SCALE, |p| p.frame(BACKDROP, 0.7, |d| stage.paint(d, &mut reg, now)))?;
    let (x0, cw) = (((WINDOW_W - SHOWN_W) / 2.0 * SCALE) as usize, (SHOWN_W * SCALE) as usize);
    let cropped: Vec<u8> = pixels.chunks_exact(w as usize * 4).flat_map(|row| row[x0 * 4..(x0 + cw) * 4].iter().copied()).collect();
    std::fs::write(path, png(cw as u32, h, &cropped)).map_err(|e| error(e.to_string()))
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
    fn png_has_the_signature_and_valid_crcs() {
        assert_eq!(crc32(&[b"IEND"]), 0xAE42_6082); // the well-known IEND CRC
        let p = png(2, 1, &[255, 0, 0, 255, 0, 255, 0, 255]);
        assert!(p.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(p.ends_with(&[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82]));
    }
}
