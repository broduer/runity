//! UI event and widget state types.

use crate::core::Entity;
use crate::math::Vec2;

/// Kind of UI event emitted by [`step_ui`](crate::ui::events::step_ui).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum UiEventKind {
    /// Pointer moved onto a raycast target; `value` is 1.0.
    PointerEnter,
    /// Pointer moved off the previously hovered raycast target.
    PointerExit,
    /// Left pointer button pressed on a raycast target.
    PointerDown,
    /// Left pointer button released after a press.
    PointerUp,
    /// Button activated by pointer release or Space/Enter; `value` is 1.0.
    Click,
    /// Widget value changed; `value` is the new slider or scrollbar value, dropdown
    /// index, or toggle state.
    ValueChanged,
    /// Toggle switched; `value` is 1.0 for on and 0.0 for off.
    Toggle,
    /// Input field submitted with Enter in single-line mode.
    Submit,
    /// Slider, scrollbar or scroll rect dragged; `value` is the normalized drag position.
    Drag,
    /// Scroll rect moved by dragging or the mouse wheel; `value` is the normalized scroll
    /// position.
    Scroll,
    /// Dropdown popup opened.
    Open,
    /// Dropdown popup closed.
    Close,
}

/// A UI event emitted by [`step_ui`](crate::ui::events::step_ui), with the element or widget it
/// targets and a numeric payload.
#[derive(Clone, Debug, PartialEq)]
pub struct UiEvent {
    /// What happened.
    pub kind: UiEventKind,
    /// Entity that received the event.
    pub target: Entity,
    /// Numeric payload; its meaning depends on `kind` (for example 1.0 when a toggle turns
    /// on, the option index for a dropdown, or a normalized position for a drag).
    pub value: f32,
}

/// Persistent pointer and focus state for [`step_ui`](crate::ui::events::step_ui).
#[derive(Clone, Debug, Default)]
pub struct UiState {
    /// Events produced by the most recent [`step_ui`](crate::ui::events::step_ui) call.
    pub events: Vec<UiEvent>,
    /// Topmost raycast target under the pointer.
    pub hovered: Option<Entity>,
    /// Element or widget pressed by the current pointer press.
    pub pressed: Option<Entity>,
    /// Widget that receives keyboard input.
    pub focused: Option<Entity>,
    /// Widget being dragged (slider, scrollbar or scroll rect).
    pub drag: Option<Entity>,
    /// Pointer position in UI pixels (origin bottom-left).
    pub pointer: Vec2,
    /// Widget clicked (Button/Toggle) during the most recent step.
    pub clicked: Option<Entity>,
    /// Dropdown whose popup is currently open, if any.
    pub dropdown_open: Option<Entity>,
}

impl UiState {
    /// Creates empty UI state with no hovered, pressed, focused or open widgets.
    pub fn new() -> Self {
        Self::default()
    }

    /// Iterates over the events from the last [`step_ui`](crate::ui::events::step_ui) call that
    /// match `kind`.
    pub fn events_of(&self, kind: UiEventKind) -> impl Iterator<Item = &UiEvent> {
        self.events.iter().filter(move |e| e.kind == kind)
    }

    /// Returns the widget clicked during the last [`step_ui`](crate::ui::events::step_ui) call, if
    /// any.
    pub fn clicked_any(&self) -> Option<Entity> {
        self.clicked
    }
}

/// Interactive widget kind detected on a UI entity, in lookup priority order.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum WidgetKind {
    /// Clickable push button activated by pointer release or Space/Enter.
    Button,
    /// On/off switch, optionally coordinated by a
    /// [`ToggleGroup`](crate::ui::components::ToggleGroup).
    Toggle,
    /// Value slider dragged along a track or adjusted with arrow keys.
    Slider,
    /// Scrollbar controlling a normalized value in `0..=1`.
    Scrollbar,
    /// Scrollable viewport that moves its first UI child.
    ScrollRect,
    /// Text field with caret navigation, editing and optional submit.
    InputField,
    /// Dropdown list with a popup of selectable options.
    Dropdown,
}

impl WidgetKind {
    pub(super) fn is_drag(self) -> bool {
        matches!(
            self,
            WidgetKind::Slider | WidgetKind::Scrollbar | WidgetKind::ScrollRect
        )
    }
}
