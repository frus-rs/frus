// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Menu mnemonics** (milestone 1008): `&File` underlines the F, Alt+F opens the menu, and
//! a letter chooses a row while the menu is open.
//!
//! A label marks its letter with an `&` before it, as the reference's menus and every
//! desktop toolkit write it: `"&File"`, `"Save &as…"`. `&&` is an ampersand. The first marked
//! letter counts. An `&` before a space or at the end is kept as it is written, so a label
//! such as `"Save & close"` reads the same as before mnemonics existed.
//!
//! The letter is underlined while Alt is held, the way Windows and Linux desktops show
//! them, or always or never, as [`MenuBar::mnemonics`](crate::MenuBar::mnemonics) says. An
//! Apple keyboard has no mnemonics: its desktop does not use them, so the markers are
//! taken out and nothing is underlined or bound there.

use std::cell::Cell;

use frus_core::{Color, Rect, ResolvedTextStyle, Scene};

thread_local! {
    /// Whether Alt is held, as the shell last heard it.
    static SHOWN: Cell<bool> = const { Cell::new(false) };
    /// Whether a mnemonic was ever built: the shell only rebuilds on Alt when one was.
    static USED: Cell<bool> = const { Cell::new(false) };
    /// Whether the shell reads the keyboard as an Apple one, when it said so; the
    /// machine's keyboard otherwise.
    static APPLE: Cell<Option<bool>> = const { Cell::new(None) };
}

/// Tells the menus whether the shell reads the keyboard as an **Apple** one, which has no
/// mnemonics. The machine's keyboard decides until this is called: the shell calls it when
/// it is told otherwise, as a test's shell is, so that a test reads the same on every
/// machine. An application has no reason to.
#[inline(never)]
pub fn set_mnemonics_apple_keyboard(apple: bool) {
    APPLE.with(|cell| cell.set(Some(apple)));
}

/// Whether the keyboard is an Apple one, as [`set_mnemonics_apple_keyboard`] said or the
/// machine's otherwise.
#[inline(never)]
fn apple_keyboard() -> bool {
    APPLE
        .with(Cell::get)
        .unwrap_or_else(|| crate::keyboard_platform().is_apple())
}

/// Tells the menus whether **Alt is held**, so that their mnemonics are underlined. The shell
/// calls it when the modifiers change; an application has no reason to.
#[inline(never)]
pub fn set_mnemonics_shown(shown: bool) {
    SHOWN.with(|cell| cell.set(shown));
}

/// Whether Alt is held, as [`set_mnemonics_shown`] last said.
#[inline(never)]
pub fn mnemonics_shown() -> bool {
    SHOWN.with(Cell::get)
}

/// Whether a menu with a mnemonic has been built: the shell builds the interface again when
/// Alt is pressed or let go only then, so an application without them pays nothing.
#[inline(never)]
pub fn mnemonics_in_use() -> bool {
    USED.with(Cell::get)
}

/// When a menu bar underlines its mnemonics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MnemonicVisibility {
    /// While Alt is held: the Windows and Linux way. The default.
    #[default]
    WhileAlt,
    /// Always, as an application that teaches its keys may want.
    Always,
    /// Never. The keys still work.
    Never,
}

impl MnemonicVisibility {
    /// Whether the letters are underlined now.
    pub(crate) fn shows(self) -> bool {
        match self {
            Self::WhileAlt => mnemonics_shown(),
            Self::Always => true,
            Self::Never => false,
        }
    }
}

/// A label's mnemonic: where its letter is in the label as shown, which letter it is, and
/// when it is underlined.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Mnemonic {
    /// The letter's place in the label as shown, in characters.
    pub(crate) index: usize,
    /// The letter, as written.
    pub(crate) letter: char,
    /// When it is underlined.
    pub(crate) visibility: MnemonicVisibility,
}

/// `label` with its markers taken out, and its mnemonic, if it has one and the keyboard
/// uses them. Marks the mnemonics as in use.
#[inline(never)]
pub(crate) fn parse(label: &str, visibility: MnemonicVisibility) -> (String, Option<Mnemonic>) {
    let (shown, found) = strip(label);
    let mnemonic = found
        .filter(|_| !apple_keyboard())
        .map(|(index, letter)| Mnemonic {
            index,
            letter,
            visibility,
        });
    if mnemonic.is_some() {
        USED.with(|cell| cell.set(true));
    }
    (shown, mnemonic)
}

