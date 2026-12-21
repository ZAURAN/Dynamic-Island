//! «Спросить»: ask Claude Code / Codex from the island (C# `ChatModule`, `ChatViewModel`, `ChatPage`). Owns the chat
//! hotkey (`Ctrl+Alt+Space` or the first free fallback, `chat::hotkey`) and the keyboard: the hotkey or a click into
//! the input makes the window take the keyboard (`wants_focus`); Esc collapses and gives it back. No compact/peek.

use super::{Area, Draw, Feature, FeatureCtx, Key, Kind, Pointer, PointerKind, Rect};
use crate::app::log;
use crate::chat::input::TextInput;
use crate::chat::runner::{install_hint, CliLocator, Runner};
use crate::chat::session::{split_blocks, ChatSession};
use crate::chat::{hotkey, provider_name, ChatEvent, ChatProvider};
use crate::platform::clipboard;
use crate::platform::hotkey::HotkeyService;
use crate::ui::render::{Font, Rgba};
use crate::ui::widgets::{Scroll, BUTTON_FILL, BUTTON_FILL_ON, ORANGE, SECONDARY, TERTIARY, WHITE};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const EMPTY_PAGE_H: f64 = 128.0;
const FULL_PAGE_H: f64 = 320.0;
const HEADER_H: f64 = 30.0;
const SEGMENT_W: f64 = 200.0;
const INPUT_MAX_TEXT_H: f64 = 48.0;
const BLINK: Duration = Duration::from_millis(530);
const AVAILABILITY_EVERY: Duration = Duration::from_secs(2);
const HINT: &str = "Enter — отправить · Shift+Enter — новая строка · Esc — свернуть";

const GLYPH_NEW: &str = "\u{E710}";
const GLYPH_SEND: &str = "\u{E74A}";
const GLYPH_STOP: &str = "\u{E71A}";
const GLYPH_COPY: &str = "\u{E8C8}";

const CLAUDE: Rgba = (0.851, 0.467, 0.341, 1.0);
const CODEX: Rgba = (0.961, 0.961, 0.969, 1.0);
const SELECTION: Rgba = (0.039, 0.518, 1.0, 0.55);
const CODE_BACK: Rgba = (0.463, 0.463, 0.502, 0.18);
const THUMB: Rgba = (0.431, 0.431, 0.451, 1.0);

const VK_BACK: u16 = 0x08;
const VK_RETURN: u16 = 0x0D;
const VK_END: u16 = 0x23;
const VK_HOME: u16 = 0x24;
const VK_LEFT: u16 = 0x25;
const VK_UP: u16 = 0x26;
const VK_RIGHT: u16 = 0x27;
const VK_DOWN: u16 = 0x28;
const VK_DELETE: u16 = 0x2E;

fn index(p: ChatProvider) -> usize {
    p as usize
}

