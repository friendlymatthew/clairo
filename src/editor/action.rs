pub enum Action<'a> {
    EnterInsertMode,
    EnterNormalMode,
    CursorLeft,
    CursorRight,
    InsertText(&'a str),
    Backspace,
}
