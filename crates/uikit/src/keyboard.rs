//! The on-screen keyboard and the text field being typed in.
//!
//! Phones draw the keyboard over the window (`GameActivity` and iOS do not
//! resize it), so the kit does what the platform's own resize would: the
//! height arrives in [`crate::Environment::keyboard`], layouts pad by it
//! ([`crate::SafeArea`], [`crate::AppShell`], sheets and dialogs), and a
//! [`ScrollArea`] keeps the focused field above it. Text fields register
//! themselves as the active field while focused and give up focus when the
//! keyboard is dismissed (back gesture, keyboard's own hide key); otherwise
//! the platform would raise the keyboard again on the next update.

use freya::prelude::*;

use crate::environment::use_environment;

/// Room left between the focused field and the keyboard or the edge of the
/// scrolled area.
pub const FIELD_MARGIN: f32 = 16.;

/// Window coordinates of the focused text field.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FieldArea {
    /// The field's accessibility id.
    pub id: AccessibilityId,
    /// Top edge, logical px from the window top.
    pub top: f32,
    /// Bottom edge, logical px from the window top.
    pub bottom: f32,
    /// The fixed item of a [`crate::PageFrame`] the field sits in, counted
    /// from the top. Such a field is always in view: a [`ScrollArea`] does
    /// not move for it.
    pub pinned: Option<usize>,
}

/// Marks a subtree as the fixed item `.0` of a [`crate::PageFrame`].
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct PinnedItem(pub(crate) usize);

/// The text field being typed in, shared from the root.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct ActiveField(pub(crate) State<Option<FieldArea>>);

/// Provides the [`ActiveField`] slot; called by
/// [`crate::use_provide_environment`].
pub(crate) fn use_provide_active_field() {
    use_provide_context(|| ActiveField(State::create(None)));
}

/// The focused field, if any field reported itself.
#[must_use]
pub fn use_active_field() -> Option<FieldArea> {
    try_consume_context::<ActiveField>().and_then(|field| *field.0.read())
}

/// Whether a text field is being typed in, read when a key arrives:
/// keyboard shortcuts of a screen never fire while it is.
#[derive(Clone, Copy, PartialEq)]
pub struct TextEntry(Option<ActiveField>);

impl TextEntry {
    /// Whether a text field holds the focus now. Not a hook: call it from
    /// event handlers.
    #[must_use]
    pub fn typing(self) -> bool {
        self.0
            .is_some_and(|field| field.0.peek().is_some_and(|area| area.id.is_focused()))
    }

    /// Take the focus from the text field that holds it, so the on-screen
    /// keyboard goes down. Call it from event handlers.
    pub fn leave(self) {
        if let Some(area) = self.0.and_then(|field| *field.0.peek())
            && area.id.is_focused()
        {
            area.id.request_unfocus();
        }
    }
}

/// The handle to ask, from a key handler, whether a text field is being
/// typed in.
#[must_use]
pub fn use_text_entry() -> TextEntry {
    TextEntry(try_consume_context::<ActiveField>())
}

/// Tracks one text field: reports its window area while it is focused and
/// drops focus when the keyboard goes down.
#[derive(Clone, Copy)]
pub(crate) struct FieldTracker {
    id: AccessibilityId,
    area: State<Option<(f32, f32)>>,
    active: Option<ActiveField>,
    pinned: Option<usize>,
}

impl FieldTracker {
    /// Records the field's area from its container's `on_sized`.
    pub(crate) fn sized(mut self, area: &Area) {
        let edges = (area.min_y(), area.max_y());
        self.area.set_if_modified(Some(edges));
        if self.id.is_focused() {
            self.publish(edges);
        }
    }

    fn publish(self, (top, bottom): (f32, f32)) {
        if let Some(ActiveField(mut slot)) = self.active {
            slot.set_if_modified(Some(FieldArea {
                id: self.id,
                top,
                bottom,
                pinned: self.pinned,
            }));
        }
    }
}

