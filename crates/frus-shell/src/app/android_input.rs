// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Android's input, read by frus (milestone 1069).
//!
//! winit makes every pointer a finger, and drops the hover, the wheel and the buttons before anyone
//! can see them. So frus reads the queue itself, at the start of each turn of the loop, through the
//! same public `android-activity` interface winit does, and hands the shell the events winit would
//! on a desktop. The fingers and the keys come out as winit made them.
//!
//! The queue has one reader at a time. frus keeps its reader until the next turn, so winit, which
//! asks for one later in the same turn, gets none: an event that came in between waits for frus,
//! rather than be taken for a finger.

use std::time::Duration;

use winit::event::{DeviceId, Force, Touch};
use winit::keyboard::{NativeKey, NativeKeyCode, SmolStr};
use winit::platform::android::activity::input::{
    Axis, InputEvent, InputIterator, KeyAction, KeyEvent, KeyMapChar, Keycode, MotionAction,
    MotionEvent, Source, ToolType,
};
use winit::platform::android::activity::{AndroidApp, InputStatus};

use frus_widgets::PointerButton;

use super::mouse_events::{For, Mouse, MouseAction, MouseEvent, MouseStep};
use super::*;

/// What is kept from one turn of the loop to the next.
pub(super) struct AndroidInput {
    app: &'static AndroidApp,
    /// The queue's only reader.
    reader: Option<InputIterator<'static>>,
    mouse: Mouse,
    /// A dead key's accent, waiting for its letter.
    accent: Option<char>,
    /// The native view that may hear the mouse, as the views were last told.
    pointed: Option<i32>,
    /// Where the finger is on a captured touchpad.
    pad: Option<(f32, f32)>,
    /// The pointer's shape, as the window was last told.
    shape: i32,
}

/// One thing read, in the order it came.
enum Told {
    Finger(Touch),
    Mouse(MouseStep),
    Down(KeyDown),
    Up(PhysicalKey, WinitKey),
}

impl AndroidInput {
    pub fn new(app: AndroidApp) -> Self {
        Self {
            // A handle on the activity, which the process keeps as long as it runs: one per
            // activity, and never let go of, as the reader below borrows it.
            app: Box::leak(Box::new(app)),
            reader: None,
            mouse: Mouse::default(),
            accent: None,
            pointed: None,
            pad: None,
            shape: ARROW,
        }
    }

    /// Everything that waits. `over`: the native view at a place on the window, in pixels.
    fn read(&mut self, over: &dyn Fn((f32, f32)) -> Option<i32>) -> Vec<(Instant, Told)> {
        let mut all = Vec::new();
        let mut told = Vec::new();
        // Asked for again each time: that is what has the queue wake the loop once more.
        self.reader = None;
        let Ok(mut reader) = self.app.input_events_iter() else {
            return all;
        };
        let now = (Instant::now(), monotonic());
        let mut steps = Vec::new();
        while reader.next(|event| {
            let (status, time) = match event {
                InputEvent::MotionEvent(motion) => (
                    self.motion(motion, over, &mut steps, &mut told),
                    motion.event_time(),
                ),
                InputEvent::KeyEvent(key) => (self.key(key, &mut told), key.event_time()),
                _ => return InputStatus::Unhandled,
            };
            told.extend(steps.drain(..).map(Told::Mouse));
            // Not before it all: an event of long ago is one whose clock is not this one.
            let age = now
                .1
                .saturating_sub(Duration::from_nanos(time.max(0) as u64));
            let at = now.0.checked_sub(age.min(LONGEST_WAIT)).unwrap_or(now.0);
            all.extend(told.drain(..).map(|told| (at, told)));
            status
        }) {}
        self.mouse.settle(&mut steps);
        all.extend(steps.into_iter().map(|step| (now.0, Told::Mouse(step))));
        self.reader = Some(reader);
        all
    }

