// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The keys held down, and who hears them come up (milestone 1068).

use frus_widgets::{KeyEvent, KeyEventKind, KeyModifiers};

use super::*;

/// One key held down on the window.
pub(super) struct HeldKey {
    place: PhysicalKey,
    /// What it wrote when it went down, which a modifier let go of meanwhile does not change.
    logical: WinitKey,
    physical: Option<frus_widgets::PhysicalKey>,
    key: Option<ShortcutKey>,
    /// The listeners that heard it go down.
    heard: Vec<WidgetId>,
}

/// frus's name for a key's place.
pub(super) fn physical_key(place: PhysicalKey) -> Option<frus_widgets::PhysicalKey> {
    let PhysicalKey::Code(code) = place else {
        return None;
    };
    match code {
        // The two winit names otherwise than the browsers.
        KeyCode::SuperLeft => Some(frus_widgets::PhysicalKey::MetaLeft),
        KeyCode::SuperRight => Some(frus_widgets::PhysicalKey::MetaRight),
        code => frus_widgets::PhysicalKey::from_code(&format!("{code:?}")),
    }
}

impl<A: Application> App<A> {
    /// Notes that a key is down. Whether it already was.
    pub(super) fn hold_key(&mut self, event: &KeyDown) -> bool {
        if self
            .held_key(event.physical_key, &event.logical_key)
            .is_some()
        {
            return true;
        }
        let key = self.keystroke(event).map(|stroke| stroke.key);
        self.win.keys.push(HeldKey {
            place: event.physical_key,
            logical: event.logical_key.clone(),
            physical: physical_key(event.physical_key),
            key,
            heard: Vec::new(),
        });
        self.publish_keys(physical_key(event.physical_key), true);
        false
    }

    /// Which held key that is: by its place, or by what it writes for a keyboard that does not
    /// say the place.
    fn held_key(&self, place: PhysicalKey, logical: &WinitKey) -> Option<usize> {
        self.win.keys.iter().position(|held| match place {
            PhysicalKey::Code(_) => held.place == place,
            PhysicalKey::Unidentified(_) => held.place == place && held.logical == *logical,
        })
    }

    /// Says which keys are held, now that `physical` has gone down or come up.
    fn publish_keys(&mut self, physical: Option<frus_widgets::PhysicalKey>, down: bool) {
        let modifiers = self.modifiers_with(physical, down);
        // winit says nothing of them on Android: a keyboard's Ctrl was never known to be held.
        #[cfg(android)]
        self.modifiers_changed(
            modifiers.ctrl,
            modifiers.shift,
            modifiers.alt,
            modifiers.meta,
        );
        frus_widgets::__set_modifiers_held(modifiers);
        let held = self.win.keys.iter();
        frus_widgets::__set_keys_held(held.filter_map(|held| held.physical).collect());
    }

    /// The modifiers held once `physical` has gone down, or come up: the system may say so only
    /// after the key itself.
    fn modifiers_with(
        &self,
        physical: Option<frus_widgets::PhysicalKey>,
        down: bool,
    ) -> KeyModifiers {
        use frus_widgets::PhysicalKey as P;
        let mut held = self.key_modifiers();
        let pairs = [
            (&mut held.ctrl, [P::ControlLeft, P::ControlRight]),
            (&mut held.shift, [P::ShiftLeft, P::ShiftRight]),
            (&mut held.alt, [P::AltLeft, P::AltRight]),
            (&mut held.meta, [P::MetaLeft, P::MetaRight]),
        ];
        for (modifier, pair) in pairs {
            if physical.is_some_and(|key| pair.contains(&key)) {
                let other = |held: &HeldKey| {
                    held.physical != physical
                        && held.physical.is_some_and(|key| pair.contains(&key))
                };
                *modifier = down || self.win.keys.iter().any(other);
            }
        }
        held
    }

