use std::hash::{DefaultHasher, Hash, Hasher};

use freya::prelude::*;

use crate::environment::{Edges, SafeArea, use_consumed_insets, use_environment};
use crate::keyboard::{ActiveField, PinnedItem, ScrollArea};
use crate::responsive::{WidthClass, use_width_class};
use crate::theme::use_theme;
use crate::tokens::{Space, Stroke};

/// Smallest height left to the scrolled content, logical px. Fixed items
/// that would leave less scroll with it instead.
const MIN_SCROLL: f32 = 200.;

/// No edge padded.
const NONE: Edges = Edges {
    top: false,
    right: false,
    bottom: false,
    left: false,
};

/// A screen whose header stays put while its content scrolls.
///
/// [`Self::top`] items (navigation bar, tabs, search field, filters) sit
/// above the scrolled content and [`Self::bottom`] (the primary action)
/// below it; the children scroll in between. The frame keeps the gutter of
/// the width class, the safe areas and, on wide windows, a centered column
/// of [`Self::max_width`].
///
/// Where the window is too short for the fixed parts (a phone on its side,
/// very large text, the on-screen keyboard), the last top items scroll with
/// the content, the first ones being the last to go. The item holding the
/// field being typed in never moves.
#[derive(Clone, PartialEq)]
pub struct PageFrame {
    top: Vec<Element>,
    children: Vec<Element>,
    bottom: Option<Element>,
    max_width: f32,
    content: u64,
    pane: Option<f32>,
}

impl Default for PageFrame {
    fn default() -> Self {
        Self {
            top: Vec::new(),
            children: Vec::new(),
            bottom: None,
            max_width: f32::MAX,
            content: 0,
            pane: None,
        }
    }
}

impl PageFrame {
    /// A page with nothing fixed yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a fixed item under the ones before it.
    #[must_use]
    pub fn top(mut self, item: impl IntoElement) -> Self {
        self.top.push(item.into_element());
        self
    }

    /// Adds a fixed item when there is one.
    #[must_use]
    pub fn maybe_top(self, item: Option<impl IntoElement>) -> Self {
        match item {
            Some(item) => self.top(item),
            None => self,
        }
    }

    /// The action fixed under the content.
    #[must_use]
    pub fn bottom(mut self, action: impl IntoElement) -> Self {
        self.bottom = Some(action.into_element());
        self
    }

    /// The action fixed under the content, when there is one.
    #[must_use]
    pub fn maybe_bottom(self, action: Option<impl IntoElement>) -> Self {
        match action {
            Some(action) => self.bottom(action),
            None => self,
        }
    }

    /// Widest column on tablets and desktops (phones use the whole width).
    #[must_use]
    pub const fn max_width(mut self, max_width: f32) -> Self {
        self.max_width = max_width;
        self
    }

    /// Drawn in a pane of a wider layout: `padding` on every side instead of
    /// the gutter, and no safe areas (the layout around it clears them).
    #[must_use]
    pub const fn in_pane(mut self, padding: f32) -> Self {
        self.pane = Some(padding);
        self
    }

    /// What the scrolled content is about (the chosen tab, day or filter):
    /// the content goes back to its start when it changes.
    #[must_use]
    pub fn showing(mut self, content: impl Hash) -> Self {
        let mut hasher = DefaultHasher::new();
        content.hash(&mut hasher);
        self.content = hasher.finish();
        self
    }
}

impl ChildrenExt for PageFrame {
    fn children_mut(&mut self) -> &mut Vec<Element> {
        &mut self.children
    }
}

/// Height the first `items` take while fixed, with their gaps.
fn top_height(items: &[f32]) -> f32 {
    if items.is_empty() {
        0.
    } else {
        items.iter().map(|height| height + Space::LG).sum::<f32>() + Space::SM
    }
}

