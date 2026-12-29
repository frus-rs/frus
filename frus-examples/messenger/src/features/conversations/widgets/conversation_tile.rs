use frus::{
    Align, Badge, BuildContext, CircleAvatar, Column, ListTile, Routes as _, StatelessWidget, Text,
    Widget,
};

use crate::common::clock;
use crate::common::routers::Route;
use crate::models::message::{Conversation, Delivery};

/// The height the list gives each.
pub const HEIGHT: f32 = 72.0;

/// One person: their name, the last thing said, when, and how much is unread.
pub struct ConversationTile {
    pub conversation: Conversation,
}

impl StatelessWidget for ConversationTile {
    fn build(&self, cx: &BuildContext) -> Box<dyn Widget> {
        let theme = cx.theme();
        let Conversation {
            person,
            last,
            unread,
            typing,
        } = &self.conversation;
        let (line, color) = match last {
            _ if *typing => ("writing…".to_owned(), theme.primary),
            Some(m) if m.delivery == Delivery::Failed => ("Not sent".to_owned(), theme.error),
            Some(m) if m.outgoing => (format!("You: {}", m.summary()), theme.muted),
            Some(m) => (m.summary(), theme.muted),
            None => ("No messages yet".to_owned(), theme.muted),
        };
        let mut when = Column::new()
            .spacing(4.0)
            .cross_axis_alignment(Align::End)
            .child(
                Text::new(
                    last.as_ref()
                        .map(|m| clock::short(m.at))
                        .unwrap_or_default(),
                )
                .size(12.0)
                .color(theme.muted),
            );
        if *unread > 0 {
            when = when.child(Badge::count(*unread as u32).background_color(theme.primary));
        }
        let (router, peer) = (cx.router(), person.id.clone());
        Box::new(
            ListTile::new()
                .leading(CircleAvatar::initials(person.name.as_str()))
                .title(person.name.as_str())
                .subtitle_child(
                    Text::new(line)
                        .size(14.0)
                        .color(color)
                        .max_lines(1)
                        .ellipsis(),
                )
                .trailing(when)
                .min_height(HEIGHT)
                .on_tap(move || {
                    let peer = peer.clone();
                    router.go(Route::Conversation { peer }.location());
                }),
        )
    }
}
