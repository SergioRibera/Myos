//! Lists and summaries: section headers, grouped rows (settings, records,
//! exercises, clients) and stat cards.

use std::borrow::Cow;

use freya::prelude::*;

use super::Action;
use super::badge::{Avatar, Signal};
use super::fit;
use super::layout::strut;
use super::press::use_press;
use super::switch::Switch;
use crate::environment::use_environment;
use crate::environment::{Density, use_row_density};
use crate::icon::{Icon, IconName};
use crate::motion::use_press_fill;
use crate::responsive::use_width_class;
use crate::theme::use_theme;
use crate::tokens::{Palette, Radius, Space, Stroke, TextRole, TextRoleExt};

/// Overline that names the group under it ("GENERAL", "RÉCORDS"), with an
/// optional action at the end ("Ver todo").
#[derive(Clone, PartialEq)]
pub struct SectionHeader {
    title: Cow<'static, str>,
    action: Option<(Cow<'static, str>, Action)>,
}

impl SectionHeader {
    /// Header reading `title`, shown in capitals.
    #[must_use]
    pub fn new(title: impl Into<Cow<'static, str>>) -> Self {
        Self {
            title: title.into(),
            action: None,
        }
    }

    /// Text action at the end.
    #[must_use]
    pub fn action(
        mut self,
        label: impl Into<Cow<'static, str>>,
        on_press: impl Into<Action>,
    ) -> Self {
        self.action = Some((label.into(), on_press.into()));
        self
    }
}

impl Component for SectionHeader {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::Center)
            .child(strut(24.))
            .child(
                label()
                    .width(Size::flex(1.))
                    .text(self.title.to_uppercase())
                    .text_role(TextRole::Label)
                    .color(palette.ink_subtle)
                    .a11y_role(AccessibilityRole::Heading),
            )
            .maybe_child(self.action.clone().map(|(text, on_press)| HeaderAction {
                label: text,
                on_press,
            }))
    }
}

#[derive(Clone, PartialEq)]
struct HeaderAction {
    label: Cow<'static, str>,
    on_press: Action,
}

impl Component for HeaderAction {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let press = use_press();
        let body = rect()
            .padding((Space::XS, 0.))
            .horizontal()
            .cross_align(Alignment::Center)
            .spacing(2.)
            .border(press.focus_border(palette.accent, false))
            .child(
                label()
                    .text(self.label.clone())
                    .text_role(TextRole::Detail)
                    .font_weight(700)
                    .color(if press.active() {
                        palette.ink
                    } else {
                        palette.accent
                    }),
            )
            .child(
                Icon::new(IconName::ChevronRight)
                    .size(16.)
                    .color(palette.accent),
            );
        press.wire(body, AccessibilityRole::Link, true, Some(&self.on_press))
    }
}

/// What starts a [`ListRow`].
#[derive(Clone, PartialEq)]
pub enum Leading {
    /// A 22 px line icon (settings rows).
    Icon(IconName),
    /// An icon on a 40 px tile; the signal colors the icon (records,
    /// suggestions).
    Tile(IconName, Signal),
    /// Initials avatar (clients, professionals).
    Avatar(Cow<'static, str>),
    /// Anything else: an exercise thumbnail, a time ("08:10").
    Element(Element),
    /// A checkbox the row toggles (picking several: DP2's clients).
    Check(bool),
}

/// What ends a [`ListRow`].
#[derive(Clone, PartialEq)]
pub enum Trailing {
    /// Nothing.
    None,
    /// Opens a detail.
    Chevron,
    /// A switch the row toggles.
    Switch(bool),
    /// Done mark: filled accent circle when on, outline when off.
    Check(bool),
    /// Anything else (a small button, a tag).
    Element(Element),
}

/// One row of a list: leading art, title, optional subtitle, a value and
/// a trailing control. Pressable rows show the pressed fill; rows whose
/// trailing is a switch toggle it from anywhere on the row.
#[derive(Clone, PartialEq)]
pub struct ListRow {
    leading: Option<Leading>,
    title: Cow<'static, str>,
    subtitle: Option<Cow<'static, str>>,
    /// Colors the subtitle (a reason the row is disabled).
    subtitle_signal: Option<Signal>,
    action: Option<Element>,
    value: Option<Cow<'static, str>>,
    trailing: Trailing,
    destructive: bool,
    selected: bool,
    enabled: bool,
    on_press: Option<Action>,
}

impl ListRow {
    /// Row titled `title`.
    #[must_use]
    pub fn new(title: impl Into<Cow<'static, str>>) -> Self {
        Self {
            leading: None,
            title: title.into(),
            subtitle: None,
            subtitle_signal: None,
            action: None,
            value: None,
            trailing: Trailing::None,
            destructive: false,
            selected: false,
            enabled: true,
            on_press: None,
        }
    }

