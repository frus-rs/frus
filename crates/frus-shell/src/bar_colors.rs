// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **The colour of what the platform paints next to the frame**: the page under a web
//! canvas and the browser's toolbar (milestones 749 and 751), and a desktop window's title
//! bar (milestone 947).
//!
//! Each takes the colour a region at that edge states first, then the colour the frame
//! actually paints there, then the theme's background, so that what the platform paints is
//! not one step away from the screen beside it.

use frus_widgets::{Brightness, Color, SystemUiOverlayStyle, Theme};

/// The background a navigation bar of `color` asks of the page, over `under` — the
/// application's own background. A page background has nothing behind it, so a translucent
/// bar is laid over `under` the way the renderer composites, in linear light, and the
/// result is opaque.
pub(crate) fn page_background(color: Color, under: Color) -> Color {
    let alpha = color.a.clamp(0.0, 1.0);
    let over = Color { a: 1.0, ..color }.to_linear();
    let under = Color { a: 1.0, ..under }.to_linear();
    under.lerp(over, alpha).to_srgb()
}

/// The colour a system bar next to the page is given (milestone 751): the colour a region
/// at that edge states for it first — an explicit request — then the colour the frame
/// actually paints at that edge, then the theme's background; laid over the theme's
/// background when translucent, since nothing in the page is behind it.
///
/// The painted colour is what keeps the bar from being one step away from the screen: a
/// scaffold that paints `#F5F5F7` over a theme whose background is `#F5F6F8` gets a bar of
/// `#F5F5F7`, not of the theme's colour.
pub(crate) fn bar_color(stated: Option<Color>, painted: Option<Color>, theme: Color) -> Color {
    page_background(stated.or(painted).unwrap_or(theme), theme)
}

/// Whether a desktop window's **title bar** is drawn dark (milestone 947): it is the
/// status bar of a window, and answers the same question — the icons a region at the top
/// states, else icons that read on the colour there ([`bar_color`]). Light icons are a dark
/// bar.
///
/// Not the system's own light or dark: a light application on a dark desktop otherwise
/// sits under a black caption, and a dark one under a white caption.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub(crate) fn caption_is_dark(
    stated: SystemUiOverlayStyle,
    painted: Option<Color>,
    theme: &Theme,
) -> bool {
    let color = bar_color(stated.status_bar_color, painted, theme.background);
    let icons = SystemUiOverlayStyle {
        status_bar_color: Some(color),
        ..stated
    }
    .resolve(theme)
    .status_bar_icons;
    icons == Brightness::Light
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_caption_follows_the_theme_when_nothing_is_painted_or_stated() {
        let none = SystemUiOverlayStyle::NONE;
        assert!(!caption_is_dark(none, None, &Theme::light()));
        assert!(caption_is_dark(none, None, &Theme::dark()));
    }

    #[test]
    fn the_caption_follows_what_the_top_of_the_frame_paints() {
        // A dark app bar across the top of a light application.
        let bar = Color::rgb(0.1, 0.1, 0.12);
        assert!(caption_is_dark(
            SystemUiOverlayStyle::NONE,
            Some(bar),
            &Theme::light()
        ));
        // And a light one across a dark application.
        assert!(!caption_is_dark(
            SystemUiOverlayStyle::NONE,
            Some(Color::WHITE),
            &Theme::dark()
        ));
    }

    #[test]
    fn a_region_at_the_top_decides_first() {
        let dark_bar = Color::rgb(0.1, 0.1, 0.12);
        // A stated colour outranks what is painted.
        let stated = SystemUiOverlayStyle::NONE.status_bar_color(Color::WHITE);
        assert!(!caption_is_dark(stated, Some(dark_bar), &Theme::dark()));
        // Stated icons outrank the colour: dark icons are a light caption.
        let icons = SystemUiOverlayStyle::NONE.status_bar_icons(Brightness::Dark);
        assert!(!caption_is_dark(icons, Some(dark_bar), &Theme::dark()));
        let icons = SystemUiOverlayStyle::NONE.status_bar_icons(Brightness::Light);
        assert!(caption_is_dark(icons, Some(Color::WHITE), &Theme::light()));
    }

    #[test]
    fn a_translucent_top_is_read_over_the_background() {
        // A faint scrim over a light background is still a light caption.
        let scrim = Color {
            a: 0.12,
            ..Color::BLACK
        };
        assert!(!caption_is_dark(
            SystemUiOverlayStyle::NONE,
            Some(scrim),
            &Theme::light()
        ));
    }
}
