//! Полка: files dropped on the island, up to 24, kept in `shelf.json`; click opens, × removes, «Очистить», drag a
//! row out into Explorer or an app (C# `ShelfFeature`, `ShelfStore`).

use super::{Area, Feature, FeatureCtx, Kind, Pointer, PointerKind};
use crate::app::log;
use crate::platform::{dragout, shellicons};
use crate::ui::render::{Draw, Font, Point, Rect, Rgba};
use crate::ui::widgets::{Scroll, BLACK, BUTTON_FILL, BUTTON_FILL_ON, SECONDARY, WHITE};
use std::path::{Path, PathBuf};
use std::time::Instant;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Storage::FileSystem::GetDriveTypeW;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXDRAG, SM_CYDRAG, SW_SHOWNORMAL};

/// Paths on the shelf, newest first, max 24, no duplicates (case-insensitive); `shelf.json` is a JSON array of
/// paths, written atomically. C# `ShelfStore`.
pub struct ShelfStore {
    file: PathBuf,
    items: Vec<String>,
}

impl ShelfStore {
    pub const MAX_ITEMS: usize = 24;

    /// Reads `file`; a missing or broken one gives an empty shelf.
    pub fn new(file: &Path) -> Self {
        let mut items: Vec<String> = match std::fs::read_to_string(file) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                log::warn(format!("shelf.json unreadable — starting with an empty shelf: {e}"));
                Vec::new()
            }),
            Err(_) => Vec::new(),
        };
        items.truncate(Self::MAX_ITEMS);
        Self { file: file.to_path_buf(), items }
    }

    pub fn items(&self) -> &[String] {
        &self.items
    }

    /// A batch goes to the top in its own order; an item already there moves up.
    pub fn add(&mut self, paths: &[String]) {
        for p in paths.iter().rev().filter(|p| !p.trim().is_empty()) {
            self.items.retain(|i| !same(i, p));
            self.items.insert(0, p.clone());
        }
        self.items.truncate(Self::MAX_ITEMS);
        self.save();
    }

    pub fn remove(&mut self, path: &str) {
        let before = self.items.len();
        self.items.retain(|i| !same(i, path));
        if self.items.len() != before {
            self.save();
        }
    }

    pub fn clear(&mut self) {
        if !self.items.is_empty() {
            self.items.clear();
            self.save();
        }
    }

    /// Drops entries that `is_gone`; returns how many. File system calls — keep it off the UI thread.
    pub fn prune_missing(&mut self) -> usize {
        let before = self.items.len();
        self.items.retain(|p| !Self::is_gone(p));
        let n = before - self.items.len();
        if n > 0 {
            self.save();
        }
        n
    }

    /// The item was deleted: its folder is there, the item is not. Network paths (UNC, mapped drives) are never
    /// checked — a dead share costs a network timeout; an unreachable folder (drive out) keeps the item too.
    pub fn is_gone(path: &str) -> bool {
        if is_network(path) || Path::new(path).exists() {
            return false;
        }
        let Ok(full) = std::path::absolute(path) else { return false };
        let full = full.to_string_lossy();
        Path::new(full.trim_end_matches(['\\', '/'])).parent().is_some_and(Path::is_dir)
    }

    fn save(&self) {
        let write = || -> std::io::Result<()> {
            if let Some(dir) = self.file.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let tmp = self.file.with_extension("json.tmp");
            std::fs::write(&tmp, serde_json::to_string_pretty(&self.items)?)?;
            std::fs::rename(&tmp, &self.file)
        };
        if let Err(e) = write() {
            log::error(format!("shelf save: {e}"));
        }
    }
}

// ponytail: Unicode lowercase stands in for .NET OrdinalIgnoreCase; differs only for exotic case pairs
fn same(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

fn is_network(path: &str) -> bool {
    const DRIVE_NO_ROOT_DIR: u32 = 1;
    const DRIVE_REMOTE: u32 = 4;
    if path.starts_with("\\\\") || path.starts_with("//") {
        return true; // \\server\share, \\?\UNC\… (and \\?\C:\ — not worth telling apart)
    }
    let b = path.as_bytes();
    if b.len() < 2 || b[1] != b':' || !b[0].is_ascii_alphabetic() {
        return false;
    }
    // a mapped or vanished drive letter; the local mount table answers, no round trip to the server
    let root: Vec<u16> = format!("{}:\\", &path[..1]).encode_utf16().chain([0]).collect();
    matches!(unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) }, DRIVE_REMOTE | DRIVE_NO_ROOT_DIR)
}