    pub(super) fn key_modifiers(&self) -> KeyModifiers {
        KeyModifiers {
            ctrl: self.ctrl,
            shift: self.shift,
            alt: self.alt,
            meta: self.meta,
        }
    }

    /// Hands a key that is down to the listeners. Whether one of them kept it, and what they send.
    pub(super) fn offer_key(
        &mut self,
        event: &KeyDown,
        repeat: bool,
        stroke: Option<KeyStroke>,
    ) -> (bool, Vec<A::Message>) {
        let Some(at) = self.held_key(event.physical_key, &event.logical_key) else {
            return (false, Vec::new());
        };
        let physical = self.win.keys[at].physical;
        let event = KeyEvent {
            kind: match repeat {
                true => KeyEventKind::Repeat,
                false => KeyEventKind::Down,
            },
            physical,
            key: self.win.keys[at].key,
            modifiers: self.modifiers_with(physical, true),
        };
        let focused = self.win.runtime.input.focused;
        let Some(ui) = self.win.ui.as_ref() else {
            return (false, Vec::new());
        };
        let heard = ui.key_event(event, stroke, focused);
        let by = &mut self.win.keys[at].heard;
        for id in heard.by {
            if !by.contains(&id) {
                by.push(id);
            }
        }
        (heard.kept, heard.messages)
    }

    /// A key came up.
    pub(super) fn key_up(&mut self, place: PhysicalKey, logical: &WinitKey) {
        if let Some(at) = self.held_key(place, logical) {
            self.release_held(at);
        }
    }

    /// The key a test held with that stroke comes up.
    #[cfg(any(test, feature = "testing"))]
    pub(super) fn release_stroke(&mut self, key: ShortcutKey) {
        let held = self.win.keys.iter();
        if let Some(at) = held.map(|held| held.key).position(|held| held == Some(key)) {
            self.release_held(at);
        }
    }

    fn release_held(&mut self, at: usize) {
        let held = self.win.keys.remove(at);
        self.publish_keys(held.physical, false);
        let event = KeyEvent {
            kind: KeyEventKind::Up,
            physical: held.physical,
            key: held.key,
            modifiers: self.modifiers_with(held.physical, false),
        };
        let messages: Vec<A::Message> = match self.win.ui.as_ref() {
            Some(ui) => {
                let sent = held.heard.iter();
                sent.filter_map(|id| ui.key_released(event, *id)).collect()
            }
            None => Vec::new(),
        };
        for message in messages {
            self.dispatch(message);
            self.request_redraw();
        }
    }

    /// The window lost the keyboard: what happens to the keys is no longer heard, so each held
    /// one comes up.
    pub(super) fn release_keys(&mut self) {
        while let Some(last) = self.win.keys.len().checked_sub(1) {
            self.release_held(last);
        }
    }

