//! Single-line editable text buffer with char-indexed cursor and command history.

/// Single-line input buffer backing edit, command, and search bars.
#[derive(Debug, Clone, Default)]
pub struct InputBuf {
    pub text: String,
    pub cursor: usize,
    pub history: Vec<String>,
    pub hist_pos: Option<usize>,
}

impl InputBuf {
    pub fn set(&mut self, value: String) {
        self.cursor = value.chars().count();
        self.text = value;
        self.hist_pos = None;
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.hist_pos = None;
    }

    pub fn take(&mut self) -> String {
        self.cursor = 0;
        self.hist_pos = None;
        std::mem::take(&mut self.text)
    }

    /// Record a non-empty submitted entry in command/search history (capped at 50).
    pub fn push_history(&mut self, item: &str) {
        let trimmed = item.trim();
        if trimmed.is_empty() {
            return;
        }
        if self.history.last().map(String::as_str) != Some(trimmed) {
            self.history.push(trimmed.to_owned());
            if self.history.len() > 50 {
                self.history.remove(0);
            }
        }
        self.hist_pos = None;
    }

    /// Walk backward to an older history entry.
    pub fn history_prev(&mut self) {
        if self.history.is_empty() {
            return;
        }
        let next = match self.hist_pos {
            Some(pos) => pos.saturating_sub(1),
            None => self.history.len() - 1,
        };
        let entry = self.history[next].clone();
        self.cursor = entry.chars().count();
        self.text = entry;
        self.hist_pos = Some(next);
    }

    /// Walk forward to a newer history entry (clearing past the newest).
    pub fn history_next(&mut self) {
        let Some(pos) = self.hist_pos else {
            return;
        };
        if pos + 1 >= self.history.len() {
            self.clear();
            return;
        }
        let next = pos + 1;
        let entry = self.history[next].clone();
        self.cursor = entry.chars().count();
        self.text = entry;
        self.hist_pos = Some(next);
    }

    pub fn insert_char(&mut self, ch: char) {
        let byte = self.byte_index(self.cursor);
        self.text.insert(byte, ch);
        self.cursor += 1;
        self.hist_pos = None;
    }

    pub fn insert_str(&mut self, s: &str) {
        for ch in s.chars() {
            if ch != '\r' && ch != '\n' {
                self.insert_char(ch);
            }
        }
    }

    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let end = self.byte_index(self.cursor);
        self.cursor -= 1;
        let start = self.byte_index(self.cursor);
        self.text.drain(start..end);
        self.hist_pos = None;
    }

    pub fn delete(&mut self) {
        let len = self.text.chars().count();
        if self.cursor >= len {
            return;
        }
        let start = self.byte_index(self.cursor);
        let end = self.byte_index(self.cursor + 1);
        self.text.drain(start..end);
        self.hist_pos = None;
    }

    pub fn move_left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    pub fn move_right(&mut self) {
        let len = self.text.chars().count();
        self.cursor = (self.cursor + 1).min(len);
    }

    pub fn home(&mut self) {
        self.cursor = 0;
    }

    pub fn end(&mut self) {
        self.cursor = self.text.chars().count();
    }

    /// Split into `(before_cursor, after_cursor)` for rendering the cursor glyph.
    pub fn split_at_cursor(&self) -> (&str, &str) {
        let idx = self.byte_index(self.cursor);
        (&self.text[..idx], &self.text[idx..])
    }

    fn byte_index(&self, char_idx: usize) -> usize {
        self.text
            .char_indices()
            .nth(char_idx)
            .map_or(self.text.len(), |(byte, _)| byte)
    }
}
