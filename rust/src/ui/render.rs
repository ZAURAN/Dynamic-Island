//! D3D11 + DXGI swap chain + DirectComposition + Direct2D + DirectWrite. `Gfx` owns the device for a window;
//! `Draw` is what features paint with; `render_to_bitmap` paints off screen for `--shot`.

use std::cell::RefCell;
use std::mem::ManuallyDrop;
use std::time::Instant;
use windows::core::{w, Interface, Result, PCWSTR};
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows_numerics::{Matrix3x2, Vector2};

const FORMAT: DXGI_FORMAT = DXGI_FORMAT_B8G8R8A8_UNORM;
const IMAGE_CACHE: usize = 32;

pub type Rgba = (f32, f32, f32, f32);

fn color(c: Rgba, alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c.0, g: c.1, b: c.2, a: c.3 * alpha }
}

fn pt(p: (f64, f64)) -> Vector2 {
    Vector2 { X: p.0 as f32, Y: p.1 as f32 }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    fn d2d(self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x as f32, top: self.y as f32, right: (self.x + self.w) as f32, bottom: (self.y + self.h) as f32 }
    }

    pub fn contains(self, x: f64, y: f64) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }

    pub fn contains_pt(self, p: Point) -> bool {
        self.contains(p.x, p.y)
    }

    pub fn right(self) -> f64 {
        self.x + self.w
    }

    pub fn bottom(self) -> f64 {
        self.y + self.h
    }

    pub fn cy(self) -> f64 {
        self.y + self.h / 2.0
    }
}

/// Text styles: Segoe UI Variable, one line with an ellipsis unless noted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Font {
    /// Display 15 semibold.
    PeekTitle,
    /// Text 13.
    PeekSub,
    /// Display 17 semibold.
    Title,
    /// Text 13.
    Body,
    /// Text 12.
    Chip,
    /// Text 11.
    Caption,
    /// Text 11, right-aligned.
    CaptionRight,
    /// Text 14 semibold.
    Project,
    /// Text 12.
    Small,
    /// Text 12, wraps, top-aligned.
    Wrapped,
    /// Cascadia Mono 13 bold.
    Mono,
}

struct Fonts {
    dwrite: IDWriteFactory,
    formats: Vec<IDWriteTextFormat>,
    icons: RefCell<Vec<(u32, IDWriteTextFormat)>>,
}

impl Fonts {
    fn new() -> Result<Self> {
        unsafe {
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let text = |family: PCWSTR, weight, size: f32, right: bool| -> Result<IDWriteTextFormat> {
                let f = dwrite.CreateTextFormat(family, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("ru-ru"))?;
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                if right {
                    f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)?;
                }
                let sign = dwrite.CreateEllipsisTrimmingSign(&f)?;
                f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &sign)?;
                Ok(f)
            };
            let (display, body) = (w!("Segoe UI Variable Display"), w!("Segoe UI Variable Text"));
            let wrapped = text(body, DWRITE_FONT_WEIGHT_NORMAL, 12.0, false)?;
            wrapped.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            wrapped.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
            // same order as `Font`
            let formats = vec![
                text(display, DWRITE_FONT_WEIGHT_SEMI_BOLD, 15.0, false)?,
                text(body, DWRITE_FONT_WEIGHT_NORMAL, 13.0, false)?,
                text(display, DWRITE_FONT_WEIGHT_SEMI_BOLD, 17.0, false)?,
                text(body, DWRITE_FONT_WEIGHT_NORMAL, 13.0, false)?,
                text(body, DWRITE_FONT_WEIGHT_NORMAL, 12.0, false)?,
                text(body, DWRITE_FONT_WEIGHT_NORMAL, 11.0, false)?,
                text(body, DWRITE_FONT_WEIGHT_NORMAL, 11.0, true)?,
                text(body, DWRITE_FONT_WEIGHT_SEMI_BOLD, 14.0, false)?,
                text(body, DWRITE_FONT_WEIGHT_NORMAL, 12.0, false)?,
                wrapped,
                text(w!("Cascadia Mono"), DWRITE_FONT_WEIGHT_BOLD, 13.0, false)?,
            ];
            Ok(Self { dwrite, formats, icons: RefCell::new(Vec::new()) })
        }
    }

    fn format(&self, font: Font) -> &IDWriteTextFormat {
        &self.formats[font as usize]
    }

    /// Segoe Fluent Icons at `size`, centered; one format per size, made on first use.
    fn icon(&self, size: f64) -> Option<IDWriteTextFormat> {
        let key = (size * 4.0).round() as u32;
        if let Some((_, f)) = self.icons.borrow().iter().find(|(k, _)| *k == key) {
            return Some(f.clone());
        }
        let f = unsafe {
            let f = self.dwrite.CreateTextFormat(w!("Segoe Fluent Icons"), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size as f32, w!("ru-ru")).ok()?;
            f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER).ok()?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER).ok()?;
            f
        };
        self.icons.borrow_mut().push((key, f.clone()));
        Some(f)
    }

    fn width(&self, s: &str, format: &IDWriteTextFormat) -> f64 {
        let text: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let Ok(layout) = self.dwrite.CreateTextLayout(&text, format, 1000.0, 100.0) else { return 0.0 };
            let mut m = DWRITE_TEXT_METRICS::default();
            _ = layout.GetMetrics(&mut m);
            m.widthIncludingTrailingWhitespace as f64
        }
    }
}

