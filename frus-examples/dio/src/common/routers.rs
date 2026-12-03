use frus::{GoRoute, GoRouter, StatefulWidget, StatelessWidget};

use crate::common::routes::{CANCEL, ECHO, HOME, UPLOAD};
use crate::features::cancel::pages::cancelpage::CancelPage;
use crate::features::echo::pages::echopage::EchoPage;
use crate::features::home::pages::homepage::HomePage;
use crate::features::upload::pages::uploadpage::UploadPage;

/// Every page of the app, by address.
///
/// On the desktop, a location given on the command line opens the app there:
/// `frus run -- /upload`. (On the Web the address bar does the same.)
pub fn router() -> GoRouter {
    let start = std::env::args()
        .nth(1)
        .filter(|location| location.starts_with('/'))
        .unwrap_or_else(|| HOME.to_string());

    GoRouter::new(vec![GoRoute::new(HOME, |_, _| HomePage.into_widget())
        .routes(vec![
            GoRoute::new(ECHO, |_, _| EchoPage.into_widget()),
            GoRoute::new(UPLOAD, |_, _| UploadPage.into_widget()),
            GoRoute::new(CANCEL, |_, _| CancelPage.into_widget()),
        ])])
    .initial_location(start)
}
