//! The settings page without the window: which rows it shows (`sections`, from `Inputs`), where they go (`layout`),
//! how it paints and what pointer and keys do (`Ui`), what a choice changes (`apply`). Texts, colors and sizes are the
//! C# `SettingsWindow` / `SettingsPalette` / `ToggleSwitch` / `SegmentedControl` ones. Coordinates in DIP.

use crate::agents::connections::{self, Agent, Connections, Status};
use crate::app::settings::{AppSettings, ChatProvider, IdleStyle, IslandShape};
use crate::chat::hotkey;
use crate::features::FeatureCtx;
use crate::island::motion::Spring;
use crate::island::Kind;
use crate::platform::monitors::{self, MonitorInfo};
use crate::ui::render::{scale_about, Draw, Font, Measure, Rect, Rgba};
use crate::ui::widgets::Scroll;
use std::rc::Rc;
use windows_numerics::Matrix3x2;

// ───────── colors (C# `SettingsPalette`, `Theme.xaml` switch brushes) ─────────

const fn argb(a: u8, r: u8, g: u8, b: u8) -> Rgba {
    (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a as f32 / 255.0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// The frame: the sidebar's ground around the sheet.
    pub window: Rgba,
    /// The sheet the chosen section lies on.
    pub sheet: Rgba,
    /// The sheet's and the cards' 1-DIP edge.
    pub edge: Rgba,
    /// The chosen sidebar item.
    pub active: Rgba,
    pub card: Rgba,
    pub text: Rgba,
    pub secondary: Rgba,
    pub separator: Rgba,
    pub fill: Rgba,
    pub thumb: Rgba,
    pub accent: Rgba,
    pub danger: Rgba,
}

pub const LIGHT: Palette = Palette {
    window: argb(0xFF, 0xF4, 0xF5, 0xF7),
    sheet: argb(0xFF, 0xFF, 0xFF, 0xFF),
    edge: argb(0xFF, 0xE8, 0xEA, 0xEC),
    active: argb(0xFF, 0xE6, 0xE8, 0xEA),
    card: argb(0xFF, 0xFF, 0xFF, 0xFF),
    text: argb(0xFF, 0x13, 0x14, 0x16),
    secondary: argb(0xFF, 0x5D, 0x5F, 0x60), // solid: 6.4:1 on white (the old 60 % gray was 3.4:1)
    separator: argb(0x4A, 0x3C, 0x3C, 0x43),
    fill: argb(0x1F, 0x76, 0x76, 0x80),
    thumb: argb(0xFF, 0xFF, 0xFF, 0xFF),
    accent: argb(0xFF, 0x00, 0x66, 0xCC), // the product blue, darkened to 5.6:1 for words on white
    danger: argb(0xFF, 0xC4, 0x24, 0x2A),
};

pub const DARK: Palette = Palette {
    window: argb(0xFF, 0x14, 0x14, 0x16),
    sheet: argb(0xFF, 0x1C, 0x1C, 0x1E),
    edge: argb(0xFF, 0x2E, 0x2E, 0x30),
    active: argb(0xFF, 0x2C, 0x2C, 0x2E),
    card: argb(0xFF, 0x2C, 0x2C, 0x2E),
    text: argb(0xFF, 0xFF, 0xFF, 0xFF),
    secondary: argb(0x99, 0xEB, 0xEB, 0xF5),
    separator: argb(0xA6, 0x54, 0x54, 0x58),
    fill: argb(0x3D, 0x76, 0x76, 0x80),
    thumb: argb(0xFF, 0x63, 0x63, 0x66),
    accent: argb(0xFF, 0x0A, 0x84, 0xFF),
    danger: argb(0xFF, 0xFF, 0x45, 0x3A),
};

const SWITCH_OFF: Rgba = argb(0x52, 0x78, 0x78, 0x80);
const KNOB: Rgba = argb(0xFF, 0xFF, 0xFF, 0xFF);

pub fn palette(light: bool) -> &'static Palette {
    if light { &LIGHT } else { &DARK }
}

// ───────── what the page shows ─────────

/// What a control changes; also its identity across rebuilds (focus, animation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Autostart,
    Monitor,
    HideInFullscreen,
    TuckOverWindows,
    IslandShape,
    IdleStyle,
    IslandScale,
    Feature(Kind),
    Agent(Agent),
    ApprovalsInIsland,
    ApprovalTimeout,
    DefaultChat,
    ChatHotkey,
    HotkeyCombo,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ctl {
    Toggle(bool),
    /// Items, selected, width.
    Segments(&'static [&'static str], usize, f64),
    /// Items (label, dimmed), selected, minimum width.
    Picker(Vec<(String, bool)>, usize, f64),
    /// Label, red (a «Отключить»).
    Button(&'static str, bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Text,
    Secondary,
    Danger,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub label: String,
    pub sub: Option<String>,
    pub action: Action,
    pub ctl: Ctl,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Row(Row),
    Note(String, Role),
}

pub struct Section {
    pub title: &'static str,
    pub lines: Vec<Line>,
}

pub const IDLE_STYLES: &[&str] = &["Капсула", "Полоска", "Скрыт"];
pub const SHAPES: &[&str] = &["Островок", "Монобровь"];
pub const SIZES: &[&str] = &["Маленький", "Обычный", "Крупный"];
/// «Размер острова» → `islandScale`.
pub const SCALES: [f64; 3] = [0.85, 1.0, 1.2];
pub const PROVIDERS: &[&str] = &["Claude", "Codex"];
const TIMEOUTS: [(i32, &str); 5] = [(15, "15 с"), (30, "30 с"), (60, "1 мин"), (120, "2 мин"), (300, "5 мин")];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AgentRow {
    pub status: Status,
    pub can_touch: bool,
}

/// Everything the page reads, gathered once per change (agent status reads files and looks for the CLIs).
#[derive(Clone, Debug, PartialEq)]
pub struct Inputs {
    pub settings: AppSettings,
    pub monitors: Vec<MonitorInfo>,
    pub claude: AgentRow,
    pub codex: AgentRow,
    pub error: Option<String>,
    pub codex_hint: bool,
    /// The hook server's port and whether it got it.
    pub server: Option<(u16, bool)>,
    /// Per `hotkey::ALL`: another program holds it.
    pub busy: [bool; 4],
    pub hotkey_status: String,
}

impl Inputs {
    pub fn gather(ctx: &FeatureCtx) -> Self {
        let settings = ctx.settings();
        let st = connections::status(ctx.paths());
        let c = Connections::get(ctx);
        Self {
            monitors: monitors::all(),
            claude: AgentRow { status: st.claude, can_touch: connections::can_touch(ctx, Agent::Claude) },
            codex: AgentRow { status: st.codex, can_touch: connections::can_touch(ctx, Agent::Codex) },
            error: c.error(),
            codex_hint: c.show_codex_hint(),
            server: c.server(),
            busy: std::array::from_fn(|i| hotkey::is_busy(hotkey::ALL[i].id)),
            hotkey_status: hotkey::status(&settings),
            settings,
        }
    }

