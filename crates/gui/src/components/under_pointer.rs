//! What a row only shows while the pointer is over it.
//!
//! Drawn invisible in every row, it still costs a frame its buttons: each of
//! them is laid out, can be hit and listens, for rows nobody points at. So it
//! is built for the row that has the pointer, and nothing is for the others.

use gpui::{
    AnyElement, App, Bounds, Edges, Element, ElementId, GlobalElementId, InspectorElementId,
    InteractiveElement as _, IntoElement as _, LayoutId, ParentElement as _, Pixels, Position,
    SharedString, Size, Style, Styled as _, Window, div,
};

/// Whether the pointer is over `row`, or a screen reader reads what is there
/// without one.
pub(crate) fn is_wanted(row: Bounds<Pixels>, window: &Window) -> bool {
    row.contains(&window.mouse_position()) || window.is_a11y_active()
}

/// What stands in for it in the other rows: it only asks whether the pointer
/// is over the row of the hover group `group`, which has the row drawn again
/// when it comes.
pub(crate) fn waiting(group: SharedString, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut waiting = div()
        .invisible()
        .group_hover(group, |style| style.visible())
        .into_any_element();
    waiting.layout_as_root(Size::default(), window, cx);
    waiting
}

type Build = Box<dyn FnOnce(&mut Window, &mut App) -> AnyElement>;

/// Lies over a row and takes no room in it. What it builds is placed in the
/// row's bounds, and hides itself while the row is not hovered: the pointer
/// can be over the row with something else in between.
pub(crate) struct UnderPointer {
    group: SharedString,
    held: bool,
    build: Option<Build>,
}

impl UnderPointer {
    /// `held` keeps it there without the pointer.
    pub fn new(
        group: SharedString,
        held: bool,
        build: impl FnOnce(&mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        Self {
            group,
            held,
            build: Some(Box::new(build)),
        }
    }
}

impl Element for UnderPointer {
    type RequestLayoutState = ();
    type PrepaintState = Option<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let style = Style {
            position: Position::Absolute,
            inset: Edges::all(Pixels::ZERO.into()),
            ..Style::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        row: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let build = self
            .build
            .take()
            .filter(|_| self.held || is_wanted(row, window));
        let mut shown = match build {
            Some(build) => {
                let content = build(window, cx);
                let mut shown = div()
                    .relative()
                    .size_full()
                    .child(content)
                    .into_any_element();
                shown.layout_as_root(row.size.map(Into::into), window, cx);
                shown
            }
            None => waiting(self.group.clone(), window, cx),
        };
        shown.prepaint_at(row.origin, window, cx);
        Some(shown)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        shown: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(shown) = shown {
            shown.paint(window, cx);
        }
    }
}
