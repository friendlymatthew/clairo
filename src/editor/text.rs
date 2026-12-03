use std::{collections::BTreeMap, ops::Range};

use super::image::PlacedImage;

pub(crate) const IMAGE_MARKER: &str = "\u{fffc}";

// holds the logical representation of text
#[derive(Debug)]
pub struct TextBuffer {
    text: String,
    line_starts: Vec<usize>,
    cursor: usize,
    pub images: BTreeMap<usize, PlacedImage>,
    preferred_column: Option<usize>,
    preferred_display_x: Option<f32>,
}

impl TextBuffer {
    pub fn new() -> Self {
        Self::from(String::new())
    }

    pub fn from_document(text: String, mut images: BTreeMap<usize, PlacedImage>) -> Self {
        if !text.contains(IMAGE_MARKER) {
            return Self::from(text);
        }

        let mut clean_text = String::with_capacity(text.len());
        let mut clean_images = BTreeMap::new();
        let mut start = 0;

        for (offset, marker) in text.match_indices(IMAGE_MARKER) {
            clean_text.push_str(&text[start..offset]);

            if let Some(image) = images.remove(&offset) {
                clean_images.insert(clean_text.len(), image);
                clean_text.push_str(marker);
            }

            start = offset + marker.len();
        }

        clean_text.push_str(&text[start..]);

        let mut buffer = Self::from(clean_text);
        buffer.images = clean_images;

        buffer
    }

    pub fn line_range(&self, line_index: usize) -> Option<Range<usize>> {
        let &start = self.line_starts.get(line_index)?;
        let end = self
            .line_starts
            .get(line_index + 1)
            .map_or(self.text.len(), |&next_start| next_start - 1);

        Some(start..end)
    }