/// Drops `**bold**` and `` `code` `` markers (one text style per block here; C# styled them).
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while !rest.is_empty() {
        let found = [("**", "**"), ("`", "`")].iter().find_map(|(open, close)| {
            let body = rest.strip_prefix(open)?;
            let end = body.find(close)?;
            let inner = &body[..end];
            (!inner.is_empty() && !inner.contains('\n') && !(open.len() == 2 && inner.contains('*'))).then(|| (inner, open.len() + end + close.len()))
        });
        match found {
            Some((inner, used)) => {
                out.push_str(inner);
                rest = &rest[used..];
            }
            None => {
                let c = rest.chars().next().unwrap_or_default();
                out.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    out
}

/// Where things were drawn, for clicks (page coordinates; `copies` in transcript content coordinates).
#[derive(Default)]
struct Hits {
    claude: Rect,
    codex: Rect,
    new_chat: Option<Rect>,
    transcript: Rect,
    copies: Vec<(Rect, String)>,
    input: Rect,
    /// The text area inside the input (its own scroll already applied to `y`).
    text: Rect,
    send: Rect,
}

pub struct ChatFeature {
    ctx: FeatureCtx,
    runner: Arc<Runner>,
    provider: ChatProvider,
    sessions: [ChatSession; 2],
    input: TextInput,
    focus: bool,
    started: bool,
    /// The turn whose events are still wanted.
    run: Option<u64>,
    runs: u64,
    cancel: Option<Arc<AtomicBool>>,
    scroll: Scroll,
    input_scroll: f64,
    copied: Option<String>,
    hover: Option<(f64, f64)>,
    dragging: bool,
    hits: Hits,
    available: bool,
    probed: Option<Instant>,
    blink_from: Instant,
    shown_phase: bool,
    dirty: bool,
    hotkeys: Option<HotkeyService>,
    /// The combo id we last tried to get; the settings we applied.
    combo: Option<&'static str>,
    applied: Option<(bool, String, ChatProvider)>,
}

impl ChatFeature {
    pub fn new(ctx: &FeatureCtx) -> Self {
        let runner = Runner::new(CliLocator::new(CliLocator::default_dirs()), ctx.paths());
        Self {
            ctx: ctx.clone(),
            runner: Arc::new(runner),
            provider: ctx.settings().default_chat_provider,
            sessions: Default::default(),
            input: TextInput::default(),
            focus: false,
            started: false,
            run: None,
            runs: 0,
            cancel: None,
            scroll: Scroll::default(),
            input_scroll: 0.0,
            copied: None,
            hover: None,
            dragging: false,
            hits: Hits::default(),
            available: true,
            probed: None,
            blink_from: Instant::now(),
            shown_phase: true,
            dirty: false,
            hotkeys: None,
            combo: None,
            applied: None,
        }
    }

    fn session(&self) -> &ChatSession {
        &self.sessions[index(self.provider)]
    }

    fn busy(&self) -> bool {
        self.session().busy
    }

    // ───────────────────────────── hotkey ─────────────────────────────

    /// Settings changed (or start): take the chosen combo, or the next free one; release it when switched off.
    fn apply_settings(&mut self) {
        let s = self.ctx.settings();
        let now = (s.chat_hotkey, s.chat_hotkey_combo.clone(), s.default_chat_provider);
        if self.applied.as_ref() == Some(&now) {
            return;
        }
        if self.applied.as_ref().is_some_and(|a| a.2 != now.2) && !self.busy() {
            self.provider = now.2;
        }
        self.applied = Some(now);
        if !s.chat_hotkey {
            self.release_hotkey();
            self.combo = None;
            return;
        }
        let preferred = hotkey::find(Some(&s.chat_hotkey_combo));
        let active = hotkey::active();
        if active.is_some_and(|a| std::ptr::eq(a, preferred)) || (active.is_some() && self.combo == Some(preferred.id)) {
            return; // held; an unrelated settings change
        }
        self.combo = Some(preferred.id);
        if self.hotkeys.is_none() {
            self.hotkeys = HotkeyService::new();
        }
        let Some(service) = self.hotkeys.as_mut() else { return };
        if let Some(old) = active {
            service.unregister(old.mods, old.vk); // registering another combo must not clash with our own
        }
        let poster = self.ctx.poster();
        // registering is the probe: a combo we win is kept, none is held "just to check"
        let won = hotkey::update(|st| {
            hotkey::claim(
                &hotkey::order(Some(preferred.id)),
                |c| {
                    let poster = poster.clone();
                    service.register(c.mods, c.vk, move || poster.post_feature::<ChatFeature>(|f, _| f.on_hotkey()))
                },
                st,
            )
        });
        match won {
            Some(c) => log::info(format!("chat hotkey: {}{}", c.id, if c.id != preferred.id { format!(" ({} is taken)", preferred.id) } else { String::new() })),
            None => log::warn("chat hotkey: every offered combo is taken by other apps"),
        }
    }

    fn release_hotkey(&mut self) {
        self.hotkeys = None; // drop unregisters
        hotkey::update(|st| {
            st.active = None;
            st.busy.clear();
        });
    }

    fn on_hotkey(&mut self) {
        if self.focus && self.ctx.visible_area(Kind::Chat) == Some(Area::Page) {
            self.focus = false;
            self.ctx.hub().collapse();
            return;
        }
        self.ctx.hub().request_page(Kind::Chat);
        self.begin_typing();
    }

    fn begin_typing(&mut self) {
        self.focus = true;
        self.blink_from = Instant::now();
        self.dirty = true;
    }

    // ───────────────────────────── conversation ─────────────────────────────

    fn send(&mut self) {
        let question = self.input.text().trim().to_string();
        let p = self.provider;
        if question.is_empty() || self.busy() {
            return;
        }
        self.input.take();
        self.input_scroll = 0.0;
        let resume = self.sessions[index(p)].begin(&question);
        self.runs += 1;
        let id = self.runs;
        self.run = Some(id);
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = Some(cancel.clone());
        self.scroll.offset = f64::MAX; // stick to the end
        let (runner, poster) = (self.runner.clone(), self.ctx.poster());
        std::thread::spawn(move || {
            let events = poster.clone();
            let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                runner.run(p, &question, resume.as_deref(), &cancel, &mut |e| events.post_feature::<ChatFeature>(move |f, _| f.on_event(id, p, e)));
            }));
            if ran.is_err() {
                log::error("chat run panicked");
                poster.post_feature::<ChatFeature>(move |f, _| f.on_event(id, p, ChatEvent::Failed("Не удалось получить ответ: внутренняя ошибка".into())));
            }
            // posted after every event of the run, so it lands after them
            poster.post_feature::<ChatFeature>(move |f, _| f.on_run_done(id, p));
        });
        self.dirty = true;
    }

    fn on_event(&mut self, id: u64, p: ChatProvider, e: ChatEvent) {
        if self.run != Some(id) {
            return; // stopped or replaced: ignore the stragglers
        }
        let back = self.sessions[index(p)].apply(e);
        self.restore(back);
        self.dirty = true; // deltas arrive fast: drawn on the next tick
    }

    fn on_run_done(&mut self, id: u64, p: ChatProvider) {
        if self.run != Some(id) {
            return;
        }
        if self.sessions[index(p)].busy {
            let back = self.sessions[index(p)].apply(ChatEvent::Completed(None));
            self.restore(back);
        }
        self.run = None;
        self.cancel = None;
        self.dirty = true;
    }

    /// «Стоп»: kills the CLI tree; what was printed stays.
    fn stop_run(&mut self) {
        if !self.busy() {
            return;
        }
        self.run = None;
        if let Some(c) = self.cancel.take() {
            c.store(true, Ordering::Release);
        }
        let back = self.sessions[index(self.provider)].stop();
        self.restore(back);
        self.dirty = true;
    }

    fn new_chat(&mut self) {
        self.stop_run();
        self.sessions[index(self.provider)].reset();
        self.copied = None;
        self.scroll = Scroll::default();
        self.dirty = true;
    }

    /// A turn that failed or stopped before printing anything gives its question back to an empty input.
    fn restore(&mut self, question: Option<String>) {
        if let Some(q) = question.filter(|_| self.input.text().trim().is_empty()) {
            self.input.set_text(&q);
        }
    }

    fn select_provider(&mut self, p: ChatProvider) {
        if p != self.provider && !self.busy() {
            self.provider = p;
            self.scroll = Scroll::default();
            self.probed = None;
        }
    }

    fn load_demo(&mut self) {
        self.provider = ChatProvider::Claude;
        let s = &mut self.sessions[index(ChatProvider::Claude)];
        s.reset();
        s.begin("Как развернуть строку в C#?");
        s.apply(ChatEvent::SessionStarted("demo".into()));
        s.apply(ChatEvent::TextDelta(
            "Проще всего — через массив символов:\n\n```csharp\nvar s = \"остров\";\nvar r = new string(s.Reverse().ToArray());\nConsole.WriteLine(r); // вортсо\n```\n\nЕсли в строке есть эмодзи, идите по `StringInfo` — так **не разорвутся** суррогатные пары.".into(),
        ));
        s.apply(ChatEvent::Completed(None));
        self.input.take();
    }

    // ───────────────────────────── input ─────────────────────────────

    fn text_w(&self) -> f64 {
        self.hits.text.w.max(1.0)
    }

    /// ↑/↓: the char on the line above/below at the caret's x.
    fn vertical(&mut self, dir: f64, extend: bool) {
        let m = self.ctx.measure();
        let (text, w) = (self.input.text().to_string(), self.text_w());
        let (x, y, h) = m.caret_at(&text, Font::Body, w, self.input.caret());
        let target = y + h / 2.0 + dir * h;
        let i = if target < 0.0 { 0 } else { m.index_at(&text, Font::Body, w, x, target) };
        let i = if target > m.measure_wrap(&text, Font::Body, w) { usize::MAX } else { i };
        self.input.move_to(i, extend);
    }

    fn copy(text: &str) -> bool {
        !text.is_empty() && clipboard::set_text(text)
    }

    fn index_at_point(&self, x: f64, y: f64) -> usize {
        let t = self.hits.text;
        self.ctx.measure().index_at(self.input.text(), Font::Body, t.w, x - t.x, y - t.y)
    }

    // ───────────────────────────── drawing ─────────────────────────────

    fn hovered(&self, r: Rect) -> bool {
        self.hover.is_some_and(|(x, y)| r.contains(x, y))
    }

    fn pill(&self, d: &Draw, r: Rect, glyph: &str, label: &str, small: bool) {
        let fg = if small { SECONDARY } else { WHITE };
        let fill = if self.hovered(r) { BUTTON_FILL_ON } else if small { (0.0, 0.0, 0.0, 0.0) } else { BUTTON_FILL };
        d.round(r, r.h / 2.0, fill);
        let (pad, icon) = if small { (9.0, 11.0) } else { (12.0, 12.0) };
        d.icon(glyph, icon, Rect::new(r.x + pad, r.y, icon, r.h), fg);
        d.text(label, if small { Font::Caption } else { Font::Compact }, Rect::new(r.x + pad + icon + 6.0, r.y, r.w, r.h), fg);
    }

    fn pill_w(d: &Draw, label: &str, small: bool) -> f64 {
        if small {
            9.0 + 11.0 + 6.0 + d.text_width(label, Font::Caption) + 10.0
        } else {
            12.0 + 12.0 + 6.0 + d.text_width(label, Font::Compact) + 13.0
        }
    }

    fn draw_header(&mut self, d: &mut Draw, r: Rect) {
        let busy = self.busy();
        let track = Rect::new(r.x, r.y, SEGMENT_W, HEADER_H);
        d.round(track, 15.0, BUTTON_FILL);
        let half = (SEGMENT_W - 4.0) / 2.0;
        self.hits.claude = Rect::new(track.x + 2.0, track.y + 2.0, half, HEADER_H - 4.0);
        self.hits.codex = Rect { x: self.hits.claude.right(), ..self.hits.claude };
        let label = if busy { (1.0, 1.0, 1.0, 0.45) } else { WHITE };
        for (p, seg) in [(ChatProvider::Claude, self.hits.claude), (ChatProvider::Codex, self.hits.codex)] {
            if p == self.provider {
                d.round(seg, 13.0, THUMB);
            }
            let name = provider_name(p);
            let tw = d.text_width(name, Font::Compact);
            // the chosen side reads brighter than the other, not only by its thumb
            let fg = if p == self.provider || busy { label } else { SECONDARY };
            d.text(name, Font::Compact, Rect { x: seg.x + (seg.w - tw) / 2.0, w: tw + 2.0, ..seg }, fg);
        }
        self.hits.new_chat = None;
        if !self.session().messages().is_empty() {
            let w = Self::pill_w(d, "Новый чат", false);
            let pill = Rect::new(r.right() - w, r.y, w, HEADER_H);
            self.pill(d, pill, GLYPH_NEW, "Новый чат", false);
            self.hits.new_chat = Some(pill);
        }
    }

    /// The transcript in content coordinates (top = 0); returns its height.
    fn draw_transcript(&mut self, d: &Draw, w: f64) -> f64 {
        let s = &self.sessions[index(self.provider)];
        let n = s.messages().len();
        let mut y = 0.0;
        let mut copies = Vec::new();
        for (i, m) in s.messages().iter().enumerate() {
            if m.from_user {
                let tw = (d.text_width(&m.text, Font::Body).ceil() + 1.0).min(376.0);
                let h = d.measure_wrap(&m.text, Font::Body, tw);
                let bubble = Rect::new(w - tw - 24.0, y + 2.0, tw + 24.0, h + 15.0);
                d.round(bubble, 16.0, BUTTON_FILL);
                d.text_wrap(&m.text, Font::Body, Rect::new(bubble.x + 12.0, bubble.y + 7.0, tw, h + 2.0), WHITE);
                y = bubble.bottom() + 8.0;
                continue;
            }
            let streaming = s.busy && i == n - 1;
            if m.text.is_empty() {
                let caption = if streaming { format!("{} думает…", provider_name(self.provider)) } else { "Пустой ответ".into() };
                d.text(&caption, Font::Chip, Rect::new(0.0, y + 2.0, w, 16.0), SECONDARY);
                y += 2.0 + 16.0 + 4.0 + 10.0;
                continue;
            }
            for b in split_blocks(&m.text) {
                if b.code {
                    let inner = w - 24.0;
                    let lang_h = if b.language.is_some() { 14.0 } else { 0.0 };
                    let h = d.measure_wrap(&b.text, Font::Mono, inner);
                    let card = Rect::new(0.0, y + 4.0, w, 8.0 + lang_h + h + 9.0);
                    d.round(card, 10.0, CODE_BACK);
                    if let Some(lang) = &b.language {
                        d.text(lang, Font::Caption, Rect::new(12.0, card.y + 6.0, inner, 14.0), SECONDARY);
                    }
                    d.text_wrap(&b.text, Font::Mono, Rect::new(12.0, card.y + 8.0 + lang_h, inner, h + 2.0), WHITE);
                    y = card.bottom() + 6.0;
                } else {
                    let text = plain(&b.text);
                    let h = d.measure_wrap(&text, Font::Body, w);
                    d.text_wrap(&text, Font::Body, Rect::new(0.0, y + 2.0, w, h + 2.0), WHITE);
                    y += 2.0 + h + 4.0;
                }
            }
            if !streaming {
                let label = if self.copied.as_deref() == Some(m.text.as_str()) { "Скопировано" } else { "Копировать" };
                let pill = Rect::new(0.0, y + 4.0, Self::pill_w(d, label, true), 24.0);
                copies.push((pill, label, m.text.clone()));
                y = pill.bottom();
            }
            y += 10.0;
        }
        let shift = self.hits.transcript.y - self.scroll.offset;
        for (pill, label, _) in &copies {
            let on_page = Rect { y: pill.y + shift, ..*pill };
            let fg = SECONDARY;
            let fill = if self.hovered(on_page) && self.hits.transcript.contains(on_page.x, on_page.cy()) { BUTTON_FILL_ON } else { (0.0, 0.0, 0.0, 0.0) };
            d.round(*pill, 12.0, fill);
            d.icon(GLYPH_COPY, 11.0, Rect::new(pill.x + 9.0, pill.y, 11.0, pill.h), fg);
            d.text(label, Font::Caption, Rect::new(pill.x + 26.0, pill.y, pill.w, pill.h), fg);
        }
        self.hits.copies = copies.into_iter().map(|(r, _, t)| (r, t)).collect();
        y
    }

    fn status(&self) -> Option<(String, Rgba)> {
        let s = self.session();
        if let Some(e) = &s.error {
            Some((e.clone(), ORANGE))
        } else if !self.available {
            Some((install_hint(self.provider).into(), ORANGE))
        } else if s.messages().is_empty() {
            Some((HINT.into(), TERTIARY))
        } else {
            None
        }
    }

    fn draw_input(&mut self, d: &mut Draw, r: Rect, bottom: f64) {
        let text_w = r.w - 16.0 - 5.0 - 30.0 - 6.0;
        let text = self.input.text().to_string();
        let line_h = d.measure_wrap("Ag", Font::Body, text_w);
        let full_h = if text.is_empty() { line_h } else { d.measure_wrap(&text, Font::Body, text_w).max(line_h) };
        let view_h = full_h.min(INPUT_MAX_TEXT_H);
        let box_h = (view_h + 18.0).max(40.0);
        let bx = Rect::new(r.x, bottom - box_h, r.w, box_h);
        self.hits.input = bx;
        d.round(bx, 20.0, BUTTON_FILL);
        let view = Rect::new(bx.x + 16.0, bx.y + (box_h - view_h) / 2.0, text_w, view_h);
        // keep the caret line in view
        let (cx, cy, ch) = d.caret_at(&text, Font::Body, text_w, self.input.caret());
        let ch = if ch > 0.0 { ch } else { line_h };
        let lo = (cy + ch - view_h).max(0.0);
        self.input_scroll = self.input_scroll.min(cy.min(full_h - view_h).max(lo)).max(lo);
        self.hits.text = Rect { y: view.y - self.input_scroll, h: full_h, ..view };
        let scroll = self.input_scroll;
        let (focus, phase) = (self.focus, self.caret_phase(d.now));
        let sel = self.input.selection();
        d.clip(Rect::new(view.x - 2.0, view.y, view.w + 4.0, view.h), |d| {
            d.offset(view.x, view.y - scroll, |d| {
                if text.is_empty() {
                    let hint = format!("Спросите {}…", provider_name(self.provider));
                    d.text(&hint, Font::Body, Rect::new(0.0, 0.0, text_w, line_h), TERTIARY);
                } else {
                    for s in d.range_rects(&text, Font::Body, text_w, sel.0, sel.1) {
                        d.round(s, 2.0, SELECTION);
                    }
                    d.text_wrap(&text, Font::Body, Rect::new(0.0, 0.0, text_w, full_h + 4.0), WHITE);
                }
                if focus && phase {
                    d.round(Rect::new(cx.max(0.0), cy, 1.5, ch), 0.75, WHITE);
                }
            });
        });
        // send / stop
        let busy = self.busy();
        let accent = if self.provider == ChatProvider::Claude { CLAUDE } else { CODEX };
        let enabled = busy || (!text.trim().is_empty() && self.available);
        let send = Rect::new(bx.right() - 5.0 - 30.0, bx.bottom() - 5.0 - 30.0, 30.0, 30.0);
        self.hits.send = send;
        let dim = |c: Rgba| if enabled { c } else { (c.0, c.1, c.2, c.3 * 0.4) };
        d.round(send, 15.0, dim(accent));
        let fg = if self.provider == ChatProvider::Claude { WHITE } else { (0.0, 0.0, 0.0, 1.0) };
        d.icon(if busy { GLYPH_STOP } else { GLYPH_SEND }, 13.0, send, dim(fg));
    }

    fn caret_phase(&self, now: Instant) -> bool {
        (now.saturating_duration_since(self.blink_from).as_millis() / BLINK.as_millis()) % 2 == 0
    }
}