    fn motion(
        &mut self,
        motion: &MotionEvent<'_>,
        over: &dyn Fn((f32, f32)) -> Option<i32>,
        steps: &mut Vec<MouseStep>,
        told: &mut Vec<Told>,
    ) -> InputStatus {
        let source = u32::from(motion.source());
        let mouse = u32::from(Source::Mouse);
        let is_mouse = source & mouse == mouse;
        let action = motion.action();
        let pointer = motion.pointer_at_index(0);
        if source & MOUSE_RELATIVE == MOUSE_RELATIVE || source & TOUCHPAD == TOUCHPAD {
            self.captured(motion, steps);
            return InputStatus::Handled;
        }
        let hovers = matches!(
            action,
            MotionAction::HoverEnter | MotionAction::HoverMove | MotionAction::HoverExit
        );
        // A pen over the screen hovers as a mouse does. A finger that hovers is a screen reader's,
        // exploring.
        let pen = matches!(pointer.tool_type(), ToolType::Stylus | ToolType::Eraser);
        if is_mouse || (hovers && pen) {
            let action = match action {
                MotionAction::Down => MouseAction::Down,
                MotionAction::Up => MouseAction::Up,
                MotionAction::Cancel => MouseAction::Cancel,
                MotionAction::HoverExit => MouseAction::HoverExit,
                MotionAction::Scroll => MouseAction::Wheel(
                    pointer.axis_value(Axis::Hscroll),
                    pointer.axis_value(Axis::Vscroll),
                ),
                _ => MouseAction::Move,
            };
            let event = MouseEvent {
                action,
                at: (pointer.x(), pointer.y()),
                // A pen's buttons are not a mouse's.
                buttons: if is_mouse { motion.button_state().0 } else { 0 },
            };
            // The end of a hover, and of a press, is for the view that had it.
            let begins = matches!(event.action, MouseAction::Move | MouseAction::Down);
            let view = if begins { over(event.at) } else { None };
            let whose = self.mouse.read(event, view.is_some(), steps);
            let moved_on = match whose {
                For::View => view.is_some(),
                For::Frus => begins && hovers,
                For::Finger => false,
            };
            // Not in the middle of a press, which stays where it began.
            let settled = event.action == MouseAction::Down || !self.mouse.pressed();
            if moved_on && settled && self.pointed != view {
                self.pointed = view;
                crate::android_platform_view::mouse(view);
            }
            // What is a view's goes on to the window, which has the views. So does every hover: the
            // window only shows the pointer the shape it was asked for as one goes by.
            match whose {
                For::View => return InputStatus::Unhandled,
                For::Frus if hovers => return InputStatus::Unhandled,
                For::Frus => return InputStatus::Handled,
                For::Finger => {}
            }
        }
        let (phase, one) = match action {
            MotionAction::Down | MotionAction::PointerDown => (TouchPhase::Started, true),
            MotionAction::Up | MotionAction::PointerUp => (TouchPhase::Ended, true),
            MotionAction::Move => (TouchPhase::Moved, false),
            MotionAction::Cancel => (TouchPhase::Cancelled, false),
            _ => return InputStatus::Handled,
        };
        let mut finger = |index: usize| {
            let pointer = motion.pointer_at_index(index);
            told.push(Told::Finger(Touch {
                device_id: DeviceId::dummy(),
                phase,
                location: (f64::from(pointer.x()), f64::from(pointer.y())).into(),
                force: Some(Force::Normalized(f64::from(pointer.pressure()))),
                id: pointer.pointer_id() as u64,
            }));
        };
        match one {
            true => finger(motion.pointer_index()),
            false => (0..motion.pointer_count()).for_each(finger),
        }
        InputStatus::Handled
    }

    /// An event of the captured mouse (milestone 1071), or of a touchpad: that one says where its
    /// fingers are.
    fn captured(&mut self, motion: &MotionEvent<'_>, steps: &mut Vec<MouseStep>) {
        let pointer = motion.pointer_at_index(0);
        let buttons = motion.button_state().0;
        let action = motion.action();
        let at = (pointer.x(), pointer.y());
        let pad = u32::from(motion.source()) & TOUCHPAD == TOUCHPAD;
        let mut gone = (0.0, 0.0);
        if pad {
            // One finger moves it, and the buttons are the pad's own.
            let one = motion.pointer_count() == 1 && action != MotionAction::Up;
            if let (Some(from), true, MotionAction::Move) = (self.pad, one, action) {
                gone = (at.0 - from.0, at.1 - from.1);
            }
            self.pad = one.then_some(at);
        } else if action == MotionAction::Scroll {
            self.mouse.captured(gone, buttons, steps);
            steps.push(MouseStep::Wheel(
                0.0 - pointer.axis_value(Axis::Hscroll),
                pointer.axis_value(Axis::Vscroll),
            ));
            return;
        } else if action == MotionAction::Move {
            // What was gathered into one event moved it too.
            gone = pointer
                .history()
                .fold(at, |sum, past| (sum.0 + past.x(), sum.1 + past.y()));
        }
        self.mouse.captured(gone, buttons, steps);
    }

