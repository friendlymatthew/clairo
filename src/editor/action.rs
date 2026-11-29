pub enum Action<'a> {
    EnterInsertMode,
    EnterNormalMode,
    CursorLeft,
    CursorRight,
    CursorPreviousWord,
    InsertText(&'a str),
    Backspace,
    DeleteLine,
    ZoomBy(f32),
}