    /// Art at the start.
    #[must_use]
    pub fn leading(mut self, leading: Leading) -> Self {
        self.leading = Some(leading);
        self
    }

    /// Second line ("Isquios · glúteos · Mancuernas").
    #[must_use]
    pub fn subtitle(mut self, subtitle: impl Into<Cow<'static, str>>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// Second line in a signal's ink ("no comparte entreno", excess).
    #[must_use]
    pub fn subtitle_signal(
        mut self,
        subtitle: impl Into<Cow<'static, str>>,
        signal: Signal,
    ) -> Self {
        self.subtitle = Some(subtitle.into());
        self.subtitle_signal = Some(signal);
        self
    }

    /// Value before the trailing control ("Sistema", "hace 3 días").
    #[must_use]
    pub fn value(mut self, value: impl Into<Cow<'static, str>>) -> Self {
        self.value = Some(value.into());
        self
    }

    /// A small button of its own before the trailing control: pressing it
    /// does not press the row.
    #[must_use]
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_element());
        self
    }

    /// Control at the end.
    #[must_use]
    pub fn trailing(mut self, trailing: Trailing) -> Self {
        self.trailing = trailing;
        self
    }

    /// Destructive action ("Borrar cuenta y datos"): excess ink.
    #[must_use]
    pub const fn destructive(mut self, destructive: bool) -> Self {
        self.destructive = destructive;
        self
    }

    /// Chosen row of a list / detail view: raised fill and outline.
    #[must_use]
    pub const fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Disabled rows are dimmed and ignore input.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Called on press (and to toggle a trailing switch).
    #[must_use]
    pub fn on_press(mut self, on_press: impl Into<Action>) -> Self {
        self.on_press = Some(on_press.into());
        self
    }
}

/// Padding, icon and chevron beside the title and value of a row.
const VALUE_INSET: f32 = 60.;

impl ListRow {
    fn leading_element(&self, palette: &Palette) -> Option<Element> {
        self.leading.clone().map(|leading| match leading {
            Leading::Icon(icon) => Icon::new(icon)
                .size(22.)
                .color(if self.destructive {
                    palette.excess
                } else {
                    palette.ink_muted
                })
                .into_element(),
            Leading::Tile(icon, signal) => rect()
                .width(Size::px(40.))
                .height(Size::px(40.))
                .center()
                .corner_radius(Radius::TILE)
                .background(palette.surface_raised)
                .child(Icon::new(icon).size(22.).color(match signal {
                    Signal::Neutral => palette.ink_muted,
                    Signal::Positive | Signal::Deficit | Signal::Excess => signal.ink(palette),
                }))
                .into_element(),
            Leading::Avatar(name) => Avatar::new(name).into_element(),
            Leading::Element(element) => element,
            Leading::Check(on) => check_box(on, self.enabled),
        })
    }

