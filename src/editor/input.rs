use crate::editor::action::Action;

pub enum Key<'a> {
    Character(&'a str),
    Escape,
    Backspace,
    Left,
    Right,
    Enter,
    Other,
}

#[derive(Default)]
pub struct Modifiers {
    pub command: bool,
    pub control: bool,
    pub alt: bool,
}

pub(super) fn resolve_key<'a>(
    is_insert_mode: bool,
    key: Key<'_>,
    text: Option<&'a str>,
    modifiers: Modifiers,
) -> Option<Action<'a>> {
    match key {
        Key::Escape => Some(Action::EnterNormalMode),
        Key::Character(key) if modifiers.command => match key {
            "+" | "=" => Some(Action::ZoomBy(2.0)),
            "-" | "_" => Some(Action::ZoomBy(-2.0)),
            _ => None,
        },
        Key::Character(key) if !is_insert_mode && !modifiers.control && !modifiers.alt => match key
        {
            "i" => Some(Action::EnterInsertMode),
            "b" => Some(Action::CursorPreviousWord),
            _ => None,
        },
        Key::Backspace if modifiers.command => Some(Action::DeleteLine),
        Key::Backspace => Some(Action::Backspace),
        Key::Left => Some(Action::CursorLeft),
        Key::Right => Some(Action::CursorRight),
        Key::Enter => Some(Action::InsertText("\n")),
        _ => text.map(Action::InsertText),
    }
}
