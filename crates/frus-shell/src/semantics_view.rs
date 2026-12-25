// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **The semantics view** (milestone 1007): the frame as a screen reader reads it, over the
//! application.
//!
//! Each node of the accessibility tree is a white box outlined in a colour of its own, with
//! what a screen reader says of it written in the middle: its label, then what it is
//! (`button`, `checked`, `textfield`, `scrollable`…). A node's outline is thicker the higher
//! it sits in the tree, so the nesting reads at a glance. A widget with nothing to say leaves
//! no box: what a screen reader misses is what the view misses.
//!
//! It is the reference's semantics debugger, drawn by the shell over the frame rather than by
//! a widget around the application, so that it shows the very tree the platform is given.

use frus_widgets::{
    Color, Rect, Role, Scene, SemanticsProperties, TextAlign, TextBlock, TextStyle, Toggled,
    WidgetId,
};

/// The size of the words in a box, in logical pixels: the reference's.
const LABEL_SIZE: f32 = 10.0;

/// Paints the semantics view into `over`, a scene already holding the frame, for nodes in
/// logical pixels on a frame drawn at `scale`. `parents` gives each node's parent, as
/// [`Ui::semantics_parents`](frus_widgets::Ui::semantics_parents) does.
pub(crate) fn paint(
    over: &mut Scene,
    nodes: &[(WidgetId, Rect, SemanticsProperties)],
    parents: &[Option<usize>],
    scale: f32,
) {
    let levels = levels(parents);
    let ranks = ranks(parents, &levels);
    let places = places(parents);
    let style = TextStyle::new(LABEL_SIZE * scale).resolved();
    over.set_clip(Rect::UNBOUNDED);
    over.set_owner(0);
    for (i, (_, rect, props)) in nodes.iter().enumerate() {
        let rect = Rect::new(
            rect.x * scale,
            rect.y * scale,
            rect.width * scale,
            rect.height * scale,
        );
        if rect.width <= 0.0 || rect.height <= 0.0 {
            continue;
        }
        let rank = ranks.get(i).copied().unwrap_or(1) as f32;
        let colour = colour_for(
            places.get(i).copied().unwrap_or(0),
            levels.get(i).copied().unwrap_or(0),
        );
        let message = message(props);
        // A layer each: within a scene the text is drawn after the shapes, and a parent's
        // words would show through its children's boxes.
        over.layer(1.0, |node| {
            let inset = rank * scale;
            let inner = Rect::new(
                rect.x + inset,
                rect.y + inset,
                rect.width - inset * 2.0,
                rect.height - inset * 2.0,
            );
            if inner.width <= 0.0 || inner.height <= 0.0 {
                node.draw_rect(rect, colour, 0.0, 0.0, Color::TRANSPARENT);
            } else {
                node.draw_rect(rect, Color::WHITE, 0.0, 0.0, Color::TRANSPARENT);
                node.draw_rect(inner, Color::TRANSPARENT, 0.0, rank * 2.0 * scale, colour);
            }
            if message.is_empty() {
                return;
            }
            node.set_clip(rect);
            let height =
                frus_text::measure_wrapped_resolved(&message, &style, Some(rect.width)).height;
            node.text_block(
                frus_widgets::Point::new(rect.x, rect.y + ((rect.height - height) / 2.0).max(0.0)),
                message,
                &style,
                Color::BLACK,
                TextBlock {
                    width: Some(rect.width),
                    soft_wrap: true,
                    align: TextAlign::Center,
                },
            );
        });
    }
}

/// What the view writes in a node's box: its label, then what it is, as the reference's
/// debugger words it. Empty for a node with nothing to say.
pub(crate) fn message(props: &SemanticsProperties) -> String {
    let mut notes: Vec<&str> = Vec::new();
    let mut wants_tap = false;
    match props.toggled {
        Toggled::None => {}
        Toggled::True => notes.push("checked"),
        Toggled::False => notes.push("unchecked"),
        Toggled::Mixed => notes.push("mixed"),
    }
    if props.toggled != Toggled::None {
        wants_tap = true;
    }
    if props.role == Role::TextInput {
        notes.push("textfield");
        wants_tap = true;
    }
    if props.clickable && !props.disabled {
        if !wants_tap {
            notes.push("button");
        }
    } else if wants_tap || (props.clickable && props.disabled) {
        notes.push("disabled");
    }
    if props
        .scroll
        .is_some_and(|scroll| scroll.max.0 > 0.0 || scroll.max.1 > 0.0)
    {
        notes.push("scrollable");
    }
    if props.range.is_some() && !props.disabled {
        notes.push("adjustable");
    }
    let label = props.label.as_deref().unwrap_or("").trim();
    match (label.is_empty(), notes.is_empty()) {
        (true, _) => notes.join("; "),
        (false, true) => label.to_string(),
        (false, false) => format!("{label} ({})", notes.join("; ")),
    }
}

/// How deep each node sits: `0` for a node with no parent.
fn levels(parents: &[Option<usize>]) -> Vec<usize> {
    let mut levels = vec![0; parents.len()];
    for i in 0..parents.len() {
        // A parent comes before its children: its level is known already.
        levels[i] = match parents[i] {
            Some(p) if p < i => levels[p] + 1,
            _ => 0,
        };
    }
    levels
}