/// Device-bound drawing resources; one per window (and one per off-screen shot).
pub struct Painter {
    factory: ID2D1Factory1,
    dc: ID2D1DeviceContext,
    brush: ID2D1SolidColorBrush,
    fonts: Fonts,
    images: RefCell<Vec<(u64, ID2D1Bitmap1)>>,
    round_caps: ID2D1StrokeStyle,
}

impl Painter {
    fn new(device: &ID3D11Device) -> Result<Self> {
        unsafe {
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dc = factory.CreateDevice(&device.cast::<IDXGIDevice>()?)?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = dc.CreateSolidColorBrush(&color((1.0, 1.0, 1.0, 1.0), 1.0), None)?;
            let round_caps = factory.cast::<ID2D1Factory>()?.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 1.0,
                    dashStyle: D2D1_DASH_STYLE_SOLID,
                    dashOffset: 0.0,
                },
                None,
            )?;
            Ok(Self { factory, dc, brush, fonts: Fonts::new()?, images: RefCell::new(Vec::new()), round_caps })
        }
    }

    fn bind(&self, surface: &IDXGISurface, scale: f64) -> Result<()> {
        let dpi = (96.0 * scale) as f32;
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: FORMAT, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: dpi,
            dpiY: dpi,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            colorContext: ManuallyDrop::new(None),
        };
        unsafe {
            let bitmap = self.dc.CreateBitmapFromDxgiSurface(surface, Some(&props))?;
            self.dc.SetTarget(&bitmap);
            self.dc.SetDpi(dpi, dpi);
            self.dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        Ok(())
    }

    /// One frame: clears to `clear` and hands a `Draw` (origin at the window's top-left) to `paint`.
    pub fn frame(&self, clear: Rgba, clock: f64, paint: impl FnOnce(&mut Draw)) -> Result<()> {
        unsafe {
            self.dc.BeginDraw();
            self.dc.SetTransform(&Matrix3x2::identity());
            self.dc.Clear(Some(&color(clear, 1.0)));
        }
        let mut d = Draw { p: self, alpha: 1.0, clock, now: Instant::now(), now_ms: crate::agents::server::now_ms(), origin: (0.0, 0.0) };
        paint(&mut d);
        unsafe { self.dc.EndDraw(None, None) }
    }
}

/// What features paint with. Coordinates in DIP relative to `origin`; every color is multiplied by `alpha`.
pub struct Draw<'a> {
    p: &'a Painter,
    /// Content fade (0..1), applied to everything drawn.
    pub alpha: f32,
    /// Seconds since the island started: drives looping motion (glyph turns, pulses).
    pub clock: f64,
    pub now: Instant,
    /// Unix milliseconds, for elapsed-time labels.
    pub now_ms: i64,
    origin: (f64, f64),
}

