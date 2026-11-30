use super::{
    action::{Action, Mode},
    input::{Input, resolve_input},
};

#[derive(Debug)]
pub struct Editor {
    buffer: String,
    cursor: usize,
    font_size: f32,

    mode: Mode,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            buffer: Default::default(),
            cursor: 0,
            font_size: 22.0,
            mode: Mode::Normal,
        }
    }
}

impl Editor {
    fn set_mode(&mut self, mode: Mode) -> bool {
        let changed = self.mode != mode;

        self.mode = mode;

        changed
    }

    pub fn handle_input(&mut self, input: Input<'_>) -> bool {
        let Some(action) = resolve_input(self.mode, input) else {
            return false;
        };

        self.apply(action)
    }

    pub fn text(&self) -> &str {
        &self.buffer
    }

    fn apply(&mut self, action: Action<'_>) -> bool {
        match action {
            Action::SetMode(mode) => self.set_mode(mode),
            Action::DeleteLine => self.delete_line(),
            Action::ZoomBy(delta) => self.zoom_by(delta),
            Action::CursorLeft => self.move_cursor_left(),
            Action::CursorRight => self.move_cursor_right(),
            Action::InsertText(text) => self.insert_text(text),
            Action::Backspace => self.backspace(),
            Action::CursorPreviousWord => self.move_cursor_previous_word(),
        }
    }

    fn move_cursor_previous_word(&mut self) -> bool {
        let start = self.buffer[..self.cursor]
            .char_indices()
            .rev()
            .skip_while(|&(_, ch)| ch.is_whitespace())
            .take_while(|&(_, ch)| !ch.is_whitespace())
            .last()
            .map_or(0, |(pos, _)| pos);

        let changed = start != self.cursor;
        self.cursor = start;

        changed
    }

    fn insert_text(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }

        self.buffer.insert_str(self.cursor, text);

        self.cursor += text.len();

        true
    }

    fn delete_line(&mut self) -> bool {
        let start = self.buffer[..self.cursor].rfind('\n').unwrap_or(0);
        if start == self.cursor {
            return false;
        }
        self.buffer.drain(start..self.cursor);
        self.cursor = start;
        true
    }

    fn backspace(&mut self) -> bool {
        let Some((start, _)) = self.buffer[..self.cursor].char_indices().next_back() else {
            return false;
        };

        self.buffer.remove(start);
        self.cursor = start;
        true
    }

    fn move_cursor_left(&mut self) -> bool {
        let Some((position, _)) = self.buffer[..self.cursor].char_indices().next_back() else {
            return false;
        };
        self.cursor = position;

        true
    }

    fn move_cursor_right(&mut self) -> bool {
        let Some(ch) = self.buffer[self.cursor..].chars().next() else {
            return false;
        };

        self.cursor += ch.len_utf8();

        true
    }

    pub fn font_size(&self) -> f32 {
        self.font_size
    }

    fn zoom_by(&mut self, delta: f32) -> bool {
        let new_size = (self.font_size + delta).clamp(8.0, 690.0);
        self.font_size = new_size;

        true
    }

    pub fn view(&self) -> EditorView<'_> {
        EditorView {
            text: self.text(),
            font_size: self.font_size(),
            cursor: self.cursor,
            status_text: match self.mode {
                Mode::Normal => "NORMAL",
                Mode::Insert => "INSERT",
            },
        }
    }
}

/// an editor view contains all the necessary information
/// the renderer needs to draw
pub struct EditorView<'a> {
    pub text: &'a str,
    pub font_size: f32,
    pub cursor: usize,
    pub status_text: &'a str,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_report_when_text_changes() {
        let mut editor = Editor::default();
        assert!(!editor.insert_text(""));
        assert!(!editor.backspace());

        assert!(editor.insert_text("a\né"));
        assert_eq!(editor.text(), "a\né");
        assert!(editor.backspace());
        assert_eq!(editor.text(), "a\n");
    }
}
