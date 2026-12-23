// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The Apple-style widgets (milestone 812): a navigation bar with a back chevron, the three
//! buttons in their sizes, switches, spinners, an alert, an action sheet and a tab bar —
//! and the adaptive switch and spinner, which follow the theme's platform. Checkboxes and
//! radio buttons, plain and adaptive (milestone 990). The bar's large title belongs to the
//! page: it goes up under the bar as the page scrolls, and stretches when the page is pulled
//! down (milestone 992). Pulled further, the page asks to be refreshed, and the spinner
//! holds a gap above it while the stand-in reload runs (milestone 993).

use frus_widgets::host;
use frus_widgets::{
    CircularProgressIndicator, CupertinoActionSheet, CupertinoActionSheetAction,
    CupertinoActivityIndicator, CupertinoAlertDialog, CupertinoButton, CupertinoButtonSize,
    CupertinoCheckbox, CupertinoDialogAction, CupertinoRadio, CupertinoSliverNavigationBar,
    CupertinoSliverRefreshControl, CupertinoSwitch, CupertinoTabBar, CupertinoTabBarItem,
    CustomScrollView, Radio, SliverToBoxAdapter, Text,
};
use std::time::Duration;

use crate::prelude::*;

/// How long the stand-in reload behind the page's pull to refresh takes.
const RELOAD: Duration = Duration::from_millis(1500);

/// The screen.
pub(crate) struct CupertinoPage;

/// What the screen keeps.
pub(crate) struct CupertinoState {
    wifi: bool,
    bluetooth: bool,
    adaptive: bool,
    milk: bool,
    sugar: Option<bool>,
    size: usize,
    adaptive_check: bool,
    alert: bool,
    sheet: bool,
    tab: usize,
    said: String,
    /// Is the page reloading? The refresh control keeps its gap for as long as it is.
    reloading: bool,
}

impl StatefulWidget for CupertinoPage {
    type State = CupertinoState;

    fn create_state(&self) -> CupertinoState {
        CupertinoState {
            wifi: true,
            bluetooth: false,
            adaptive: true,
            milk: true,
            sugar: None,
            size: 1,
            adaptive_check: false,
            alert: false,
            sheet: false,
            tab: 0,
            said: "Press a button.".into(),
            reloading: false,
        }
    }
}

/// A section's heading.
fn heading(label: &str, theme: &Theme) -> Text {
    // A heading a reader can jump to, one level under the screen's title (milestone 848).
    text(label).size(13.0).color(theme.muted).heading_level(2)
}

impl State for CupertinoState {
    type Widget = CupertinoPage;