    /// Defaults with both agents found, not connected: the `--shot settings` page (as the C# test's).
    pub fn sample() -> Self {
        let settings = AppSettings::default();
        let agent = AgentRow { status: Status { found: true, connected: false }, can_touch: true };
        Self {
            monitors: Vec::new(),
            claude: agent,
            codex: agent,
            error: None,
            codex_hint: false,
            server: None,
            busy: [false; 4],
            hotkey_status: hotkey::status(&settings),
            settings,
        }
    }
}

/// «Время на ответ» choices; a value set by hand elsewhere joins them in order.
pub fn timeout_options(current: i32) -> Vec<(i32, String)> {
    let mut v: Vec<(i32, String)> = TIMEOUTS.iter().map(|(s, l)| (*s, l.to_string())).collect();
    if !v.iter().any(|o| o.0 == current) {
        v.push((current, format!("{current} с")));
        v.sort_by_key(|o| o.0);
    }
    v
}

/// The preset nearest to `islandScale`.
pub fn scale_index(scale: f64) -> usize {
    (0..SCALES.len()).min_by(|&a, &b| (SCALES[a] - scale).abs().total_cmp(&(SCALES[b] - scale).abs())).unwrap_or(1)
}

fn row(label: &str, sub: Option<&str>, action: Action, ctl: Ctl) -> Line {
    Line::Row(Row { label: label.into(), sub: sub.map(Into::into), action, ctl, enabled: true })
}

fn monitor_picker(i: &Inputs) -> Ctl {
    let mut items = vec![("Основной".to_string(), false)];
    items.extend(i.monitors.iter().map(|m| (format!("{}{}", m.friendly_name, if m.primary { " · основной" } else { "" }), false)));
    let selected = match &i.settings.monitor_device_name {
        None => 0,
        Some(name) => i.monitors.iter().position(|m| m.device_name.eq_ignore_ascii_case(name)).map_or(0, |p| p + 1),
    };
    Ctl::Picker(items, selected, 190.0)
}

fn agent_rows(i: &Inputs, lines: &mut Vec<Line>) {
    for (agent, a, suffix) in [(Agent::Claude, i.claude, ""), (Agent::Codex, i.codex, " · только ответы на разрешения")] {
        let connected = a.status.connected;
        lines.push(Line::Row(Row {
            label: agent.name().into(),
            sub: Some(format!("{}{suffix}", a.status.text(a.can_touch))),
            action: Action::Agent(agent),
            ctl: Ctl::Button(if connected { "Отключить" } else { "Подключить" }, connected),
            enabled: a.can_touch,
        }));
    }
    if let Some(e) = &i.error {
        lines.push(Line::Note(e.clone(), Role::Danger));
    }
    if let Some((port, false)) = i.server {
        lines.push(Line::Note(format!("Порт {port} занят другой программой — агенты не достучатся до острова"), Role::Danger));
    }
    if i.codex_hint {
        lines.push(Line::Note(crate::agents::hooks::CODEX_TRUST_HINT.into(), Role::Secondary));
    }
}

/// The page's sections and rows, as C# `SettingsWindow.Rebuild` (+ «Форма острова», «Размер острова»).
pub fn sections(i: &Inputs) -> Vec<Section> {
    let s = &i.settings;
    let f = &s.features;
    let mut agents = Vec::new();
    agent_rows(i, &mut agents);
    let timeouts = timeout_options(s.approval_timeout_sec);
    let timeout = timeouts.iter().position(|o| o.0 == s.approval_timeout_sec).unwrap_or(0);
    agents.push(row("Отвечать на разрешения в острове", Some("Кнопки «Разрешить» и «Отклонить» в острове"), Action::ApprovalsInIsland, Ctl::Toggle(s.approvals_in_island)));
    agents.push(row("Время на ответ", Some("Потом вопрос уйдёт в терминал"), Action::ApprovalTimeout, Ctl::Picker(timeouts.into_iter().map(|o| (o.1, false)).collect(), timeout, 100.0)));
    agents.push(row("Чат по умолчанию", None, Action::DefaultChat, Ctl::Segments(PROVIDERS, (s.default_chat_provider == ChatProvider::Codex) as usize, 170.0)));

    let combo = hotkey::find(Some(&s.chat_hotkey_combo)).id;
    let combos = hotkey::ALL.iter().zip(i.busy).map(|(c, busy)| (format!("{}{}", c.id, if busy { " — занято" } else { "" }), busy)).collect();
    let selected = hotkey::ALL.iter().position(|c| c.id == combo).unwrap_or(0);

    let feature = |label: &str, sub: Option<&str>, kind: Kind| row(label, sub, Action::Feature(kind), Ctl::Toggle(f.is_enabled(kind)));
    vec![
        Section {
            title: "Основные",
            lines: vec![
                row("Запускать вместе с Windows", None, Action::Autostart, Ctl::Toggle(s.autostart)),
                row("Монитор", None, Action::Monitor, monitor_picker(i)),
                row("Прятать в полноэкранных приложениях", Some("Игры, видео и презентации"), Action::HideInFullscreen, Ctl::Toggle(s.hide_in_fullscreen)),
                row("Не закрывать вкладки браузера", Some("У развёрнутого окна остров сжимается в полоску"), Action::TuckOverWindows, Ctl::Toggle(s.tuck_over_windows)),
                row("Форма острова", None, Action::IslandShape, Ctl::Segments(SHAPES, s.island_shape as usize, 210.0)),
                row("Вид в простое", None, Action::IdleStyle, Ctl::Segments(IDLE_STYLES, s.idle_style as usize, 210.0)),
                row("Размер острова", None, Action::IslandScale, Ctl::Segments(SIZES, scale_index(s.island_scale), 270.0)),
            ],
        },
        Section {
            title: "Активности",
            lines: vec![
                feature("Музыка", None, Kind::Media),
                feature("ИИ-агенты", Some("Claude Code и Codex"), Kind::Agents),
                feature("Чат", None, Kind::Chat),
                feature("Таймер", None, Kind::Timer),
                feature("Громкость", None, Kind::Volume),
                feature("Батарея", None, Kind::Battery),
                feature("Раскладка и Caps Lock", None, Kind::Keyboard),
                feature("Микрофон и камера", None, Kind::Privacy),
                feature("Загрузки", Some("Готовый файл в папке «Загрузки»"), Kind::Downloads),
                feature("Сеть", Some("Wi-Fi, интернет и VPN"), Kind::Network),
                feature("Наушники Bluetooth", Some("Название и заряд при подключении"), Kind::Headphones),
                feature("Яркость", Some("Только встроенный экран ноутбука"), Kind::Brightness),
            ],
        },
        Section { title: "ИИ-агенты", lines: agents },
        Section {
            title: "Горячая клавиша",
            lines: vec![
                row("Открывать чат сочетанием", None, Action::ChatHotkey, Ctl::Toggle(s.chat_hotkey)),
                Line::Row(Row { label: "Сочетание".into(), sub: Some(i.hotkey_status.clone()), action: Action::HotkeyCombo, ctl: Ctl::Picker(combos, selected, 170.0), enabled: s.chat_hotkey }),
            ],
        },
    ]
}