    fn key(&mut self, key: &KeyEvent<'_>, told: &mut Vec<Told>) -> InputStatus {
        let code = key.key_code();
        // The system's to answer.
        if matches!(
            code,
            Keycode::VolumeUp | Keycode::VolumeDown | Keycode::VolumeMute
        ) {
            return InputStatus::Unhandled;
        }
        let physical = match place(code) {
            Some(place) => PhysicalKey::Code(place),
            None => PhysicalKey::Unidentified(NativeKeyCode::Android(code.into())),
        };
        let down = key.action() == KeyAction::Down;
        let logical = self.written(key, down);
        told.push(match down {
            true => Told::Down(KeyDown {
                text: logical.to_text().map(SmolStr::new),
                logical_key: logical,
                physical_key: physical,
                repeat: key.repeat_count() > 0,
            }),
            false => Told::Up(physical, logical),
        });
        InputStatus::Handled
    }

    /// What a key writes under the keyboard's own layout, or its name.
    fn written(&mut self, key: &KeyEvent<'_>, down: bool) -> WinitKey {
        let code = key.key_code();
        let map = match self.app.device_key_character_map(key.device_id()) {
            Ok(map) => Some(map),
            Err(err) => {
                log::warn!("no layout for the keyboard {}: {err}", key.device_id());
                None
            }
        };
        let written = map
            .as_ref()
            .and_then(|map| map.get(code, key.meta_state()).ok());
        match (written, map) {
            (Some(KeyMapChar::Unicode(letter)), Some(map)) => {
                let accent = if down { self.accent.take() } else { None };
                let letter = match accent {
                    // An accent the letter does not take writes the letter.
                    Some(accent) => map
                        .get_dead_char(accent, letter)
                        .ok()
                        .flatten()
                        .unwrap_or(letter),
                    None => letter,
                };
                match letter {
                    '\n' | '\r' => WinitKey::Named(NamedKey::Enter),
                    '\t' => WinitKey::Named(NamedKey::Tab),
                    ' ' => WinitKey::Named(NamedKey::Space),
                    letter => WinitKey::Character(SmolStr::from_iter([letter])),
                }
            }
            (Some(KeyMapChar::CombiningAccent(accent)), _) => {
                if down {
                    self.accent = Some(accent);
                }
                WinitKey::Dead(Some(accent))
            }
            _ => name(code),
        }
    }
}

impl<A: Application> App<A> {
    /// Reads what came in since the last turn, and answers it.
    pub(super) fn read_android_input(&mut self, event_loop: &ActiveEventLoop) {
        let Some(mut input) = self.android_input.take() else {
            return;
        };
        let scale = self.total_scale();
        let told = input.read(&|(x, y)| {
            self.native_view_at(Point::new(x / scale, y / scale))
                .map(|(view, _)| view)
        });
        self.android_input = Some(input);
        if told.is_empty() {
            return;
        }
        let Some(window) = self.win.window.as_ref().map(|window| window.id()) else {
            return;
        };
        for (at, told) in told {
            self.input_at = Some(at);
            match told {
                Told::Finger(touch) => {
                    self.window_event(event_loop, window, WindowEvent::Touch(touch));
                }
                Told::Mouse(step) => self.android_mouse(event_loop, window, step),
                Told::Down(key) => self.key_down(&key, Some(event_loop)),
                Told::Up(place, logical) => self.key_up(place, &logical),
            }
        }
        self.input_at = None;
    }

