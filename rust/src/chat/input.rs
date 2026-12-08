//! The chat input field model: text, caret and selection in chars (a char is a whole code point, so an emoji or a
//! surrogate pair is one step). Keys map onto it in `features::chat`; drawing and hit-testing are the feature's.

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextInput {
    text: String,
    caret: usize,
    /// The other end of the selection; == caret when nothing is selected.
    anchor: usize,
}

impl TextInput {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn caret(&self) -> usize {
        self.caret
    }

    fn len(&self) -> usize {
        self.text.chars().count()
    }

    fn byte(&self, i: usize) -> usize {
        self.text.char_indices().nth(i).map_or(self.text.len(), |(b, _)| b)
    }

    /// Ordered `(from, to)`; empty when `from == to`.
    pub fn selection(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }

    pub fn selected(&self) -> &str {
        let (a, b) = self.selection();
        &self.text[self.byte(a)..self.byte(b)]
    }

    /// Replaces everything; the caret goes to the end.
    pub fn set_text(&mut self, s: &str) {
        self.text = s.replace("\r\n", "\n").replace('\r', "\n");
        self.caret = self.len();
        self.anchor = self.caret;
    }

    /// Types or pastes `s` over the selection (`\r\n` → `\n`).
    pub fn insert(&mut self, s: &str) {
        let s = s.replace("\r\n", "\n").replace('\r', "\n");
        let (a, b) = self.selection();
        let (ba, bb) = (self.byte(a), self.byte(b));
        self.text.replace_range(ba..bb, &s);
        self.caret = a + s.chars().count();
        self.anchor = self.caret;
    }

    /// Deletes the selection, else the char before the caret.
    pub fn backspace(&mut self) {
        if self.caret == self.anchor && self.caret > 0 {
            self.anchor = self.caret - 1;
        }
        self.insert("");
    }

    /// Deletes the selection, else the char after the caret.
    pub fn delete(&mut self) {
        if self.caret == self.anchor && self.caret < self.len() {
            self.anchor = self.caret + 1;
        }
        self.insert("");
    }

    /// Puts the caret at `i`; `extend` keeps the anchor (Shift, a mouse drag).
    pub fn move_to(&mut self, i: usize, extend: bool) {
        self.caret = i.min(self.len());
        if !extend {
            self.anchor = self.caret;
        }
    }

    /// ←: a selection collapses to its start; Shift extends by one char.
    pub fn left(&mut self, extend: bool) {
        let (a, b) = self.selection();
        let to = if !extend && a != b { a } else { self.caret.saturating_sub(1) };
        self.move_to(to, extend);
    }

    /// →: a selection collapses to its end; Shift extends by one char.
    pub fn right(&mut self, extend: bool) {
        let (a, b) = self.selection();
        let to = if !extend && a != b { b } else { self.caret + 1 };
        self.move_to(to, extend);
    }

    /// Home: the start of the caret's line (`\n`-separated).
    pub fn home(&mut self, extend: bool) {
        let before: Vec<char> = self.text.chars().take(self.caret).collect();
        let start = before.iter().rposition(|&c| c == '\n').map_or(0, |p| p + 1);
        self.move_to(start, extend);
    }

    /// End: the end of the caret's line.
    pub fn end(&mut self, extend: bool) {
        let after = self.text.chars().skip(self.caret).position(|c| c == '\n');
        let to = after.map_or(self.len(), |p| self.caret + p);
        self.move_to(to, extend);
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.caret = self.len();
    }

    /// Empties the field and returns what was in it.
    pub fn take(&mut self) -> String {
        self.caret = 0;
        self.anchor = 0;
        std::mem::take(&mut self.text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(s: &str) -> TextInput {
        let mut t = TextInput::default();
        for c in s.chars() {
            t.insert(&c.to_string());
        }
        t
    }

    #[test]
    fn typing_cyrillic_and_emoji_moves_the_caret_one_char_each() {
        let t = typed("при😀в");
        assert_eq!((t.text(), t.caret()), ("при😀в", 5));
    }

    #[test]
    fn backspace_and_delete_remove_one_whole_char_around_the_caret() {
        let mut t = typed("аб😀в");
        t.left(false);
        t.backspace();
        assert_eq!((t.text(), t.caret()), ("абв", 2), "the emoji goes as one char");
        t.delete();
        assert_eq!((t.text(), t.caret()), ("аб", 2));
        t.delete();
        assert_eq!(t.text(), "аб", "delete at the end does nothing");
        t.move_to(0, false);
        t.backspace();
        assert_eq!((t.text(), t.caret()), ("аб", 0), "backspace at the start does nothing");
    }

    #[test]
    fn arrows_move_and_stop_at_the_ends() {
        let mut t = typed("ab");
        t.right(false);
        assert_eq!(t.caret(), 2);
        t.left(false);
        t.left(false);
        t.left(false);
        assert_eq!(t.caret(), 0);
        t.insert("x");
        assert_eq!(t.text(), "xab");
    }

    #[test]
    fn shift_arrows_select_and_typing_replaces_the_selection() {
        let mut t = typed("привет");
        t.left(true);
        t.left(true);
        t.left(true);
        assert_eq!((t.selection(), t.selected()), ((3, 6), "вет"));
        t.insert("ет");
        assert_eq!((t.text(), t.caret(), t.selection()), ("приет", 5, (5, 5)));
    }

    #[test]
    fn plain_arrow_collapses_a_selection_to_its_side() {
        let mut t = typed("abcd");
        t.left(true);
        t.left(true);
        t.left(false);
        assert_eq!((t.caret(), t.selection()), (2, (2, 2)));
        t.right(true);
        t.right(true);
        t.right(false);
        assert_eq!(t.caret(), 4);
    }

    #[test]
    fn backspace_deletes_the_selection_only() {
        let mut t = typed("hello");
        t.select_all();
        assert_eq!(t.selected(), "hello");
        t.backspace();
        assert_eq!((t.text(), t.caret()), ("", 0));
    }

    #[test]
    fn paste_normalizes_line_breaks_and_home_end_work_per_line() {
        let mut t = TextInput::default();
        t.insert("один\r\nдва\rтри");
        assert_eq!(t.text(), "один\nдва\nтри");
        t.move_to(6, false);
        t.home(false);
        assert_eq!(t.caret(), 5);
        t.end(true);
        assert_eq!(t.selected(), "два");
    }

    #[test]
    fn take_empties_and_set_text_puts_the_caret_at_the_end() {
        let mut t = typed("вопрос");
        assert_eq!(t.take(), "вопрос");
        assert_eq!((t.text(), t.caret()), ("", 0));
        t.set_text("назад");
        assert_eq!(t.caret(), 5);
    }
}