const VISIBLE_ROWS: usize = 4;
const ROW_H: f64 = 38.0;
const HEADER_H: f64 = 36.0;
/// Page width (`ui::stage`: 560 − 2 × 20).
const PAGE_W: f64 = 520.0;
const BLUE: Rgba = (0.039, 0.518, 1.0, 1.0);
const ICON_REMOVE: &str = "\u{E711}";
const ICON_DROP: &str = "\u{E896}";

/// What the pointer is over on the page.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Clear,
    Row(usize),
    Remove(usize),
}

pub struct ShelfFeature {
    ctx: FeatureCtx,
    store: Option<ShelfStore>,
    /// What the page shows, newest first (the store's items; demo data in demos).
    items: Vec<String>,
    drag_over: bool,
    scroll: Scroll,
    hover: Option<Hit>,
    /// Pressed here; moving a row past the drag distance drags the file out.
    pressed: Option<(Hit, Point)>,
    /// The page was on screen at the last tick (opening it checks for deleted files).
    page_shown: bool,
}

impl ShelfFeature {
    pub fn new(ctx: &FeatureCtx) -> Self {
        Self { ctx: ctx.clone(), store: None, items: Vec::new(), drag_over: false, scroll: Scroll::default(), hover: None, pressed: None, page_shown: false }
    }

    fn store(&mut self) -> &mut ShelfStore {
        let file = &self.ctx.paths().shelf_file;
        self.store.get_or_insert_with(|| ShelfStore::new(file))
    }

    fn sync(&mut self) {
        self.items = self.store().items().to_vec();
        self.ctx.hub().redraw(); // the page height follows the number of rows
    }

    /// Removes `gone` (checked on a thread) from the shelf.
    fn drop_gone(&mut self, gone: Vec<String>) {
        gone.iter().for_each(|p| self.store().remove(p));
        self.sync();
    }

    /// Existence checks never run on the UI thread: a dead share would freeze the island for its network timeout.
    fn prune_in_background(&self) {
        let (paths, poster) = (self.items.clone(), self.ctx.poster());
        std::thread::spawn(move || {
            let gone: Vec<String> = paths.into_iter().filter(|p| ShelfStore::is_gone(p)).collect();
            if !gone.is_empty() {
                poster.post_feature::<ShelfFeature>(move |f, _| f.drop_gone(gone));
            }
        });
    }

    /// A click: the check and `ShellExecuteW` run on a thread — on a dead share they block just the same.
    fn open(&self, path: String) {
        if self.ctx.is_demo() {
            return;
        }
        let poster = self.ctx.poster();
        std::thread::spawn(move || {
            if ShelfStore::is_gone(&path) {
                return poster.post_feature::<ShelfFeature>(move |f, _| f.drop_gone(vec![path]));
            }
            let wide = HSTRING::from(path.as_str());
            unsafe {
                _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
                if ShellExecuteW(None, w!("open"), &wide, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL).0 as usize <= 32 {
                    log::warn(format!("shelf open failed: {path}"));
                }
            }
        });
    }

    fn drag_out(&mut self, path: &str) {
        self.ctx.hub().set_pinned(Kind::Shelf, true); // the panel stays while the user drags
        if let Err(e) = dragout::drag_out(Path::new(path)) {
            log::warn(format!("shelf drag out: {e}"));
        }
        self.ctx.hub().set_pinned(Kind::Shelf, false);
    }

    /// The list's visible part.
    fn list_view(&self, r: Rect) -> Rect {
        Rect::new(r.x, r.y + HEADER_H, r.w, self.items.len().min(VISIBLE_ROWS) as f64 * ROW_H)
    }

    fn clear_rect(width: f64, r: Rect) -> Rect {
        Rect::new(r.right() - width, r.y + 1.0, width, 26.0)
    }

    fn clear_width(text_width: f64) -> f64 {
        text_width + 28.0
    }

