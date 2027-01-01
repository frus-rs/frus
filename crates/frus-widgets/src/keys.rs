// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The keyboard as keys that go down and come up (milestone 1068): [`KeyEvent`],
//! [`PhysicalKey`], and which keys are held now, [`key_held`].
//!
//! A [`KeyStroke`] is a key that was pressed, which is all a shortcut needs. Something that moves
//! **while** a key is held needs its release as well.

use std::cell::{Cell, RefCell};

use crate::listener::KeyModifiers;
use crate::shortcuts::{KeyStroke, ShortcutKey};

macro_rules! physical_keys {
    ($($name:ident),* $(,)?) => {
        /// A key by **its place on the keyboard**, whatever the layout writes there. Each is named
        /// after what a US keyboard has in that place, as in browsers: `KeyW` is the key above `S`,
        /// which types a `z` on a French keyboard.
        ///
        /// Keys that are used together for their place — W, A, S and D to move about — are told
        /// by this. A key that is meant for its letter is told by [`KeyEvent::key`].
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[non_exhaustive]
        #[allow(missing_docs)]
        pub enum PhysicalKey {
            $($name),*
        }

        impl PhysicalKey {
            /// Every key there is a name for.
            pub const ALL: &'static [Self] = &[$(Self::$name),*];

            /// The key's name in the browsers' standard, `KeyboardEvent.code`: what to write in a
            /// file of settings.
            pub const fn code(self) -> &'static str {
                match self {
                    $(Self::$name => stringify!($name)),*
                }
            }
        }
    };
}

physical_keys!(
    KeyA,
    KeyB,
    KeyC,
    KeyD,
    KeyE,
    KeyF,
    KeyG,
    KeyH,
    KeyI,
    KeyJ,
    KeyK,
    KeyL,
    KeyM,
    KeyN,
    KeyO,
    KeyP,
    KeyQ,
    KeyR,
    KeyS,
    KeyT,
    KeyU,
    KeyV,
    KeyW,
    KeyX,
    KeyY,
    KeyZ,
    Digit0,
    Digit1,
    Digit2,
    Digit3,
    Digit4,
    Digit5,
    Digit6,
    Digit7,
    Digit8,
    Digit9,
    Backquote,
    Minus,
    Equal,
    BracketLeft,
    BracketRight,
    Backslash,
    Semicolon,
    Quote,
    Comma,
    Period,
    Slash,
    IntlBackslash,
    IntlRo,
    IntlYen,
    ShiftLeft,
    ShiftRight,
    ControlLeft,
    ControlRight,
    AltLeft,
    AltRight,
    MetaLeft,
    MetaRight,
    Space,
    Enter,
    Tab,
    Escape,
    Backspace,
    CapsLock,
    ContextMenu,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
    NumLock,
    Numpad0,
    Numpad1,
    Numpad2,
    Numpad3,
    Numpad4,
    Numpad5,
    Numpad6,
    Numpad7,
    Numpad8,
    Numpad9,
    NumpadAdd,
    NumpadSubtract,
    NumpadMultiply,
    NumpadDivide,
    NumpadDecimal,
    NumpadEnter,
    NumpadEqual,
    NumpadComma,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    F13,
    F14,
    F15,
    F16,
    F17,
    F18,
    F19,
    F20,
    F21,
    F22,
    F23,
    F24,
    PrintScreen,
    ScrollLock,
    Pause,
    MediaPlayPause,
    MediaStop,
    MediaTrackNext,
    MediaTrackPrevious,
    AudioVolumeUp,
    AudioVolumeDown,
    AudioVolumeMute,
);

impl PhysicalKey {
    /// The key of that [`code`](Self::code), if it has a name here.
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|key| key.code() == code)
    }
}

/// What a key did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyEventKind {
    /// It went down.
    Down,
    /// It is held, and the system sends it again, as for a letter typed many times.
    Repeat,
    /// It came up — or the window lost the keyboard, and what the key does after that is not
    /// known.
    Up,
}

/// A key that went down, is held, or came up (milestone 1068): what
/// [`KeyboardListener::on_key_event`](crate::KeyboardListener::on_key_event) hears.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    /// What happened.
    pub kind: KeyEventKind,
    /// Which key, by its place. `None` for one with no name in [`PhysicalKey`], and for a
    /// keyboard that does not say, as a phone's on-screen one.
    pub physical: Option<PhysicalKey>,
    /// Which key, by what the layout writes there. `None` for one no shortcut is made of: Shift or
    /// Control by itself, a dead key. A release has what its press had.
    pub key: Option<ShortcutKey>,
    /// The modifier keys held, once this has happened: Shift going down is held, and coming up
    /// no longer is.
    pub modifiers: KeyModifiers,
}

impl KeyEvent {
    /// The same as a [`KeyStroke`], to compare with a shortcut.
    pub fn stroke(&self) -> Option<KeyStroke> {
        let mut stroke = KeyStroke::new(self.key?);
        let held = self.modifiers;
        (stroke.ctrl, stroke.shift, stroke.alt, stroke.meta) =
            (held.ctrl, held.shift, held.alt, held.meta);
        Some(stroke)
    }
}

thread_local! {
    static HELD: RefCell<Vec<PhysicalKey>> = const { RefCell::new(Vec::new()) };
    static MODIFIERS: Cell<KeyModifiers> = const {
        Cell::new(KeyModifiers { ctrl: false, shift: false, alt: false, meta: false })
    };
}

/// Whether `key` is **held down now** (milestone 1068), for something that moves at each frame for
/// as long as it is: a camera, a character.
///
/// It is the keyboard itself, whoever has the focus: a letter typed in a field is held too, but on
/// the web, where the field's own keys go to the browser. No key is held once the window has lost
/// the keyboard. Ask it on the thread the interface is built on.
///
/// ```
/// use frus_widgets::{key_held, PhysicalKey};
///
/// // In `tick`, or where a frame is made:
/// let forward = f32::from(key_held(PhysicalKey::KeyW)) - f32::from(key_held(PhysicalKey::KeyS));
/// assert_eq!(forward, 0.0);
/// ```
#[inline(never)]
pub fn key_held(key: PhysicalKey) -> bool {
    HELD.with_borrow(|held| held.contains(&key))
}

/// Every key held down now, the first pressed first: see [`key_held`].
#[inline(never)]
pub fn keys_held() -> Vec<PhysicalKey> {
    HELD.with_borrow(Clone::clone)
}

/// The modifier keys held down now.
#[inline(never)]
pub fn modifiers_held() -> KeyModifiers {
    MODIFIERS.get()
}

/// The shell's: what [`keys_held`] answers from now on.
#[doc(hidden)]
#[inline(never)]
pub fn __set_keys_held(keys: Vec<PhysicalKey>) {
    HELD.set(keys);
}

/// The shell's: what [`modifiers_held`] answers from now on.
#[doc(hidden)]
#[inline(never)]
pub fn __set_modifiers_held(modifiers: KeyModifiers) {
    MODIFIERS.set(modifiers);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every name is its own, and is read back.
    #[test]
    fn a_key_is_read_back_from_its_code() {
        for key in PhysicalKey::ALL {
            assert_eq!(PhysicalKey::from_code(key.code()), Some(*key));
        }
        assert_eq!(PhysicalKey::KeyW.code(), "KeyW");
        assert_eq!(PhysicalKey::from_code("Nothing"), None);
    }
}
