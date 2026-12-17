// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`PopScope`]: a page that decides whether the system's Back may leave it (milestone 945).

use std::rc::Rc;

use crate::widget::Widget;

/// Decides whether the system's **Back** (Android's button or gesture, the browser's back key)
/// may leave the page it wraps.
///
/// While `can_pop` is `false` and the scope is on screen, Back neither pops the page nor, at
/// the root, leaves the application: it sends the scope's message instead, for the page to
/// ask "Discard your changes?", close something of its own, or go back itself once it is
/// ready. Back still closes an open sheet, dialog or menu first, and a page's mode (a list in
/// multi-select) before the scope is asked. Escape is not Back: it never asks a scope.
///
/// ```
/// use frus_widgets::{text, Callback, PopScope};
///
/// let editing = true;
/// let page: PopScope = PopScope::new(text("A form with unsaved changes"))
///     .can_pop(!editing)
///     .on_pop_invoked(Callback::new(|| { /* ask whether to discard */ }));
/// # let _ = page;
/// ```
///
/// With `can_pop` `true`, the default, the scope changes nothing. A scope that refuses with no
/// message does not take Back: give it one. The innermost scope on screen answers, and of two
/// pages the one on top.
///
/// It is the reference's `PopScope`, for the pop it refuses; the reference also tells it of a
/// pop that went ahead, which frus does not.
pub struct PopScope<Msg = crate::callback::Callback> {
    inner: Box<dyn Widget<Msg>>,
    can_pop: bool,
    on_pop: Option<Rc<dyn Fn() -> Msg>>,
}

impl<Msg> PopScope<Msg> {
    /// A scope around `child` that lets Back go back until [`PopScope::can_pop`] says not.
    pub fn new(child: impl Widget<Msg> + 'static) -> Self {
        Self {
            inner: Box::new(child),
            can_pop: true,
            on_pop: None,
        }
    }

    /// Whether Back may leave the page. `false` keeps it, and sends
    /// [`PopScope::on_pop_invoked`]'s message instead.
    #[must_use]
    pub fn can_pop(mut self, can_pop: bool) -> Self {
        self.can_pop = can_pop;
        self
    }

    /// What a refused Back sends.
    #[must_use]
    pub fn on_pop_invoked(mut self, message: impl Into<Msg>) -> Self
    where
        Msg: Clone + 'static,
    {
        let message = message.into();
        self.on_pop = Some(Rc::new(move || message.clone()));
        self
    }

    /// A scope is not a box: its child's own, unchanged.
    fn restyle(&self, base: frus_layout::Style) -> frus_layout::Style {
        base
    }
}

