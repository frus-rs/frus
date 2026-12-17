// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`Flow`]: children moved, scaled, turned and faded by a function the application writes,
//! **at paint time** (milestone 925) — a fan of buttons opening out of a corner, cards
//! spreading, a menu unfolding, where the movement changes every frame and nothing around it
//! should be laid out again for it.

use std::cell::RefCell;
use std::rc::Rc;

use frus_core::{Alignment, Point, Rect, Scene, Size};
use frus_layout::Style;

use crate::customlayout::{ChildConstraints, ChildLayout};
use crate::interaction::Status;
use crate::lazy::Lazy;
use crate::theme::Theme;
use crate::widget::Widget;

/// **Where and how a [`Flow`]'s child is painted**: moved by `(dx, dy)` from the flow's top
/// left, scaled and turned about its `pivot` (its top left by default, as the reference's
/// matrix is), and faded to `opacity`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlowTransform {
    /// Across, from the flow's left edge.
    pub dx: f32,
    /// Down, from the flow's top edge.
    pub dy: f32,
    /// The scale, `1.0` for none.
    pub scale: f32,
    /// The turn, in radians, clockwise.
    pub rotation: f32,
    /// What the scale and the turn are about, in the child's own box.
    pub pivot: Alignment,
    /// The opacity, `1.0` for opaque.
    pub opacity: f32,
}

impl FlowTransform {
    /// The child at the flow's top left, as it is.
    pub const IDENTITY: Self = Self {
        dx: 0.0,
        dy: 0.0,
        scale: 1.0,
        rotation: 0.0,
        pivot: Alignment::TOP_LEFT,
        opacity: 1.0,
    };

    /// The child with its top left at `(dx, dy)` from the flow's.
    pub const fn translate(dx: f32, dy: f32) -> Self {
        Self {
            dx,
            dy,
            ..Self::IDENTITY
        }
    }

    /// The same, scaled by `scale` about the pivot.
    #[must_use]
    pub const fn scaled(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    /// The same, turned by `radians` clockwise about the pivot.
    #[must_use]
    pub const fn rotated(mut self, radians: f32) -> Self {
        self.rotation = radians;
        self
    }

    /// The same, scaled and turned about `pivot` in the child's box.
    #[must_use]
    pub const fn about(mut self, pivot: Alignment) -> Self {
        self.pivot = pivot;
        self
    }

    /// The same, at `opacity`.
    #[must_use]
    pub const fn faded(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }
}

impl Default for FlowTransform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

/// **What a [`Flow`]'s function is handed**: the flow's size, each child's, and the means to
/// paint them.
pub struct FlowContext<'a> {
    size: Size,
    sizes: &'a [Size],
    painted: Vec<Option<FlowTransform>>,
}

impl FlowContext<'_> {
    /// The flow's own size.
    pub fn size(&self) -> Size {
        self.size
    }

    /// How many children the flow has.
    pub fn child_count(&self) -> usize {
        self.sizes.len()
    }

    /// The size child `index` was laid out at, or `None` past the last child.
    pub fn child_size(&self, index: usize) -> Option<Size> {
        self.sizes.get(index).copied()
    }

    /// Paints child `index` as `transform` says. A child never painted is not shown and
    /// takes no presses; one painted twice keeps the second. An index past the last child
    /// is ignored.
    pub fn paint_child(&mut self, index: usize, transform: FlowTransform) {
        if let Some(slot) = self.painted.get_mut(index) {
            *slot = Some(transform);
        }
    }
}

