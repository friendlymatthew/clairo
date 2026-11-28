use std::sync::Arc;

use anyhow::{Context, Result};
use winit::{
    application::ApplicationHandler,
    event::{ElementState, Ime, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop},
    keyboard::{Key, ModifiersState, NamedKey},
    window::{Window, WindowId},
};

use crate::{editor::Editor, renderer::Renderer};

pub fn run() -> Result<()> {
    let event_loop = EventLoop::new()?;
    let mut app = App::default();

    event_loop.run_app(&mut app)?;
    app.error.map_or(Ok(()), Err)
}

#[derive(Default)]
struct App {
    editor: Editor,
    is_layout_dirty: bool,
    window_state: Option<WindowState>,
    error: Option<anyhow::Error>,

    modifiers: ModifiersState,
}

struct WindowState {
    window: Arc<Window>,
    renderer: Renderer,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window_state.is_some() {
            return;
        }

        let attributes = Window::default_attributes()
            .with_title("clairo")
            .with_maximized(true);

        let result = event_loop
            .create_window(attributes)
            .context("could not create window")
            .and_then(|window| {
                let window = Arc::new(window);
                let renderer = pollster::block_on(Renderer::new(Arc::clone(&window)))?;
                window.set_ime_allowed(true);
                window.request_redraw();
                Ok(WindowState { window, renderer })
            });

        match result {
            Ok(state) => {
                self.window_state = Some(state);
                self.is_layout_dirty = true;
            }
            Err(error) => {
                self.error = Some(error);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(state) = self
            .window_state
            .as_mut()
            .filter(|state| state.window.id() == id)
        else {
            return;
        };

        let WindowState { window, renderer } = state;

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state == ElementState::Pressed => {
                // TODO: IF WE WERE TO ADD VIM, ESC IS RIGHT NOW USED TO CLOSE
                if let Key::Named(NamedKey::Escape) = event.logical_key {
                    event_loop.exit();
                }

                let changed = match event.logical_key {
                    Key::Character(key) if self.modifiers.super_key() => match key.as_str() {
                        "+" | "=" => self.editor.zoom_by(2.0),
                        "-" | "_" => self.editor.zoom_by(-2.0),
                        _ => false,
                    },
                    Key::Named(NamedKey::Backspace) => {
                        if self.modifiers.super_key() {
                            self.editor.delete_line()
                        } else {
                            self.editor.backspace()
                        }
                    }
                    Key::Named(NamedKey::ArrowLeft) => self.editor.move_cursor_left(),
                    Key::Named(NamedKey::ArrowRight) => self.editor.move_cursor_right(),
                    Key::Named(NamedKey::Enter) => self.editor.insert_text("\n"),
                    _ => event.text.is_some_and(|text| {
                        let printable = text.chars().collect::<String>();

                        self.editor.insert_text(&printable)
                    }),
                };

                if changed {
                    self.is_layout_dirty = true;
                    window.request_redraw();
                }
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                if self.editor.insert_text(&text) {
                    self.is_layout_dirty = true;
                    window.request_redraw();
                }
            }
            WindowEvent::Resized(size) => {
                renderer.resize(size);
                self.is_layout_dirty = true;
                window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                renderer.resize(window.inner_size());
                self.is_layout_dirty = true;
                window.request_redraw();
            }
            WindowEvent::Occluded(false) => window.request_redraw(),
            WindowEvent::RedrawRequested => {
                match renderer.render(self.editor.view(), self.is_layout_dirty) {
                    Ok(()) => self.is_layout_dirty = false,
                    Err(error) => {
                        self.error = Some(error);
                        event_loop.exit();
                    }
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
            }
            _ => {}
        }
    }
}
