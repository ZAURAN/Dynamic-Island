//! D3D11 + DXGI swap chain + DirectComposition + Direct2D + DirectWrite. `Gfx` owns the device for a window;
//! `Draw` is what features paint with; `render_to_bitmap` paints off screen for `--shot`.

use std::cell::RefCell;
use std::mem::ManuallyDrop;
use std::time::Instant;
use windows::core::{w, Interface, Result, BOOL, PCWSTR};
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
    /// Text 13 semibold (C# `CompactText`: tabs, compact labels).
    Compact,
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
                text(body, DWRITE_FONT_WEIGHT_SEMI_BOLD, 13.0, false)?,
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

    /// A wrapping, top-aligned layout of `s` in `width` (height unbounded unless `height` is given).
    fn wrapped(&self, s: &str, format: &IDWriteTextFormat, width: f64, height: f64) -> Option<IDWriteTextLayout> {
        let text: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let layout = self.dwrite.CreateTextLayout(&text, format, width.max(0.0) as f32, height.max(0.0) as f32).ok()?;
            layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP).ok()?;
            layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR).ok()?;
            Some(layout)
        }
    }

    fn measure_wrap(&self, s: &str, font: Font, width: f64) -> f64 {
        let Some(layout) = self.wrapped(s, self.format(font), width, 1e6) else { return 0.0 };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe { _ = layout.GetMetrics(&mut m) };
        m.height as f64
    }

    fn caret_at(&self, s: &str, font: Font, width: f64, index: usize) -> (f64, f64, f64) {
        let Some(layout) = self.wrapped(s, self.format(font), width, 1e6) else { return (0.0, 0.0, 0.0) };
        let (mut x, mut y, mut m) = (0.0f32, 0.0f32, DWRITE_HIT_TEST_METRICS::default());
        unsafe { _ = layout.HitTestTextPosition(utf16_index(s, index), false, &mut x, &mut y, &mut m) };
        (x as f64, y as f64, m.height as f64)
    }

    fn index_at(&self, s: &str, font: Font, width: f64, x: f64, y: f64) -> usize {
        let Some(layout) = self.wrapped(s, self.format(font), width, 1e6) else { return 0 };
        let (mut trailing, mut inside, mut m) = (BOOL::default(), BOOL::default(), DWRITE_HIT_TEST_METRICS::default());
        unsafe { _ = layout.HitTestPoint(x as f32, y as f32, &mut trailing, &mut inside, &mut m) };
        char_index(s, m.textPosition + if trailing.as_bool() { m.length } else { 0 })
    }

    fn range_rects(&self, s: &str, font: Font, width: f64, from: usize, to: usize) -> Vec<Rect> {
        let (a, b) = (utf16_index(s, from.min(to)), utf16_index(s, from.max(to)));
        let Some(layout) = self.wrapped(s, self.format(font), width, 1e6).filter(|_| b > a) else { return Vec::new() };
        let mut n = 0u32;
        unsafe { _ = layout.HitTestTextRange(a, b - a, 0.0, 0.0, None, &mut n) };
        let mut m = vec![DWRITE_HIT_TEST_METRICS::default(); n as usize];
        if unsafe { layout.HitTestTextRange(a, b - a, 0.0, 0.0, Some(&mut m), &mut n) }.is_err() {
            return Vec::new();
        }
        m.iter().take(n as usize).map(|m| Rect::new(m.left as f64, m.top as f64, m.width as f64, m.height as f64)).collect()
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

/// Text measuring without drawing (DirectWrite only, no D2D target) for `on_pointer` / `on_key`:
/// `ctx.measure().caret_at(…)`. Same fonts and results as the `Draw` methods of the same names.
pub struct Measure(Option<Fonts>);

impl Measure {
    pub fn new() -> Self {
        Self(Fonts::new().map_err(|e| crate::app::log::warn(format!("text measuring unavailable: {e}"))).ok())
    }

    pub fn text_width(&self, s: &str, font: Font) -> f64 {
        self.0.as_ref().map_or(0.0, |f| f.width(s, f.format(font)))
    }

    pub fn measure_wrap(&self, s: &str, font: Font, width: f64) -> f64 {
        self.0.as_ref().map_or(0.0, |f| f.measure_wrap(s, font, width))
    }

    pub fn caret_at(&self, s: &str, font: Font, width: f64, index: usize) -> (f64, f64, f64) {
        self.0.as_ref().map_or((0.0, 0.0, 0.0), |f| f.caret_at(s, font, width, index))
    }

    pub fn index_at(&self, s: &str, font: Font, width: f64, x: f64, y: f64) -> usize {
        self.0.as_ref().map_or(0, |f| f.index_at(s, font, width, x, y))
    }

    pub fn range_rects(&self, s: &str, font: Font, width: f64, from: usize, to: usize) -> Vec<Rect> {
        self.0.as_ref().map_or(Vec::new(), |f| f.range_rects(s, font, width, from, to))
    }
}

impl Default for Measure {
    fn default() -> Self {
        Self::new()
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
    /// Softens content while it fades in or out; None = drawn sharp.
    blur: Option<ID2D1Effect>,
}

/// Drawing recorded for an effect: `Draw::record`, then `Draw::draw_blurred`.
pub struct Recorded(ID2D1CommandList);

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
            let blur = dc.CreateEffect(&CLSID_D2D1GaussianBlur).ok();
            Ok(Self { factory, dc, brush, fonts: Fonts::new()?, images: RefCell::new(Vec::new()), round_caps, blur })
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
        let mut d = Draw { p: self, alpha: 1.0, clock, now: Instant::now(), now_ms: crate::agents::server::now_ms(), origin: (0.0, 0.0), base: Matrix3x2::identity() };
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
    /// Applied after the origin: the window's alert swell and content transitions scale everything with it.
    base: Matrix3x2,
}

/// Scales by `k` about `(cx, cy)`.
pub fn scale_about(k: f64, cx: f64, cy: f64) -> Matrix3x2 {
    let k = k as f32;
    Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: cx as f32 * (1.0 - k), M32: cy as f32 * (1.0 - k) }
}

