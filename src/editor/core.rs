use super::action::Action;

#[derive(Debug)]
pub struct Editor {
    buffer: String,
    cursor: usize,
    font_size: f32,

    is_insert_mode: bool,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            buffer: Default::default(),
            cursor: 0,
            font_size: 18.0,
            is_insert_mode: false,
        }
    }
}

impl Editor {
    fn set_mode(&mut self, is_insert: bool) -> bool {
        if self.is_insert_mode == is_insert {
            return false;
        }

        self.is_insert_mode = is_insert;
        true
    }

    pub fn is_insert_mode(&self) -> bool {
        self.is_insert_mode
    }

    pub fn text(&self) -> &str {
        &self.buffer
    }

    pub fn apply(&mut self, action: Action<'_>) -> bool {
        match action {
            Action::EnterInsertMode => self.set_mode(true),
            Action::EnterNormalMode => self.set_mode(false),
            Action::CursorLeft => self.move_cursor_left(),
            Action::CursorRight => self.move_cursor_right(),
            Action::InsertText(str) => {
                if !self.is_insert_mode {
                    return false;
                }

                self.insert_text(str)
            }
            Action::Backspace => {
                if !self.is_insert_mode {
                    return false;
                }

                self.backspace()
            }
            Action::CursorPreviousWord => {
                if self.is_insert_mode() {
                    return false;
                }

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
        }
    }

    fn insert_text(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }

        self.buffer.insert_str(self.cursor, text);

        self.cursor += text.len();

        true
    }

    pub fn delete_line(&mut self) -> bool {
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

    pub fn zoom_by(&mut self, delta: f32) -> bool {
        let new_size = (self.font_size + delta).clamp(8.0, 690.0);
        self.font_size = new_size;

        true
    }

    pub fn view(&self) -> EditorView<'_> {
        EditorView {
            text: self.text(),
            font_size: self.font_size(),
            cursor: self.cursor,
        }
    }
}

/// an editor view contains all the necessary information
/// the renderer needs to draw
pub struct EditorView<'a> {
    pub text: &'a str,
    pub font_size: f32,
    pub cursor: usize,
}

#[cfg(test)]
mod tests {
    use super::Editor;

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