    fn android_mouse(&mut self, event_loop: &ActiveEventLoop, window: WindowId, step: MouseStep) {
        let device_id = DeviceId::dummy();
        // A press on frus takes the focus from a native view, as a finger's does.
        let captured = self.win.capture.locked();
        if matches!(step, MouseStep::Button(_, true)) && self.native_focus.is_some() && !captured {
            crate::android_platform_view::clear_focus();
        }
        if let (MouseStep::Wheel(x, y), Some((view, at))) = (
            step,
            self.native_view_at(self.win.cursor).filter(|_| !captured),
        ) {
            crate::android_platform_view::wheel(view, at, 0.0 - x, y);
            return;
        }
        let event = match step {
            MouseStep::Move(x, y) => WindowEvent::CursorMoved {
                device_id,
                position: (f64::from(x), f64::from(y)).into(),
            },
            MouseStep::Left => WindowEvent::CursorLeft { device_id },
            MouseStep::Wheel(x, y) => WindowEvent::MouseWheel {
                device_id,
                delta: MouseScrollDelta::LineDelta(x, y),
                phase: TouchPhase::Moved,
            },
            MouseStep::Button(button, down) => WindowEvent::MouseInput {
                device_id,
                state: match down {
                    true => ElementState::Pressed,
                    false => ElementState::Released,
                },
                button: match button {
                    PointerButton::Primary => MouseButton::Left,
                    PointerButton::Secondary => MouseButton::Right,
                    PointerButton::Middle => MouseButton::Middle,
                    PointerButton::Back => MouseButton::Back,
                    PointerButton::Forward => MouseButton::Forward,
                },
            },
            MouseStep::Captured(x, y) => {
                let scale = self.total_scale();
                self.captured_mouse_moved(x / scale, y / scale);
                return;
            }
            MouseStep::Cancel => {
                let position = self.win.cursor;
                let kind = PointerKind::Cancel;
                self.pointer(
                    event_loop,
                    PointerEvent {
                        kind,
                        position,
                        touch: false,
                    },
                );
                self.drop_buttons();
                return;
            }
        };
        self.window_event(event_loop, window, event);
    }

    /// The native view at `at`, and where on it, in pixels.
    fn native_view_at(&self, at: Point) -> Option<(i32, (f32, f32))> {
        if self.platform_views.is_empty() {
            return None;
        }
        let placement = self.win.ui.as_ref()?.platform_view_at(at)?;
        let view = self.platform_views.view_of(placement.id)?;
        let rect = self.platform_views.rect_of(view)?;
        let scale = self.total_scale();
        let inside = (at.x * scale - rect.x as f32, at.y * scale - rect.y as f32);
        Some((view, inside))
    }

    /// Shows the mouse's pointer as `cursor`. Android draws it, and only while there is a mouse.
    pub(super) fn show_android_pointer(&mut self, cursor: UiCursor) {
        let Some(input) = self.android_input.as_mut() else {
            return;
        };
        let shape = shape_of(cursor);
        if std::mem::replace(&mut input.shape, shape) != shape {
            ask_shape(input.app, shape);
        }
    }
}

/// `InputDevice`'s sources of a captured pointer: a mouse, and a touchpad.
const MOUSE_RELATIVE: u32 = 0x0002_0004;
const TOUCHPAD: u32 = 0x0010_0008;

/// How long an event may have waited, at most: what is older is taken for that old.
const LONGEST_WAIT: Duration = Duration::from_secs(1);

/// The clock Android dates its events by, which is the one behind [`Instant`].
fn monotonic() -> Duration {
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: it writes one `timespec`, and that clock is always there.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut now) };
    Duration::new(now.tv_sec as u64, now.tv_nsec as u32)
}

/// `PointerIcon.TYPE_ARROW`.
const ARROW: i32 = 1000;

/// `android.view.PointerIcon`'s types.
fn shape_of(cursor: UiCursor) -> i32 {
    match cursor {
        UiCursor::Default => ARROW,
        UiCursor::None => 0,
        UiCursor::ContextMenu => 1001,
        UiCursor::Pointer => 1002,
        UiCursor::Help => 1003,
        UiCursor::Wait | UiCursor::Progress => 1004,
        UiCursor::Precise => 1007,
        UiCursor::Text => 1008,
        UiCursor::Forbidden => 1012,
        UiCursor::Move => 1013,
        UiCursor::ResizeColumn => 1014,
        UiCursor::ResizeRow => 1015,
        UiCursor::ZoomIn => 1018,
        UiCursor::ZoomOut => 1019,
        UiCursor::Grab => 1020,
        UiCursor::Grabbing => 1021,
    }
}

