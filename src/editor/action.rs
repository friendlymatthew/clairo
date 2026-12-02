use winit::event_loop::ActiveEventLoop;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Mode {
    Normal,
    Insert,
    Status,
}

pub(crate) enum Action<'a> {
    SetMode(Mode),
    CursorLeft,
    CursorRight,
    DeleteLine,
    DeleteToNextWord,
    ZoomBy(f32),
    InsertText(&'a str),
    Backspace,
    CursorPreviousWord,
    CursorNextWord,
    RunStatusCommand(&'a ActiveEventLoop),
}
