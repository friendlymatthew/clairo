use std::collections::BTreeMap;

use super::image::{DocumentImage, PlacedImage};
use winit::event_loop::ActiveEventLoop;

use crate::{
    editor::{input::InputHandler, text::TextBuffer},
    fs,
};

use super::{
    action::{Action, Mode},
    input::Input,
};

const DEFAULT_FONT_SIZE: f32 = 20.0;

#[derive(Debug)]
pub struct Editor {
    buffer: TextBuffer,
    status_buffer: String,

    font_size: f32,
    mode: Mode,

    file_path: Option<String>,

    input_handler: InputHandler,
    secret: Option<String>,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            buffer: TextBuffer::new(),
            font_size: DEFAULT_FONT_SIZE,
            mode: Mode::Normal,
            status_buffer: Default::default(),
            file_path: None,
            input_handler: Default::default(),
            secret: None,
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

    pub(crate) fn handle_input(
        &mut self,
        input: Input<'_>,
        event_loop: &ActiveEventLoop,
        display_destination: impl FnOnce(EditorView<'_>, isize, Option<f32>) -> Option<(usize, f32)>,
    ) -> bool {
        let Some(action) = self
            .input_handler
            .resolve_input(self.mode, input, event_loop)
        else {
            return false;
        };

        if !matches!(action, Action::MoveDisplayCursor(_)) {
            self.buffer
                .reset_columns(matches!(action, Action::CursorDown | Action::CursorUp));
        }

        match action {
            Action::SetMode(mode) => self.set_mode(mode),
            Action::DeleteImage => self.buffer.delete_image(),
            Action::DeleteLine => self.buffer.delete_line(),
            Action::DeleteToNextWord => self.buffer.delete_to_next_word(),
            Action::ZoomBy(delta) => self.zoom_by(delta),
            Action::CursorLeft => self.buffer.move_cursor_left(),
            Action::CursorRight => self.buffer.move_cursor_right(),
            Action::CursorDown => self.buffer.move_cursor_vertically(1),
            Action::CursorUp => self.buffer.move_cursor_vertically(-1),
            Action::MoveDisplayCursor(row_delta) => {
                let Some((cursor, x)) =
                    display_destination(self.view(), row_delta, self.buffer.preferred_display_x())
                else {
                    return false;
                };
                self.buffer.move_display_cursor(cursor, x);
                true
            }
            Action::InsertText(text) => match self.mode {
                Mode::Normal | Mode::StatusError | Mode::StatusSuccess => false,
                Mode::Insert => self.buffer.insert_text(text),
                Mode::Status => self.insert_status_text(text),
            },
            Action::Backspace => match self.mode {
                Mode::Normal | Mode::StatusError | Mode::StatusSuccess => false,
                Mode::Insert => self.buffer.backspace(),
                Mode::Status => self.backspace_status(),
            },
            Action::CursorPreviousWord => self.buffer.move_cursor_previous_word(),
            Action::CursorNextWord => self.buffer.move_cursor_next_word(),
            Action::RunStatusCommand(event_loop) => match self.mode {
                Mode::Normal | Mode::Insert | Mode::StatusError | Mode::StatusSuccess => false,
                Mode::Status => self.run_status_command(|| event_loop.exit()),
            },

            Action::FindNextCharacter(c) => self.buffer.find_next_character(c),
            // Action::RunPreviousAction => {
            //     if let Some(prev_action) = self.action_history.last() {
            //         self.apply(*prev_action)
            //     } else {
            //         false
            //     }
            // }
        }
    }

    pub fn text(&self) -> &str {
        self.buffer.as_str()
    }

    pub(crate) fn set_secret(&mut self, secret: Option<String>) {
        self.secret = secret;
    }

    pub(crate) fn set_document(&mut self, document: fs::file::Document) {
        self.set_font_size(document.font_size);
        self.buffer = TextBuffer::from_document(document.text, document.images);
    }

    pub(crate) fn insert_image(&mut self, offset: usize, image: DocumentImage) {
        self.input_handler = InputHandler::default();
        self.set_mode(Mode::Normal);
        self.buffer.insert_image(offset, PlacedImage::new(image));
    }

    pub(crate) fn select_image(&mut self, offset: usize) {
        self.buffer.move_display_cursor(offset, 0.0);
        self.buffer.reset_columns(false);
    }

    pub(crate) fn report_error(&mut self, message: String) {
        self.set_mode(Mode::StatusError);
        self.status_buffer = message;
    }

    pub(crate) fn report_success(&mut self, message: String) {
        self.set_mode(Mode::StatusSuccess);
        self.status_buffer = message;
    }

    fn insert_status_text(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }

        // we don't need to insert_str because status text writing is linear
        self.status_buffer.push_str(text);

        true
    }

    fn backspace_status(&mut self) -> bool {
        let Some((start, _)) = self.status_buffer.char_indices().next_back() else {
            return false;
        };

        self.status_buffer.remove(start);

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
            [':', 'q'] => quit(),
            [':', 'w', 'q'] => {
                let Some(fp) = self.file_path.as_ref() else {
                    self.report_error("No file path set. Use :w <path>".to_string());
                    return true;
                };

                if let Err(e) = fs::file::write(fp, self.view()) {
                    self.report_error(format!("{:?}", e));
                    return true;
                }

                quit();
            }
            [':', 'w', ' ', fp @ ..] => {
                let fp = fp.iter().collect::<String>();

                if let Err(e) = fs::file::write(&fp, self.view()) {
                    self.report_error(format!("{:?}", e));

                    return true;
                }

                self.file_path = Some(fp.to_string());
                self.report_success(format!("Saved document to {:?}", fp));

                return true;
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
        if matches!(self.mode, Mode::Normal | Mode::Insert)
            && let Some(image) = self.buffer.selected_image_mut()
        {
            return image.resize(delta);
        }

        let new_size = (self.font_size + delta).clamp(8.0, 690.0);
        self.font_size = new_size;

        true
    }

    pub fn view(&self) -> EditorView<'_> {
        EditorView {
            text: self.text(),
            images: &self.buffer.images,
            font_size: self.font_size(),
            cursor: self.buffer.cursor(),
            status_state: self.mode.into(),
            status_text: match self.mode {
                Mode::Normal => "normal",
                Mode::Insert => "insert",
                Mode::Status | Mode::StatusError | Mode::StatusSuccess => &self.status_buffer,
            },
            secret: self.secret.as_deref(),
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum StatusState {
    Normal,
    Success,
    Error,
}

impl From<Mode> for StatusState {
    fn from(value: Mode) -> Self {
        match value {
            Mode::Normal | Mode::Insert | Mode::Status => Self::Normal,
            Mode::StatusError => Self::Error,
            Mode::StatusSuccess => Self::Success,
        }
    }
}

/// an editor view contains all the necessary information
/// the renderer needs to draw
#[derive(Debug)]
pub struct EditorView<'a> {
    pub text: &'a str,
    pub(crate) images: &'a BTreeMap<usize, PlacedImage>,
    pub font_size: f32,
    pub cursor: usize,
    pub status_state: StatusState,
    pub status_text: &'a str,
    pub secret: Option<&'a str>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_report_when_text_changes() {
        let mut editor = Editor::default();
        assert!(!editor.buffer.insert_text(""));
        assert!(!editor.buffer.backspace());

        assert!(editor.buffer.insert_text("a\né"));
        assert_eq!(editor.text(), "a\né");
        assert!(editor.buffer.backspace());
        assert_eq!(editor.text(), "a\n");
    }
}