/// Gives the window's root view the pointer `shape`, on the thread views are touched from.
fn ask_shape(app: &AndroidApp, shape: i32) {
    use jni::objects::JObject;
    let activity = app.clone();
    app.run_on_java_main_thread(Box::new(move || {
        // SAFETY: the VM of the process, as `android-activity` hands it out.
        let Ok(vm) = (unsafe { jni::JavaVM::from_raw(activity.vm_as_ptr().cast()) }) else {
            return;
        };
        let Ok(mut env) = vm.get_env() else {
            return;
        };
        // SAFETY: a reference the handle keeps for as long as it lives.
        let context = unsafe { JObject::from_raw(activity.activity_as_ptr().cast()) };
        let given = env.with_local_frame(8, |env| -> Result<(), jni::errors::Error> {
            let icon = env
                .call_static_method(
                    "android/view/PointerIcon",
                    "getSystemIcon",
                    "(Landroid/content/Context;I)Landroid/view/PointerIcon;",
                    &[(&context).into(), shape.into()],
                )?
                .l()?;
            let window = env
                .call_method(&context, "getWindow", "()Landroid/view/Window;", &[])?
                .l()?;
            let decor = env
                .call_method(&window, "getDecorView", "()Landroid/view/View;", &[])?
                .l()?;
            env.call_method(
                &decor,
                "setPointerIcon",
                "(Landroid/view/PointerIcon;)V",
                &[(&icon).into()],
            )?;
            Ok(())
        });
        if let Err(err) = given {
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
            }
            log::warn!("the pointer keeps its shape ({err})");
        }
    }));
}

/// Where a key is, in the browsers' names, which are winit's.
fn place(code: Keycode) -> Option<KeyCode> {
    macro_rules! places {
        ($($same:ident)*; $($android:ident $name:ident),* $(,)?) => {
            match code {
                $(Keycode::$same => KeyCode::$same,)*
                $(Keycode::$android => KeyCode::$name,)*
                _ => return None,
            }
        };
    }
    Some(places! {
        Numpad0 Numpad1 Numpad2 Numpad3 Numpad4 Numpad5 Numpad6 Numpad7 Numpad8 Numpad9
        NumpadAdd NumpadSubtract NumpadMultiply NumpadDivide NumpadEnter NumpadComma
        NumLock F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12 Space Escape Enter Tab PageUp
        PageDown Insert Copy Paste Cut MediaPlayPause MediaStop Minus Semicolon Slash
        Backslash Comma Period ScrollLock ShiftLeft ShiftRight AltLeft AltRight Power
        Sleep;
        A KeyA, B KeyB, C KeyC, D KeyD, E KeyE, F KeyF, G KeyG, H KeyH, I KeyI, J KeyJ,
        K KeyK, L KeyL, M KeyM, N KeyN, O KeyO, P KeyP, Q KeyQ, R KeyR, S KeyS, T KeyT,
        U KeyU, V KeyV, W KeyW, X KeyX, Y KeyY, Z KeyZ, Keycode0 Digit0,
        Keycode1 Digit1, Keycode2 Digit2, Keycode3 Digit3, Keycode4 Digit4,
        Keycode5 Digit5, Keycode6 Digit6, Keycode7 Digit7, Keycode8 Digit8,
        Keycode9 Digit9, NumpadEquals NumpadEqual, NumpadDot NumpadDecimal,
        DpadLeft ArrowLeft, DpadRight ArrowRight, DpadUp ArrowUp, DpadDown ArrowDown,
        MoveHome Home, MoveEnd End, Del Backspace, ForwardDel Delete,
        MediaNext MediaTrackNext, MediaPrevious MediaTrackPrevious, Plus Equal,
        Equals Equal, Apostrophe Quote, Grave Backquote, Sysrq PrintScreen, Break Pause,
        Yen IntlYen, Kana Lang1, KatakanaHiragana KanaMode, CtrlLeft ControlLeft,
        CtrlRight ControlRight, MetaLeft SuperLeft, MetaRight SuperRight,
        LeftBracket BracketLeft, RightBracket BracketRight, Wakeup WakeUp,
        Menu ContextMenu, Back BrowserBack, Forward BrowserForward,
    })
}

