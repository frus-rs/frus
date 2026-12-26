//! `MediaQuery::display_features` and `DisplayFeatureSubScreen` — what splits a foldable's
//! screen: its hinge, its fold, and the cut-outs.
//!
//! On a foldable opened flat, a fold is a line nothing needs to avoid. Half opened, like a
//! laptop or a book, the fold splits the screen in two, and so does a hinge, always. Dialogs
//! and sheets then open in one half, never across the fold, and a `TwoPane` puts one pane on
//! each side. Try it on a foldable, or on a foldable emulator, changing the posture.

use frus::{
    component, AlertDialog, Align, Button, Color, Column, Container, DisplayFeatureState,
    DisplayFeatureType, LayoutBuilder, MediaQuery, SizeClass, SizedBox, Text, TwoPane, Variant,
    Widget,
};

use crate::common::shared::{section, sections};

pub fn example() -> Box<dyn Widget> {
    // A dialog is built around what it opens over: here, the whole page.
    Box::new(component(|cx| {
        let open = cx.use_state(|| false);
        let (show, close, dismiss) = (open.clone(), open.clone(), open.clone());
        let page = sections(vec![
            // Read when laid out, so that a new posture shows at once.
            Box::new(section(
                "What splits the screen",
                LayoutBuilder::new(|_| features()),
            )),
            Box::new(section(
                "A dialog opens in one half",
                Button::new("Open a dialog").on_press(move || show.set(true)),
            )),
            Box::new(section("TwoPane splits on the hinge", panes())),
        ]);
        Box::new(
            AlertDialog::new(open.get())
                .title("One half of the screen")
                .content("On a split screen this dialog stays clear of the fold.")
                .action(
                    Button::new("Close")
                        .variant(Variant::Text)
                        .on_press(move || close.set(false)),
                )
                .on_dismiss(move || dismiss.set(false))
                .body(page),
        )
    }))
}

/// The features the platform reports, one line each.
fn features() -> Column {
    let media = MediaQuery::of();
    let mut lines = Column::new()
        .spacing(4.0)
        .cross_axis_alignment(Align::Start);
    if media.display_features.is_empty() {
        lines = lines.child(Text::new("None: this screen is in one piece.").wrap());
    }
    for feature in &media.display_features {
        let kind = match feature.kind {
            DisplayFeatureType::Fold => "Fold",
            DisplayFeatureType::Hinge => "Hinge",
            DisplayFeatureType::Cutout => "Cut-out",
            DisplayFeatureType::Unknown => "Feature",
        };
        let posture = match feature.state {
            DisplayFeatureState::PostureFlat => ", flat",
            DisplayFeatureState::PostureHalfOpened => ", half opened",
            DisplayFeatureState::Unknown => "",
        };
        let b = feature.bounds;
        lines = lines.child(
            Text::new(format!(
                "{kind} at ({:.0}, {:.0}), {:.0} × {:.0}{posture}{}",
                b.x,
                b.y,
                b.width,
                b.height,
                if feature.obstructs() {
                    ": splits the screen"
                } else {
                    ""
                }
            ))
            .wrap(),
        );
    }
    lines
}

/// A list and its detail: side by side across a hinge, or one above the other across a fold
/// half opened, whatever the size class.
fn panes() -> impl Widget {
    let pane = |label: &str, color: &str| {
        Container::new()
            .padding(12.0)
            .color(Color::hex(color))
            .child(Text::new(label.to_string()).color(Color::hex("#0F172A")))
    };
    SizedBox::new(
        TwoPane::new(SizeClass::Compact)
            .list(pane("The list", "#E0E7FF"))
            .detail(pane("The detail", "#DCFCE7")),
    )
    .height(240.0)
}