/// How many of the `top` items stay fixed in `room`, and whether the
/// bottom action does.
fn fixed_parts(room: f32, top: &[f32], bottom: Option<f32>) -> (usize, bool) {
    let bottom = bottom.map(|height| height + Space::SM + Space::LG);
    let first = top_height(top.get(..1).unwrap_or_default());
    let keeps_bottom = bottom.is_some_and(|height| room - first - height >= MIN_SCROLL);
    let left = room
        - if keeps_bottom {
            bottom.unwrap_or_default()
        } else {
            0.
        };
    let count = (1..=top.len())
        .rev()
        .find(|count| {
            top.get(..*count)
                .is_some_and(|items| left - top_height(items) >= MIN_SCROLL)
        })
        .unwrap_or(0);
    (count, keeps_bottom)
}

impl Component for PageFrame {
    #[expect(
        clippy::too_many_lines,
        reason = "the three parts share the measurements that place them"
    )]
    fn render(&self) -> impl IntoElement {
        let class = use_width_class();
        let gutter = self.pane.unwrap_or_else(|| class.gutter());
        let edge = self.pane.unwrap_or(Space::LG);
        let (end, max) = match (self.pane, class) {
            (Some(padding), _) => (padding, f32::MAX),
            (None, WidthClass::Compact) => (Space::XXL, f32::MAX),
            (None, _) => (Space::XL, self.max_width),
        };
        let safe = self.pane.is_none();
        let environment = use_environment();
        let consumed = use_consumed_insets();
        let keyboard_up = environment.keyboard_up();
        let mut controller = use_scroll_controller(ScrollConfig::default);
        // The frame's height now, and the last one without the keyboard.
        let mut height = use_state(|| None::<f32>);
        let mut full = use_state(|| None::<f32>);
        let mut tops = use_state(Vec::<f32>::new);
        let mut action = use_state(|| 0f32);
        let active = try_consume_context::<ActiveField>();
        let typing = use_memo(move || {
            active
                .and_then(|active| *active.0.read())
                .and_then(|field| field.pinned)
        });
        use_side_effect_with_deps(&self.content, move |_| {
            controller.scroll_to_y(0.);
        });

        let insets = if safe {
            (environment.safe_area.top - consumed.top).max(0.)
                + (environment.safe_area.bottom - consumed.bottom).max(0.)
        } else {
            0.
        };
        let heights: Vec<f32> = (0..self.top.len())
            .map(|index| tops.read().get(index).copied().unwrap_or_default())
            .collect();
        let bottom = self.bottom.as_ref().map(|_| action());
        let parts = |room: Option<f32>| {
            room.map_or((heights.len(), true), |room| {
                fixed_parts(room - insets, &heights, bottom)
            })
        };
        let (mut fixed, mut keeps_bottom) = parts(*full.read());
        if keyboard_up {
            // The keyboard takes its room from the items that can scroll,
            // never from the one being typed in: moving it would drop its
            // focus.
            let (now, _) = parts(*height.read());
            fixed = fixed.min(now.max((*typing.read()).map_or(0, |item| item + 1)));
            keeps_bottom = false;
        }

        let measured = |index: usize, item: &Element| {
            rect()
                .key(("fixed", index))
                .width(Size::fill())
                .on_sized(move |e: Event<SizedEventData>| {
                    let height = e.area.height();
                    if tops.peek().get(index) != Some(&height) {
                        let mut tops = tops.write();
                        if tops.len() <= index {
                            tops.resize(index + 1, 0.);
                        }
                        if let Some(slot) = tops.get_mut(index) {
                            *slot = height;
                        }
                    }
                })
                .child(item.clone())
        };
        let column = || {
            rect()
                .width(Size::fill())
                .max_width(Size::px(max))
                .spacing(Space::LG)
        };
        let centered = |column: Rect| {
            rect()
                .width(Size::fill())
                .cross_align(Alignment::Center)
                .child(column)
        };
        let split = fixed.min(self.top.len());
        let (pinned, folded) = self.top.split_at(split);
        let header = (!pinned.is_empty()).then(|| {
            SafeArea::new(Edges { top: safe, ..NONE })
                .width(Size::fill())
                .child(centered(
                    column()
                        .padding((edge, gutter, Space::SM, gutter))
                        .children(pinned.iter().enumerate().map(|(index, item)| {
                            rect()
                                .key(("fixed", index))
                                .width(Size::fill())
                                .child(Pinned {
                                    index,
                                    child: measured(index, item).into_element(),
                                })
                                .into_element()
                        })),
                ))
        });
        let action_bar = |item: &Element| {
            rect()
                .width(Size::fill())
                .on_sized(move |e: Event<SizedEventData>| {
                    action.set_if_modified(e.area.height());
                })
                .child(item.clone())
        };
        let start = if header.is_some() { Space::SM } else { edge };
        let content = SafeArea::new(Edges {
            top: safe && header.is_none(),
            bottom: safe && (self.bottom.is_none() || !keeps_bottom),
            ..NONE
        })
        .width(Size::fill())
        .child(centered(
            column()
                .padding((start, gutter, end, gutter))
                .children(
                    folded
                        .iter()
                        .enumerate()
                        .map(|(index, item)| measured(split + index, item).into_element()),
                )
                .children(self.children.clone())
                .maybe_child(
                    self.bottom
                        .as_ref()
                        .filter(|_| !keeps_bottom)
                        .map(action_bar),
                ),
        ));
        let footer = self.bottom.as_ref().filter(|_| keeps_bottom).map(|item| {
            SafeArea::new(Edges {
                bottom: safe,
                ..NONE
            })
            .width(Size::fill())
            .child(centered(
                column()
                    .padding((Space::SM, gutter, edge, gutter))
                    .child(action_bar(item)),
            ))
        });
        rect()
            .expanded()
            .content(Content::flex())
            .on_sized(move |e: Event<SizedEventData>| {
                height.set_if_modified(Some(e.area.height()));
                if !keyboard_up {
                    full.set_if_modified(Some(e.area.height()));
                } else if full.peek().is_none() {
                    full.set(Some(e.area.height() + environment.keyboard_height()));
                }
            })
            .maybe_child(header.map(|header| {
                rect()
                    .key("top")
                    .width(Size::fill())
                    .child(header)
                    .child(ScrolledEdge(controller))
            }))
            .child(
                rect()
                    .key("content")
                    .width(Size::fill())
                    .height(Size::flex(1.))
                    .child(
                        ScrollArea::new()
                            .scroll_controller(controller)
                            .child(content),
                    ),
            )
            .maybe_child(
                footer.map(|footer| rect().key("bottom").width(Size::fill()).child(footer)),
            )
    }
}

