use std::sync::Arc;

use anyhow::{Context, Result};
use winit::{
    application::ApplicationHandler,
    event::{ElementState, Ime, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop},
    keyboard::{Key, ModifiersState, NamedKey},
    window::{Window, WindowId},
};

use crate::{
    editor::{
        Editor,
        input::{Input, Key as EditorKey, Modifiers as EditorModifiers},
    },
    fs::{self},
    renderer::engine::Renderer,
};

pub fn run(file_path: Option<String>) -> Result<()> {
    let event_loop = EventLoop::new()?;

    let mut app = {
        let mut app = App::default();

        if let Some(path) = file_path.as_ref() {
            let mut e = Editor::default();
            e.set_file_path(path);

            match fs::file::read(path) {
                Ok((font_size, text)) => {
                    e.set_font_size(font_size);
                    e.set_text(text);
                }
                Err(e) => {
                    panic!("{e:?}")
                }
            }

            app.editor = e;
        }

        app
    };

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

#[cfg(target_os = "macos")]
fn set_dock_icon() {
    use objc2::ClassType;
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::{MainThreadMarker, NSData};

    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    let icon_data = NSData::with_bytes(include_bytes!("../packaging/macos/Clairo.icns"));
    if let Some(icon) = NSImage::initWithData(NSImage::alloc(), &icon_data) {
        let application = NSApplication::sharedApplication(main_thread);
        // AppKit requires the main thread for changes to the Dock icon.
        unsafe { application.setApplicationIconImage(Some(&icon)) };
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window_state.is_some() {
            return;
        }

        #[cfg(target_os = "macos")]
        set_dock_icon();

        let title = self.editor.file_path().unwrap_or("clairo");

        let attributes = Window::default_attributes()
            .with_title(title)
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
                let modifiers = EditorModifiers {
                    command: self.modifiers.super_key(),
                    control: self.modifiers.control_key(),
                    alt: self.modifiers.alt_key(),
                };

                let key = match &event.logical_key {
                    Key::Character(key) if modifiers.shortcut_key() && key.as_str() == "q" => {
                        event_loop.exit();
                        return;
                    }
                    Key::Character(key) => EditorKey::Character(key.as_str()),
                    Key::Named(NamedKey::Escape) => EditorKey::Escape,
                    Key::Named(NamedKey::Backspace) => EditorKey::Backspace,
                    Key::Named(NamedKey::ArrowLeft) => EditorKey::Left,
                    Key::Named(NamedKey::ArrowRight) => EditorKey::Right,
                    Key::Named(NamedKey::Enter) => EditorKey::Enter,
                    Key::Named(NamedKey::Shift) => return,
                    _ => EditorKey::Other,
                };

                let before = self.editor.view();
                let document_state = (before.cursor, before.text.len(), before.font_size);
                if self.editor.handle_input(
                    Input::Key {
                        key,
                        text: event.text.as_deref(),
                        modifiers,
                    },
                    event_loop,
                    |view, delta, x| renderer.display_cursor_destination(view, delta, x),
                ) {
                    let after = self.editor.view();
                    if document_state != (after.cursor, after.text.len(), after.font_size) {
                        renderer.reveal_cursor();
                    }
                    self.is_layout_dirty = true;
                    window.request_redraw();
                }
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                let before = self.editor.view();
                let document_state = (before.cursor, before.text.len(), before.font_size);
                if self.editor.handle_input(
                    Input::ImeCommit(&text),
                    event_loop,
                    |view, delta, x| renderer.display_cursor_destination(view, delta, x),
                ) {
                    let after = self.editor.view();
                    if document_state != (after.cursor, after.text.len(), after.font_size) {
                        renderer.reveal_cursor();
                    }
                    self.is_layout_dirty = true;
                    window.request_redraw();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let delta = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y * self.editor.font_size(),
                    MouseScrollDelta::PixelDelta(position) => {
                        position.to_logical::<f32>(window.scale_factor()).y
                    }
                };
                if delta.is_finite() && delta != 0.0 {
                    renderer.scroll_by(-delta);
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