/// Each node's rank, as the reference's debugger counts it: the deepest branch under the
/// tree's top for a top node, one less for each level down. The outline is twice as thick.
fn ranks(parents: &[Option<usize>], levels: &[usize]) -> Vec<usize> {
    // The depth of the tree each top node heads, ones counted: a node alone is 1.
    let mut depth = vec![1usize; parents.len()];
    for i in (0..parents.len()).rev() {
        if let Some(p) = parents[i].filter(|p| *p < i) {
            depth[p] = depth[p].max(depth[i] + 1);
        }
    }
    let mut top = vec![0usize; parents.len()];
    for i in 0..parents.len() {
        top[i] = match parents[i] {
            Some(p) if p < i => top[p],
            _ => i,
        };
    }
    (0..parents.len())
        .map(|i| depth[top[i]].saturating_sub(levels[i]).max(1))
        .collect()
}

/// Each node's place among its parent's children, from `0`.
fn places(parents: &[Option<usize>]) -> Vec<usize> {
    let mut counts = std::collections::HashMap::<Option<usize>, usize>::new();
    parents
        .iter()
        .map(|parent| {
            let count = counts.entry(*parent).or_insert(0);
            let place = *count;
            *count += 1;
            place
        })
        .collect()
}

/// A node's outline colour: a hue of its own, picked from its place and level so that it
/// stays the same from frame to frame, fully saturated and light.
fn colour_for(place: usize, level: usize) -> Color {
    // A small mixing hash: the same node gets the same colour on every run.
    let mut seed = (level as u64)
        .wrapping_mul(10_000)
        .wrapping_add(place as u64);
    seed ^= seed >> 33;
    seed = seed.wrapping_mul(0xff51_afd7_ed55_8ccd);
    seed ^= seed >> 33;
    let hue = (seed % 3600) as f32 / 10.0;
    hsl(hue, 1.0, 0.7)
}

/// The colour of a hue in degrees, a saturation and a lightness.
fn hsl(hue: f32, saturation: f32, lightness: f32) -> Color {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let h = hue / 60.0;
    let x = chroma * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let m = lightness - chroma / 2.0;
    Color::rgb(r + m, g + m, b + m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use frus_widgets::{Primitive, SemanticsScroll};

    #[test]
    fn a_node_says_its_label_then_what_it_is() {
        let button = SemanticsProperties::new(Role::Button).label("Save");
        let mut button = button;
        button.clickable = true;
        assert_eq!(message(&button), "Save (button)");

        let mut check = SemanticsProperties::new(Role::CheckBox).label("Wi-Fi");
        check.toggled = Toggled::True;
        check.clickable = true;
        assert_eq!(message(&check), "Wi-Fi (checked)");

        let mut off = SemanticsProperties::new(Role::Switch);
        off.toggled = Toggled::False;
        assert_eq!(message(&off), "unchecked; disabled");

        let field = SemanticsProperties::new(Role::TextInput).label("Name");
        assert_eq!(message(&field), "Name (textfield; disabled)");

        let mut list = SemanticsProperties::new(Role::ScrollView);
        list.scroll = Some(SemanticsScroll {
            offset: (0.0, 0.0),
            max: (0.0, 400.0),
        });
        assert_eq!(message(&list), "scrollable");

        let mut slider = SemanticsProperties::new(Role::Slider).label("Volume");
        slider.range = Some((0.0, 1.0, 0.5));
        assert_eq!(message(&slider), "Volume (adjustable)");

        assert_eq!(
            message(&SemanticsProperties::new(Role::Label).label("Hi")),
            "Hi"
        );
        assert_eq!(message(&SemanticsProperties::new(Role::Group)), "");
    }

    #[test]
    fn the_outline_thins_down_the_tree() {
        // 0 ─ 1 ─ 2
        //   └ 3
        // 4 (another top node, alone)
        let parents = [None, Some(0), Some(1), Some(0), None];
        let levels = levels(&parents);
        assert_eq!(levels, [0, 1, 2, 1, 0]);
        assert_eq!(ranks(&parents, &levels), [3, 2, 1, 2, 1]);
        assert_eq!(places(&parents), [0, 0, 0, 1, 1]);
        // The same node, the same colour.
        assert_eq!(colour_for(1, 2), colour_for(1, 2));
    }

    #[test]
    fn each_node_is_a_layer_of_its_box_and_its_words() {
        let mut button = SemanticsProperties::new(Role::Button).label("Save");
        button.clickable = true;
        let nodes = [
            (
                WidgetId::from_u64(1),
                Rect::new(0.0, 0.0, 200.0, 100.0),
                SemanticsProperties::new(Role::Group),
            ),
            (
                WidgetId::from_u64(2),
                Rect::new(20.0, 20.0, 80.0, 30.0),
                button,
            ),
            // Nothing on screen: no box.
            (
                WidgetId::from_u64(3),
                Rect::new(0.0, 0.0, 0.0, 0.0),
                SemanticsProperties::new(Role::Label).label("hidden"),
            ),
        ];
        let mut over = Scene::new();
        paint(&mut over, &nodes, &[None, Some(0), Some(0)], 2.0);
        let layers: Vec<&Vec<Primitive>> = over
            .primitives()
            .iter()
            .filter_map(|p| match p {
                Primitive::Layer { primitives, .. } => Some(primitives),
                _ => None,
            })
            .collect();
        assert_eq!(layers.len(), 2);
        // The group: a white box and its outline, no words.
        assert!(!layers[0]
            .iter()
            .any(|p| matches!(p, Primitive::Text { .. })));
        // The button: its words, in physical pixels, inside its box.
        let words = layers[1]
            .iter()
            .find_map(|p| match p {
                Primitive::Text { text, position, .. } => Some((text.clone(), *position)),
                _ => None,
            })
            .unwrap();
        assert_eq!(words.0, "Save (button)");
        assert!(words.1.x >= 40.0 && words.1.y >= 40.0 && words.1.y < 100.0);
    }
}
