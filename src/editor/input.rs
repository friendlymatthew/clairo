use winit::event_loop::ActiveEventLoop;

use crate::editor::action::{Action, Mode};

pub enum Key<'a> {
    Character(&'a str),
    Escape,
    Backspace,
    Delete,
    Up,
    Down,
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

impl Modifiers {
    pub fn shortcut_key(&self) -> bool {
        if cfg!(target_os = "macos") {
            self.command
        } else {
            self.control
        }
    }

    pub fn all_false(&self) -> bool {
        !(self.command || self.control || self.alt)
    }
}

pub enum Input<'a> {
    Key {
        key: Key<'a>,
        text: Option<&'a str>,
        modifiers: Modifiers,
    },
    ImeCommit(&'a str),
}

#[derive(Debug)]
pub(crate) enum PendingCommand {
    Delete,
    Find,
    Go,
}

#[derive(Debug, Default)]
pub struct InputHandler {
    pending_command: Option<PendingCommand>,
}

impl InputHandler {
    pub fn resolve_input<'a>(
        &mut self,
        mode: Mode,
        input: Input<'a>,
        event_loop: &'a ActiveEventLoop,
    ) -> Option<Action<'a>> {
        match input {
            Input::Key {
                key,
                text,
                modifiers,
            } => self.resolve_key(mode, key, text, modifiers, event_loop),
            Input::ImeCommit(text) => (mode == Mode::Insert).then_some(Action::InsertText(text)),
        }
    }

    fn resolve_key<'a>(
        &mut self,
        mode: Mode,
        key: Key<'_>,
        text: Option<&'a str>,
        modifiers: Modifiers,
        event_loop: &'a ActiveEventLoop,
    ) -> Option<Action<'a>> {
        match key {
            // global keybindings, agnostic of which mode you're in
            Key::Escape => {
                self.pending_command = None;
                Some(Action::SetMode(Mode::Normal))
            }
            Key::Character("+" | "=") if modifiers.shortcut_key() => Some(Action::ZoomBy(2.0)),
            Key::Character("-" | "_") if modifiers.shortcut_key() => Some(Action::ZoomBy(-2.0)),
            Key::Character(_) if modifiers.shortcut_key() || modifiers.command => None,
            Key::Backspace if modifiers.shortcut_key() && mode != Mode::StatusError => {
                Some(Action::DeleteLine)
            }
            Key::Delete if matches!(mode, Mode::Normal | Mode::Insert) => Some(Action::DeleteImage),
            Key::Up => Some(Action::MoveDisplayCursor(-1)),
            Key::Down => Some(Action::MoveDisplayCursor(1)),
            Key::Left => Some(Action::CursorLeft),
            Key::Right => Some(Action::CursorRight),
            key => match mode {
                Mode::Insert => match key {
                    Key::Backspace => Some(Action::Backspace),
                    Key::Enter => Some(Action::InsertText("\n")),
                    _ => text.map(Action::InsertText),
                },
                Mode::Normal => match key {
                    Key::Character(key) if modifiers.all_false() => self.resolve_normal_key(key),
                    _ => None,
                },
                Mode::Status => match key {
                    Key::Backspace => Some(Action::Backspace),
                    Key::Enter => Some(Action::RunStatusCommand(event_loop)),
                    _ => text.map(Action::InsertText),
                },
                Mode::StatusError | Mode::StatusSuccess => match key {
                    Key::Character(":") if modifiers.all_false() => {
                        Some(Action::SetMode(Mode::Status))
                    }
                    Key::Escape if modifiers.all_false() => Some(Action::SetMode(Mode::Normal)),
                    Key::Character("i") if modifiers.all_false() => {
                        Some(Action::SetMode(Mode::Insert))
                    }
                    _ => None,
                },
            },
        }
    }

    fn resolve_normal_key(&mut self, key: &str) -> Option<Action<'static>> {
        let previous = self.pending_command.take();

        match previous {
            Some(PendingCommand::Find) => {
                let char = key.chars().next().expect("key can't be empty");

                Some(Action::FindNextCharacter(char))
            }
            Some(PendingCommand::Delete) => match key {
                "w" => Some(Action::DeleteToNextWord),
                "d" => Some(Action::DeleteLine),
                _ => None,
            },
            Some(PendingCommand::Go) => match key {
                "j" => Some(Action::MoveDisplayCursor(1)),
                "k" => Some(Action::MoveDisplayCursor(-1)),
                _ => None,
            },
            None => match key {
                "g" => {
                    self.pending_command = Some(PendingCommand::Go);
                    None
                }
                "d" => {
                    self.pending_command = Some(PendingCommand::Delete);
                    None
                }
                "f" => {
                    self.pending_command = Some(PendingCommand::Find);
                    None
                }
                "i" => Some(Action::SetMode(Mode::Insert)),
                "b" => Some(Action::CursorPreviousWord),
                ":" => Some(Action::SetMode(Mode::Status)),
                "l" => Some(Action::CursorRight),
                "h" => Some(Action::CursorLeft),
                // for me, i personally use j and k for the display cursor movement
                "j" => Some(Action::MoveDisplayCursor(1)),
                "k" => Some(Action::MoveDisplayCursor(-1)),
                "w" => Some(Action::CursorNextWord),
                _ => None,
            },
        }
    }
}
