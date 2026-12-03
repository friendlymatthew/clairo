use std::time::Duration;

use winit::event_loop::ActiveEventLoop;

use crate::{editor::input::InputHandler, fs};

use super::{
    action::{Action, Mode},
    input::Input,
};

const DEFAULT_FONT_SIZE: f32 = 20.0;

#[derive(Debug)]
pub struct Editor {
    cursor: usize,
    buffer: String,
    status_buffer: String,

    font_size: f32,
    mode: Mode,

    file_path: Option<String>,

    input_handler: InputHandler,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            buffer: Default::default(),
            cursor: 0,
            font_size: DEFAULT_FONT_SIZE,
            mode: Mode::Normal,
            status_buffer: Default::default(),
            file_path: None,
            input_handler: Default::default(),
        }
    }
}

impl Editor {
    fn set_mode(&mut self, to_mode: Mode) -> bool {
        let from_mode = self.mode;

        let changed = from_mode != to_mode;

        self.mode = to_mode;

        if matches!(to_mode, Mode::Status) {
            self.status_buffer.clear();
            return self.insert_status_text(":");
        }

        if changed && matches!(from_mode, Mode::Status | Mode::StatusError) {
            self.status_buffer.clear();
        }

        changed
    }

    pub fn file_path(&self) -> Option<&str> {
        self.file_path.as_deref()
    }

    pub fn set_file_path(&mut self, file_path: &str) {
        self.file_path = Some(file_path.to_string());
    }

    pub fn handle_input(&mut self, input: Input<'_>, event_loop: &ActiveEventLoop) -> bool {
        let Some(action) = self
            .input_handler
            .resolve_input(self.mode, input, event_loop)
        else {
            return false;
        };

        self.apply(action)
    }

    pub fn text(&self) -> &str {
        &self.buffer
    }

    pub(crate) fn set_text(&mut self, text: String) {
        self.buffer = text;
    }

    fn apply(&mut self, action: Action<'_>) -> bool {
        match action {
            Action::SetMode(mode) => self.set_mode(mode),
            Action::DeleteLine => self.delete_line(),
            Action::DeleteToNextWord => self.delete_to_next_word(),
            Action::ZoomBy(delta) => self.zoom_by(delta),
            Action::CursorLeft => self.move_cursor_left(),
            Action::CursorRight => self.move_cursor_right(),
            Action::InsertText(text) => match self.mode {
                Mode::Normal | Mode::StatusError => false,
                Mode::Insert => self.insert_text(text),
                Mode::Status => self.insert_status_text(text),
            },
            Action::Backspace => match self.mode {
                Mode::Normal | Mode::StatusError => false,
                Mode::Insert => self.backspace(),
                Mode::Status => self.backspace_status(),
            },
            Action::CursorPreviousWord => self.move_cursor_previous_word(),
            Action::CursorNextWord => self.move_cursor_next_word(),
            Action::RunStatusCommand(event_loop) => match self.mode {
                Mode::Normal | Mode::Insert | Mode::StatusError => false,
                Mode::Status => self.run_status_command(|| event_loop.exit()),
            },

            Action::FindNextCharacter(c) => self.find_next_character(c),
            // Action::RunPreviousAction => {
            //     if let Some(prev_action) = self.action_history.last() {
            //         self.apply(*prev_action)
            //     } else {
            //         false
            //     }
            // }
        }
    }

    fn next_word_position(&self, end: usize) -> usize {
        self.buffer[self.cursor..end]
            .char_indices()
            .skip_while(|&(_, ch)| !ch.is_whitespace())
            .find(|&(_, ch)| !ch.is_whitespace())
            .map_or(end, |(offset, _)| self.cursor + offset)
    }

    fn move_cursor_next_word(&mut self) -> bool {
        let next = self.next_word_position(self.buffer.len());
        let changed = self.cursor != next;
        self.cursor = next;
        changed
    }

    fn delete_to_next_word(&mut self) -> bool {
        let line_end = self.cursor
            + self.buffer[self.cursor..]
                .lines()
                .next()
                .map_or(0, str::len);

        let delete_until = self.next_word_position(line_end);
        if delete_until == self.cursor {
            return false;
        }

        self.buffer.replace_range(self.cursor..delete_until, "");

        true
    }

    fn find_next_character(&mut self, char: char) -> bool {
        let Some((seek_to, _)) = self.buffer[self.cursor..]
            .char_indices()
            .skip(1)
            .find(|&(_, ch)| ch == char)
        else {
            return false;
        };

        self.cursor = seek_to;
        true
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

    fn insert_status_text(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }

        // we don't need to insert_str because status text writing is linear
        self.status_buffer.push_str(text);

        true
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

    fn backspace_status(&mut self) -> bool {
        let Some((start, _)) = self.status_buffer.char_indices().next_back() else {
            return false;
        };

        self.status_buffer.remove(start);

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

    fn run_status_command(&mut self, quit: impl FnOnce()) -> bool {
        if self.status_buffer.is_empty() {
            return false;
        }

        let status_buffer_text = std::mem::take(&mut self.status_buffer)
            .chars()
            .collect::<Vec<_>>();

        match status_buffer_text.as_slice() {
            [':', 'w', 'q'] => {
                let Some(fp) = self.file_path.as_ref() else {
                    self.status_buffer
                        .push_str("No file path set. Use :w <path>.");

                    self.mode = Mode::StatusError;

                    return true;
                };

                fs::file::write(fp, self.view()).expect("failed to write");

                quit();
            }
            [':', 'w', ' ', fp @ ..] => {
                let fp = fp.iter().collect::<String>();
                fs::file::write(&fp, self.view()).expect("failed to write")
            }
            _ => {
                // show some unrecognized status command but remain in status mode
                self.mode = Mode::Status;
                return true;
            }
        }

        self.mode = Mode::Normal;

        true
    }

    pub fn font_size(&self) -> f32 {
        self.font_size
    }

    pub fn set_font_size(&mut self, font_size: f32) {
        if font_size <= 12.0 {
            return;
        }

        self.font_size = font_size;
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
            status_is_error: self.mode == Mode::StatusError,
            status_text: match self.mode {
                Mode::Normal => "normal",
                Mode::Insert => "insert",
                Mode::Status | Mode::StatusError => &self.status_buffer,
            },
        }
    }
}

/// an editor view contains all the necessary information
/// the renderer needs to draw
#[derive(Debug)]
pub struct EditorView<'a> {
    pub text: &'a str,
    pub font_size: f32,
    pub cursor: usize,
    pub status_is_error: bool,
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