/// Carries out a choice: `v` is the new switch state (0/1) or the chosen item; buttons ignore it. Settings are saved
/// at once (`update_settings`); the caller then runs `App::after_event` so features, the island and autostart follow.
pub fn apply(ctx: &FeatureCtx, i: &Inputs, action: Action, v: usize) {
    if let Action::Agent(agent) = action {
        Connections::get(ctx).toggle(ctx, agent);
        return;
    }
    let on = v != 0;
    ctx.update_settings(|s| match action {
        Action::Autostart => s.autostart = on,
        Action::Monitor => s.monitor_device_name = v.checked_sub(1).and_then(|k| i.monitors.get(k)).map(|m| m.device_name.clone()),
        Action::HideInFullscreen => s.hide_in_fullscreen = on,
        Action::TuckOverWindows => s.tuck_over_windows = on,
        Action::IdleStyle => s.idle_style = [IdleStyle::Pill, IdleStyle::Sliver, IdleStyle::Hidden][v.min(2)],
        Action::IslandShape => s.island_shape = if v == 0 { IslandShape::Island } else { IslandShape::Notch },
        Action::IslandScale => s.island_scale = SCALES[v.min(2)],
        Action::Feature(kind) => s.features.set(kind, on),
        Action::ApprovalsInIsland => s.approvals_in_island = on,
        Action::ApprovalTimeout => {
            if let Some(o) = timeout_options(s.approval_timeout_sec).get(v) {
                s.approval_timeout_sec = o.0;
            }
        }
        Action::DefaultChat => s.default_chat_provider = if v == 0 { ChatProvider::Claude } else { ChatProvider::Codex },
        Action::ChatHotkey => s.chat_hotkey = on,
        Action::HotkeyCombo => s.chat_hotkey_combo = hotkey::ALL[v.min(hotkey::ALL.len() - 1)].id.into(),
        Action::Agent(_) => {}
    });
}

// ───────── text styles (sizes the island's fonts don't have are drawn scaled) ─────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Style {
    /// Display 26 semibold.
    Title,
    /// 14, wraps.
    Label,
    /// 12, wraps.
    Sub,
    /// 12.5, wraps.
    Note,
    /// 14, one line.
    Value,
    /// 12.5 semibold.
    Segment,
    /// 13 semibold.
    Button,
}

impl Style {
    /// Base font, scale, wraps.
    fn spec(self) -> (Font, f64, bool) {
        match self {
            Style::Title => (Font::Title, 22.0 / 17.0, false),
            Style::Button => (Font::Compact, 1.0, false),
            Style::Label => (Font::Wrapped, 14.0 / 12.0, true),
            Style::Sub => (Font::Wrapped, 1.0, true),
            Style::Note => (Font::Wrapped, 12.5 / 12.0, true),
            Style::Value => (Font::Body, 14.0 / 13.0, false),
            Style::Segment => (Font::Compact, 12.5 / 13.0, false),
        }
    }

    fn height(self, m: &Measure, s: &str, width: f64) -> f64 {
        let (font, k, _) = self.spec();
        m.measure_wrap(s, font, width / k) * k
    }

    fn width(self, m: &Measure, s: &str) -> f64 {
        let (font, k, _) = self.spec();
        m.text_width(s, font) * k
    }
}

/// Draws `f` scaled by `k` about `(x, y)` (absolute: the page draws with the origin at the window's corner).
fn scaled(d: &mut Draw, k: f64, x: f64, y: f64, f: impl FnOnce(&mut Draw)) {
    if (k - 1.0).abs() < 1e-9 {
        return f(d);
    }
    d.set_base(scale_about(k, x, y));
    f(d);
    d.set_base(Matrix3x2::identity());
}

fn draw_text(d: &mut Draw, style: Style, s: &str, r: Rect, c: Rgba) {
    let (font, k, wrap) = style.spec();
    let inner = Rect::new(r.x, r.y, r.w / k, r.h / k);
    scaled(d, k, r.x, r.y, |d| if wrap { d.text_wrap(s, font, inner, c) } else { d.text(s, font, inner, c) });
}

// ───────── layout: a sidebar of sections in the frame, the chosen one on a sheet (card r10, row ≥ 44) ─────────

