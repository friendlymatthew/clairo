use std::sync::Arc;

use anyhow::{Context, Result};
use winit::{
    application::ApplicationHandler,
    dpi::LogicalPosition,
    event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop},
    keyboard::{Key, ModifiersState, NamedKey},
    window::{Window, WindowId},
};

use crate::{
    editor::{
        Editor,
        image::DocumentImage,
        input::{Input, Key as EditorKey, Modifiers as EditorModifiers},
    },
    fs::{self},
    renderer::engine::Renderer,
};

pub fn run(file_path: Option<String>, secret: Option<String>) -> Result<()> {
    let event_loop = EventLoop::new()?;

    let mut app = {
        let mut app = App::default();

        let mut e = Editor::default();

        e.set_secret(secret.clone());

        if let Some(path) = file_path.as_ref() {
            e.set_file_path(path);

            match fs::file::read(path, secret) {
                Ok(document) => e.set_document(document),
                Err(e) => {
                    panic!("{e:?}")
                }
            }
        }

        app.editor = e;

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
    pointer: Option<LogicalPosition<f32>>,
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
            WindowEvent::CursorMoved { position, .. } => {
                self.pointer = Some(position.to_logical(window.scale_factor()));
            }
            WindowEvent::CursorLeft { .. } => self.pointer = None,
            WindowEvent::DroppedFile(path) => {
                let image = std::fs::read(&path)
                    .context("could not read file")
                    .and_then(DocumentImage::decode);
                match image {
                    Ok(image) => {
                        let position = if self.is_layout_dirty {
                            None
                        } else {
                            drop_position(window, self.pointer)
                        };

                        let offset = renderer
                            .image_drop_offset(self.editor.view(), position.map(|point| point.y));

                        self.editor.insert_image(offset, image);
                    }
                    Err(error) => self
                        .editor
                        .report_error(format!("Could not open {}: {error}", path.display())),
                }
                self.is_layout_dirty = true;
                window.request_redraw();
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } if !self.is_layout_dirty => {
                if let Some(pointer) = self.pointer
                    && let Some(offset) = renderer.image_at(pointer.x, pointer.y)
                {
                    self.editor.select_image(offset);
                    self.is_layout_dirty = true;
                    window.request_redraw();
                }
            }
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
                    Key::Named(NamedKey::Delete) => EditorKey::Delete,
                    Key::Named(NamedKey::ArrowUp) => EditorKey::Up,
                    Key::Named(NamedKey::ArrowDown) => EditorKey::Down,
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

#[cfg(target_os = "macos")]
fn drop_position(
    window: &Window,
    fallback: Option<LogicalPosition<f32>>,
) -> Option<LogicalPosition<f32>> {
    use objc2_app_kit::NSView;
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    // Winit's file-drop event has no coordinates and AppKit handles the drag.
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return fallback;
    };
    // The borrowed handle keeps the winit view valid on the main thread.
    let view = unsafe { &*handle.ns_view.as_ptr().cast::<NSView>() };
    let Some(native_window) = view.window() else {
        return fallback;
    };
    let position = view.convertPoint_fromView(
        unsafe { native_window.mouseLocationOutsideOfEventStream() },
        None,
    );
    let bounds = view.bounds();
    let x = position.x - bounds.origin.x;
    let y = position.y - bounds.origin.y;
    let y = if view.isFlipped() {
        y
    } else {
        bounds.size.height - y
    };
    Some(LogicalPosition::new(x as f32, y as f32))
}

#[cfg(not(target_os = "macos"))]
fn drop_position(
    _window: &Window,
    position: Option<LogicalPosition<f32>>,
) -> Option<LogicalPosition<f32>> {
    position
}