/// The function that paints a [`Flow`]'s children.
type PaintFn = dyn Fn(&mut FlowContext<'_>);
/// The constraints a [`Flow`] lays a child out under, from its index and the flow's size.
type ConstraintsFn = dyn Fn(usize, Size) -> ChildConstraints;

/// What a [`Flow`] was told, until it is laid out.
struct FlowParts<Msg> {
    paint: Rc<PaintFn>,
    constraints: Option<Rc<ConstraintsFn>>,
    children: Vec<Box<dyn Widget<Msg>>>,
    width: Option<f32>,
    height: Option<f32>,
    clip: bool,
}

/// **Children placed, scaled, turned and faded by a function, at paint time.**
///
/// Each child is laid out once — at most the flow's size, unless
/// [`child_constraints`](Self::child_constraints) says otherwise — and the function is then
/// handed the sizes and decides where each is painted ([`FlowContext::paint_child`]). Moving
/// a child is a paint, not a layout: a flow whose function reads an animated value moves its
/// children every frame without laying anything out again, which is what it is for.
///
/// ```
/// use frus_widgets::{Container, Flow, FlowTransform};
///
/// // Four buttons fanned out from the top left, `open` of the way (0 to 1).
/// let open = 0.5;
/// let _fan: Flow<()> = Flow::new(move |flow| {
///     for i in 0..flow.child_count() {
///         let step = 64.0 * i as f32 * open;
///         flow.paint_child(i, FlowTransform::translate(step, 0.0));
///     }
/// })
/// .children((0..4).map(|_| Container::<()>::new().width(56.0).height(56.0)));
/// ```
///
/// Like the reference's, its size does not depend on its children: it takes the room it is
/// given, or the size set with [`width`](Self::width) and [`height`](Self::height). What is
/// painted past its edges is cut off unless [`clip`](Self::clip) says otherwise. A child is
/// pressed where it is painted.
///
/// Children are painted **in their order**, the first underneath, whatever order the
/// function paints them in: to bring one to the top, give it last.
pub struct Flow<Msg = crate::callback::Callback> {
    inner: Lazy<FlowParts<Msg>, Msg>,
}

impl<Msg: Clone + 'static> Flow<Msg> {
    /// A flow whose children are painted by `paint`, with no children yet.
    pub fn new(paint: impl Fn(&mut FlowContext<'_>) + 'static) -> Self {
        Self {
            inner: Lazy::new(
                FlowParts {
                    paint: Rc::new(paint),
                    constraints: None,
                    children: Vec::new(),
                    width: None,
                    height: None,
                    clip: true,
                },
                build_flow,
            ),
        }
    }

    /// Adds a child, after the ones before it — and painted over them.
    #[must_use]
    pub fn child(mut self, child: impl Widget<Msg> + 'static) -> Self {
        self.inner.parts_mut().children.push(Box::new(child));
        self
    }

    /// Adds children, in order.
    #[must_use]
    pub fn children<W: Widget<Msg> + 'static>(
        mut self,
        children: impl IntoIterator<Item = W>,
    ) -> Self {
        self.inner.parts_mut().children.extend(
            children
                .into_iter()
                .map(|c| Box::new(c) as Box<dyn Widget<Msg>>),
        );
        self
    }

    /// The constraints child `index` is laid out under, from its index and the flow's size:
    /// at most the flow's size unless this says otherwise.
    #[must_use]
    pub fn child_constraints(
        mut self,
        constraints: impl Fn(usize, Size) -> ChildConstraints + 'static,
    ) -> Self {
        self.inner.parts_mut().constraints = Some(Rc::new(constraints));
        self
    }

    /// A width of its own, instead of the room.
    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.inner.parts_mut().width = Some(width);
        self
    }

    /// A height of its own, instead of the room.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.inner.parts_mut().height = Some(height);
        self
    }

    /// Whether what is painted past the flow's edges is cut off. On by default, as the
    /// reference's is.
    #[must_use]
    pub fn clip(mut self, clip: bool) -> Self {
        self.inner.parts_mut().clip = clip;
        self
    }
}

crate::composite::composite_widget!(Flow);

fn build_flow<Msg: Clone + 'static>(p: FlowParts<Msg>) -> Box<dyn Widget<Msg>> {
    let count = p.children.len();
    let painted: Rc<RefCell<Vec<Option<FlowTransform>>>> = Rc::new(RefCell::new(vec![None; count]));
    let (paint, constraints, cells) = (p.paint, p.constraints, painted.clone());
    let mut layout =
        crate::CustomMultiChildLayout::new(move |size, layout: &mut ChildLayout<'_>| {
            let sizes: Vec<Size> = (0..count)
                .map(|i| {
                    let given = constraints
                        .as_ref()
                        .map_or_else(|| ChildConstraints::loose(size), |c| c(i, size));
                    layout.layout_child(i, given)
                })
                .collect();
            let mut context = FlowContext {
                size,
                sizes: &sizes,
                painted: vec![None; count],
            };
            paint(&mut context);
            for (i, transform) in context.painted.iter().enumerate() {
                match transform {
                    Some(t) => layout.position_child(i, Point::new(t.dx, t.dy)),
                    None => layout.forget_child(i),
                }
            }
            *cells.borrow_mut() = context.painted;
        });
    if let Some(width) = p.width {
        layout = layout.width(width);
    }
    if let Some(height) = p.height {
        layout = layout.height(height);
    }
    for (index, child) in p.children.into_iter().enumerate() {
        layout = layout.child(
            index,
            FlowChild {
                index,
                painted: painted.clone(),
                children: vec![child],
            },
        );
    }
    if p.clip {
        Box::new(crate::ClipRect::new().child(layout))
    } else {
        Box::new(layout)
    }
}