/// Hook of a text field whose input uses accessibility id `id`.
pub(crate) fn use_field_tracker(id: AccessibilityId) -> FieldTracker {
    let focused = use_focus(id)().is_focused();
    let keyboard_up = use_environment().keyboard_up();
    let tracker = FieldTracker {
        id,
        area: use_state(|| None),
        active: try_consume_context::<ActiveField>(),
        pinned: try_consume_context::<PinnedItem>().map(|item| item.0),
    };
    use_side_effect_with_deps(&focused, move |focused| {
        let Some(ActiveField(mut slot)) = tracker.active else {
            return;
        };
        if *focused {
            if let Some(edges) = *tracker.area.peek() {
                tracker.publish(edges);
            }
        } else if slot.peek().is_some_and(|field| field.id == id) {
            slot.set(None);
        }
    });
    let mut was_up = use_state(|| keyboard_up);
    use_side_effect_with_deps(&keyboard_up, move |up| {
        let dismissed = *was_up.peek() && !*up;
        was_up.set_if_modified(*up);
        if dismissed && id.is_focused() {
            id.request_unfocus();
        }
    });
    tracker
}

/// How far to scroll down (positive) or up (negative) so `field` sits
/// inside `visible` (top, bottom) with [`FIELD_MARGIN`] around it. A field
/// taller than the room keeps its top in view.
#[must_use]
pub fn field_correction(field: FieldArea, visible: (f32, f32)) -> f32 {
    let (top, bottom) = visible;
    let below = field.bottom + FIELD_MARGIN - bottom;
    let above = field.top - FIELD_MARGIN - top;
    if above < 0. {
        above
    } else if below > 0. {
        below.min(above)
    } else {
        0.
    }
}

/// Vertical scroll container that keeps the focused text field visible
/// when the keyboard opens or the field gains focus.
///
/// The user can still
/// scroll the field away afterwards: it only moves when the keyboard, the
/// field or the room it has changes.
#[derive(Clone, PartialEq)]
pub struct ScrollArea {
    children: Vec<Element>,
    layout: LayoutData,
    spacing: f32,
    controller: Option<ScrollController>,
    scrollbar: bool,
}

impl Default for ScrollArea {
    fn default() -> Self {
        Self {
            children: Vec::new(),
            layout: LayoutData::default(),
            spacing: 0.,
            controller: None,
            scrollbar: true,
        }
        .expanded()
    }
}

impl ScrollArea {
    /// An expanded scroll area.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Scroll through `controller`, to read or drive the position. Pass
    /// one on every render or on none.
    #[must_use]
    pub const fn scroll_controller(mut self, controller: ScrollController) -> Self {
        self.controller = Some(controller);
        self
    }

    /// Gap between children.
    #[must_use]
    pub const fn spacing(mut self, spacing: f32) -> Self {
        self.spacing = spacing;
        self
    }

    /// Show the scroll indicator while the content overflows (the
    /// default). Off where the owner already knows the content fits, so a
    /// fraction of a pixel left from rounding never draws one.
    #[must_use]
    pub const fn scrollbar(mut self, scrollbar: bool) -> Self {
        self.scrollbar = scrollbar;
        self
    }
}

impl ChildrenExt for ScrollArea {
    fn children_mut(&mut self) -> &mut Vec<Element> {
        &mut self.children
    }
}

impl LayoutExt for ScrollArea {
    fn layout_mut(&mut self) -> &mut LayoutData {
        &mut self.layout
    }
}

impl ContainerSizeExt for ScrollArea {}