    /// Accessibility role and toggle state.
    const fn semantics(&self, pressable: bool) -> (AccessibilityRole, Option<bool>) {
        if let Some(Leading::Check(on)) = &self.leading {
            return (AccessibilityRole::CheckBox, Some(*on));
        }
        match self.trailing {
            Trailing::Switch(on) => (AccessibilityRole::Switch, Some(on)),
            Trailing::Check(on) => (AccessibilityRole::CheckBox, Some(on)),
            Trailing::None | Trailing::Chevron | Trailing::Element(_) => (
                if pressable {
                    AccessibilityRole::Button
                } else {
                    AccessibilityRole::ListItem
                },
                None,
            ),
        }
    }

    /// Large text may leave no room for two columns: the value then goes
    /// under the title.
    fn stacks(&self) -> bool {
        let scale = use_environment().clamped_text_scale();
        let size = TextRole::BodyStrong.style().size * scale;
        // Beside a value the title may wrap, but never inside a word.
        let word = fit::longest_word(&self.title) * size;
        let row = fit::use_row() - VALUE_INSET;
        self.value.as_ref().is_some_and(|value| {
            let value_width =
                (fit::ems(value) * TextRole::Detail.style().size * scale).min(row * 0.4);
            word + value_width > row
                || (scale >= fit::STACKED_FROM
                    && fit::use_overflows_row(
                        &format!("{} {value}", self.title),
                        size,
                        VALUE_INSET,
                    ))
        })
    }

    /// The value, on the trailing side or under the title.
    fn value_element(&self, palette: &Palette) -> Option<Label> {
        self.value.clone().map(|value| {
            label()
                .text(value)
                .text_role(TextRole::Detail)
                .font_weight(600)
                .color(palette.ink_subtle)
                .max_lines(fit::use_lines(2))
                .text_overflow(TextOverflow::Ellipsis)
        })
    }

    /// The action when it goes under the words, and what the row ends with.
    fn end_elements(&self, palette: &Palette) -> (Option<Rect>, Option<Rect>) {
        // The row's own press must not follow the action's.
        let action = self.action.clone().map(|action| {
            rect()
                .on_all_press(|e: Event<PressEventData>| e.stop_propagation())
                .child(action)
        });
        // Large text keeps the row's width for the words.
        let (action, below) = if use_environment().clamped_text_scale() >= fit::STACKED_FROM {
            (None, action)
        } else {
            (action, None)
        };
        let trailing = self.trailing_element(palette);
        // The action's own margin already sets it apart from the control.
        let end = (action.is_some() || trailing.is_some()).then(|| {
            rect()
                .horizontal()
                .cross_align(Alignment::Center)
                .maybe_child(action)
                .maybe_child(trailing)
        });
        (below, end)
    }

    fn trailing_element(&self, palette: &Palette) -> Option<Element> {
        match &self.trailing {
            Trailing::None => None,
            Trailing::Chevron => Some(
                Icon::new(IconName::ChevronRight)
                    .size(18.)
                    .color(palette.ink_subtle)
                    .into_element(),
            ),
            Trailing::Switch(on) => Some(Switch::new(*on).enabled(self.enabled).into_element()),
            Trailing::Check(done) => Some(check_mark(*done)),
            Trailing::Element(element) => Some(element.clone()),
        }
    }
}