enum Item {
    Title(Rect, &'static str),
    Card(Rect),
    Sep(Rect),
    Text(Rect, String, Style, Role),
}

pub struct Control {
    pub action: Action,
    pub ctl: Ctl,
    pub enabled: bool,
    /// In page coordinates (before scrolling).
    pub rect: Rect,
}

pub struct Page {
    items: Vec<Item>,
    pub controls: Vec<Control>,
    pub height: f64,
}

const SCROLLBAR_W: f64 = 10.0;
/// The sidebar's width; the sheet starts at its edge.
pub const SIDE: f64 = 200.0;
/// The sheet's inset from the window's top, right and bottom edges.
const INSET: f64 = 8.0;
/// Padding inside the sheet.
const PAD: f64 = 24.0;
/// The widest the column of cards gets.
const COLUMN_MAX: f64 = 600.0;
const NAV_TOP: f64 = 64.0;
const NAV_PITCH: f64 = 36.0;
const NAV_H: f64 = 34.0;
/// One outline icon per section, in the sections' order (Segoe Fluent Icons).
const NAV_ICONS: [&str; 4] = ["\u{E713}", "\u{E71D}", "\u{E99A}", "\u{E765}"];
const PRODUCT: &str = "Dynamic Island";
const POPUP_ITEM_H: f64 = 30.0;

fn ctl_size(ctl: &Ctl, m: &Measure) -> (f64, f64) {
    match ctl {
        Ctl::Toggle(_) => (51.0, 31.0),
        Ctl::Segments(_, _, w) => (*w, 30.0),
        Ctl::Button(t, _) => ((Style::Button.width(m, t) + 28.0).max(96.0).ceil(), 28.0),
        Ctl::Picker(items, sel, min) => {
            let value = items.get(*sel).map_or("", |i| i.0.as_str());
            ((12.0 + Style::Value.width(m, value) + 8.0 + 11.0 + 10.0).max(*min).ceil(), 28.0)
        }
    }
}

/// The sheet in a `w` × `h` window.
pub fn sheet(w: f64, h: f64) -> Rect {
    Rect::new(SIDE, INSET, (w - SIDE - INSET).max(0.0), (h - 2.0 * INSET).max(0.0))
}

/// The sidebar item `i`.
fn nav_rect(i: usize) -> Rect {
    Rect::new(8.0, NAV_TOP + NAV_PITCH * i as f64, SIDE - 16.0, NAV_H)
}

/// `section` on the sheet of a window `width` wide: its name as the page's one title, then its card.
pub fn layout(section: Section, width: f64, m: &Measure) -> Page {
    let (mut items, mut controls) = (Vec::new(), Vec::new());
    let card_x = SIDE + PAD;
    let card_w = (width - SIDE - INSET - 2.0 * PAD).clamp(0.0, COLUMN_MAX);
    let title_h = Style::Title.height(m, section.title, 1000.0);
    items.push(Item::Title(Rect::new(card_x, INSET + PAD - 4.0, card_w, title_h), section.title));
    let mut y = INSET + PAD - 4.0 + title_h + 16.0;
    {
        let card_top = y;
        let card_at = items.len();
        items.push(Item::Card(Rect::default()));
        for (n, line) in section.lines.into_iter().enumerate() {
            if n > 0 {
                items.push(Item::Sep(Rect::new(card_x + 16.0, y, card_w - 16.0, 1.0)));
                y += 1.0;
            }
            let (x0, x1) = (card_x + 16.0, card_x + card_w - 16.0);
            match line {
                Line::Note(text, role) => {
                    let h = Style::Note.height(m, &text, x1 - x0);
                    items.push(Item::Text(Rect::new(x0, y + 8.0, x1 - x0, h + 2.0), text, Style::Note, role));
                    y += 8.0 + h + 10.0;
                }
                Line::Row(r) => {
                    let (cw, ch) = ctl_size(&r.ctl, m);
                    let tw = (x1 - cw - 12.0 - x0).max(1.0);
                    let lh = Style::Label.height(m, &r.label, tw);
                    let sh = r.sub.as_deref().map_or(0.0, |s| 1.0 + Style::Sub.height(m, s, tw));
                    let h = (lh + sh + 16.0).max(44.0).max(ch);
                    let ty = y + (h - lh - sh) / 2.0;
                    items.push(Item::Text(Rect::new(x0, ty, tw, lh + 2.0), r.label, Style::Label, Role::Text));
                    if let Some(sub) = r.sub {
                        items.push(Item::Text(Rect::new(x0, ty + lh + 1.0, tw, sh + 1.0), sub, Style::Sub, Role::Secondary));
                    }
                    controls.push(Control { action: r.action, ctl: r.ctl, enabled: r.enabled, rect: Rect::new(x1 - cw, y + (h - ch) / 2.0, cw, ch) });
                    y += h;
                }
            }
        }
        items[card_at] = Item::Card(Rect::new(card_x, card_top, card_w, y - card_top));
    }
    Page { items, controls, height: y + PAD + INSET }
}

// ───────── the interactive page ─────────

const VK_TAB: u32 = 0x09;
const VK_RETURN: u32 = 0x0D;
const VK_ESCAPE: u32 = 0x1B;
const VK_SPACE: u32 = 0x20;
const VK_PRIOR: u32 = 0x21;
const VK_NEXT: u32 = 0x22;
const VK_END: u32 = 0x23;
const VK_HOME: u32 = 0x24;
const VK_LEFT: u32 = 0x25;
const VK_UP: u32 = 0x26;
const VK_RIGHT: u32 = 0x27;
const VK_DOWN: u32 = 0x28;

/// A choice to carry out with `apply`.
pub type Cmd = (Action, usize);

/// The page with its scroll, focus, open list and animations. Feed it pointer and keys in client DIP; paint it.
pub struct Ui {
    pub inputs: Inputs,
    pub light: bool,
    measure: Rc<Measure>,
    size: (f64, f64),
    page: Page,
    scroll: Scroll,
    focus: Option<Action>,
    /// The focus ring shows after Tab, not after a click.
    ring: bool,
    pressed: Option<Action>,
    /// The open list: its picker and the highlighted item.
    popup: Option<(Action, usize)>,
    /// Swallow the release of the click that closed a list.
    swallow: bool,
    /// Scroll thumb drag: pointer y and offset at the press.
    drag: Option<(f64, f64)>,
    anims: Vec<(Action, Spring)>,
    reduced: bool,
    /// The chosen section; the sidebar's marker slides to it.
    pub tab: usize,
    tab_marker: Spring,
    /// Something changed since the last paint.
    pub dirty: bool,
}

impl Ui {
    pub fn new(inputs: Inputs, light: bool, measure: Rc<Measure>, w: f64, h: f64, reduced: bool) -> Self {
        let page = Page { items: Vec::new(), controls: Vec::new(), height: 0.0 };
        let mut ui = Self { inputs, light, measure, size: (w, h), page, scroll: Scroll::default(), focus: None, ring: false, pressed: None, popup: None, swallow: false, drag: None, anims: Vec::new(), reduced, tab: 0, tab_marker: Spring::new(0.0, 0.3, 0.86), dirty: true };
        ui.relayout();
        ui
    }

    pub fn palette(&self) -> &'static Palette {
        palette(self.light)
    }

    pub fn content_height(&self) -> f64 {
        self.page.height
    }

    pub fn set_inputs(&mut self, inputs: Inputs) {
        if inputs != self.inputs {
            self.inputs = inputs;
            self.relayout();
        }
    }

    pub fn set_light(&mut self, light: bool) {
        self.dirty |= light != self.light;
        self.light = light;
    }

    pub fn resize(&mut self, w: f64, h: f64) {
        if (w, h) != self.size {
            self.size = (w, h);
            self.relayout();
        }
    }

    /// Rebuilds the rows; a scroll bar (10 DIP) takes its width off the page when it overflows, as WPF's.
    fn relayout(&mut self) {
        let (w, h) = self.size;
        let section = || {
            let mut all = sections(&self.inputs);
            all.swap_remove(self.tab.min(all.len() - 1))
        };
        let mut page = layout(section(), w, &self.measure);
        if page.height > h {
            page = layout(section(), w - SCROLLBAR_W, &self.measure);
        }
        self.scroll.set_sizes(page.height, h);
        self.page = page;
        let alive = |a: Option<Action>, page: &Page| a.filter(|a| page.controls.iter().any(|c| c.action == *a && c.enabled));
        self.focus = alive(self.focus, &self.page);
        if alive(self.popup.map(|p| p.0), &self.page).is_none() {
            self.popup = None;
        }
        self.sync_anims();
        self.dirty = true;
    }

    fn sync_anims(&mut self) {
        for c in &self.page.controls {
            let (target, response, damping) = match &c.ctl {
                Ctl::Toggle(on) => (*on as u8 as f64, 0.32, 0.78),
                Ctl::Segments(_, sel, _) => (*sel as f64, 0.36, 0.8),
                _ => continue,
            };
            match self.anims.iter_mut().find(|(a, _)| *a == c.action) {
                Some((_, s)) if self.reduced => s.snap(target),
                Some((_, s)) => s.target = target,
                None => self.anims.push((c.action, Spring::new(target, response, damping))),
            }
        }
    }

    pub fn animating(&self) -> bool {
        !self.tab_marker.at_rest() || self.anims.iter().any(|(_, s)| !s.at_rest())
    }

    /// Opens section `i`: its controls replace the shown ones, the page starts at its top.
    pub fn select(&mut self, i: usize) {
        let n = sections(&self.inputs).len();
        let i = i.min(n - 1);
        if i == self.tab {
            return;
        }
        self.tab = i;
        self.popup = None;
        self.focus = None;
        self.scroll.offset = 0.0;
        if self.reduced {
            self.tab_marker.snap(i as f64);
        } else {
            self.tab_marker.target = i as f64;
        }
        self.relayout();
    }