    /// Command came up in a browser on a Mac, which does not say when a key pressed with it does.
    #[cfg(web)]
    pub(super) fn release_keys_of_command(&mut self) {
        let modifier = |held: &HeldKey| {
            let code = held.physical.map_or("", |key| key.code());
            ["Shift", "Control", "Alt", "Meta"]
                .iter()
                .any(|name| code.starts_with(name))
        };
        while let Some(at) = self.win.keys.iter().position(|held| !modifier(held)) {
            self.release_held(at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::Driver;
    use crate::{Application, Command};
    use frus_widgets::{
        key_held, keys_held, CallbackShortcuts, Container, EventAnswer, Flex, Focus, KeyEvent,
        KeyEventKind, KeyStroke, KeyboardListener, PhysicalKey, Point, ShortcutKey, TextField,
        Theme, Widget,
    };
    use std::cell::RefCell;
    use std::rc::Rc;
    use winit::keyboard::KeyCode;
    use KeyEventKind::{Down, Repeat, Up};

    #[derive(Clone, Debug, PartialEq)]
    enum Msg {
        Key(&'static str, KeyEventKind, Option<PhysicalKey>),
        Bound(&'static str),
        Typed(String),
    }

    type Build = fn() -> Box<dyn Widget<Msg>>;

    struct Page {
        build: Build,
        heard: Rc<RefCell<Vec<Msg>>>,
    }

    impl Application for Page {
        type Message = Msg;

        fn update(&mut self, message: Msg) -> Command<Msg> {
            self.heard.borrow_mut().push(message);
            Command::none()
        }

        fn view(&self, _theme: &Theme) -> Box<dyn Widget<Msg>> {
            (self.build)()
        }
    }

    struct Trial {
        driver: Driver<Page>,
        heard: Rc<RefCell<Vec<Msg>>>,
    }

    impl Trial {
        fn new(build: Build) -> Self {
            let heard = Rc::new(RefCell::new(Vec::new()));
            let page = Page {
                build,
                heard: heard.clone(),
            };
            let mut driver = Driver::new(page, 400.0, 400.0);
            driver.run(0.2);
            Self { driver, heard }
        }

        fn heard(&mut self) -> Vec<Msg> {
            std::mem::take(&mut self.heard.borrow_mut())
        }

        /// A click at the middle of the 40 px row `at`, which gives it the focus.
        fn click(&mut self, at: usize) {
            let at = Point::new(20.0, at as f32 * 40.0 + 20.0);
            self.driver.press_mouse(at);
            self.driver.release_mouse(at);
            self.driver.run(0.1);
        }
    }

    fn stop() -> Focus<Msg> {
        Focus::new(Container::new().width(200.0).height(40.0))
    }

    const W: ShortcutKey = ShortcutKey::Char('w');
    const KEY_W: Option<PhysicalKey> = Some(PhysicalKey::KeyW);

    fn letter(key: char) -> KeyStroke {
        KeyStroke::new(ShortcutKey::Char(key))
    }

    /// Two scenes, one above the other, that keep their keys, and a field.
    fn scenes() -> Box<dyn Widget<Msg>> {
        let scene = |name: &'static str| {
            KeyboardListener::events(stop(), move |event: KeyEvent| match event.key {
                Some(ShortcutKey::Char('x')) => EventAnswer::Pass,
                _ => EventAnswer::KeepWith(Msg::Key(name, event.kind, event.physical)),
            })
        };
        let page = Flex::column()
            .child(scene("first"))
            .child(scene("second"))
            .child(TextField::new("").width(200.0).on_input(Msg::Typed));
        Box::new(
            CallbackShortcuts::new(page)
                .bind(letter('w'), Msg::Bound("w"))
                .bind(letter('x'), Msg::Bound("x")),
        )
    }

    #[test]
    fn a_key_goes_down_repeats_and_comes_up() {
        let mut page = Trial::new(scenes);
        page.click(0);
        for _ in 0..2 {
            page.driver.hold_key(letter('w'));
        }
        assert!(key_held(PhysicalKey::KeyW));
        page.driver.hold_key(letter('x'));
        assert_eq!(keys_held(), [PhysicalKey::KeyW, PhysicalKey::KeyX]);
        page.driver.release_key(W);
        assert_eq!(keys_held(), [PhysicalKey::KeyX]);
        page.driver.release_key(W);
        page.driver.release_key(ShortcutKey::Char('x'));
        assert_eq!(
            page.heard(),
            [
                Msg::Key("first", Down, KEY_W),
                Msg::Key("first", Repeat, KEY_W),
                // Let through, so it is the shortcut's.
                Msg::Bound("x"),
                Msg::Key("first", Up, KEY_W),
            ]
        );
    }

    /// The release goes to the one that heard the press, wherever the focus is by then; and it
    /// comes when the window loses the keyboard.
    #[test]
    fn a_release_follows_its_press() {
        let mut page = Trial::new(scenes);
        page.click(0);
        page.driver.hold_key(letter('w'));
        page.click(1);
        page.driver.hold_key(letter('a'));
        page.driver.release_key(W);
        page.driver.leave();
        assert!(keys_held().is_empty());
        page.driver.release_key(ShortcutKey::Char('a'));
        let key_a = Some(PhysicalKey::KeyA);
        assert_eq!(
            page.heard(),
            [
                Msg::Key("first", Down, KEY_W),
                Msg::Key("second", Down, key_a),
                Msg::Key("first", Up, KEY_W),
                Msg::Key("second", Up, key_a),
            ]
        );
    }

    /// A letter typed in a field is the field's, and its release is nobody's. With anything else
    /// focused it is the shortcut's: it was no one's.
    #[test]
    fn a_letter_is_a_fields_alone() {
        let mut page = Trial::new(scenes);
        page.click(2);
        page.driver.key(letter('w'));
        assert_eq!(page.heard(), [Msg::Typed("w".into())]);
        let mut page = Trial::new(|| {
            Box::new(CallbackShortcuts::new(stop()).bind(letter('w'), Msg::Bound("w")))
        });
        page.click(0);
        page.driver.key(letter('w'));
        assert_eq!(page.heard(), [Msg::Bound("w")]);
    }

    /// Shift by itself is a key, held once it is down and no longer once it is up, whichever of the
    /// two the system says first.
    #[test]
    fn a_modifier_is_a_key_of_its_own() {
        use super::super::{KeyDown, WinitKey};
        use winit::keyboard::{NamedKey, PhysicalKey as Place};
        let shifts = Rc::new(RefCell::new(Vec::new()));
        struct Scene(Rc<RefCell<Vec<(KeyEventKind, bool)>>>);
        impl Application for Scene {
            type Message = ();
            fn update(&mut self, _: ()) -> Command<()> {
                Command::none()
            }
            fn view(&self, _theme: &Theme) -> Box<dyn Widget<()>> {
                let heard = self.0.clone();
                let pad = Container::new().width(40.0).height(40.0);
                Box::new(KeyboardListener::events(pad, move |event| {
                    assert_eq!(event.key, None);
                    assert_eq!(frus_widgets::modifiers_held(), event.modifiers);
                    heard.borrow_mut().push((event.kind, event.modifiers.shift));
                    EventAnswer::Keep
                }))
            }
        }
        let mut driver = Driver::new(Scene(shifts.clone()), 100.0, 100.0);
        driver.run(0.1);
        let shift = |code| KeyDown {
            logical_key: WinitKey::Named(NamedKey::Shift),
            physical_key: Place::Code(code),
            text: None,
            repeat: false,
        };
        let shell = driver.shell_mut();
        shell.key_down(&shift(KeyCode::ShiftLeft), None);
        shell.modifiers_changed(false, true, false, false);
        shell.key_down(&shift(KeyCode::ShiftRight), None);
        let logical = WinitKey::Named(NamedKey::Shift);
        shell.key_up(Place::Code(KeyCode::ShiftLeft), &logical);
        shell.key_up(Place::Code(KeyCode::ShiftRight), &logical);
        assert_eq!(
            *shifts.borrow(),
            [(Down, true), (Down, true), (Up, true), (Up, false)]
        );
    }

    /// winit's names and the browsers' are the same but for two.
    #[test]
    fn every_place_has_its_name() {
        use winit::keyboard::PhysicalKey as Place;
        let name = |code| super::physical_key(Place::Code(code));
        assert_eq!(name(KeyCode::KeyW), KEY_W);
        assert_eq!(name(KeyCode::SuperLeft), Some(PhysicalKey::MetaLeft));
        assert_eq!(name(KeyCode::ArrowUp), Some(PhysicalKey::ArrowUp));
        assert_eq!(name(KeyCode::Numpad5), Some(PhysicalKey::Numpad5));
        assert_eq!(
            name(KeyCode::AudioVolumeUp),
            Some(PhysicalKey::AudioVolumeUp)
        );
        assert_eq!(name(KeyCode::BracketLeft), Some(PhysicalKey::BracketLeft));
        assert_eq!(name(KeyCode::Katakana), None);
    }
}
