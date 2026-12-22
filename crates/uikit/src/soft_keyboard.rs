//! Text typed on the on-screen keyboard, delivered to the focused field.
//!
//! On Android winit drops the text events of `GameActivity` (only Backspace
//! and Enter arrive, and only while its editor is empty). istmo publishes
//! each edit of the keyboard on its `SoftKeyboard` stream as backspaces,
//! text and Enter; the app turns them into [`KeyStroke`]s and hands them to
//! a [`SoftKeyboardInput`]. The [`SoftKeyboardPlugin`] replays them as key
//! presses on the window, so Freya's `Input` edits the focused field as it
//! does for a hardware keyboard.

use std::sync::{Arc, Mutex, PoisonError};

use freya::prelude::{Code, Key, Modifiers, NamedKey};
use freya_core::integration::{KeyboardEventName, PlatformEvent};
use freya_winit::plugins::{FreyaPlugin, PluginEvent, PluginHandle};
use freya_winit::winit::window::WindowId;

/// One step of an on-screen keyboard edit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyStroke {
    /// Delete the character before the cursor.
    Backspace,
    /// Insert text at the cursor; whole strings, so composed and accented
    /// text arrives as the keyboard wrote it.
    Text(String),
    /// The keyboard's action key (done, next, send).
    Enter,
}

impl KeyStroke {
    /// The key press and release this stroke is replayed as.
    #[must_use]
    pub fn platform_events(self) -> [PlatformEvent; 2] {
        let (key, code) = match self {
            Self::Backspace => (Key::Named(NamedKey::Backspace), Code::Backspace),
            Self::Text(text) => (Key::Character(text), Code::Unidentified),
            Self::Enter => (Key::Named(NamedKey::Enter), Code::Enter),
        };
        [KeyboardEventName::KeyDown, KeyboardEventName::KeyUp].map(|name| PlatformEvent::Keyboard {
            name,
            key: key.clone(),
            code,
            modifiers: Modifiers::empty(),
        })
    }
}

/// Where strokes go: the renderer once a window exists, a queue before.
#[derive(Default)]
struct Target {
    window: Option<(PluginHandle, WindowId)>,
    pending: Vec<KeyStroke>,
}

impl Target {
    fn deliver(handle: &PluginHandle, window: WindowId, stroke: KeyStroke) {
        for event in stroke.platform_events() {
            handle.send_platform_event(event, window);
        }
    }
}

/// Sends [`KeyStroke`]s to the window of a [`SoftKeyboardPlugin`]. Cheap
/// to clone and usable from any thread (the one reading istmo's stream).
#[derive(Clone, Default)]
pub struct SoftKeyboardInput {
    target: Arc<Mutex<Target>>,
}

impl SoftKeyboardInput {
    /// Delivers `strokes` in order to the focused field. Strokes sent
    /// before the window exists wait for it.
    pub fn send(&self, strokes: impl IntoIterator<Item = KeyStroke>) {
        let mut target = self.target.lock().unwrap_or_else(PoisonError::into_inner);
        let strokes = strokes.into_iter();
        match &target.window {
            Some((handle, window)) => {
                let (handle, window) = (handle.clone(), *window);
                for stroke in strokes {
                    Target::deliver(&handle, window, stroke);
                }
            }
            None => target.pending.extend(strokes),
        }
    }
}

/// Freya plugin that receives the strokes of a [`SoftKeyboardInput`].
/// Add it with `LaunchConfig::with_plugin`.
pub struct SoftKeyboardPlugin {
    target: Arc<Mutex<Target>>,
}

impl SoftKeyboardPlugin {
    /// The plugin and the input that feeds it.
    #[must_use]
    pub fn new() -> (Self, SoftKeyboardInput) {
        let input = SoftKeyboardInput::default();
        (
            Self {
                target: Arc::clone(&input.target),
            },
            input,
        )
    }
}

impl FreyaPlugin for SoftKeyboardPlugin {
    fn plugin_id(&self) -> &'static str {
        "myos-uikit-soft-keyboard"
    }

    fn on_event(&mut self, event: &mut PluginEvent, handle: PluginHandle) {
        let window = match event {
            PluginEvent::WindowCreated { window, .. }
            | PluginEvent::WindowResumed { window, .. } => window.id(),
            PluginEvent::WindowClosed { .. } => {
                self.target
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .window = None;
                return;
            }
            _ => return,
        };
        let mut target = self.target.lock().unwrap_or_else(PoisonError::into_inner);
        for stroke in std::mem::take(&mut target.pending) {
            Target::deliver(&handle, window, stroke);
        }
        target.window = Some((handle, window));
    }
}
