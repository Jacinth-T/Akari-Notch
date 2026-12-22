//! Pure-Rust native text editing state (caret, selection, Ctrl+A/C/V/X, word jump, scrolling).

#[derive(Clone, Debug, Default)]
pub struct TextBuffer {
    pub text: String,
    pub cursor: usize,      // char index
    pub sel_anchor: usize,  // char index (== cursor when no selection)
    pub scroll_x: f32,
    pub scroll_y: f32,
    pub max_len: Option<usize>,
    pub digits_only: bool,
    pub multiline: bool,
}

impl TextBuffer {
    pub fn new(initial: &str) -> Self {
        let len = initial.chars().count();
        Self {
            text: initial.to_string(),
            cursor: len,
            sel_anchor: len,
            ..Default::default()
        }
    }

    pub fn set(&mut self, value: &str) {
        self.text = value.to_string();
        let len = self.char_len();
        self.cursor = len;
        self.sel_anchor = len;
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.sel_anchor = 0;
        self.scroll_x = 0.0;
        self.scroll_y = 0.0;
    }

    pub fn char_len(&self) -> usize {
        self.text.chars().count()
    }

    pub fn byte_idx(&self, char_pos: usize) -> usize {
        self.text
            .char_indices()
            .nth(char_pos)
            .map(|(i, _)| i)
            .unwrap_or(self.text.len())
    }

    pub fn utf16_pos(&self, char_pos: usize) -> u32 {
        self.text.chars().take(char_pos).map(|c| c.len_utf16() as u32).sum()
    }

    pub fn char_pos_from_utf16(&self, utf16: u32) -> usize {
        let mut u = 0u32;
        for (i, c) in self.text.chars().enumerate() {
            if u >= utf16 {
                return i;
            }
            u += c.len_utf16() as u32;
        }
        self.char_len()
    }

    pub fn selection_range(&self) -> (usize, usize) {
        if self.cursor <= self.sel_anchor {
            (self.cursor, self.sel_anchor)
        } else {
            (self.sel_anchor, self.cursor)
        }
    }

    pub fn has_selection(&self) -> bool {
        self.cursor != self.sel_anchor
    }

    pub fn selected_text(&self) -> &str {
        let (a, b) = self.selection_range();
        &self.text[self.byte_idx(a)..self.byte_idx(b)]
    }

    pub fn select_all(&mut self) {
        self.sel_anchor = 0;
        self.cursor = self.char_len();
    }

    pub fn delete_selection(&mut self) -> bool {
        if !self.has_selection() {
            return false;
        }
        let (a, b) = self.selection_range();
        let ba = self.byte_idx(a);
        let bb = self.byte_idx(b);
        self.text.replace_range(ba..bb, "");
        self.cursor = a;
        self.sel_anchor = a;
        true
    }

    pub fn insert_str(&mut self, s: &str) -> bool {
        let filtered: String = s
            .chars()
            .filter(|&c| {
                if self.digits_only {
                    c.is_ascii_digit()
                } else if self.multiline {
                    c == '\n' || !c.is_control()
                } else {
                    !c.is_control()
                }
            })
            .collect();
        if filtered.is_empty() {
            return false;
        }
        self.delete_selection();
        let cur_len = self.char_len();
        let insert: String = if let Some(max) = self.max_len {
            let room = max.saturating_sub(cur_len);
            if room == 0 {
                return false;
            }
            filtered.chars().take(room).collect()
        } else {
            filtered
        };
        let b = self.byte_idx(self.cursor);
        self.text.insert_str(b, &insert);
        self.cursor += insert.chars().count();
        self.sel_anchor = self.cursor;
        true
    }

    pub fn insert_char(&mut self, ch: char) -> bool {
        if ch == '\r' {
            return if self.multiline { self.insert_str("\n") } else { false };
        }
        let mut buf = [0u8; 4];
        self.insert_str(ch.encode_utf8(&mut buf))
    }

    pub fn backspace(&mut self) -> bool {
        if self.delete_selection() {
            return true;
        }
        if self.cursor == 0 {
            return false;
        }
        let prev = self.cursor - 1;
        let ba = self.byte_idx(prev);
        let bb = self.byte_idx(self.cursor);
        self.text.replace_range(ba..bb, "");
        self.cursor = prev;
        self.sel_anchor = prev;
        true
    }

    pub fn delete_forward(&mut self) -> bool {
        if self.delete_selection() {
            return true;
        }
        if self.cursor >= self.char_len() {
            return false;
        }
        let ba = self.byte_idx(self.cursor);
        let bb = self.byte_idx(self.cursor + 1);
        self.text.replace_range(ba..bb, "");
        true
    }

