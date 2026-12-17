// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`CupertinoContextMenuAction`]: an action in a
//! [`CupertinoContextMenu`](crate::CupertinoContextMenu)'s sheet (milestone 924).
//!
//! An action that sends nothing is the reference's disabled one: it neither greys while held
//! nor takes the focus.

use frus_core::{Color, FontWeight, Insets, Rect, Scene};
use frus_layout::{Align, Dimension, FlexDirection, Justify, Style};

use crate::cupertinocolors::{CupertinoColors, CupertinoDynamicColor};
use crate::cupertinocontextmenu::{BoxedChild, BACKGROUND};
use crate::cupertinolistsection::{body, styled};
use crate::icons::IconData;
use crate::interaction::{Interaction, Status};
use crate::lazy::Lazy;
use crate::theme::Theme;
use crate::widget::Widget;

/// An action: held, its height, its padding, its type and its icon (`context_menu_action.dart`
/// `:51-63`, `:121`, `:129`).
const ACTION_PRESSED: CupertinoDynamicColor = CupertinoDynamicColor::with_brightness(
    Color::from_argb_u32(0xFFDD_DDDD),
    Color::from_argb_u32(0xFF3F_3F40),
);
const ACTION_HEIGHT: f32 = 43.0;
const ACTION_PADDING: Insets = Insets::new(8.0, 17.5, 8.0, 15.5);
const ACTION_TEXT_SIZE: f32 = 16.0;
const ACTION_ICON_SIZE: f32 = 21.0;

/// What a [`CupertinoContextMenuAction`] was told, until it is laid out.
struct ActionParts<Msg> {
    child: Box<dyn Widget<Msg>>,
    on_pressed: Option<Msg>,
    default_action: bool,
    destructive: bool,
    trailing_icon: Option<IconData>,
}

/// **An action in a [`CupertinoContextMenu`](crate::CupertinoContextMenu)'s sheet**: a
/// 16-point label at least 43 points tall, an icon at its end, greyed while it is held.
///
/// The label is the primary label's colour; [`default_action`](Self::default_action) makes it
/// semibold, [`destructive`](Self::destructive) red. The icon is 21 points, the label's colour.
pub struct CupertinoContextMenuAction<Msg = crate::callback::Callback> {
    inner: Lazy<ActionParts<Msg>, Msg>,
}

impl<Msg: Clone + 'static> CupertinoContextMenuAction<Msg> {
    /// An action showing `child`, usually a [`Text`](crate::Text).
    pub fn new(child: impl Widget<Msg> + 'static) -> Self {
        Self {
            inner: Lazy::new(
                ActionParts {
                    child: Box::new(child),
                    on_pressed: None,
                    default_action: false,
                    destructive: false,
                    trailing_icon: None,
                },
                build_action,
            ),
        }
    }

    /// The message a press sends.
    #[must_use]
    pub fn on_pressed(mut self, msg: impl Into<Msg>) -> Self {
        self.inner.parts_mut().on_pressed = Some(msg.into());
        self
    }

    /// The action a press on the widget would take anyway: its label semibold.
    #[must_use]
    pub fn default_action(mut self) -> Self {
        self.inner.parts_mut().default_action = true;
        self
    }

    /// An action that deletes or destroys something: its label and its icon red.
    #[must_use]
    pub fn destructive(mut self) -> Self {
        self.inner.parts_mut().destructive = true;
        self
    }

    /// The icon at the end of the row.
    #[must_use]
    pub fn trailing_icon(mut self, icon: IconData) -> Self {
        self.inner.parts_mut().trailing_icon = Some(icon);
        self
    }
}

crate::composite::composite_widget!(CupertinoContextMenuAction);

/// The colour of an action's label and icon.
fn action_color(destructive: bool, theme: &Theme) -> Color {
    if destructive {
        CupertinoColors::DESTRUCTIVE_RED.resolve(theme)
    } else {
        CupertinoColors::LABEL.resolve(theme)
    }
}

fn build_action<Msg: Clone + 'static>(p: ActionParts<Msg>) -> Box<dyn Widget<Msg>> {
    let (default_action, destructive) = (p.default_action, p.destructive);
    let label = styled(p.child, false, move |t| {
        let style = body(t)
            .size(ACTION_TEXT_SIZE)
            .weight(FontWeight::Regular)
            .color(action_color(destructive, t));
        if default_action && !destructive {
            style.weight(FontWeight::SemiBold)
        } else {
            style
        }
    });
    let mut children: Vec<Box<dyn Widget<Msg>>> =
        vec![Box::new(crate::Flexible::new(BoxedChild(label)))];
    if let Some(icon) = p.trailing_icon {
        children.push(Box::new(crate::ThemeBuilder::new(move |theme: &Theme| {
            crate::Icon::new(icon)
                .size(ACTION_ICON_SIZE)
                .color(action_color(destructive, theme))
        })));
    }
    Box::new(ActionRow {
        on_pressed: p.on_pressed,
        children,
    })
}

/// The action's row: its label and icon apart, at least 43 tall, across the sheet.
struct ActionRow<Msg> {
    on_pressed: Option<Msg>,
    children: Vec<Box<dyn Widget<Msg>>>,
}

impl<Msg: Clone> Widget<Msg> for ActionRow<Msg> {
    fn style(&self) -> Style {
        Widget::<Msg>::style_themed(self, &Theme::default())
    }

    /// The padding in layout space: a right-to-left frame is mirrored whole, so the physical
    /// sides are swapped first to come back where they are named.
    fn style_themed(&self, theme: &Theme) -> Style {
        let p = ACTION_PADDING;
        let padding = if theme.direction == frus_core::TextDirection::Rtl {
            Insets::new(p.top, p.left, p.bottom, p.right)
        } else {
            p
        };
        Style {
            flex_direction: FlexDirection::Row,
            align: Align::Center,
            justify: Justify::SpaceBetween,
            min_height: Dimension::Length(ACTION_HEIGHT),
            padding,
            ..Style::default()
        }
    }

    fn fill_axes(&self, _theme: &Theme) -> crate::widget::FillAxes {
        crate::widget::FillAxes::WIDTH
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &self.children
    }

    /// The sheet's colour, and a darker grey while it is held.
    fn paint(&self, bounds: Rect, status: Status, theme: &Theme, scene: &mut Scene) {
        let held = self.on_pressed.is_some() && status.interaction == Interaction::Pressed;
        let color = if held { ACTION_PRESSED } else { BACKGROUND };
        scene.draw_rect(
            bounds,
            color.resolve(theme).fade(status.opacity),
            0.0,
            0.0,
            Color::TRANSPARENT,
        );
    }

    fn on_click(&self) -> Option<Msg> {
        self.on_pressed.clone()
    }

    fn focusable(&self) -> bool {
        self.on_pressed.is_some()
    }

    fn semantics(&self) -> Option<frus_core::SemanticsProperties> {
        Some(frus_core::SemanticsProperties::new(frus_core::Role::Button).clickable())
    }

    fn debug_name(&self) -> &'static str {
        "CupertinoContextMenuAction"
    }
}
