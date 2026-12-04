//! Tooltip helpers built on gpui-kit's `Tooltip` component.
//!
//! The component owns appearance, delay, placement and accessibility; the app
//! only supplies the text.

use gpui_kit::component::button::Button;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::{div, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement};

/// Wrap a control so it carries the standard component tooltip.
pub(crate) fn tipped(
    id: &'static str,
    text: impl Into<SharedString>,
    child: impl gpui_kit::IntoElement,
) -> gpui_kit::AnyElement {
    let text = text.into();
    div()
        .id(id)
        .tooltip(move |window, cx| Tooltip::new(text.clone()).build(window, cx))
        .child(child)
        .into_any_element()
}

/// Attach the standard tooltip to an interactive element.
pub(crate) trait WithTooltip: Sized {
    fn omdb_tooltip(self, text: impl Into<SharedString>) -> Self;
}

impl<E> WithTooltip for E
where
    E: StatefulInteractiveElement + Sized,
{
    fn omdb_tooltip(self, text: impl Into<SharedString>) -> Self {
        let text = text.into();
        self.tooltip(move |window, cx| Tooltip::new(text.clone()).build(window, cx))
    }
}

/// Native `Button`s carry their own tooltip slot, but the call sites use the
/// same spelling as the hand-built controls.
pub(crate) trait WithNativeTooltip: Sized {
    fn omdb_tooltip(self, text: impl Into<SharedString>) -> Self;
}

impl WithNativeTooltip for Button {
    fn omdb_tooltip(self, text: impl Into<SharedString>) -> Self {
        // The visible tooltip is also the control's accessible name; icon-only
        // buttons otherwise reach assistive clients unnamed.
        let text = text.into();
        self.tooltip(text.clone()).accessibility_label(text)
    }
}
