//! The application's pages, and who may see them.

use frus::{GoRouter, Model, Routes, StatefulWidget, StatelessWidget, Widget};

use crate::features::camera::pages::camerapage::CameraPage;
use crate::features::conversation::pages::{
    conversationpage::ConversationPage, mediapage::MediaPage,
};
use crate::features::conversations::pages::conversationspage::ConversationsPage;
use crate::features::signin::pages::signinpage::SignInPage;
use crate::models::messenger::Messenger;

#[derive(Routes, Clone, Debug, PartialEq)]
pub enum Route {
    #[route("/")]
    Conversations,
    #[route("/signin")]
    SignIn,
    #[route("/chat/:peer")]
    Conversation { peer: String },
    #[route("/chat/:peer/camera")]
    Camera { peer: String },
    #[route("/chat/:peer/media/:id")]
    Media { peer: String, id: String },
}

pub fn router(model: Model<Messenger>) -> GoRouter {
    GoRouter::new(Route::go_routes(|_, _, route| -> Box<dyn Widget> {
        match route {
            Route::Conversations => Box::new(ConversationsPage.into_widget()),
            Route::SignIn => Box::new(SignInPage.into_widget()),
            Route::Conversation { peer } => Box::new(ConversationPage { peer }.into_widget()),
            Route::Camera { peer } => Box::new(CameraPage { peer }.into_widget()),
            Route::Media { peer, id } => Box::new(MediaPage { peer, id }.into_widget()),
        }
    }))
    .redirect(move |state| {
        let signing_in = state.path() == "/signin";
        match (model.with(Messenger::signed_in), signing_in) {
            (false, false) => Some(Route::SignIn.location()),
            (true, true) => Some(Route::Conversations.location()),
            _ => None,
        }
    })
}