impl Component for ListRow {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let press = use_press();
        let compact_rows = use_row_density() == Density::Compact;
        let min_height = match (self.subtitle.is_some(), compact_rows) {
            (false, false) => 50.,
            (true, false) => 64.,
            (false, true) => 40.,
            (true, true) => 52.,
        };
        let vertical = if compact_rows { Space::XS } else { Space::SM };
        let pressable = self.on_press.is_some();
        let fill = if self.selected || (pressable && self.enabled && press.active()) {
            palette.surface_raised
        } else {
            palette.surface_raised.with_a(0)
        };
        let ink = if self.destructive {
            palette.excess
        } else {
            palette.ink
        };
        let leading = self.leading_element(palette);
        let value = self.value_element(palette);
        let (value, value_below) = if self.stacks() {
            (None, value)
        } else {
            (value.map(|value| value.max_width(Size::percent(40.))), None)
        };
        let text = rect()
            .width(Size::flex(1.))
            .spacing(2.)
            .child(
                label()
                    .width(Size::fill())
                    .text(self.title.clone())
                    .text_role(TextRole::BodyStrong)
                    .font_weight(if self.subtitle.is_some() { 700 } else { 600 })
                    .color(ink)
                    .max_lines(fit::use_lines(3))
                    .text_overflow(TextOverflow::Ellipsis),
            )
            .maybe_child(value_below)
            .maybe_child(self.subtitle.clone().map(|subtitle| {
                label()
                    .width(Size::fill())
                    .text(subtitle)
                    .text_role(TextRole::Caption)
                    .color(
                        self.subtitle_signal
                            .map_or(palette.ink_subtle, |signal| signal.ink(palette)),
                    )
                    .max_lines(fit::use_lines(6))
                    .text_overflow(TextOverflow::Ellipsis)
            }));
        let (action_below, end) = self.end_elements(palette);
        let text = text.maybe_child(action_below);
        let outline = self.selected.then(|| {
            Border::new()
                .fill(palette.ink)
                .width(Stroke::REGULAR)
                .alignment(BorderAlignment::Inner)
        });
        let content = rect()
            .width(Size::flex(1.))
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::Center)
            .spacing(Space::MD)
            .maybe_child(leading)
            .child(text)
            .maybe_child(value)
            .maybe_child(end);
        let body = rect()
            .width(Size::fill())
            .padding((vertical, Space::LG, vertical, 14.))
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::Center)
            .corner_radius(Radius::ROW)
            .background(use_press_fill(fill))
            .border(press.focus_border(palette.accent, true).or(outline))
            .child(strut(vertical.mul_add(-2., min_height)))
            .child(content);
        let (role, toggled) = self.semantics(pressable);
        let body = body.a11y_builder(move |node| {
            if let Some(on) = toggled {
                node.set_toggled(if on {
                    accesskit::Toggled::True
                } else {
                    accesskit::Toggled::False
                });
            }
        });
        press.wire(body, role, self.enabled, self.on_press.as_ref())
    }
}

/// The done mark of exercise and meal rows.
/// A square checkbox: filled call-to-action with a tick when on, an
/// outline when off.
fn check_box(on: bool, enabled: bool) -> Element {
    let palette = use_theme().palette;
    let square = rect()
        .width(Size::px(24.))
        .height(Size::px(24.))
        .center()
        .corner_radius(6.);
    let square = if on {
        square.background(palette.cta).child(
            Icon::new(IconName::Check)
                .size(16.)
                .weight(2.6)
                .color(palette.on_cta),
        )
    } else {
        square.border(
            Border::new()
                .fill(if enabled {
                    palette.ink_muted
                } else {
                    palette.ink_subtle
                })
                .width(Stroke::REGULAR)
                .alignment(BorderAlignment::Inner),
        )
    };
    square.into_element()
}

fn check_mark(done: bool) -> Element {
    let palette = use_theme().palette;
    let circle = rect()
        .width(Size::px(32.))
        .height(Size::px(32.))
        .center()
        .corner_radius(16.);
    if done {
        circle
            .background(palette.surface_raised)
            .child(
                Icon::new(IconName::Check)
                    .size(20.)
                    .weight(2.6)
                    .color(palette.accent),
            )
            .into_element()
    } else {
        circle
            .border(
                Border::new()
                    .fill(palette.ink_subtle)
                    .width(Stroke::REGULAR)
                    .alignment(BorderAlignment::Inner),
            )
            .into_element()
    }
}

/// Rows on one surface with inset hairlines between them (settings
/// groups).
#[derive(Clone, PartialEq, Default)]
pub struct ListGroup {
    rows: Vec<Element>,
}

impl ListGroup {
    /// Empty group.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a row.
    #[must_use]
    pub fn row(mut self, row: impl IntoElement) -> Self {
        self.rows.push(row.into_element());
        self
    }
}