/// A child of a flow: scaled, turned and faded as the flow's function painted it this frame.
/// Its offset is its place in the layout.
struct FlowChild<Msg> {
    index: usize,
    painted: Rc<RefCell<Vec<Option<FlowTransform>>>>,
    children: Vec<Box<dyn Widget<Msg>>>,
}

impl<Msg> FlowChild<Msg> {
    fn transform(&self) -> Option<FlowTransform> {
        self.painted.borrow().get(self.index).copied().flatten()
    }
}

impl<Msg: Clone> Widget<Msg> for FlowChild<Msg> {
    fn style(&self) -> Style {
        Style::default()
    }

    /// The child's own box: this adds nothing round it.
    fn style_themed(&self, theme: &Theme) -> Style {
        crate::nested::nested_box(self.children[0].style_themed(theme))
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &self.children
    }

    fn paint(&self, _bounds: Rect, _status: Status, _theme: &Theme, _scene: &mut Scene) {}

    fn on_click(&self) -> Option<Msg> {
        None
    }

    fn transform_scale(&self) -> Option<(f32, f32, Alignment)> {
        self.transform()
            .filter(|t| (t.scale - 1.0).abs() > f32::EPSILON)
            .map(|t| (t.scale, t.scale, t.pivot))
    }

    fn transform_rotate(&self) -> Option<(f32, Alignment)> {
        self.transform()
            .filter(|t| t.rotation != 0.0)
            .map(|t| (t.rotation, t.pivot))
    }

    fn opacity_group(&self) -> Option<f32> {
        self.transform()
            .filter(|t| t.opacity < 1.0)
            .map(|t| t.opacity.clamp(0.0, 1.0))
    }

    fn debug_name(&self) -> &'static str {
        "FlowChild"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cupertinobutton::AllPrimitives;
    use crate::{build_ui, Container, Runtime, Ui};
    use frus_core::{Color, Primitive};

    const RED: Color = Color::rgb(1.0, 0.0, 0.0);
    const BLUE: Color = Color::rgb(0.0, 0.0, 1.0);

    #[derive(Clone, Debug, PartialEq)]
    enum Msg {
        Red,
        Blue,
    }

    fn block(color: Color, msg: Msg) -> crate::GestureDetector<Msg> {
        crate::GestureDetector::new(Container::new().width(40.0).height(20.0).color(color))
            .on_tap(msg)
    }

    fn lay(flow: Flow<Msg>) -> Ui<Msg> {
        let page = crate::Flex::column()
            .width(300.0)
            .height(200.0)
            .child(flow.width(300.0).height(200.0));
        build_ui(
            &page,
            Size::new(300.0, 200.0),
            &Runtime::default(),
            &Theme::light(),
        )
    }

    fn rects_of(ui: &Ui<Msg>, color: Color) -> Vec<Rect> {
        ui.scene()
            .all()
            .into_iter()
            .filter_map(|p| match p {
                Primitive::Rect { rect, color: c, .. } if *c == color => Some(*rect),
                _ => None,
            })
            .collect()
    }

    /// The matrix of the innermost transformed layer holding a rect of `color`, at any depth.
    fn transformed(primitives: &[Primitive], color: Color) -> Option<frus_core::Affine> {
        primitives.iter().find_map(|p| match p {
            Primitive::Layer {
                transform,
                primitives,
                ..
            } => transformed(primitives, color).or_else(|| {
                let holds = primitives
                    .iter()
                    .any(|q| matches!(q, Primitive::Rect { color: c, .. } if *c == color));
                transform.as_ref().filter(|_| holds).map(|t| t.affine)
            }),
            _ => None,
        })
    }

    /// Every layer's opacity and whether it is transformed, at any depth.
    fn layers_in(primitives: &[Primitive], out: &mut Vec<(f32, bool)>) {
        for p in primitives {
            if let Primitive::Layer {
                opacity,
                transform,
                primitives,
                ..
            } = p
            {
                out.push((*opacity, transform.is_some()));
                layers_in(primitives, out);
            }
        }
    }

    fn click(ui: &Ui<Msg>, at: Point) -> Option<Msg> {
        ui.hit(at).and_then(|id| ui.msg_for(id))
    }