    fn build(&self, cx: &StateContext<Self>) -> Box<dyn Widget> {
        let theme = cx.theme().clone();
        let said = |what: &'static str| cx.callback(move |s| s.said = what.into());

        let buttons = Flex::column()
            .gap(8.0)
            .child(heading("BUTTONS", &theme))
            .child(
                Flex::row()
                    .gap(8.0)
                    .child(CupertinoButton::new("Plain").on_press(said("Plain")))
                    .child(
                        CupertinoButton::new("Tinted")
                            .tinted()
                            .on_press(said("Tinted")),
                    )
                    .child(
                        CupertinoButton::new("Filled")
                            .filled()
                            .on_press(said("Filled")),
                    ),
            )
            .child(
                Flex::row()
                    .gap(8.0)
                    .child(
                        CupertinoButton::new("Small")
                            .filled()
                            .size(CupertinoButtonSize::Small)
                            .on_press(said("Small")),
                    )
                    .child(
                        CupertinoButton::new("Medium")
                            .filled()
                            .size(CupertinoButtonSize::Medium)
                            .on_press(said("Medium")),
                    )
                    .child(CupertinoButton::new("Disabled").filled()),
            )
            .child(text(self.said.clone()).size(13.0).color(theme.on_surface));

        let switches = Flex::column()
            .gap(8.0)
            .child(heading("SWITCHES", &theme))
            .child(
                Flex::row()
                    .gap(12.0)
                    .child(text("Wi-Fi").size(17.0).color(theme.on_surface))
                    .child(
                        CupertinoSwitch::new(self.wifi)
                            .on_toggle(cx.handler(|s, on: bool| s.wifi = on)),
                    ),
            )
            .child(
                Flex::row()
                    .gap(12.0)
                    .child(text("Bluetooth").size(17.0).color(theme.on_surface))
                    .child(
                        CupertinoSwitch::new(self.bluetooth)
                            .on_toggle(cx.handler(|s, on: bool| s.bluetooth = on)),
                    ),
            )
            .child(
                Flex::row()
                    .gap(12.0)
                    .child(text("Disabled").size(17.0).color(theme.muted))
                    .child(CupertinoSwitch::new(true).enabled(false)),
            )
            .child(
                Flex::row()
                    .gap(12.0)
                    .child(
                        text(format!("Adaptive ({})", theme.platform.name()))
                            .size(17.0)
                            .color(theme.on_surface),
                    )
                    .child(
                        Switch::adaptive(self.adaptive)
                            .on_toggle(cx.handler(|s, on: bool| s.adaptive = on)),
                    ),
            );

        let row = |label: String, control: Box<dyn Widget>| {
            Flex::row()
                .gap(12.0)
                .align(Align::Center)
                .child(text(label).size(17.0).color(theme.on_surface))
                .child(control)
        };
        let sizes = ["Small", "Medium", "Large"];
        let mut radios = Flex::row().gap(16.0).align(Align::Center);
        for (i, name) in sizes.into_iter().enumerate() {
            radios = radios
                .child(
                    CupertinoRadio::new(self.size == i)
                        .semantic_label(name)
                        .on_select(cx.callback(move |s| s.size = i)),
                )
                .child(text(name).size(15.0).color(theme.on_surface));
        }
        let toggles = Flex::column()
            .gap(8.0)
            .child(heading("CHECKBOXES AND RADIOS", &theme))
            .child(row(
                "Milk".into(),
                Box::new(
                    CupertinoCheckbox::new(self.milk)
                        .semantic_label("Milk")
                        .on_toggle(cx.handler(|s, on: bool| s.milk = on)),
                ),
            ))
            .child(row(
                "Sugar (three answers)".into(),
                Box::new(
                    CupertinoCheckbox::maybe(self.sugar)
                        .semantic_label("Sugar")
                        .on_change(cx.handler(|s, v: Option<bool>| s.sugar = v)),
                ),
            ))
            .child(row(
                "Disabled".into(),
                Box::new(CupertinoCheckbox::<Callback>::new(true).enabled(false)),
            ))
            .child(radios)
            .child(row(
                "Checkmark style".into(),
                Box::new(
                    CupertinoRadio::new(true)
                        .checkmark_style(true)
                        .on_select(cx.callback(|_| {})),
                ),
            ))
            .child(row(
                format!("Adaptive ({})", theme.platform.name()),
                Box::new(
                    Checkbox::adaptive(self.adaptive_check)
                        .on_toggle(cx.handler(|s, on: bool| s.adaptive_check = on)),
                ),
            ))
            .child(row(
                format!("Adaptive radio ({})", theme.platform.name()),
                Box::new(
                    Radio::adaptive(self.adaptive_check)
                        .on_select(cx.callback(|s| s.adaptive_check = !s.adaptive_check)),
                ),
            ));

        let spinners = Flex::column()
            .gap(8.0)
            .child(heading("ACTIVITY INDICATORS", &theme))
            .child(
                Flex::row()
                    .gap(24.0)
                    .child(CupertinoActivityIndicator::new())
                    .child(CupertinoActivityIndicator::new().radius(20.0))
                    .child(CupertinoActivityIndicator::new().animating(false))
                    .child(CupertinoActivityIndicator::partially_revealed(0.5))
                    .child(CircularProgressIndicator::adaptive(None)),
            );

        let dialogs = Flex::column()
            .gap(8.0)
            .child(heading("ALERT AND ACTION SHEET", &theme))
            .child(
                Flex::row()
                    .gap(8.0)
                    .child(
                        CupertinoButton::new("Show alert")
                            .tinted()
                            .on_press(cx.callback(|s| s.alert = true)),
                    )
                    .child(
                        CupertinoButton::new("Show action sheet")
                            .tinted()
                            .on_press(cx.callback(|s| s.sheet = true)),
                    ),
            );

        let router = cx.router();
        let handle = cx.handle();
        let refresh = CupertinoSliverRefreshControl::new()
            .on_refresh(Callback::new(move || {
                let done = handle.clone();
                handle.set_state(|s| s.reloading = true);
                host::after(RELOAD, move || {
                    done.set_state(|s| {
                        s.reloading = false;
                        s.said = "Refreshed.".into();
                    })
                });
            }))
            .refreshing(self.reloading);
        // Bouncing on every platform, so that the page can be pulled past its top to stretch
        // the bar and refresh, as it is on an Apple one.
        let content = CustomScrollView::new()
            .physics(ScrollPhysics::BOUNCING)
            .flex(1.0)
            .sliver(
                CupertinoSliverNavigationBar::new("Apple-style")
                    .back(Callback::new(move || {
                        router.pop();
                    }))
                    .previous_page_title("Tasks")
                    .trailing(
                        CupertinoButton::new("Edit")
                            .padding(Default::default())
                            .on_press(said("Edit")),
                    )
                    .stretch(true),
            )
            .sliver(refresh)
            .sliver(SliverToBoxAdapter::new(
                Flex::column()
                    .gap(24.0)
                    .padding(16.0)
                    .child(buttons)
                    .child(switches)
                    .child(spinners)
                    .child(dialogs)
                    .child(toggles),
            ));

        let page = Flex::column().flex(1.0).child(content).child(
            CupertinoTabBar::new(self.tab, cx.handler(|s, i: usize| s.tab = i))
                .item(CupertinoTabBarItem::new(Icons::HOME, "Home"))
                .item(CupertinoTabBarItem::new(Icons::SEARCH, "Search"))
                .item(CupertinoTabBarItem::new(Icons::SETTINGS, "Settings")),
        );

        let sheet = CupertinoActionSheet::new(self.sheet)
            .title("Share this photo")
            .message("Choose where to send it.")
            .action(CupertinoActionSheetAction::new(
                "Copy link",
                cx.callback(|s| {
                    s.sheet = false;
                    s.said = "Copied the link".into();
                }),
            ))
            .action(
                CupertinoActionSheetAction::new(
                    "Delete",
                    cx.callback(|s| {
                        s.sheet = false;
                        s.said = "Deleted".into();
                    }),
                )
                .destructive(),
            )
            .cancel(
                CupertinoActionSheetAction::new("Cancel", cx.callback(|s| s.sheet = false))
                    .default_action(),
            )
            .on_dismiss(cx.callback(|s| s.sheet = false))
            .body(page);

        let alert = CupertinoAlertDialog::new(self.alert)
            .title("Delete this photo?")
            .content("It will be removed from all your devices.")
            .action(
                CupertinoDialogAction::new("Cancel", cx.callback(|s| s.alert = false))
                    .default_action(),
            )
            .action(
                CupertinoDialogAction::new(
                    "Delete",
                    cx.callback(|s| {
                        s.alert = false;
                        s.said = "Deleted".into();
                    }),
                )
                .destructive(),
            )
            .body(sheet);

        Box::new(
            Container::new()
                .color(theme.background)
                .flex(1.0)
                .child(alert),
        )
    }
}