impl Component for ListGroup {
    fn render(&self) -> impl IntoElement {
        let fill = super::layout::use_fill();
        let palette = use_theme().palette;
        let count = self.rows.len();
        let rows = self.rows.iter().enumerate().flat_map(|(index, row)| {
            let separator = (index + 1 < count).then(|| {
                rect()
                    .width(Size::fill())
                    .padding((0., Space::LG))
                    .child(
                        rect()
                            .width(Size::fill())
                            .height(Size::px(Stroke::HAIRLINE))
                            .background(palette.line),
                    )
                    .into_element()
            });
            std::iter::once(row.clone()).chain(separator)
        });
        rect()
            .width(Size::fill())
            .corner_radius(Radius::CONTROL)
            .background(fill)
            .a11y_role(AccessibilityRole::List)
            .children(rows)
    }
}

/// Size of a [`StatCard`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum StatSize {
    /// KPI tile: label, 30/800 value, delta line (B2B dashboards).
    #[default]
    Regular,
    /// Session summary tile: 20/800 value with its label under it.
    Small,
}

/// One number with its meaning ("Adherencia media 78 % · +4 pts").
#[derive(Clone, PartialEq, Eq)]
pub struct StatCard {
    label: Cow<'static, str>,
    value: Cow<'static, str>,
    delta: Option<(Cow<'static, str>, Signal)>,
    size: StatSize,
    outlined: bool,
}

impl StatCard {
    /// Card showing `value` under `label`.
    #[must_use]
    pub fn new(label: impl Into<Cow<'static, str>>, value: impl Into<Cow<'static, str>>) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
            delta: None,
            size: StatSize::Regular,
            outlined: false,
        }
    }

    /// Change or context line, colored by its meaning.
    #[must_use]
    pub fn delta(mut self, text: impl Into<Cow<'static, str>>, signal: Signal) -> Self {
        self.delta = Some((text.into(), signal));
        self
    }

    /// Size.
    #[must_use]
    pub const fn size(mut self, size: StatSize) -> Self {
        self.size = size;
        self
    }

    /// Hairline outline (cards on a light desktop ground).
    #[must_use]
    pub const fn outlined(mut self) -> Self {
        self.outlined = true;
        self
    }
}

impl Component for StatCard {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let radius = use_width_class().card_radius();
        let value_role = match self.size {
            StatSize::Regular => TextRole::Title1,
            StatSize::Small => TextRole::Title2,
        };
        let value = label()
            .text(self.value.clone())
            .text_role(value_role)
            .font_tabular()
            .color(palette.ink)
            .max_lines(1);
        let label_text = label()
            .text(self.label.clone())
            .text_role(match self.size {
                StatSize::Regular => TextRole::Detail,
                StatSize::Small => TextRole::Caption,
            })
            .font_weight(600)
            .color(match self.size {
                StatSize::Regular => palette.ink_muted,
                StatSize::Small => palette.ink_subtle,
            })
            .max_lines(2);
        let delta = self.delta.clone().map(|(text, signal)| {
            label()
                .text(text)
                .text_role(TextRole::Caption)
                .font_weight(700)
                .color(match signal {
                    Signal::Neutral => palette.ink_muted,
                    Signal::Positive | Signal::Deficit | Signal::Excess => signal.ink(palette),
                })
                .max_lines(2)
        });
        let body = rect()
            .width(Size::fill())
            .padding(match self.size {
                StatSize::Regular => (18., Space::XL),
                StatSize::Small => (Space::LG, 14.),
            })
            .spacing(Space::XS)
            .corner_radius(radius)
            .background(palette.surface)
            .maybe(self.outlined, |el| {
                el.border(
                    Border::new()
                        .fill(palette.line)
                        .width(Stroke::HAIRLINE)
                        .alignment(BorderAlignment::Inner),
                )
            })
            .a11y_role(AccessibilityRole::Group);
        match self.size {
            StatSize::Regular => body.child(label_text).child(value).maybe_child(delta),
            StatSize::Small => body.child(value).child(label_text).maybe_child(delta),
        }
    }
}