    /// Ctrl+Tab / Ctrl+Shift+Tab: the next or the previous section, round.
    pub fn cycle(&mut self, back: bool) {
        let n = sections(&self.inputs).len();
        self.select(if back { (self.tab + n - 1) % n } else { (self.tab + 1) % n });
    }

    fn nav_at(&self, x: f64, y: f64) -> Option<usize> {
        (x < SIDE).then(|| (0..NAV_ICONS.len()).find(|&i| nav_rect(i).contains(x, y))).flatten()
    }

    /// Advances the springs; true while any still moves.
    pub fn step(&mut self, dt: f64) -> bool {
        let mut moving = self.tab_marker.step(dt);
        for (_, s) in &mut self.anims {
            moving |= s.step(dt);
        }
        self.dirty = true;
        moving
    }

    fn anim(&self, action: Action) -> Option<f64> {
        self.anims.iter().find(|(a, _)| *a == action).map(|(_, s)| s.value)
    }

    fn view_rect(&self, c: &Control) -> Rect {
        Rect { y: c.rect.y - self.scroll.offset, ..c.rect }
    }

    fn control(&self, action: Action) -> Option<&Control> {
        self.page.controls.iter().find(|c| c.action == action)
    }

    fn hit(&self, x: f64, y: f64) -> Option<&Control> {
        let sheet = sheet(self.size.0, self.size.1);
        self.page.controls.iter().find(|c| c.enabled && sheet.contains(x, y) && self.view_rect(c).contains(x, y))
    }

    fn overflows(&self) -> bool {
        self.scroll.max() > 0.0
    }

    fn thumb(&self) -> Rect {
        let (w, h) = self.size;
        let th = (h * h / self.scroll.content.max(1.0)).clamp(16.0_f64.min(h), h);
        let y = if self.scroll.max() > 0.0 { (h - th) * self.scroll.offset / self.scroll.max() } else { 0.0 };
        Rect::new(w - 8.0, y + 2.0, 6.0, (th - 4.0).max(0.0))
    }

    /// The open list: its box and its items.
    fn popup_geom(&self) -> Option<(Rect, &[(String, bool)], usize)> {
        let (action, highlight) = self.popup?;
        let c = self.control(action)?;
        let Ctl::Picker(items, _, min) = &c.ctl else { return None };
        let face = self.view_rect(c);
        let widest = items.iter().map(|i| 8.0 + 18.0 + Style::Value.width(&self.measure, &i.0) + 14.0).fold(0.0, f64::max);
        let (w, h) = ((widest + 10.0).max(*min).max(face.w).ceil(), 10.0 + POPUP_ITEM_H * items.len() as f64);
        let (vw, vh) = self.size;
        let x = (face.right() - w).min(vw - w - 8.0).max(8.0);
        let below = face.bottom() + 4.0;
        let y = if below + h <= vh - 8.0 || face.y - 4.0 - h < 8.0 { below } else { face.y - 4.0 - h };
        Some((Rect::new(x, y, w, h), items, highlight))
    }

    fn popup_item_at(&self, x: f64, y: f64) -> Option<usize> {
        let (r, items, _) = self.popup_geom()?;
        let i = ((y - r.y - 5.0) / POPUP_ITEM_H).floor();
        (r.contains(x, y) && i >= 0.0 && (i as usize) < items.len()).then_some(i as usize)
    }

    pub fn hand_at(&self, x: f64, y: f64) -> bool {
        if self.popup.is_some() {
            return self.popup_item_at(x, y).is_some();
        }
        self.nav_at(x, y).is_some_and(|i| i != self.tab) || self.hit(x, y).is_some()
    }

    pub fn pointer_move(&mut self, x: f64, y: f64) {
        if let Some((y0, offset0)) = self.drag {
            let track = self.size.1 - self.thumb().h - 4.0;
            if track > 0.0 {
                let to = (offset0 + (y - y0) * self.scroll.max() / track).clamp(0.0, self.scroll.max());
                self.dirty |= to != self.scroll.offset;
                self.scroll.offset = to;
            }
            return;
        }
        if let (Some((a, h)), Some(i)) = (self.popup, self.popup_item_at(x, y)) {
            if i != h {
                self.popup = Some((a, i));
                self.dirty = true;
            }
        }
    }

    pub fn pointer_down(&mut self, x: f64, y: f64) {
        self.ring = false;
        self.pressed = None;
        if self.popup.is_some() {
            if self.popup_item_at(x, y).is_none() {
                // as a WPF popup that doesn't stay open: the click outside only closes it
                self.popup = None;
                self.swallow = true;
                self.dirty = true;
            }
            return;
        }
        if self.overflows() && x >= self.size.0 - SCROLLBAR_W {
            let t = self.thumb();
            if y >= t.y - 2.0 && y <= t.bottom() + 2.0 {
                self.drag = Some((y, self.scroll.offset));
            } else {
                let page = if y < t.y { -self.size.1 } else { self.size.1 };
                self.scroll_by(page);
            }
            return;
        }
        if let Some(i) = self.nav_at(x, y) {
            self.select(i);
            return;
        }
        self.pressed = self.hit(x, y).map(|c| c.action);
        if let Some(a) = self.pressed {
            self.focus = Some(a);
        }
        self.dirty = true;
    }

    pub fn pointer_up(&mut self, x: f64, y: f64) -> Option<Cmd> {
        self.drag = None;
        if std::mem::take(&mut self.swallow) {
            return None;
        }
        if let Some((action, _)) = self.popup {
            let item = self.popup_item_at(x, y)?;
            self.popup = None;
            self.dirty = true;
            return Some((action, item));
        }
        let pressed = self.pressed.take()?;
        let c = self.hit(x, y).filter(|c| c.action == pressed)?;
        let r = self.view_rect(c);
        match &c.ctl {
            Ctl::Segments(items, sel, _) => {
                let seg = (r.w - 4.0) / items.len() as f64;
                let i = (((x - r.x - 2.0) / seg).floor().max(0.0) as usize).min(items.len() - 1);
                (i != *sel).then_some((pressed, i))
            }
            _ => self.activate(pressed),
        }
    }

    /// Space / Enter / a click on a control.
    fn activate(&mut self, action: Action) -> Option<Cmd> {
        let c = self.control(action).filter(|c| c.enabled)?;
        match &c.ctl {
            Ctl::Toggle(on) => Some((action, !on as usize)),
            Ctl::Button(..) => Some((action, 0)),
            Ctl::Segments(items, sel, _) => Some((action, (sel + 1) % items.len())),
            Ctl::Picker(_, sel, _) => {
                self.popup = Some((action, *sel));
                self.dirty = true;
                None
            }
        }
    }

    fn scroll_by(&mut self, dy: f64) {
        let to = (self.scroll.offset + dy).clamp(0.0, self.scroll.max());
        self.dirty |= to != self.scroll.offset;
        self.scroll.offset = to;
    }

    pub fn wheel(&mut self, delta: f64) {
        if self.popup.take().is_some() {
            self.dirty = true;
        }
        self.dirty |= self.scroll.wheel(delta);
    }