/// What a key is that writes nothing: an arrow, or a letter under Ctrl, which the layout says
/// writes none.
fn name(code: Keycode) -> WinitKey {
    let named = match code {
        Keycode::Back => NamedKey::BrowserBack,
        Keycode::Forward => NamedKey::BrowserForward,
        Keycode::Menu => NamedKey::ContextMenu,
        Keycode::DpadUp => NamedKey::ArrowUp,
        Keycode::DpadDown => NamedKey::ArrowDown,
        Keycode::DpadLeft => NamedKey::ArrowLeft,
        Keycode::DpadRight => NamedKey::ArrowRight,
        Keycode::DpadCenter | Keycode::Enter | Keycode::NumpadEnter => NamedKey::Enter,
        Keycode::Tab => NamedKey::Tab,
        Keycode::Space => NamedKey::Space,
        Keycode::Escape => NamedKey::Escape,
        Keycode::Del => NamedKey::Backspace,
        Keycode::ForwardDel => NamedKey::Delete,
        Keycode::Insert => NamedKey::Insert,
        Keycode::MoveHome => NamedKey::Home,
        Keycode::MoveEnd => NamedKey::End,
        Keycode::PageUp => NamedKey::PageUp,
        Keycode::PageDown => NamedKey::PageDown,
        Keycode::Copy => NamedKey::Copy,
        Keycode::Cut => NamedKey::Cut,
        Keycode::Paste => NamedKey::Paste,
        Keycode::ShiftLeft | Keycode::ShiftRight => NamedKey::Shift,
        Keycode::CtrlLeft | Keycode::CtrlRight => NamedKey::Control,
        Keycode::AltLeft | Keycode::AltRight => NamedKey::Alt,
        Keycode::MetaLeft | Keycode::MetaRight => NamedKey::Super,
        Keycode::CapsLock => NamedKey::CapsLock,
        Keycode::NumLock => NamedKey::NumLock,
        Keycode::ScrollLock => NamedKey::ScrollLock,
        Keycode::Sysrq => NamedKey::PrintScreen,
        Keycode::Break => NamedKey::Pause,
        Keycode::F1 => NamedKey::F1,
        Keycode::F2 => NamedKey::F2,
        Keycode::F3 => NamedKey::F3,
        Keycode::F4 => NamedKey::F4,
        Keycode::F5 => NamedKey::F5,
        Keycode::F6 => NamedKey::F6,
        Keycode::F7 => NamedKey::F7,
        Keycode::F8 => NamedKey::F8,
        Keycode::F9 => NamedKey::F9,
        Keycode::F10 => NamedKey::F10,
        Keycode::F11 => NamedKey::F11,
        Keycode::F12 => NamedKey::F12,
        code => {
            return match letter(code) {
                Some(letter) => WinitKey::Character(SmolStr::from_iter([letter])),
                None => WinitKey::Unidentified(NativeKey::Android(code.into())),
            }
        }
    };
    WinitKey::Named(named)
}

/// What is engraved on a key of an American keyboard.
fn letter(code: Keycode) -> Option<char> {
    let engraved = match place(code)? {
        KeyCode::Comma | KeyCode::NumpadComma => ',',
        KeyCode::Period | KeyCode::NumpadDecimal => '.',
        KeyCode::Slash | KeyCode::NumpadDivide => '/',
        KeyCode::Minus | KeyCode::NumpadSubtract => '-',
        KeyCode::Equal if code == Keycode::Plus => '+',
        KeyCode::Equal | KeyCode::NumpadEqual => '=',
        KeyCode::NumpadAdd => '+',
        KeyCode::NumpadMultiply => '*',
        KeyCode::Semicolon => ';',
        KeyCode::Quote => '\'',
        KeyCode::Backquote => '`',
        KeyCode::Backslash => '\\',
        KeyCode::BracketLeft => '[',
        KeyCode::BracketRight => ']',
        // `KeyA`, `Digit1`, `Numpad1`.
        place => {
            let place = format!("{place:?}");
            let engraved = ["Key", "Digit", "Numpad"]
                .iter()
                .find_map(|kind| place.strip_prefix(kind))?;
            let mut letters = engraved.chars();
            return match (letters.next(), letters.next()) {
                (Some(letter), None) => Some(letter.to_ascii_lowercase()),
                _ => None,
            };
        }
    };
    Some(engraved)
}
