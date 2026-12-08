//! `--shot <file.png> <scene>`: the island of a demo scene rendered off screen (software rasterizer) into a PNG.

use super::render::{error, render_to_bitmap, Rgba};
use super::window::{paint, PAGE_CHROME};
use crate::app::args::AppArgs;
use crate::app::paths::AppPaths;
use crate::app::settings::{AppSettings, SettingsStore};
use crate::app::ui_thread::Poster;
use crate::demo;
use crate::features::{FeatureCtx, Registry};
use crate::island::layout::{WINDOW_H, WINDOW_W};
use crate::island::presenter::{compute, PresenterInput};
use std::path::Path;

const BACKDROP: Rgba = (0.75, 0.78, 0.82, 1.0);
const SCALE: f64 = 1.5;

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
    reg.demo(&ctx, scene);

    let (primary, secondary, peek, page) = {
        let mut hub = ctx.hub();
        (hub.primary(), hub.secondary(), hub.current_peek().cloned(), hub.take_requested_page())
    };
    let tabs: Vec<_> = reg.tabs().into_iter().map(|t| t.0).collect();
    let page_kind = page.or(primary).filter(|k| tabs.contains(k)).or(tabs.first().copied());
    let input = PresenterInput {
        primary,
        secondary,
        peek: peek.as_ref().map(|p| p.kind),
        hovering: page.is_some(),
        requested_page: page_kind,
        idle_style: settings.idle_style,
        compact_content_w: primary.and_then(|k| reg.get(k)).map_or(140.0, |f| f.compact_width()),
        expanded_page_h: PAGE_CHROME + page_kind.and_then(|k| reg.get(k)).map_or(0.0, |f| f.page_height()),
        ..Default::default()
    };
    let visual = compute(&input);
    ctx.set_visual(visual);

    let (w, h) = ((WINDOW_W * SCALE).ceil() as u32, (WINDOW_H * SCALE).ceil() as u32);
    let pixels = render_to_bitmap(w, h, SCALE, |p| {
        p.frame(BACKDROP, 0.7, |d| {
            paint(d, visual.size, &visual, 1.0, peek.as_ref(), &mut reg);
        })
    })?;
    std::fs::write(path, png(w, h, &pixels)).map_err(|e| error(e.to_string()))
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