    /// Popups close when the window loses the keyboard.
    pub fn deactivate(&mut self) {
        if self.popup.take().is_some() {
            self.dirty = true;
        }
    }

    fn reveal(&mut self, action: Action) {
        let Some(r) = self.control(action).map(|c| c.rect) else { return };
        let (view, o) = (self.size.1, self.scroll.offset);
        if r.y - 8.0 < o {
            self.scroll_by(r.y - 8.0 - o);
        } else if r.bottom() + 8.0 > o + view {
            self.scroll_by(r.bottom() + 8.0 - view - o);
        }
    }

    /// A key press: true when the page used it; a choice to carry out.
    pub fn key(&mut self, vk: u32, shift: bool) -> (bool, Option<Cmd>) {
        if let Some((action, h)) = self.popup {
            let n = match self.control(action).map(|c| &c.ctl) {
                Some(Ctl::Picker(items, ..)) => items.len(),
                _ => 0,
            };
            match vk {
                VK_UP | VK_DOWN if n > 0 => {
                    let h = if vk == VK_UP { h.saturating_sub(1) } else { (h + 1).min(n - 1) };
                    self.popup = Some((action, h));
                }
                VK_RETURN | VK_SPACE => {
                    self.popup = None;
                    self.dirty = true;
                    return (true, Some((action, h)));
                }
                VK_ESCAPE | VK_TAB => self.popup = None,
                _ => return (false, None),
            }
            self.dirty = true;
            return (true, None);
        }
        let enabled: Vec<Action> = self.page.controls.iter().filter(|c| c.enabled).map(|c| c.action).collect();
        match vk {
            VK_TAB if !enabled.is_empty() => {
                let at = self.focus.and_then(|f| enabled.iter().position(|a| *a == f));
                let next = match (at, shift) {
                    (None, false) => 0,
                    (None, true) => enabled.len() - 1,
                    (Some(i), false) => (i + 1) % enabled.len(),
                    (Some(i), true) => (i + enabled.len() - 1) % enabled.len(),
                };
                self.focus = Some(enabled[next]);
                self.ring = true;
                self.reveal(enabled[next]);
                self.dirty = true;
                (true, None)
            }
            VK_SPACE | VK_RETURN => match self.focus {
                Some(a) => {
                    self.ring = true;
                    (true, self.activate(a))
                }
                None => (false, None),
            },
            VK_LEFT | VK_RIGHT => {
                let Some(c) = self.focus.and_then(|a| self.control(a)) else { return (false, None) };
                let cmd = match &c.ctl {
                    Ctl::Segments(items, sel, _) => {
                        let to = if vk == VK_LEFT { sel.saturating_sub(1) } else { (sel + 1).min(items.len() - 1) };
                        (to != *sel).then_some((c.action, to))
                    }
                    Ctl::Toggle(on) => (*on != (vk == VK_RIGHT)).then_some((c.action, (vk == VK_RIGHT) as usize)),
                    _ => None,
                };
                self.ring = true;
                self.dirty = true;
                (true, cmd)
            }
            VK_UP | VK_DOWN => {
                self.scroll_by(if vk == VK_UP { -Scroll::STEP } else { Scroll::STEP });
                (true, None)
            }
            VK_PRIOR | VK_NEXT => {
                self.scroll_by(if vk == VK_PRIOR { -self.size.1 } else { self.size.1 });
                (true, None)
            }
            VK_HOME | VK_END => {
                self.scroll_by(if vk == VK_HOME { -self.scroll.content } else { self.scroll.content });
                (true, None)
            }
            _ => (false, None),
        }
    }

    // ───────── painting ─────────

    /// The frame's sidebar: the product's mark and name, then one row per section, the chosen one on a gray pill.
    fn paint_sidebar(&self, d: &mut Draw, p: &Palette) {
        // the mark: the island itself, a small dark capsule with a blue activity dot at its left
        let mark = Rect::new(18.0, 23.0, 26.0, 9.0);
        d.round(mark, 4.5, if self.light { p.text } else { p.thumb }); // dark: `active` was 1.4:1 on the sidebar
        d.round(Rect::new(mark.x + 3.0, mark.y + 2.5, 4.0, 4.0), 2.0, p.accent);
        draw_text(d, Style::Button, PRODUCT, Rect::new(mark.right() + 9.0, 17.0, SIDE - mark.right() - 20.0, 21.0), p.text);
        let marker = Rect { y: NAV_TOP + NAV_PITCH * self.tab_marker.value, ..nav_rect(0) };
        d.round(marker, 8.0, p.active);
        for (i, section) in sections(&self.inputs).iter().enumerate() {
            let r = nav_rect(i);
            let c = if i == self.tab { p.text } else { p.secondary };
            d.icon(NAV_ICONS[i.min(NAV_ICONS.len() - 1)], 15.0, Rect::new(r.x + 10.0, r.y, 16.0, r.h), c);
            draw_text(d, if i == self.tab { Style::Button } else { Style::Value }, section.title, Rect::new(r.x + 36.0, r.y, r.w - 44.0, r.h), c);
        }
    }

    pub fn paint(&self, d: &mut Draw) {
        let p = self.palette();
        self.paint_sidebar(d, p);
        let (w, h) = self.size;
        let sheet = sheet(w, h);
        d.round(sheet, 12.0, p.edge);
        d.round(Rect::new(sheet.x + 1.0, sheet.y + 1.0, sheet.w - 2.0, sheet.h - 2.0), 11.0, p.sheet);
        d.clip(Rect::new(sheet.x + 1.0, sheet.y + 1.0, sheet.w - 2.0, sheet.h - 2.0), |d| self.paint_sheet(d, p));
        if self.overflows() {
            let s = p.secondary;
            d.round(self.thumb(), 3.0, (s.0, s.1, s.2, s.3 / 2.0));
        }
        self.paint_popup(d, p);
    }

    fn paint_sheet(&self, d: &mut Draw, p: &Palette) {
        let dy = -self.scroll.offset;
        let at = |r: &Rect| Rect { y: r.y + dy, ..*r };
        for item in &self.page.items {
            match item {
                Item::Title(r, t) => draw_text(d, Style::Title, t, at(r), p.text),
                Item::Card(r) => {
                    d.round(at(r), 10.0, p.edge);
                    d.round(Rect::new(r.x + 1.0, r.y + dy + 1.0, r.w - 2.0, r.h - 2.0), 9.0, p.card);
                }
                Item::Sep(r) => d.round(at(r), 0.0, p.separator),
                Item::Text(r, s, style, role) => {
                    let c = match role {
                        Role::Text => p.text,
                        Role::Secondary => p.secondary,
                        Role::Danger => p.danger,
                    };
                    draw_text(d, *style, s, at(r), c);
                }
            }
        }
        for c in &self.page.controls {
            let r = self.view_rect(c);
            if r.bottom() < 0.0 || r.y > self.size.1 {
                continue;
            }
            let saved = d.alpha;
            if !c.enabled {
                d.alpha = saved * 0.4;
            }
            self.paint_control(d, c, r, p);
            d.alpha = saved;
            if self.ring && self.focus == Some(c.action) {
                let k = 3.0;
                let radius = match c.ctl {
                    Ctl::Toggle(_) => 15.5,
                    Ctl::Segments(..) => 15.0,
                    Ctl::Button(..) => 14.0,
                    Ctl::Picker(..) => 8.0,
                };
                d.stroke_round(Rect::new(r.x - k, r.y - k, r.w + 2.0 * k, r.h + 2.0 * k), radius + k, 2.0, p.accent);
            }
        }
    }