/// A fixed item: the fields inside report themselves as always in view.
#[derive(Clone, PartialEq)]
struct Pinned {
    index: usize,
    child: Element,
}

impl Component for Pinned {
    fn render(&self) -> impl IntoElement {
        let index = self.index;
        use_provide_context(move || PinnedItem(index));
        self.child.clone()
    }
}

/// The line under the fixed header, drawn once content went under it.
#[derive(Clone, PartialEq)]
struct ScrolledEdge(ScrollController);

impl Component for ScrolledEdge {
    fn render(&self) -> impl IntoElement {
        let scrolled = self.0.position().read().y > 0.5;
        let line = use_theme().palette.line;
        rect()
            .width(Size::fill())
            .height(Size::px(Stroke::HAIRLINE))
            .background(if scrolled { line } else { line.with_a(0) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_stays_fixed_with_room_for_it() {
        assert_eq!(fixed_parts(700., &[56., 52., 40.], Some(60.)), (3, true));
        assert_eq!(fixed_parts(700., &[], None), (0, false));
    }

    #[test]
    fn a_short_window_folds_the_last_items_first() {
        assert_eq!(fixed_parts(340., &[56., 52., 40.], None), (1, false));
        assert_eq!(fixed_parts(360., &[56., 52., 40.], None), (2, false));
    }

    #[test]
    fn the_action_goes_before_the_navigation_bar() {
        assert_eq!(fixed_parts(320., &[56.], Some(60.)), (1, false));
        assert_eq!(fixed_parts(240., &[56.], Some(60.)), (0, false));
    }
}
