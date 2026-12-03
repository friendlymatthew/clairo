use winit::event_loop::ActiveEventLoop;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    Normal,
    Insert,
    Status,
    StatusError,
}

#[derive(Debug, Clone, Copy)]
pub enum Action<'a> {
    SetMode(Mode),
    CursorLeft,
    CursorRight,
    CursorDown,
    CursorUp,
    MoveDisplayCursor(isize),
    DeleteLine,
    DeleteToNextWord,
    FindNextCharacter(char),
    ZoomBy(f32),
    InsertText(&'a str),
    Backspace,
    CursorPreviousWord,
    CursorNextWord,
    RunStatusCommand(&'a ActiveEventLoop),
}
