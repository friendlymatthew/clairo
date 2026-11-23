#[derive(Debug)]
pub struct Editor {
    buffer: String,
    font_size: f32,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            buffer: Default::default(),
            font_size: 18.0,
        }
    }
}

impl Editor {
    pub fn text(&self) -> &str {
        &self.buffer
    }

    pub fn insert_text(&mut self, text: &str) -> bool {
        self.buffer.push_str(text);
        !text.is_empty()
    }

    pub fn delete_line(&mut self) -> bool {
        let curr_len = self.buffer.len();

        while let Some(c) = self.buffer.pop() {
            if c == '\n' {
                break;
            }
        }

        curr_len != self.buffer.len()
    }

    pub fn backspace(&mut self) -> bool {
        self.buffer.pop().is_some()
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
        }
    }
}

/// an editor view contains all the necessary information
/// the renderer needs to draw
pub struct EditorView<'a> {
    pub text: &'a str,
    pub font_size: f32,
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
