//! The menu: one card per demo, each opening a sub-route.

use frus::{
    AppBar, BuildContext, Callback, Card, Column, Icon, Icons, ListTile, Scaffold,
    SingleChildScrollView, StatelessWidget, Text, Widget,
};

use crate::common::routes::{cancel_location, echo_location, upload_location};

/// The home page: a short word on what the app is, then the three demos.
pub struct HomePage;

impl StatelessWidget for HomePage {
    fn build(&self, cx: &BuildContext) -> Box<dyn Widget> {
        let theme = cx.theme();
        let router = cx.router();

        let intro = Text::new(
            "A small lab for the Dio HTTP client. Every call goes through one configured \
             client — a base address, a bearer token added by an interceptor, and a log \
             interceptor that prints each request to the console.",
        )
        .color(theme.muted);

        let demo = |icon, title: &str, subtitle: &str, location: String| {
            let router = router.clone();
            Card::new().child(
                ListTile::new()
                    .leading(Icon::new(icon).color(theme.primary))
                    .title(title)
                    .subtitle(subtitle)
                    // Room for the subtitle to wrap: on a narrow phone a two-line tile cuts
                    // it short with an ellipsis.
                    .three_line()
                    .trailing(Icon::new(Icons::CHEVRON_RIGHT).color(theme.muted))
                    .on_tap(Callback::new(move || router.push(&location))),
            )
        };

        let content = Column::new()
            .spacing(12.0)
            .child(intro)
            .child(demo(
                Icons::SWAP_HORIZ,
                "Echo a request",
                "A GET with query parameters, decoded into a struct",
                echo_location(),
            ))
            .child(demo(
                Icons::CLOUD_UPLOAD,
                "Upload a file",
                "A multipart FormData POST with send progress",
                upload_location(),
            ))
            .child(demo(
                Icons::TIMER,
                "Cancel a request",
                "A slow request a button calls off with a token",
                cancel_location(),
            ));

        Scaffold::new()
            .background(theme.background)
            .app_bar(AppBar::new().title(Text::new("Dio Lab")))
            .body(
                SingleChildScrollView::new()
                    .padding_each(16.0, 16.0, 32.0, 16.0)
                    .child(content),
            )
            .build()
    }
}