/// `label` as shown, with its mnemonic markers taken out: `"&File"` reads `"File"`, `"A&&B"`
/// reads `"A&B"`.
pub fn strip_mnemonic_markers(label: &str) -> String {
    strip(label).0
}

/// The label as shown, and the first marked letter: its place in characters and the letter.
fn strip(label: &str) -> (String, Option<(usize, char)>) {
    let mut shown = String::with_capacity(label.len());
    let mut count = 0;
    let mut found = None;
    let mut chars = label.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '&' {
            shown.push(c);
            count += 1;
            continue;
        }
        match chars.peek().copied() {
            // `&&` is an ampersand.
            Some('&') => {
                chars.next();
                shown.push('&');
                count += 1;
            }
            // A marked letter: the first one counts, the later ones lose their marker.
            Some(next) if !next.is_whitespace() => {
                chars.next();
                if found.is_none() {
                    found = Some((count, next));
                }
                shown.push(next);
                count += 1;
            }
            // Before a space or at the end, an `&` is the word "and".
            _ => {
                shown.push('&');
                count += 1;
            }
        }
    }
    (shown, found)
}

/// Underlines the mnemonic of `label`, drawn at `(x, top)` in `style`, in `ink`, when it is
/// to be shown now.
pub(crate) fn underline(
    scene: &mut Scene,
    label: &str,
    mnemonic: Option<Mnemonic>,
    x: f32,
    top: f32,
    style: &ResolvedTextStyle,
    ink: Color,
) {
    let Some(mnemonic) = mnemonic.filter(|m| m.visibility.shows()) else {
        return;
    };
    let before: String = label.chars().take(mnemonic.index).collect();
    let letter: String = label.chars().skip(mnemonic.index).take(1).collect();
    if letter.is_empty() {
        return;
    }
    let start = frus_text::measure_resolved(&before, style).width;
    let width = frus_text::measure_resolved(&letter, style).width;
    // The baseline of a line of the style's height: the font's own, moved down by half of
    // the room a taller line adds.
    let baseline = frus_text::baseline(style.size, style.weight, style.italic)
        + (style.line_height() - frus_text::line_height(style.size)) * 0.5;
    let thickness = (style.size / 14.0).max(1.0);
    scene.draw_rect(
        Rect::new(x + start, top + baseline + thickness, width, thickness),
        ink,
        0.0,
        0.0,
        Color::TRANSPARENT,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_marked_letter_is_the_mnemonic() {
        assert_eq!(strip("&File"), ("File".to_string(), Some((0, 'F'))));
        assert_eq!(strip("Save &as…"), ("Save as…".to_string(), Some((5, 'a'))));
        assert_eq!(
            strip("&Edit &now"),
            ("Edit now".to_string(), Some((0, 'E')))
        );
        assert_eq!(strip("File"), ("File".to_string(), None));
    }

    #[test]
    fn an_ampersand_that_marks_nothing_stays() {
        assert_eq!(strip("A&&B"), ("A&B".to_string(), None));
        assert_eq!(strip("Save & close"), ("Save & close".to_string(), None));
        assert_eq!(strip("Fish &"), ("Fish &".to_string(), None));
        assert_eq!(strip("&&&Go"), ("&Go".to_string(), Some((1, 'G'))));
        assert_eq!(strip_mnemonic_markers("&Help"), "Help");
    }

    #[test]
    fn the_letter_is_underlined_as_the_visibility_says() {
        let style = frus_core::TextStyle::new(13.0).resolved();
        let at = |visibility| {
            let mut scene = Scene::new();
            let mnemonic = Mnemonic {
                index: 1,
                letter: 'd',
                visibility,
            };
            underline(
                &mut scene,
                "Edit",
                Some(mnemonic),
                10.0,
                5.0,
                &style,
                Color::BLACK,
            );
            scene.primitives().len()
        };
        set_mnemonics_shown(false);
        assert_eq!(at(MnemonicVisibility::WhileAlt), 0);
        assert_eq!(at(MnemonicVisibility::Always), 1);
        set_mnemonics_shown(true);
        assert_eq!(at(MnemonicVisibility::WhileAlt), 1);
        assert_eq!(at(MnemonicVisibility::Never), 0);
        set_mnemonics_shown(false);
    }
}