    fn hit(&self, p: Point) -> Option<Hit> {
        let r = Rect::new(0.0, 0.0, PAGE_W, self.page_height());
        let clear_w = Self::clear_width(self.ctx.measure().text_width("Очистить", Font::Compact));
        if !self.items.is_empty() && Self::clear_rect(clear_w, r).contains_pt(p) {
            return Some(Hit::Clear);
        }
        let view = self.list_view(r);
        if !view.contains_pt(p) {
            return None;
        }
        let i = ((p.y - view.y + self.scroll.offset) / ROW_H) as usize;
        let row = Rect::new(view.x, view.y + i as f64 * ROW_H - self.scroll.offset, view.w, ROW_H - 4.0);
        if i >= self.items.len() || !row.contains_pt(p) {
            return None;
        }
        Some(if remove_rect(row).contains_pt(p) { Hit::Remove(i) } else { Hit::Row(i) })
    }
}

/// The × of a row.
fn remove_rect(row: Rect) -> Rect {
    Rect::new(row.right() - 26.0 - 4.0, row.cy() - 13.0, 26.0, 26.0)
}

impl Feature for ShelfFeature {
    fn kind(&self) -> Kind {
        Kind::Shelf
    }

    fn title(&self) -> &'static str {
        "Полка"
    }

    fn glyph(&self) -> &'static str {
        "\u{E8B7}"
    }

    fn has_page(&self) -> bool {
        true
    }

    fn compact_width(&self) -> f64 {
        300.0
    }

    fn page_height(&self) -> f64 {
        (HEADER_H + self.items.len().min(VISIBLE_ROWS) as f64 * ROW_H).max(96.0)
    }

    fn draw_page(&mut self, d: &mut Draw, r: Rect) {
        d.text("Полка", Font::Title, Rect::new(r.x, r.y, r.w, 28.0), WHITE);
        if self.items.is_empty() {
            let hint = "Перетащите файлы на остров — они останутся здесь";
            let w = d.text_width(hint, Font::Caption) + 1.0;
            d.text(hint, Font::Caption, Rect::new(r.x + (r.w - w) / 2.0, r.y + HEADER_H + 14.0, w, 15.0), SECONDARY);
        } else {
            let clear = Self::clear_rect(Self::clear_width(d.text_width("Очистить", Font::Compact)), r);
            d.round(clear, 13.0, if self.hover == Some(Hit::Clear) { BUTTON_FILL_ON } else { BUTTON_FILL });
            d.text("Очистить", Font::Compact, Rect::new(clear.x + 14.0, clear.y, clear.w - 27.0, clear.h), WHITE);
            let view = self.list_view(r);
            self.scroll.set_sizes(self.items.len() as f64 * ROW_H, view.h);
            let (items, hover, offset) = (&self.items, self.hover, self.scroll.offset);
            d.clip(view, |d| {
                d.offset(0.0, -offset, |d| {
                    for (i, path) in items.iter().enumerate() {
                        let row = Rect::new(view.x, view.y + i as f64 * ROW_H, view.w, ROW_H - 4.0);
                        if matches!(hover, Some(Hit::Row(h) | Hit::Remove(h)) if h == i) {
                            d.round(row, 8.0, BUTTON_FILL);
                        }
                        // ponytail: a folder is told by name (no extension), as in C# — no disk access while drawing
                        let folder = Path::new(path).extension().is_none();
                        if let Some(icon) = shellicons::icon(path, folder) {
                            d.image(icon.id, &icon.bgra, icon.w, icon.h, Rect::new(row.x + 6.0, row.cy() - 10.0, 20.0, 20.0), 0.0);
                        }
                        let trimmed = path.trim_end_matches(['\\', '/']);
                        let name = Path::new(trimmed).file_name().map(|n| n.to_string_lossy().into_owned()).filter(|n| !n.is_empty()).unwrap_or_else(|| path.clone());
                        d.text(&name, Font::Body, Rect::new(row.x + 32.0, row.y, row.w - 32.0 - 26.0 - 4.0 - 8.0, row.h), WHITE);
                        let remove = remove_rect(row);
                        if hover == Some(Hit::Remove(i)) {
                            d.round(remove, 13.0, BUTTON_FILL_ON);
                        }
                        d.icon(ICON_REMOVE, 11.0, remove, WHITE);
                    }
                });
            });
            self.scroll.bar(d, view);
        }
        if self.drag_over {
            // the drop zone hides the list while a drag is over the island
            d.round(r, 0.0, BLACK);
            let zone = Rect::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, r.h - 2.0);
            d.round(zone, 14.0, (BLUE.0, BLUE.1, BLUE.2, 0.1));
            // ponytail: solid outline — C# draws it dashed; `Draw` has no dash style
            d.stroke_round(zone, 14.0, 1.5, BLUE);
            let text = "Отпустите, чтобы положить на полку";
            let w = d.text_width(text, Font::Compact) + 1.0;
            let top = r.cy() - (22.0 + 6.0 + 17.0) / 2.0;
            d.icon(ICON_DROP, 22.0, Rect::new(r.x, top, r.w, 22.0), BLUE);
            d.text(text, Font::Compact, Rect::new(r.x + (r.w - w) / 2.0, top + 28.0, w, 17.0), BLUE);
        }
    }

    fn draw_bubble(&mut self, d: &mut Draw, r: Rect) {
        d.icon(self.glyph(), 15.0, r, BLUE);
    }

    fn on_pointer(&mut self, ev: &Pointer, area: Area) -> bool {
        if area != Area::Page {
            return false;
        }
        match ev.kind {
            PointerKind::Wheel(delta) => self.scroll.wheel(delta),
            PointerKind::Move => {
                if let Some((Hit::Row(i), at)) = self.pressed {
                    let (dx, dy) = unsafe { (GetSystemMetrics(SM_CXDRAG) as f64, GetSystemMetrics(SM_CYDRAG) as f64) };
                    if (ev.pos.x - at.x).abs() >= dx || (ev.pos.y - at.y).abs() >= dy {
                        self.pressed = None;
                        if let Some(path) = self.items.get(i).cloned() {
                            self.drag_out(&path);
                        }
                    }
                    return true;
                }
                self.hover = self.hit(ev.pos);
                false
            }
            PointerKind::Leave => {
                (self.hover, self.pressed) = (None, None);
                false
            }
            PointerKind::Down => {
                self.pressed = self.hit(ev.pos).map(|h| (h, ev.pos));
                self.pressed.is_some()
            }
            PointerKind::Up => {
                let (pressed, now) = (self.pressed.take().map(|p| p.0), self.hit(ev.pos));
                if pressed.is_none() || pressed != now {
                    return pressed.is_some();
                }
                match now {
                    Some(Hit::Clear) => {
                        self.store().clear();
                        self.sync();
                    }
                    Some(Hit::Remove(i)) => {
                        if let Some(p) = self.items.get(i).cloned() {
                            self.store().remove(&p);
                            self.sync();
                        }
                    }
                    Some(Hit::Row(i)) => {
                        if let Some(p) = self.items.get(i).cloned() {
                            self.open(p);
                        }
                    }
                    None => {}
                }
                true
            }
        }
    }

    fn on_drag(&mut self, over: bool) -> bool {
        self.drag_over = over;
        over
    }

    fn on_drop(&mut self, paths: &[PathBuf]) -> bool {
        let paths: Vec<String> = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        self.store().add(&paths);
        self.sync();
        true
    }

    fn tick(&mut self, _now: Instant) -> bool {
        let shown = self.ctx.visible_area(Kind::Shelf) == Some(Area::Page);
        if shown && !self.page_shown && !self.ctx.is_demo() {
            self.prune_in_background();
        }
        self.page_shown = shown;
        false
    }

    fn start(&mut self, _ctx: &FeatureCtx) {
        self.sync();
        self.prune_in_background();
    }

    fn stop(&mut self, _ctx: &FeatureCtx) {
        (self.drag_over, self.hover, self.pressed) = (false, None, None);
    }

    fn demo(&mut self, ctx: &FeatureCtx, scenario: &str) {
        if !matches!(scenario, "shelf" | "shelf-drop") {
            return;
        }
        self.items = ["C:\\Users\\demo\\Документы\\Отчёт за квартал.pdf", "C:\\Users\\demo\\Изображения\\Скриншот 2026-11-07.png", "C:\\Users\\demo\\Загрузки\\installer-setup.exe", "C:\\Users\\demo\\Проекты\\Лендинг"].map(String::from).to_vec();
        self.drag_over = scenario == "shelf-drop";
        let mut hub = ctx.hub();
        hub.request_page(Kind::Shelf);
        hub.set_pinned(Kind::Shelf, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// C# `ShelfStoreTests`: a fresh folder per test.
    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("di-shelf-{name}-{}", std::process::id()));
            _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn json(&self) -> PathBuf {
            self.0.join("shelf.json")
        }
        fn store(&self) -> ShelfStore {
            ShelfStore::new(&self.json())
        }
        fn make(&self, name: &str) -> String {
            let p = self.0.join(name);
            std::fs::write(&p, "x").unwrap();
            p.to_string_lossy().into_owned()
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn v(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn newest_first_and_a_batch_keeps_its_own_order() {
        let d = Dir::new("order");
        let mut s = d.store();
        s.add(&v(&["C:\\a", "C:\\b"]));
        s.add(&v(&["C:\\c"]));
        assert_eq!(s.items(), v(&["C:\\c", "C:\\a", "C:\\b"]));
    }

    #[test]
    fn adding_again_moves_to_the_top_without_a_duplicate_case_insensitively() {
        let d = Dir::new("dup");
        let mut s = d.store();
        s.add(&v(&["C:\\a", "C:\\b"]));
        s.add(&v(&["c:\\B"]));
        assert_eq!(s.items(), v(&["c:\\B", "C:\\a"]));
    }

    #[test]
    fn keeps_at_most_24_dropping_the_oldest() {
        let d = Dir::new("max");
        let mut s = d.store();
        s.add(&(1..=30).map(|i| format!("C:\\f{i}")).collect::<Vec<_>>());
        assert_eq!(s.items().len(), 24);
        assert_eq!(s.items()[0], "C:\\f1");
        assert_eq!(s.items()[23], "C:\\f24");
    }

    #[test]
    fn survives_a_restart_as_a_json_array_of_paths() {
        let d = Dir::new("restart");
        d.store().add(&v(&["C:\\a", "C:\\b"]));
        assert_eq!(d.store().items(), v(&["C:\\a", "C:\\b"]));
        let json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(d.json()).unwrap()).unwrap();
        assert_eq!(json, serde_json::json!(["C:\\a", "C:\\b"]));
    }

    #[test]
    fn remove_and_clear_persist() {
        let d = Dir::new("remove");
        let mut s = d.store();
        s.add(&v(&["C:\\a", "C:\\b", "C:\\c"]));
        s.remove("c:\\B");
        assert_eq!(d.store().items(), v(&["C:\\a", "C:\\c"]));
        s.clear();
        assert!(d.store().items().is_empty());
    }

    #[test]
    fn prune_missing_drops_deleted_files_and_reports_how_many() {
        let d = Dir::new("prune");
        let (keep, gone) = (d.make("keep.txt"), d.make("gone.txt"));
        let mut s = d.store();
        s.add(&[keep.clone(), gone.clone()]);
        std::fs::remove_file(&gone).unwrap();
        assert_eq!(s.prune_missing(), 1);
        assert_eq!(s.items(), [keep.clone()]);
        assert_eq!(d.store().items(), [keep]);
        assert_eq!(s.prune_missing(), 0);
    }

    #[test]
    fn prune_missing_never_checks_network_paths_and_keeps_items_whose_folder_is_unreachable() {
        let d = Dir::new("network");
        let share = "\\\\di-test.invalid\\share\\Отчёт.pdf".to_string(); // a share that does not answer
        let no_folder = d.0.join("unplugged").join("a.txt").to_string_lossy().into_owned(); // drive out, tree moved
        let gone = d.make("gone.txt");
        std::fs::remove_file(&gone).unwrap(); // folder here, file not: the only one dropped
        let mut s = d.store();
        s.add(&[share.clone(), no_folder.clone(), gone]);
        let started = Instant::now();
        assert_eq!(s.prune_missing(), 1);
        assert!(started.elapsed().as_millis() < 500, "the share was looked up");
        assert_eq!(s.items(), [share.clone(), no_folder]);
        assert!(!ShelfStore::is_gone(&share));
    }

    #[test]
    fn folders_count_as_existing() {
        let d = Dir::new("folder");
        let mut s = d.store();
        s.add(&[d.0.to_string_lossy().into_owned()]);
        assert_eq!(s.prune_missing(), 0);
        assert_eq!(s.items().len(), 1);
    }

    #[test]
    fn a_corrupt_file_gives_an_empty_shelf_and_does_not_panic() {
        let d = Dir::new("corrupt");
        std::fs::write(d.json(), "{not json").unwrap();
        let mut s = d.store();
        assert!(s.items().is_empty());
        s.add(&v(&["C:\\a"]));
        assert_eq!(d.store().items(), v(&["C:\\a"]));
    }
}