fn utf16_index(s: &str, chars: usize) -> u32 {
    s.chars().take(chars).map(char::len_utf16).sum::<usize>() as u32
}

fn char_index(s: &str, utf16: u32) -> usize {
    let mut units = 0;
    for (i, c) in s.chars().enumerate() {
        if units >= utf16 as usize {
            return i;
        }
        units += c.len_utf16();
    }
    s.chars().count()
}

impl Draw<'_> {
    fn brush(&self, c: Rgba) -> &ID2D1SolidColorBrush {
        unsafe { self.p.brush.SetColor(&color(c, self.alpha)) };
        &self.p.brush
    }

    /// Moves the origin to absolute `(x, y)` (the window does this before each area).
    pub fn set_origin(&mut self, x: f64, y: f64) {
        self.origin = (x, y);
        unsafe { self.p.dc.SetTransform(&(Matrix3x2::translation(x as f32, y as f32) * self.base)) };
    }

    pub fn origin(&self) -> (f64, f64) {
        self.origin
    }

    /// The window's scale on top of everything (absolute coordinates); features don't need it.
    pub fn set_base(&mut self, base: Matrix3x2) {
        self.base = base;
        self.set_origin(self.origin.0, self.origin.1);
    }

    pub fn base(&self) -> Matrix3x2 {
        self.base
    }

    /// Draws `f` with the origin moved by `(dx, dy)` (a scrolled list: `d.offset(0.0, -scroll.offset, |d| …)`).
    pub fn offset(&mut self, dx: f64, dy: f64, f: impl FnOnce(&mut Self)) {
        let (x, y) = self.origin;
        self.set_origin(x + dx, y + dy);
        f(self);
        self.set_origin(x, y);
    }

    /// Draws `f` clipped to `r`.
    pub fn clip(&mut self, r: Rect, f: impl FnOnce(&mut Self)) {
        unsafe { self.p.dc.PushAxisAlignedClip(&r.d2d(), D2D1_ANTIALIAS_MODE_ALIASED) };
        f(self);
        unsafe { self.p.dc.PopAxisAlignedClip() };
    }

    /// Draws `f` clipped to the rounded rectangle `r` (antialiased edge), at `opacity`.
    pub fn clip_round(&mut self, r: Rect, radius: f64, opacity: f32, f: impl FnOnce(&mut Self)) {
        let rr = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius as f32, radiusY: radius as f32 };
        let Ok(g) = (unsafe { self.p.factory.CreateRoundedRectangleGeometry(&rr) }) else { return f(self) };
        let mut params = D2D1_LAYER_PARAMETERS1 {
            contentBounds: D2D_RECT_F { left: -1e6, top: -1e6, right: 1e6, bottom: 1e6 },
            geometricMask: ManuallyDrop::new(g.cast::<ID2D1Geometry>().ok()),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity,
            opacityBrush: ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        unsafe { self.p.dc.PushLayer(&params, None) };
        f(self);
        unsafe {
            self.p.dc.PopLayer();
            ManuallyDrop::drop(&mut params.geometricMask);
        }
    }

    /// Records what `f` draws instead of drawing it. Only with no clip or layer pushed (the target changes meanwhile).
    pub fn record(&mut self, f: impl FnOnce(&mut Self)) -> Option<Recorded> {
        let dc = self.p.dc.clone();
        let (target, list) = unsafe { (dc.GetTarget().ok()?, dc.CreateCommandList().ok()?) };
        // a new target may bring its own DPI: keep the window's
        let (mut dpi_x, mut dpi_y) = (0.0f32, 0.0f32);
        unsafe {
            dc.GetDpi(&mut dpi_x, &mut dpi_y);
            dc.SetTarget(&list);
            dc.SetDpi(dpi_x, dpi_y);
        }
        f(self);
        unsafe {
            dc.SetTarget(&target);
            dc.SetDpi(dpi_x, dpi_y);
            list.Close().ok()?;
        }
        Some(Recorded(list))
    }

    /// Draws a recording softened by a Gaussian blur of `radius` DIP (standard deviation); the recording keeps the
    /// alpha and transforms it was drawn with.
    pub fn draw_blurred(&self, rec: &Recorded, radius: f64) {
        let dc = &self.p.dc;
        unsafe {
            let mut saved = Matrix3x2::default();
            dc.GetTransform(&mut saved);
            dc.SetTransform(&Matrix3x2::identity());
            let blurred = self.p.blur.as_ref().and_then(|fx| {
                fx.SetInput(0, &rec.0, true);
                fx.SetValue(D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &(radius.max(0.0) as f32).to_le_bytes()).ok()?;
                fx.GetOutput().ok()
            });
            match blurred {
                Some(image) => dc.DrawImage(&image, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER),
                None => dc.DrawImage(&rec.0, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER),
            }
            dc.SetTransform(&saved);
        }
    }

    pub fn text(&self, s: &str, font: Font, r: Rect, c: Rgba) {
        let utf16: Vec<u16> = s.encode_utf16().collect();
        unsafe { self.p.dc.DrawText(&utf16, self.p.fonts.format(font), &r.d2d(), self.brush(c), D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL) };
    }

    pub fn text_width(&self, s: &str, font: Font) -> f64 {
        self.p.fonts.width(s, self.p.fonts.format(font))
    }

    /// `s` wrapped at word boundaries inside `r`, top-aligned; the last line that fits ends with «…» when more is cut.
    pub fn text_wrap(&self, s: &str, font: Font, r: Rect, c: Rgba) {
        let fonts = &self.p.fonts;
        if let Some(layout) = fonts.wrapped(s, fonts.format(font), r.w, r.h) {
            unsafe {
                if let Ok(sign) = fonts.dwrite.CreateEllipsisTrimmingSign(&layout) {
                    _ = layout.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_WORD, delimiter: 0, delimiterCount: 0 }, &sign);
                }
                self.p.dc.DrawTextLayout(pt((r.x, r.y)), &layout, self.brush(c), D2D1_DRAW_TEXT_OPTIONS_CLIP);
            }
        }
    }

    /// Height of `s` wrapped in `width` (for scroll extents and growing pages). Outside drawing: `FeatureCtx::measure()`.
    pub fn measure_wrap(&self, s: &str, font: Font, width: f64) -> f64 {
        self.p.fonts.measure_wrap(s, font, width)
    }

    /// The caret before char `index` of `s` wrapped in `width`: `(x, y, line height)` relative to the text's top-left.
    pub fn caret_at(&self, s: &str, font: Font, width: f64, index: usize) -> (f64, f64, f64) {
        self.p.fonts.caret_at(s, font, width, index)
    }

    /// The char index of `s` wrapped in `width` nearest to the point `(x, y)` (relative to the text's top-left).
    pub fn index_at(&self, s: &str, font: Font, width: f64, x: f64, y: f64) -> usize {
        self.p.fonts.index_at(s, font, width, x, y)
    }

    /// One rectangle per line covered by chars `from..to` of `s` wrapped in `width` (a selection highlight).
    pub fn range_rects(&self, s: &str, font: Font, width: f64, from: usize, to: usize) -> Vec<Rect> {
        self.p.fonts.range_rects(s, font, width, from, to)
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

    /// A soft glow (or shadow) around the rounded rect `r`: `spread` DIP of rings fading out, peak `c.3` at the edge.
    // ponytail: stacked rings instead of a D2D shadow effect — no offscreen bitmap per frame; looks the same at 20-30 DIP
    pub fn glow(&self, r: Rect, radius: f64, spread: f64, c: Rgba) {
        const RINGS: usize = 12;
        // nested fills add up: ring i carries the drop of the (1 − d/spread)² profile between its edge and the next
        let profile = |t: f64| (1.0 - t).powi(2);
        for i in (1..=RINGS).rev() {
            let (t0, t1) = ((i - 1) as f64 / RINGS as f64, i as f64 / RINGS as f64);
            let a = c.3 * (profile(t0) - profile(t1)) as f32;
            let grow = spread * t1;
            let ring = Rect { x: r.x - grow, y: r.y - grow, w: r.w + 2.0 * grow, h: r.h + 2.0 * grow };
            self.round(ring, radius + grow, (c.0, c.1, c.2, a));
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measure_wraps_finds_carets_and_selection_lines_without_a_target() {
        let m = Measure::new();
        let one = m.measure_wrap("Привет", Font::Body, 400.0);
        let long = "слово ".repeat(30);
        assert!(m.measure_wrap(&long, Font::Body, 120.0) > one * 3.0, "wraps into several lines");
        let (x0, ..) = m.caret_at("Привет", Font::Body, 400.0, 0);
        let (x3, ..) = m.caret_at("Привет", Font::Body, 400.0, 3);
        assert!(x0 == 0.0 && x3 > 0.0);
        assert_eq!(m.index_at("Привет", Font::Body, 400.0, x3 + 0.5, 5.0), 3);
        assert_eq!(m.index_at("a😀b", Font::Body, 400.0, 1000.0, 5.0), 3, "chars, not UTF-16 units");
        assert_eq!(m.range_rects(&long, Font::Body, 120.0, 0, long.chars().count()).len() as f64, (m.measure_wrap(&long, Font::Body, 120.0) / one).round());
        assert!(m.range_rects("abc", Font::Body, 400.0, 2, 2).is_empty());
    }
}