impl Draw<'_> {
    fn brush(&self, c: Rgba) -> &ID2D1SolidColorBrush {
        unsafe { self.p.brush.SetColor(&color(c, self.alpha)) };
        &self.p.brush
    }

    /// Moves the origin to absolute `(x, y)` (the window does this before each area).
    pub fn set_origin(&mut self, x: f64, y: f64) {
        self.origin = (x, y);
        unsafe { self.p.dc.SetTransform(&Matrix3x2::translation(x as f32, y as f32)) };
    }

    pub fn origin(&self) -> (f64, f64) {
        self.origin
    }

    /// Draws `f` clipped to `r`.
    pub fn clip(&mut self, r: Rect, f: impl FnOnce(&mut Self)) {
        unsafe { self.p.dc.PushAxisAlignedClip(&r.d2d(), D2D1_ANTIALIAS_MODE_ALIASED) };
        f(self);
        unsafe { self.p.dc.PopAxisAlignedClip() };
    }

    pub fn text(&self, s: &str, font: Font, r: Rect, c: Rgba) {
        let utf16: Vec<u16> = s.encode_utf16().collect();
        unsafe { self.p.dc.DrawText(&utf16, self.p.fonts.format(font), &r.d2d(), self.brush(c), D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL) };
    }

    pub fn text_width(&self, s: &str, font: Font) -> f64 {
        self.p.fonts.width(s, self.p.fonts.format(font))
    }

    /// A Segoe Fluent Icons glyph (`"\u{E768}"`) of `size` DIP centered in `r`.
    pub fn icon(&self, glyph: &str, size: f64, r: Rect, c: Rgba) {
        let Some(format) = self.p.fonts.icon(size) else { return };
        let utf16: Vec<u16> = glyph.encode_utf16().collect();
        unsafe { self.p.dc.DrawText(&utf16, &format, &r.d2d(), self.brush(c), D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL) };
    }

    pub fn round(&self, r: Rect, radius: f64, c: Rgba) {
        let rr = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius as f32, radiusY: radius as f32 };
        unsafe { self.p.dc.FillRoundedRectangle(&rr, self.brush(c)) };
    }

    pub fn stroke_round(&self, r: Rect, radius: f64, width: f64, c: Rgba) {
        let rr = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius as f32, radiusY: radius as f32 };
        unsafe { self.p.dc.DrawRoundedRectangle(&rr, self.brush(c), width as f32, None) };
    }

    pub fn line(&self, a: (f64, f64), b: (f64, f64), width: f64, c: Rgba) {
        unsafe { self.p.dc.DrawLine(pt(a), pt(b), self.brush(c), width as f32, &self.p.round_caps) };
    }

    /// Fills an absolute `M L C Z` path drawn on a 24×24 grid, centered on `at`, scaled to `size`, turned by `angle` degrees.
    pub fn path(&self, d: &str, at: (f64, f64), size: f64, angle: f64, c: Rgba) {
        let (sin, cos) = angle.to_radians().sin_cos();
        let k = size / 24.0;
        let map = |x: f64, y: f64| {
            let (dx, dy) = ((x - 12.0) * k, (y - 12.0) * k);
            pt((at.0 + dx * cos - dy * sin, at.1 + dx * sin + dy * cos))
        };
        let build = || -> Result<ID2D1PathGeometry1> {
            unsafe {
                let g = self.p.factory.CreatePathGeometry()?;
                let sink = g.Open()?;
                sink.SetFillMode(D2D1_FILL_MODE_WINDING);
                let mut it = d.split_whitespace();
                while let Some(cmd) = it.next() {
                    let mut p = || {
                        let x = it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
                        let y = it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
                        map(x, y)
                    };
                    match cmd {
                        "M" => sink.BeginFigure(p(), D2D1_FIGURE_BEGIN_FILLED),
                        "L" => sink.AddLine(p()),
                        "C" => {
                            let (point1, point2, point3) = (p(), p(), p());
                            sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1, point2, point3 });
                        }
                        _ => sink.EndFigure(D2D1_FIGURE_END_CLOSED),
                    }
                }
                sink.Close()?;
                Ok(g)
            }
        };
        if let Ok(g) = build() {
            unsafe { self.p.dc.FillGeometry(&g, self.brush(c), None) };
        }
    }

    /// Fills a figure built from absolute lines and elliptic arcs (the island outline).
    pub fn fill_figure(&self, start: (f64, f64), segs: &[crate::island::shape::Seg], c: Rgba) {
        use crate::island::shape::Seg;
        let build = || -> Result<ID2D1PathGeometry1> {
            unsafe {
                let g = self.p.factory.CreatePathGeometry()?;
                let sink = g.Open()?;
                sink.SetFillMode(D2D1_FILL_MODE_WINDING);
                sink.BeginFigure(pt(start), D2D1_FIGURE_BEGIN_FILLED);
                for seg in segs {
                    match *seg {
                        Seg::Line(to) => sink.AddLine(pt(to)),
                        Seg::Arc { to, rx, ry, clockwise } => sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: pt(to),
                            size: D2D_SIZE_F { width: rx as f32, height: ry as f32 },
                            rotationAngle: 0.0,
                            sweepDirection: if clockwise { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        }),
                    }
                }
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                Ok(g)
            }
        };
        if let Ok(g) = build() {
            unsafe { self.p.dc.FillGeometry(&g, self.brush(c), None) };
        }
    }

    fn bitmap(&self, id: u64, bgra: &[u8], w: u32, h: u32) -> Result<ID2D1Bitmap1> {
        if let Some((_, b)) = self.p.images.borrow().iter().find(|(i, _)| *i == id) {
            return Ok(b.clone());
        }
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: FORMAT, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            colorContext: ManuallyDrop::new(None),
        };
        let bitmap = unsafe { self.p.dc.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(bgra.as_ptr() as _), w * 4, &props)? };
        let mut cache = self.p.images.borrow_mut();
        if cache.len() >= IMAGE_CACHE {
            cache.remove(0);
        }
        cache.push((id, bitmap.clone()));
        Ok(bitmap)
    }

    /// A premultiplied BGRA image, center-cropped to a square and scaled into `r` with rounded corners.
    /// `id` names the pixels: the same id reuses the uploaded bitmap.
    pub fn image(&self, id: u64, bgra: &[u8], w: u32, h: u32, r: Rect, radius: f64) {
        if w == 0 || h == 0 || bgra.len() < (w * h * 4) as usize {
            return;
        }
        let Ok(bitmap) = self.bitmap(id, bgra, w, h) else { return };
        let side = w.min(h) as f64;
        let k = r.w / side;
        let (crop_x, crop_y) = ((w as f64 - side) / 2.0, (h as f64 - side) / 2.0);
        unsafe {
            let Ok(brush) = self.p.dc.CreateBitmapBrush(&bitmap, None, None) else { return };
            brush.SetOpacity(self.alpha);
            brush.SetTransform(&Matrix3x2 { M11: k as f32, M12: 0.0, M21: 0.0, M22: k as f32, M31: (r.x - crop_x * k) as f32, M32: (r.y - crop_y * k) as f32 });
            let rr = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius as f32, radiusY: radius as f32 };
            self.p.dc.FillRoundedRectangle(&rr, &brush);
        }
    }
}