    #[test]
    fn the_function_says_where_each_child_is_painted() {
        let ui = lay(Flow::new(|flow| {
            assert_eq!(flow.size(), Size::new(300.0, 200.0));
            assert_eq!(flow.child_size(0), Some(Size::new(40.0, 20.0)));
            assert_eq!(flow.child_size(2), None);
            flow.paint_child(0, FlowTransform::translate(10.0, 30.0));
            flow.paint_child(1, FlowTransform::translate(100.0, 50.0));
        })
        .child(block(RED, Msg::Red))
        .child(block(BLUE, Msg::Blue)));
        assert_eq!(rects_of(&ui, RED), vec![Rect::new(10.0, 30.0, 40.0, 20.0)]);
        assert_eq!(
            rects_of(&ui, BLUE),
            vec![Rect::new(100.0, 50.0, 40.0, 20.0)]
        );
        // Pressed where they are painted.
        assert_eq!(click(&ui, Point::new(15.0, 35.0)), Some(Msg::Red));
        assert_eq!(click(&ui, Point::new(105.0, 55.0)), Some(Msg::Blue));
    }

    #[test]
    fn a_child_never_painted_is_not_shown_and_takes_no_press() {
        let ui = lay(
            Flow::new(|flow| flow.paint_child(1, FlowTransform::translate(0.0, 0.0)))
                .child(block(RED, Msg::Red))
                .child(block(BLUE, Msg::Blue)),
        );
        assert!(rects_of(&ui, RED).is_empty());
        assert_eq!(rects_of(&ui, BLUE).len(), 1);
        assert_eq!(click(&ui, Point::new(5.0, 5.0)), Some(Msg::Blue));
    }

    #[test]
    fn a_child_is_scaled_turned_and_faded_as_painted() {
        let ui = lay(Flow::new(|flow| {
            flow.paint_child(0, FlowTransform::translate(50.0, 50.0).scaled(2.0));
            flow.paint_child(
                1,
                FlowTransform::translate(150.0, 50.0)
                    .rotated(0.5)
                    .about(Alignment::CENTER)
                    .faded(0.5),
            );
        })
        .child(block(RED, Msg::Red))
        .child(block(BLUE, Msg::Blue)));
        // Scaled about its top left: a matrix that doubles, the corner where it was.
        let scaled =
            transformed(ui.scene().primitives(), RED).expect("the red block in a scaled layer");
        assert!((scaled.m[0] - 2.0).abs() < 1e-3 && (scaled.m[3] - 2.0).abs() < 1e-3);
        let corner = scaled.apply(Point::new(50.0, 50.0));
        assert!(
            (corner.x - 50.0).abs() < 0.5 && (corner.y - 50.0).abs() < 0.5,
            "{corner:?}"
        );
        let mut layers = Vec::new();
        layers_in(ui.scene().primitives(), &mut layers);
        assert!(
            layers.iter().any(|(o, _)| (*o - 0.5).abs() < 1e-4),
            "faded: {layers:?}"
        );
        assert!(
            layers.iter().any(|(_, turned)| *turned),
            "turned: {layers:?}"
        );
    }

    #[test]
    fn what_is_painted_past_the_edge_is_cut_unless_asked() {
        let past = |clip: bool| {
            lay(
                Flow::new(|flow| flow.paint_child(0, FlowTransform::translate(280.0, 0.0)))
                    .child(block(RED, Msg::Red))
                    .clip(clip),
            )
        };
        let clipped = past(true);
        // The red block in a layer cut at the flow's right edge.
        let clip = clipped
            .scene()
            .primitives()
            .iter()
            .find_map(|p| match p {
                Primitive::Layer {
                    clip, primitives, ..
                } if primitives
                    .iter()
                    .any(|q| matches!(q, Primitive::Rect { color, .. } if *color == RED)) =>
                {
                    Some(*clip)
                }
                _ => None,
            })
            .expect("the block is painted in a clipped layer");
        assert!(clip.x + clip.width <= 300.0 + 0.5, "{clip:?}");
        assert_eq!(rects_of(&past(false), RED).len(), 1);
    }

    #[test]
    fn children_are_laid_out_under_the_constraints_asked() {
        let ui = lay(Flow::new(|flow| {
            assert_eq!(flow.child_size(0), Some(Size::new(300.0, 10.0)));
            flow.paint_child(0, FlowTransform::IDENTITY);
        })
        .child_constraints(|_, size| ChildConstraints::tight(Size::new(size.width, 10.0)))
        .child(Container::new().color(RED)));
        assert_eq!(rects_of(&ui, RED), vec![Rect::new(0.0, 0.0, 300.0, 10.0)]);
    }
}