crate::transparent::forward_transparent!(pop PopScope {
    /// The one thing it does: refuse Back with its message, or pass the question on to the
    /// widget it holds.
    fn pop_scope(&self) -> Option<Msg> {
        if !self.can_pop {
            if let Some(on_pop) = &self.on_pop {
                return Some(on_pop());
            }
        }
        self.inner.pop_scope()
    }
    /// Forwarded: the area's bar is the area's, whatever wraps it.
    fn area_toolbar(
        &self,
        context: crate::ToolbarContext,
    ) -> Option<Option<&dyn crate::widget::Widget<Msg>>> {
        self.inner.area_toolbar(context)
    }
    /// A scope is not a form: the child's answer.
    fn autofill_group(&self) -> bool {
        self.inner.autofill_group()
    }
    /// A scope is not an identity: the child's key, if it has one.
    fn key(&self) -> Option<u64> {
        self.inner.key()
    }
    /// Forwarded, as for every transparent wrapper: a scope is not a place, not a theme, and
    /// not a surface.
    fn positioned(&self) -> Option<crate::positioned::Positioning> {
        self.inner.positioned()
    }
    fn theme_override(
        &self,
        inherited: &crate::theme::Theme,
    ) -> Option<Box<crate::theme::Theme>> {
        self.inner.theme_override(inherited)
    }
    fn media_override(&self, inherited: crate::MediaQuery) -> Option<crate::MediaQuery> {
        self.inner.media_override(inherited)
    }
    fn scaffold_override(&self) -> Option<crate::ScaffoldInfo> {
        self.inner.scaffold_override()
    }
    fn scroll_behavior_override(&self) -> Option<crate::ScrollBehavior> {
        self.inner.scroll_behavior_override()
    }
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{build_ui, button, text, Column, Keyed, Runtime, Theme, Ui};
    use frus_core::Size;

    #[derive(Clone, Debug, PartialEq)]
    enum Msg {
        Refused,
        Inner,
        Dismiss,
    }

    fn laid_out(root: impl Widget<Msg> + 'static) -> Ui<Msg> {
        build_ui(
            &root,
            Size::new(400.0, 300.0),
            &Runtime::default(),
            &Theme::default(),
        )
    }

    #[test]
    fn a_scope_that_may_pop_changes_nothing() {
        let ui = laid_out(PopScope::new(text("page")).on_pop_invoked(Msg::Refused));
        assert_eq!(ui.top_pop_scope(), None);
    }

    #[test]
    fn a_refusing_scope_answers_back_and_not_escape() {
        let ui = laid_out(
            PopScope::new(text("page"))
                .can_pop(false)
                .on_pop_invoked(Msg::Refused),
        );
        assert_eq!(ui.top_pop_scope(), Some(Msg::Refused));
        assert_eq!(
            ui.top_dismiss(),
            None,
            "Escape falls back to the dismissals, which a scope is not among"
        );
    }

    #[test]
    fn a_refusing_scope_with_no_message_does_not_take_back() {
        let ui = laid_out(PopScope::<Msg>::new(text("page")).can_pop(false));
        assert_eq!(ui.top_pop_scope(), None);
    }

    #[test]
    fn the_innermost_scope_answers() {
        let inner = PopScope::new(button("save", Msg::Inner))
            .can_pop(false)
            .on_pop_invoked(Msg::Inner);
        let outer = PopScope::new(Column::new().child(inner))
            .can_pop(false)
            .on_pop_invoked(Msg::Refused);
        assert_eq!(laid_out(outer).top_pop_scope(), Some(Msg::Inner));
    }

    #[test]
    fn a_wrapper_around_a_scope_keeps_it() {
        let scope = PopScope::new(text("page"))
            .can_pop(false)
            .on_pop_invoked(Msg::Refused);
        let ui = laid_out(Keyed::new(7, scope));
        assert_eq!(ui.top_pop_scope(), Some(Msg::Refused));
    }

    #[test]
    fn a_scope_wraps_a_page_with_its_own_back_mode() {
        // A mode the page is in (a list in multi-select) is a dismissal: Back leaves it
        // first, as the shell asks for dismissals before scopes.
        struct Mode;
        impl Widget<Msg> for Mode {
            fn style(&self) -> frus_layout::Style {
                frus_layout::Style {
                    width: frus_layout::Dimension::Length(100.0),
                    height: frus_layout::Dimension::Length(100.0),
                    ..Default::default()
                }
            }
            fn children(&self) -> &[Box<dyn Widget<Msg>>] {
                &[]
            }
            fn on_click(&self) -> Option<Msg> {
                None
            }
            fn paint(
                &self,
                _: frus_core::Rect,
                _: crate::Status,
                _: &crate::Theme,
                _: &mut frus_core::Scene,
            ) {
            }
            fn back_dismiss(&self) -> Option<Msg> {
                Some(Msg::Dismiss)
            }
        }
        let ui = laid_out(
            PopScope::new(Mode)
                .can_pop(false)
                .on_pop_invoked(Msg::Refused),
        );
        assert_eq!(ui.top_dismiss(), Some(Msg::Dismiss));
        assert_eq!(ui.top_pop_scope(), Some(Msg::Refused));
    }
}