fn d3d_device(driver: D3D_DRIVER_TYPE) -> Result<ID3D11Device> {
    let mut device = None;
    unsafe {
        D3D11CreateDevice(None, driver, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, None)?;
    }
    Ok(device.expect("D3D11CreateDevice returned no device"))
}

/// A window's swap chain composed by DirectComposition (per-pixel alpha, no redirection bitmap).
pub struct Gfx {
    pub painter: Painter,
    swap: IDXGISwapChain1,
    dcomp: IDCompositionDevice,
    _target: IDCompositionTarget,
    _visual: IDCompositionVisual,
}

impl Gfx {
    /// `w`, `h` in physical pixels; `scale` = DPI / 96.
    pub fn new(hwnd: HWND, w: u32, h: u32, scale: f64) -> Result<Self> {
        let device = d3d_device(D3D_DRIVER_TYPE_HARDWARE)?;
        let painter = Painter::new(&device)?;
        unsafe {
            let factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: w,
                Height: h,
                Format: FORMAT,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let swap = factory.CreateSwapChainForComposition(&device, &desc, None)?;
            painter.bind(&swap.GetBuffer::<IDXGISurface>(0)?, scale)?;
            let dcomp: IDCompositionDevice = DCompositionCreateDevice(&device.cast::<IDXGIDevice>()?)?;
            let target = dcomp.CreateTargetForHwnd(hwnd, true)?;
            let visual = dcomp.CreateVisual()?;
            visual.SetContent(&swap)?;
            target.SetRoot(&visual)?;
            dcomp.Commit()?;
            Ok(Self { painter, swap, dcomp, _target: target, _visual: visual })
        }
    }

    pub fn present(&self) -> Result<()> {
        unsafe {
            self.swap.Present(1, DXGI_PRESENT(0)).ok()?;
            self.dcomp.Commit()
        }
    }
}

/// Paints off screen on the software rasterizer (no window, no GPU) and returns top-down BGRA pixels.
pub fn render_to_bitmap(w: u32, h: u32, scale: f64, paint: impl FnOnce(&Painter) -> Result<()>) -> Result<Vec<u8>> {
    let device = d3d_device(D3D_DRIVER_TYPE_WARP)?;
    let painter = Painter::new(&device)?;
    let mut desc = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: 1,
        ArraySize: 1,
        Format: FORMAT,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
        ..Default::default()
    };
    unsafe {
        let mut target = None;
        device.CreateTexture2D(&desc, None, Some(&mut target))?;
        let target = target.expect("no render texture");
        painter.bind(&target.cast::<IDXGISurface>()?, scale)?;
        paint(&painter)?;

        desc.Usage = D3D11_USAGE_STAGING;
        desc.BindFlags = 0;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut staging = None;
        device.CreateTexture2D(&desc, None, Some(&mut staging))?;
        let staging = staging.expect("no staging texture");
        let ctx = device.GetImmediateContext()?;
        ctx.CopyResource(&staging, &target);
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            let row = (map.pData as *const u8).add(y * map.RowPitch as usize);
            pixels.extend_from_slice(std::slice::from_raw_parts(row, w as usize * 4));
        }
        ctx.Unmap(&staging, 0);
        Ok(pixels)
    }
}

/// A windows-rs error carrying a message (file IO in `--shot`).
pub fn error(message: impl AsRef<str>) -> windows::core::Error {
    windows::core::Error::new(windows::core::HRESULT(-1), message.as_ref())
}
