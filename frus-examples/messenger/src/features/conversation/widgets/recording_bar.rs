use std::time::Duration;

use frus::{
    Align, AudioRecorder, BuildContext, Callback, Container, Expanded, Icon, IconButton, Icons,
    LinearProgressIndicator, Row, StatelessWidget, Text, Widget,
};

use crate::models::message::length;

/// Takes the composer's place while a voice message is recorded.
pub struct RecordingBar {
    pub recorder: AudioRecorder,
    pub on_cancel: Callback,
    pub on_send: Callback,
}

impl StatelessWidget for RecordingBar {
    fn build(&self, cx: &BuildContext) -> Box<dyn Widget> {
        let theme = cx.theme();
        // The time and the level: looked at a few times a second, by this bar alone.
        let seen = cx.use_state(|| (0u32, None::<f32>));
        let (recorder, shown) = (self.recorder.clone(), seen.clone());
        cx.use_interval(Duration::from_millis(120), move || {
            let elapsed = recorder.elapsed().as_secs() as u32;
            shown.set((elapsed, recorder.amplitude()));
        });
        let (elapsed, level) = seen.get();
        let mut row = Row::new()
            .spacing(10.0)
            .cross_axis_alignment(Align::Center)
            .child(
                IconButton::new(Icons::DELETE)
                    .label("Discard the recording")
                    .on_press(self.on_cancel.clone()),
            )
            .child(
                Icon::new(Icons::FIBER_MANUAL_RECORD)
                    .size(16.0)
                    .color(theme.error),
            )
            .child(Text::new(length(elapsed)));
        // Not every platform measures the level.
        row = row.child(Expanded::new(match level {
            Some(level) => Row::new().child(Expanded::new(
                LinearProgressIndicator::new(level.clamp(0.0, 1.0)).semantics_label("Level"),
            )),
            None => Row::new().child(Text::new("Recording…").color(theme.muted)),
        }));
        Box::new(
            Container::new().padding(8.0).child(
                row.child(
                    IconButton::new(Icons::SEND)
                        .label("Send the recording")
                        .icon_color(theme.primary)
                        .on_press(self.on_send.clone()),
                ),
            ),
        )
    }
}