    fn paint_control(&self, d: &mut Draw, c: &Control, r: Rect, p: &Palette) {
        match &c.ctl {
            Ctl::Toggle(on) => {
                let t = self.anim(c.action).unwrap_or(*on as u8 as f64).clamp(0.0, 1.0);
                d.round(r, 15.5, SWITCH_OFF);
                d.round(r, 15.5, (p.accent.0, p.accent.1, p.accent.2, p.accent.3 * t as f32)); // on: the product blue, the one selected state
                let knob = Rect::new(r.x + 2.0 + t * 20.0, r.y + 2.0, 27.0, 27.0);
                d.glow(Rect { y: knob.y + 2.0, ..knob }, 13.5, 3.0, (0.0, 0.0, 0.0, 0.25));
                d.round(knob, 13.5, KNOB);
            }
            Ctl::Segments(items, sel, _) => {
                d.round(r, 15.0, p.fill);
                let seg = (r.w - 4.0) / items.len() as f64;
                let pos = self.anim(c.action).unwrap_or(*sel as f64);
                d.round(Rect::new(r.x + 2.0 + pos * seg, r.y + 2.0, seg, r.h - 4.0), 13.0, p.thumb);
                for (i, item) in items.iter().enumerate() {
                    let w = Style::Segment.width(&self.measure, item).min(seg - 4.0);
                    let cx = r.x + 2.0 + seg * (i as f64 + 0.5);
                    draw_text(d, Style::Segment, item, Rect::new(cx - w / 2.0, r.y, w + 1.0, r.h), p.text);
                }
            }
            Ctl::Button(label, danger) => {
                d.round(r, 14.0, p.fill);
                let w = Style::Button.width(&self.measure, label);
                draw_text(d, Style::Button, label, Rect::new(r.x + (r.w - w) / 2.0, r.y, w + 1.0, r.h), if *danger { p.danger } else { p.accent });
            }
            Ctl::Picker(items, sel, _) => {
                d.round(r, 8.0, p.fill);
                let value = items.get(*sel).map_or("", |i| i.0.as_str());
                let chevron_x = r.right() - 10.0 - 11.0;
                let w = Style::Value.width(&self.measure, value).min(chevron_x - 8.0 - r.x - 12.0);
                draw_text(d, Style::Value, value, Rect::new(chevron_x - 8.0 - w, r.y, w + 1.0, r.h), p.secondary);
                d.icon("\u{E70D}", 11.0, Rect::new(chevron_x, r.y + 1.0, 11.0, r.h), p.secondary);
            }
        }
    }