impl Component for ScrollArea {
    fn render(&self) -> impl IntoElement {
        let mut controller = self
            .controller
            .unwrap_or_else(|| use_scroll_controller(ScrollConfig::default));
        let mut viewport = use_state(|| (0f32, 0f32));
        let active = try_consume_context::<ActiveField>();
        let scrolled = |field: &FieldArea| field.pinned.is_none();
        let field = active.and_then(|active| *active.0.read()).filter(scrolled);
        let keyboard = use_environment().keyboard_height();
        #[expect(
            clippy::cast_possible_truncation,
            reason = "whole logical px are enough to notice a change"
        )]
        let deps = (
            keyboard as i32,
            field.map(|field| (field.id, field.top as i32, field.bottom as i32)),
            viewport.read().1 as i32,
        );
        // The callback is kept from the first render: read the current
        // field and room through their states.
        use_side_effect_with_deps(&deps, move |_| {
            let field = active.and_then(|active| *active.0.peek()).filter(scrolled);
            let (Some(field), visible) = (field, *viewport.peek()) else {
                return;
            };
            if visible.1 <= visible.0 {
                return;
            }
            let delta = field_correction(field, visible);
            if delta != 0. {
                let current = controller.position().peek().y;
                // Offsets grow as the content moves up.
                controller.scroll_to_y(current + f64::from(delta));
            }
        });
        ScrollView::new_controlled(controller)
            .layout(self.layout.clone())
            .spacing(self.spacing)
            .show_scrollbar(self.scrollbar)
            .on_sized(move |e: Event<SizedEventData>| {
                viewport.set_if_modified((e.area.min_y(), e.area.max_y()));
            })
            .children(self.children.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(top: f32, bottom: f32) -> FieldArea {
        FieldArea {
            id: AccessibilityId(1),
            top,
            bottom,
            pinned: None,
        }
    }

    #[test]
    fn a_field_in_view_does_not_move() {
        assert!(field_correction(field(100., 152.), (0., 400.)).abs() < f32::EPSILON);
    }

    #[test]
    fn a_field_under_the_keyboard_scrolls_up_with_a_margin() {
        let delta = field_correction(field(500., 552.), (0., 400.));
        assert!((delta - 168.).abs() < f32::EPSILON);
    }

    #[test]
    fn a_tall_field_keeps_its_top_in_view() {
        let delta = field_correction(field(100., 600.), (50., 400.));
        assert!((delta - 34.).abs() < f32::EPSILON);
    }

    #[test]
    fn a_field_above_the_area_scrolls_back_down() {
        let delta = field_correction(field(-80., -28.), (0., 400.));
        assert!((delta + 96.).abs() < f32::EPSILON);
    }
}

/// Tab and Shift+Tab move between controls, never onto a scroll
/// container.
///
/// Freya makes every scroll view a focus stop, including the one inside
/// each text input: without this, every field took two Tab presses, the
/// first one landing on an invisible node. Render one at the window root;
/// when a Tab or Shift+Tab press lands the focus on a scroll view, it moves
/// the focus on in the same direction.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct TabStops;

/// How a Tab press moved the focus, kept until the focus settles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TabMove {
    forward: bool,
    at: std::time::Instant,
    skipped: u8,
}

/// Scroll views passed over for one press at most: a screen made of
/// nothing else stops on one instead of cycling forever.
const MAX_SKIPPED: u8 = 8;
/// How long after the press a focus change still belongs to it.
const TAB_WINDOW: std::time::Duration = std::time::Duration::from_millis(500);

impl Component for TabStops {
    fn render(&self) -> impl IntoElement {
        let window = Platform::get().current_window();
        let mut pending = use_state(|| None::<TabMove>);
        use_side_effect(move || {
            let role = window.focused_accessibility_node.read().role();
            let Some(step) = *pending.peek() else {
                return;
            };
            let fresh = step.at.elapsed() <= TAB_WINDOW;
            if role != AccessibilityRole::ScrollView || !fresh || step.skipped >= MAX_SKIPPED {
                pending.set(None);
                return;
            }
            pending.set(Some(TabMove {
                skipped: step.skipped + 1,
                ..step
            }));
            let movement = AccessibilityFocusMovement::OutsideGroup;
            window.send(WindowCommand::FocusAccessibilityNode(if step.forward {
                AccessibilityFocusStrategy::Forward(movement)
            } else {
                AccessibilityFocusStrategy::Backward(movement)
            }));
        });
        rect()
            .position(Position::new_absolute())
            .width(Size::px(0.))
            .height(Size::px(0.))
            .on_global_key_down(move |event: Event<KeyboardEventData>| {
                let forward = match event.key {
                    Key::Named(NamedKey::Tab) if event.modifiers.is_empty() => true,
                    Key::Named(NamedKey::Tab) if event.modifiers == Modifiers::SHIFT => false,
                    _ => {
                        pending.set_if_modified(None);
                        return;
                    }
                };
                pending.set(Some(TabMove {
                    forward,
                    at: std::time::Instant::now(),
                    skipped: 0,
                }));
            })
            .on_global_pointer_down(move |_: Event<PointerEventData>| {
                pending.set_if_modified(None);
            })
    }
}