    pub fn move_left(&mut self, shift: bool) {
        if !shift && self.has_selection() {
            let (a, _) = self.selection_range();
            self.cursor = a;
            self.sel_anchor = a;
            return;
        }
        if self.cursor > 0 {
            self.cursor -= 1;
        }
        if !shift {
            self.sel_anchor = self.cursor;
        }
    }

    pub fn move_right(&mut self, shift: bool) {
        if !shift && self.has_selection() {
            let (_, b) = self.selection_range();
            self.cursor = b;
            self.sel_anchor = b;
            return;
        }
        let len = self.char_len();
        if self.cursor < len {
            self.cursor += 1;
        }
        if !shift {
            self.sel_anchor = self.cursor;
        }
    }

    pub fn move_home(&mut self, shift: bool) {
        self.cursor = 0;
        if !shift {
            self.sel_anchor = 0;
        }
    }

    pub fn move_end(&mut self, shift: bool) {
        self.cursor = self.char_len();
        if !shift {
            self.sel_anchor = self.cursor;
        }
    }

    pub fn move_word_left(&mut self, shift: bool) {
        if !shift && self.has_selection() {
            let (a, _) = self.selection_range();
            self.cursor = a;
            self.sel_anchor = a;
            return;
        }
        let chars: Vec<char> = self.text.chars().collect();
        let mut i = self.cursor;
        while i > 0 && chars[i - 1].is_whitespace() {
            i -= 1;
        }
        while i > 0 && !chars[i - 1].is_whitespace() {
            i -= 1;
        }
        self.cursor = i;
        if !shift {
            self.sel_anchor = i;
        }
    }

    pub fn move_word_right(&mut self, shift: bool) {
        if !shift && self.has_selection() {
            let (_, b) = self.selection_range();
            self.cursor = b;
            self.sel_anchor = b;
            return;
        }
        let chars: Vec<char> = self.text.chars().collect();
        let len = chars.len();
        let mut i = self.cursor;
        while i < len && !chars[i].is_whitespace() {
            i += 1;
        }
        while i < len && chars[i].is_whitespace() {
            i += 1;
        }
        self.cursor = i;
        if !shift {
            self.sel_anchor = i;
        }
    }

    pub fn delete_word_back(&mut self) -> bool {
        if self.delete_selection() {
            return true;
        }
        if self.cursor == 0 {
            return false;
        }
        let end = self.cursor;
        self.move_word_left(true);
        let start = self.cursor;
        if start == end {
            return false;
        }
        let ba = self.byte_idx(start);
        let bb = self.byte_idx(end);
        self.text.replace_range(ba..bb, "");
        self.cursor = start;
        self.sel_anchor = start;
        true
    }

    pub fn move_line_up(&mut self, shift: bool) {
        let chars: Vec<char> = self.text.chars().collect();
        let line_start = chars[..self.cursor]
            .iter()
            .rposition(|&c| c == '\n')
            .map(|p| p + 1)
            .unwrap_or(0);
        if line_start == 0 {
            self.move_home(shift);
            return;
        }
        let col = self.cursor - line_start;
        let prev_end = line_start - 1;
        let prev_start = chars[..prev_end]
            .iter()
            .rposition(|&c| c == '\n')
            .map(|p| p + 1)
            .unwrap_or(0);
        let prev_len = prev_end - prev_start;
        self.cursor = prev_start + col.min(prev_len);
        if !shift {
            self.sel_anchor = self.cursor;
        }
    }

    pub fn move_line_down(&mut self, shift: bool) {
        let chars: Vec<char> = self.text.chars().collect();
        let len = chars.len();
        let line_start = chars[..self.cursor]
            .iter()
            .rposition(|&c| c == '\n')
            .map(|p| p + 1)
            .unwrap_or(0);
        let col = self.cursor - line_start;
        let Some(rel_end) = chars[self.cursor..].iter().position(|&c| c == '\n') else {
            self.move_end(shift);
            return;
        };
        let next_start = self.cursor + rel_end + 1;
        if next_start > len {
            self.move_end(shift);
            return;
        }
        let next_end = chars[next_start..]
            .iter()
            .position(|&c| c == '\n')
            .map(|p| next_start + p)
            .unwrap_or(len);
        let next_len = next_end - next_start;
        self.cursor = next_start + col.min(next_len);
        if !shift {
            self.sel_anchor = self.cursor;
        }
    }

    pub fn display_text(&self, masked: bool) -> String {
        if masked {
            "•".repeat(self.char_len())
        } else {
            self.text.clone()
        }
    }
}