    fn paint_popup(&self, d: &mut Draw, p: &Palette) {
        let Some((r, items, highlight)) = self.popup_geom() else { return };
        let selected = match self.popup.and_then(|(a, _)| self.control(a)).map(|c| &c.ctl) {
            Some(Ctl::Picker(_, sel, _)) => *sel,
            _ => usize::MAX,
        };
        d.glow(Rect { y: r.y + 4.0, ..r }, 10.0, 14.0, (0.0, 0.0, 0.0, if self.light { 0.12 } else { 0.3 }));
        d.round(r, 10.0, p.card);
        d.stroke_round(Rect::new(r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0), 10.0, 1.0, p.separator);
        for (i, (label, dim)) in items.iter().enumerate() {
            let row = Rect::new(r.x + 5.0, r.y + 5.0 + POPUP_ITEM_H * i as f64, r.w - 10.0, POPUP_ITEM_H);
            if i == highlight {
                d.round(row, 6.0, p.fill);
            }
            if i == selected {
                d.icon("\u{E73E}", 11.0, Rect::new(row.x + 8.0, row.y, 11.0, row.h), p.accent);
            }
            let x = row.x + 8.0 + 18.0;
            draw_text(d, Style::Value, label, Rect::new(x, row.y, row.right() - 14.0 - x, row.h), if *dim { p.secondary } else { p.text });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::args::AppArgs;
    use crate::app::paths::AppPaths;
    use crate::app::settings::SettingsStore;
    use crate::app::ui_thread::Poster;

    fn ctx(tag: &str) -> (FeatureCtx, SettingsStore) {
        let dir = std::env::temp_dir().join(format!("di-settings-ui-{tag}-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&dir);
        let paths = AppPaths::new(Some(&dir), Some(&dir.join("claude.json")), Some(&dir.join("codex")));
        let store = SettingsStore::new(dir.join("settings.json"));
        let (poster, _jobs) = Poster::channel();
        let ctx = FeatureCtx::new(paths, AppArgs::default(), AppSettings::default(), SettingsStore::new(dir.join("settings.json")), poster);
        (ctx, store)
    }

    fn rows(i: &Inputs) -> Vec<Row> {
        sections(i).into_iter().flat_map(|s| s.lines).filter_map(|l| if let Line::Row(r) = l { Some(r) } else { None }).collect()
    }

    fn notes(i: &Inputs) -> Vec<(String, Role)> {
        sections(i).into_iter().flat_map(|s| s.lines).filter_map(|l| if let Line::Note(t, r) = l { Some((t, r)) } else { None }).collect()
    }

    fn ui(i: Inputs) -> Ui {
        Ui::new(i, true, Rc::new(Measure::new()), 760.0, 640.0, true)
    }

    /// Presses and releases at the center of `action`'s control, scrolled into view (`dx` from the center).
    fn click(u: &mut Ui, action: Action, dx: f64) -> Option<Cmd> {
        u.reveal(action);
        let r = u.view_rect(u.control(action).unwrap());
        let (x, y) = (r.x + r.w / 2.0 + dx, r.cy());
        u.pointer_down(x, y);
        u.pointer_up(x, y)
    }

    #[test]
    fn the_page_has_every_csharp_row_every_switch_and_the_size_segments() {
        let i = Inputs::sample();
        let titles: Vec<_> = sections(&i).iter().map(|s| s.title).collect();
        assert_eq!(titles, ["Основные", "Активности", "ИИ-агенты", "Горячая клавиша"]);
        let rows = rows(&i);
        assert_eq!(rows.iter().filter(|r| matches!(r.ctl, Ctl::Toggle(_))).count(), 1 + 2 + 12 + 1 + 1, "autostart, fullscreen + tuck, 12 activities, approvals, hotkey");
        let segments: Vec<_> = rows.iter().filter_map(|r| if let Ctl::Segments(items, sel, _) = r.ctl { Some((items, sel)) } else { None }).collect();
        assert_eq!(segments, [(SHAPES, 0), (IDLE_STYLES, 0), (SIZES, 1), (PROVIDERS, 0)]);
        assert_eq!(IDLE_STYLES, ["Капсула", "Полоска", "Скрыт"]);
        assert_eq!(SIZES, ["Маленький", "Обычный", "Крупный"]);
        let labels: Vec<_> = rows.iter().map(|r| r.label.as_str()).collect();
        for l in ["Запускать вместе с Windows", "Монитор", "Форма острова", "Размер острова", "Загрузки", "Claude Code", "Codex", "Время на ответ", "Чат по умолчанию", "Сочетание"] {
            assert!(labels.contains(&l), "{l}");
        }
        let codex = rows.iter().find(|r| r.label == "Codex").unwrap();
        assert_eq!(codex.sub.as_deref(), Some("Найден, не подключён · только ответы на разрешения"));
        assert_eq!(codex.ctl, Ctl::Button("Подключить", false));
    }

    #[test]
    fn a_click_on_a_switch_saves_at_once_and_turns_a_feature_off() {
        let (ctx, store) = ctx("switch");
        let mut u = ui(Inputs::sample());
        let cmd = click(&mut u, Action::Autostart, 0.0);
        assert_eq!(cmd, Some((Action::Autostart, 0)));
        apply(&ctx, &u.inputs, Action::Autostart, 0);
        assert!(!store.load().autostart, "saved to settings.json");
        assert!(u.control(Action::Feature(Kind::Timer)).is_none(), "only the chosen section is on the sheet");
        let nav = nav_rect(1);
        u.pointer_down(nav.x + 40.0, nav.cy());
        assert_eq!(u.pointer_up(nav.x + 40.0, nav.cy()), None, "a sidebar click changes no setting");
        assert_eq!(u.tab, 1, "it opens «Активности»");
        let cmd = click(&mut u, Action::Feature(Kind::Timer), 0.0).unwrap();
        apply(&ctx, &u.inputs, cmd.0, cmd.1);
        assert!(!store.load().features.timer);
        assert!(ctx.take_settings_changed(), "the app is told to apply them");
    }

    #[test]
    fn island_size_segments_are_085_1_and_12() {
        let (ctx, store) = ctx("size");
        let mut u = ui(Inputs::sample());
        let w = u.control(Action::IslandScale).unwrap().rect.w;
        let cmd = click(&mut u, Action::IslandScale, w / 3.0).unwrap();
        assert_eq!(cmd, (Action::IslandScale, 2), "the right third is «Крупный»");
        apply(&ctx, &u.inputs, cmd.0, cmd.1);
        assert_eq!(store.load().island_scale, 1.2);
        apply(&ctx, &u.inputs, Action::IslandScale, 0);
        assert_eq!(store.load().island_scale, 0.85);
        assert_eq!((scale_index(0.85), scale_index(1.0), scale_index(1.2), scale_index(1.05)), (0, 1, 2, 1));
    }

    #[test]
    fn island_shape_switches_to_the_notch_and_back() {
        let (ctx, store) = ctx("shape");
        let mut u = ui(Inputs::sample());
        let w = u.control(Action::IslandShape).unwrap().rect.w;
        let cmd = click(&mut u, Action::IslandShape, w / 4.0).unwrap();
        assert_eq!(cmd, (Action::IslandShape, 1), "the right half is «Монобровь»");
        apply(&ctx, &u.inputs, cmd.0, cmd.1);
        assert_eq!(store.load().island_shape, IslandShape::Notch);
        apply(&ctx, &u.inputs, Action::IslandShape, 0);
        assert_eq!(store.load().island_shape, IslandShape::Island);
    }

    #[test]
    fn a_hand_set_timeout_joins_the_choices_in_order() {
        let labels = |v: Vec<(i32, String)>| v.into_iter().map(|o| o.1).collect::<Vec<_>>();
        assert_eq!(labels(timeout_options(60)), ["15 с", "30 с", "1 мин", "2 мин", "5 мин"]);
        assert_eq!(labels(timeout_options(45)), ["15 с", "30 с", "45 с", "1 мин", "2 мин", "5 мин"]);
    }

    #[test]
    fn busy_combos_errors_and_a_busy_port_are_shown() {
        let mut i = Inputs::sample();
        i.busy[0] = true;
        i.error = Some("Не удалось подключить".into());
        i.server = Some((47909, false));
        let combo = rows(&i).into_iter().find(|r| r.action == Action::HotkeyCombo).unwrap();
        let Ctl::Picker(items, ..) = combo.ctl else { panic!() };
        assert_eq!(items[0], ("Ctrl+Alt+Space — занято".to_string(), true));
        assert_eq!(items[1], ("Ctrl+Shift+Space".to_string(), false));
        let notes = notes(&i);
        assert!(notes.contains(&("Не удалось подключить".into(), Role::Danger)));
        assert!(notes.iter().any(|(t, _)| t.contains("47909") && t.contains("занят")));
    }

    #[test]
    fn tab_moves_the_focus_space_toggles_and_a_list_opens_and_picks_with_keys() {
        let mut u = ui(Inputs::sample());
        assert_eq!(u.key(VK_TAB, false), (true, None));
        assert_eq!(u.focus, Some(Action::Autostart));
        assert_eq!(u.key(VK_SPACE, false), (true, Some((Action::Autostart, 0))));
        u.key(VK_TAB, false);
        assert_eq!(u.focus, Some(Action::Monitor));
        assert_eq!(u.key(VK_RETURN, false), (true, None), "opens the list");
        assert!(u.popup.is_some());
        assert_eq!(u.key(VK_ESCAPE, false), (true, None));
        assert!(u.popup.is_none());
        u.key(VK_TAB, true);
        assert_eq!(u.focus, Some(Action::Autostart), "Shift+Tab goes back");
        u.key(VK_TAB, true);
        assert_eq!(u.focus, Some(Action::IslandScale), "wraps to the last of the section");
        u.cycle(true);
        assert_eq!((u.tab, u.focus), (3, None), "Ctrl+Shift+Tab: the previous section, round, nothing focused");
        u.key(VK_TAB, true);
        assert_eq!(u.focus, Some(Action::HotkeyCombo));
        u.key(VK_RETURN, false);
        u.key(VK_DOWN, false);
        assert_eq!(u.key(VK_RETURN, false), (true, Some((Action::HotkeyCombo, 1))));
    }

    #[test]
    fn the_page_scrolls_by_wheel_and_by_dragging_the_bar() {
        let mut u = Ui::new(Inputs::sample(), true, Rc::new(Measure::new()), 760.0, 300.0, true);
        u.select(1);
        assert!(u.content_height() > 300.0, "taller than the window");
        u.wheel(-120.0);
        assert_eq!(u.scroll.offset, Scroll::STEP);
        let t = u.thumb();
        u.pointer_down(t.x + 3.0, t.cy());
        u.pointer_move(t.x + 3.0, t.cy() + 1000.0);
        assert_eq!(u.scroll.offset, u.scroll.max(), "dragged to the end");
        u.pointer_up(t.x + 3.0, t.cy() + 1000.0);
    }
}