impl Feature for ChatFeature {
    fn kind(&self) -> Kind {
        Kind::Chat
    }

    fn title(&self) -> &'static str {
        "Спросить"
    }

    fn glyph(&self) -> &'static str {
        "\u{E8F2}"
    }

    fn has_page(&self) -> bool {
        true
    }

    fn compact_width(&self) -> f64 {
        300.0
    }

    fn page_height(&self) -> f64 {
        if self.session().messages().is_empty() {
            EMPTY_PAGE_H
        } else {
            FULL_PAGE_H
        }
    }

    fn draw_page(&mut self, d: &mut Draw, r: Rect) {
        if !self.ctx.is_demo() && self.probed.is_none_or(|t| d.now.saturating_duration_since(t) >= AVAILABILITY_EVERY) {
            self.available = self.runner.is_available(self.provider); // probes the disk: a CLI installed meanwhile shows up
            self.probed = Some(d.now);
        }
        self.draw_header(d, r);
        let status = self.status();
        let status_h = status.as_ref().map_or(0.0, |(t, _)| 6.0 + d.measure_wrap(t, Font::Caption, r.w - 28.0));
        if let Some((t, c)) = &status {
            d.text_wrap(t, Font::Caption, Rect::new(r.x + 14.0, r.bottom() - status_h + 6.0, r.w - 28.0, status_h), *c);
        }
        self.draw_input(d, r, r.bottom() - status_h);
        let top = r.y + HEADER_H + 10.0;
        let view = Rect::new(r.x, top, r.w, (self.hits.input.y - 10.0 - top).max(0.0));
        self.hits.transcript = view;
        if self.session().messages().is_empty() {
            return;
        }
        let stick = self.scroll.offset >= self.scroll.max() - 8.0 || self.busy();
        let offset = self.scroll.offset.min(self.scroll.max());
        // measure first (offset-independent), then draw at the settled offset
        let content = {
            let mut h = 0.0;
            d.clip(Rect::new(0.0, 0.0, 0.0, 0.0), |d| h = self.draw_transcript(d, view.w));
            h
        };
        self.scroll.offset = offset;
        self.scroll.set_sizes(content, view.h);
        if stick {
            self.scroll.to_end();
        }
        let shift = view.y - self.scroll.offset;
        d.clip(view, |d| {
            d.offset(view.x, shift, |d| {
                self.draw_transcript(d, view.w);
            })
        });
    }

    fn on_pointer(&mut self, ev: &Pointer, area: Area) -> bool {
        if area != Area::Page {
            return false;
        }
        let (x, y) = (ev.pos.x, ev.pos.y);
        match ev.kind {
            PointerKind::Move => {
                self.hover = Some((x, y));
                if self.dragging {
                    let i = self.index_at_point(x, y);
                    self.input.move_to(i, true);
                }
                return false;
            }
            PointerKind::Leave => {
                self.hover = None;
                return false;
            }
            PointerKind::Wheel(delta) => {
                return self.hits.transcript.contains(x, y) && self.scroll.wheel(delta);
            }
            PointerKind::Down => {
                if self.hits.input.contains(x, y) && !self.hits.send.contains(x, y) {
                    if !self.focus {
                        self.begin_typing();
                    }
                    let i = self.index_at_point(x, y);
                    self.input.move_to(i, false);
                    self.blink_from = Instant::now();
                    self.dragging = true;
                    return true;
                }
                return false;
            }
            PointerKind::Up => {
                if std::mem::take(&mut self.dragging) {
                    return true;
                }
            }
        }
        let h = &self.hits;
        if h.send.contains(x, y) {
            if self.busy() {
                self.stop_run();
            } else if self.available {
                self.send();
            }
        } else if h.claude.contains(x, y) {
            self.select_provider(ChatProvider::Claude);
        } else if h.codex.contains(x, y) {
            self.select_provider(ChatProvider::Codex);
        } else if h.new_chat.is_some_and(|r| r.contains(x, y)) {
            self.new_chat();
        } else if h.transcript.contains(x, y) {
            let (cx, cy) = (x - h.transcript.x, y - h.transcript.y + self.scroll.offset);
            if let Some(text) = h.copies.iter().find(|(r, _)| r.contains(cx, cy)).map(|(_, t)| t.clone()) {
                if Self::copy(&text) {
                    self.copied = Some(text);
                }
            }
        }
        true
    }

    fn on_key(&mut self, ev: &Key) -> bool {
        self.blink_from = Instant::now();
        match *ev {
            Key::Char(c) => self.input.insert(c.encode_utf8(&mut [0; 4])),
            Key::Down { vk, ctrl, shift, alt } => {
                let shortcut = |k: u8| ctrl && !alt && vk == k as u16;
                match vk {
                    VK_RETURN if shift => self.input.insert("\n"),
                    VK_RETURN => self.send(),
                    VK_BACK => self.input.backspace(),
                    VK_DELETE => self.input.delete(),
                    VK_LEFT => self.input.left(shift),
                    VK_RIGHT => self.input.right(shift),
                    VK_HOME => self.input.home(shift),
                    VK_END => self.input.end(shift),
                    VK_UP => self.vertical(-1.0, shift),
                    VK_DOWN => self.vertical(1.0, shift),
                    _ if shortcut(b'A') => self.input.select_all(),
                    _ if shortcut(b'C') => _ = Self::copy(self.input.selected()),
                    _ if shortcut(b'X') => {
                        if Self::copy(self.input.selected()) {
                            self.input.insert("");
                        }
                    }
                    _ if shortcut(b'V') => {
                        if let Some(t) = clipboard::get_text() {
                            self.input.insert(&t);
                        }
                    }
                    _ => return false, // Esc and the rest: the window collapses / default handling
                }
            }
        }
        self.dirty = true;
        true
    }

    fn wants_focus(&self) -> bool {
        self.focus
    }

    fn on_blur(&mut self) {
        self.focus = false;
        self.dragging = false;
        self.dirty = true;
    }

    fn tick(&mut self, now: Instant) -> bool {
        if self.started {
            self.apply_settings();
        }
        if self.focus && self.ctx.visible_area(Kind::Chat) != Some(Area::Page) {
            self.focus = false; // another tab or the island collapsed: give the keyboard back
        }
        let phase = self.focus && self.caret_phase(now);
        let blink = phase != std::mem::replace(&mut self.shown_phase, phase);
        std::mem::take(&mut self.dirty) || (blink && self.ctx.visible_area(Kind::Chat) == Some(Area::Page))
    }

    fn start(&mut self, ctx: &FeatureCtx) {
        self.started = true;
        self.provider = ctx.settings().default_chat_provider;
        self.applied = None;
        self.apply_settings();
    }

    fn stop(&mut self, _ctx: &FeatureCtx) {
        self.started = false;
        self.release_hotkey();
        self.combo = None;
        self.applied = None;
        self.stop_run();
        self.focus = false;
    }

    fn demo(&mut self, ctx: &FeatureCtx, scenario: &str) {
        if scenario != "chat" {
            return;
        }
        self.load_demo();
        let mut hub = ctx.hub();
        hub.request_page(Kind::Chat);
        hub.set_pinned(Kind::Chat, true);
    }
}

#[cfg(test)]
mod tests {
    use super::plain;

    #[test]
    fn inline_markers_are_dropped_and_lone_ones_kept() {
        assert_eq!(plain("идите по `StringInfo` — так **не разорвутся** пары"), "идите по StringInfo — так не разорвутся пары");
        assert_eq!(plain("2 * 3 ** 4 и `"), "2 * 3 ** 4 и `");
        assert_eq!(plain("**жирный\nперенос**"), "**жирный\nперенос**");
    }
}