    pub fn line_index_at(&self, byte_offset: usize) -> Option<usize> {
        if byte_offset > self.text.len() {
            return None;
        }

        let next_line = self
            .line_starts
            .partition_point(|&start| start <= byte_offset);

        Some(next_line - 1)
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    fn insert(&mut self, byte_offset: usize, text: &str) {
        let shifted = self.images.split_off(&byte_offset);
        self.images.extend(
            shifted
                .into_iter()
                .map(|(offset, image)| (offset + text.len(), image)),
        );
        self.text.insert_str(byte_offset, text);
        self.rebuild_line_starts();
    }

    fn delete(&mut self, byte_range: Range<usize>) {
        let shifted = self.images.split_off(&byte_range.end);

        self.images.split_off(&byte_range.start);

        self.images.extend(
            shifted
                .into_iter()
                .map(|(offset, image)| (offset - byte_range.len(), image)),
        );

        self.text.replace_range(byte_range, "");

        self.rebuild_line_starts();
    }

    fn rebuild_line_starts(&mut self) {
        self.line_starts.clear();
        self.line_starts.push(0);
        self.line_starts
            .extend(self.text.match_indices('\n').map(|(offset, _)| offset + 1));
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn preferred_display_x(&self) -> Option<f32> {
        self.preferred_display_x
    }

    pub fn move_display_cursor(&mut self, cursor: usize, x: f32) {
        self.cursor = cursor;
        self.preferred_column = None;
        self.preferred_display_x = Some(x);
    }

    pub fn reset_columns(&mut self, keep_logical_column: bool) {
        self.preferred_display_x = None;
        if !keep_logical_column {
            self.preferred_column = None;
        }
    }

    fn next_word_position(&self, end: usize) -> usize {
        self.as_str()[self.cursor..end]
            .char_indices()
            .skip_while(|&(_, ch)| !ch.is_whitespace())
            .find(|&(_, ch)| !ch.is_whitespace())
            .map_or(end, |(offset, _)| self.cursor + offset)
    }

    pub fn move_cursor_next_word(&mut self) -> bool {
        let next = self.next_word_position(self.as_str().len());
        let changed = self.cursor != next;
        self.cursor = next;
        changed
    }

    pub fn delete_to_next_word(&mut self) -> bool {
        if self.delete_image() {
            return true;
        }

        let line_end = self.cursor
            + self.as_str()[self.cursor..]
                .lines()
                .next()
                .map_or(0, str::len);

        let delete_until = self.next_word_position(line_end);
        if delete_until == self.cursor {
            return false;
        }

        self.delete(self.cursor..delete_until);

        true
    }

    pub fn find_next_character(&mut self, char: char) -> bool {
        let Some((seek_to, _)) = self.as_str()[self.cursor..]
            .char_indices()
            .skip(1)
            .find(|&(_, ch)| ch == char)
        else {
            return false;
        };

        self.cursor += seek_to;
        true
    }

    pub fn move_cursor_previous_word(&mut self) -> bool {
        let start = self.as_str()[..self.cursor]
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

    pub fn insert_image(&mut self, mut offset: usize, image: PlacedImage) {
        if offset > 0 && self.text.as_bytes()[offset - 1] != b'\n' {
            self.insert(offset, "\n");
            offset += 1;
        }
        self.insert(offset, &format!("{IMAGE_MARKER}\n"));
        self.images.insert(offset, image);
        self.cursor = offset + IMAGE_MARKER.len() + 1;
        self.reset_columns(false);
    }

    fn cursor_image_line(&self) -> Option<Range<usize>> {
        let range = self.line_range(self.line_index_at(self.cursor)?)?;
        self.images.contains_key(&range.start).then_some(range)
    }

    pub fn selected_image_mut(&mut self) -> Option<&mut PlacedImage> {
        let line = self.cursor_image_line()?;
        self.images.get_mut(&line.start)
    }

    pub fn delete_image(&mut self) -> bool {
        self.cursor_image_line().is_some() && self.delete_line()
    }

    pub fn insert_text(&mut self, text: &str) -> bool {
        if text.contains(IMAGE_MARKER) {
            return self.insert_text(&text.replace(IMAGE_MARKER, ""));
        }
        if text.is_empty() {
            return false;
        }

        if let Some(image) = self.cursor_image_line() {
            self.cursor = image.end + 1;
        }
        self.insert(self.cursor, text);

        self.cursor += text.len();

        true
    }

    pub fn delete_line(&mut self) -> bool {
        let Some(line_index) = self.line_index_at(self.cursor) else {
            return false;
        };

        let line = self.line_range(line_index).expect("valid line index");

        let (range, cursor) = if let Some(&next_start) = self.line_starts.get(line_index + 1) {
            (line.start..next_start, line.start)
        } else if line_index > 0 {
            let previous = self.line_starts[line_index - 1];

            if self.images.contains_key(&previous) {
                (line.clone(), line.start)
            } else {
                (line.start - 1..line.end, previous)
            }
        } else {
            (line, 0)
        };

        if range.is_empty() {
            return false;
        }

        self.delete(range);
        self.cursor = cursor;

        true
    }

    pub fn backspace(&mut self) -> bool {
        if self.delete_image() {
            return true;
        }

        if self.cursor > 0
            && self.text.as_bytes()[self.cursor - 1] == b'\n'
            && let Some(line) = self
                .line_index_at(self.cursor - 1)
                .and_then(|index| self.line_range(index))
            && self.images.contains_key(&line.start)
        {
            self.delete(line.start..self.cursor);
            self.cursor = line.start;
            return true;
        }

        let Some((start, _)) = self.as_str()[..self.cursor].char_indices().next_back() else {
            return false;
        };

        self.delete(start..self.cursor);
        self.cursor = start;
        true
    }

    pub fn move_cursor_vertically(&mut self, line_delta: isize) -> bool {
        let Some(line_index) = self.line_index_at(self.cursor) else {
            return false;
        };

        let Some(target_range) = line_index
            .checked_add_signed(line_delta)
            .and_then(|index| self.line_range(index))
        else {
            return false;
        };

        let column = self.preferred_column.unwrap_or_else(|| {
            let line = self.line_range(line_index).expect("valid line index");
            self.as_str()[line.start..self.cursor].chars().count()
        });

        let target_start = target_range.start;
        let mut positions = self.as_str()[target_range].char_indices();

        let offset = positions
            .clone()
            .nth(column)
            .or_else(|| positions.next_back())
            .map_or(0, |(offset, _)| offset);

        self.cursor = target_start + offset;
        self.preferred_column = Some(column);

        true
    }

    pub fn move_cursor_left(&mut self) -> bool {
        let Some((position, _)) = self.as_str()[..self.cursor].char_indices().next_back() else {
            return false;
        };
        self.cursor = position;

        true
    }

    pub fn move_cursor_right(&mut self) -> bool {
        let Some(ch) = self.as_str()[self.cursor..].chars().next() else {
            return false;
        };

        self.cursor += ch.len_utf8();

        true
    }
}

impl From<String> for TextBuffer {
    fn from(text: String) -> Self {
        let mut buffer = Self {
            text,
            line_starts: Vec::new(),
            cursor: 0,
            images: BTreeMap::new(),
            preferred_column: None,
            preferred_display_x: None,
        };
        buffer.rebuild_line_starts();
        buffer
    }
}
