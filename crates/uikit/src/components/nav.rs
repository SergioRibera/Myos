use std::borrow::Cow;

use freya::prelude::*;

use super::Action;
use super::fit;
use super::icon_button::IconButton;
use super::layout::strut;
use super::press::use_press;
use crate::environment::use_environment;
use crate::icon::{Icon, IconName};
use crate::motion::use_press_fill;
use crate::responsive::{WidthClass, use_width_class};
use crate::theme::use_theme;
use crate::tokens::{Dimen, Space, Stroke, TextRole, TextRoleExt};

/// One destination of the [`TabBar`] (Penpot component `Ítem de tab`).
#[derive(Clone, PartialEq)]
pub struct TabItem {
    icon: IconName,
    label: Cow<'static, str>,
    active: bool,
    on_press: Option<Action>,
    label_size: Option<f32>,
}

impl TabItem {
    /// Inactive tab.
    #[must_use]
    pub fn new(icon: IconName, label: impl Into<Cow<'static, str>>) -> Self {
        Self {
            icon,
            label: label.into(),
            active: false,
            on_press: None,
            label_size: None,
        }
    }

    /// The current destination.
    #[must_use]
    pub const fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// Navigate here.
    #[must_use]
    pub fn on_press(mut self, on_press: impl Into<Action>) -> Self {
        self.on_press = Some(on_press.into());
        self
    }
}

/// Icon, gap and padding above and below the label of a tab.
const ICON_ROOM: f32 = 36.;

impl Component for TabItem {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let press = use_press();
        let large = large_text();
        let (icon, ink, weight) = if self.active {
            (palette.accent, palette.ink, 700)
        } else if press.active() {
            (palette.ink_muted, palette.ink_muted, 600)
        } else {
            (palette.ink_subtle, palette.ink_subtle, 600)
        };
        let text = label()
            .text(self.label.clone())
            .text_role(TextRole::Label)
            .letter_spacing(0.)
            .font_weight(weight)
            .color(ink);
        let size = self.label_size.unwrap_or_else(|| {
            TextRole::Label.style().size * use_environment().clamped_text_scale()
        });
        let text = text.font_size(size);
        let label_height = size * 1.4;
        // At the default size the item is Penpot's 72 x 64 box. Larger text
        // sizes it to its label, which the bar keeps small enough to fit
        // beside the others, so the label is never cut.
        let body = if large {
            // The touch-target minimum sits on an outer box: a centered
            // label is painted centered in its parent's width, so the box
            // around it must hug it.
            rect()
                .min_width(Size::px(Dimen::TOUCH))
                .height(Size::px(64f32.max(label_height + ICON_ROOM)))
                .center()
                .child(
                    rect()
                        .padding((Space::XS, Space::XS))
                        .cross_align(Alignment::Center)
                        .spacing(Space::XS)
                        .child(Icon::new(self.icon).color(icon))
                        .child(text.max_lines(1)),
                )
        } else {
            rect()
                .width(Size::fill())
                .max_width(Size::px(72.))
                .height(Size::px(64.))
                .center()
                .spacing(Space::XS)
                .child(Icon::new(self.icon).color(icon))
                .child(
                    text.width(Size::fill())
                        .text_align(TextAlign::Center)
                        .max_lines(1),
                )
        }
        .corner_radius(Space::LG)
        .border(press.focus_border(palette.accent, true))
        .a11y_builder({
            let active = self.active;
            move |node| node.set_selected(active)
        });
        press.wire(body, AccessibilityRole::Tab, true, self.on_press.as_ref())
    }
}

/// Bottom navigation of the mobile app: a floating, rounded bar with the
/// tabs around a highlighted central "register" action (decision 7A).
///
/// It keeps clear of the home indicator on its own: place it at the bottom
/// of the screen without a [`crate::SafeArea`] below it.
#[derive(Clone, PartialEq, Default)]
pub struct TabBar {
    tabs: Vec<TabItem>,
    center: Option<(Cow<'static, str>, Action)>,
}

impl TabBar {
    /// Empty bar.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a tab. Tabs split evenly around the center action.
    #[must_use]
    pub fn tab(mut self, tab: TabItem) -> Self {
        self.tabs.push(tab);
        self
    }

    /// The central action; `label` is its accessible name.
    #[must_use]
    pub fn center_action(
        mut self,
        label: impl Into<Cow<'static, str>>,
        on_press: impl Into<Action>,
    ) -> Self {
        self.center = Some((label.into(), on_press.into()));
        self
    }
}

impl TabBar {
    /// The size every label fits at, the same for all of them.
    fn use_label_size(&self, large: bool) -> f32 {
        let size = TextRole::Label.style().size * use_environment().clamped_text_scale();
        let window = Platform::get().current_window().root_size.read().width;
        let center = if self.center.is_some() {
            CENTER_SIZE
        } else {
            0.
        };
        let room = 2f32.mul_add(-(Space::LG + Space::SM), window) - center;
        #[expect(clippy::cast_precision_loss, reason = "a handful of tabs")]
        let count = self.tabs.len().max(1) as f32;
        if large {
            // Items hug their labels: together they share the bar.
            let ems: f32 = self.tabs.iter().map(|tab| fit::ems(&tab.label)).sum();
            // (its round ends, and a gap between items, stay clear).
            let room = (2. * Space::SM).mul_add(-count, room) - Space::LG;
            return size.min(room / ems.max(1.));
        }
        let slot = (room / count).min(72.);
        self.tabs
            .iter()
            .fold(size, |size, tab| fit::font_size(&tab.label, size, slot))
    }
}

impl Component for TabBar {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let bottom = use_environment().safe_area.bottom.max(Space::LG) - 2.;
        let half = self.tabs.len().div_ceil(2);
        let (leading, trailing) = self.tabs.split_at(half);
        let large = large_text();
        let label_size = self.use_label_size(large);
        let slot = |tab: &TabItem| {
            let mut tab = tab.clone();
            tab.label_size = Some(label_size);
            if large {
                hugging_slot(tab)
            } else {
                even_slot(tab)
            }
        };
        let bar = if large {
            // Items sized to their labels, spread over the bar; the bar
            // grows with them.
            rect()
                .min_height(Size::px(Dimen::TAB_BAR))
                .padding((Space::XS, Space::SM))
                .main_align(Alignment::SpaceEvenly)
        } else {
            rect()
                .height(Size::px(Dimen::TAB_BAR))
                .content(Content::flex())
        }
        .width(Size::fill())
        .horizontal()
        .cross_align(Alignment::Center)
        .corner_radius(Dimen::TAB_BAR / 2.)
        .background(palette.surface)
        .border(
            Border::new()
                .fill(palette.line)
                .width(Stroke::HAIRLINE)
                .alignment(BorderAlignment::Inner),
        )
        .a11y_role(AccessibilityRole::TabList)
        .children(leading.iter().map(slot))
        .maybe_child(
            self.center
                .clone()
                .map(|(name, on_press)| CenterAction { name, on_press }),
        )
        .children(trailing.iter().map(slot));
        rect()
            .width(Size::fill())
            .padding((0., Space::LG, bottom, Space::LG))
            .child(bar)
    }
}

/// A tab sharing the bar's width with its siblings, centered in its share.
fn even_slot(tab: TabItem) -> Element {
    rect()
        .width(Size::flex(1.))
        .center()
        .child(tab)
        .into_element()
}

/// A tab as wide as its label (text larger than the default).
fn hugging_slot(tab: TabItem) -> Element {
    rect().center().child(tab).into_element()
}

/// Whether the user's text size is above the default: tab items then size
/// to their labels instead of Penpot's fixed 72 x 64 box, so no label is
/// cut. Call it while rendering.
fn large_text() -> bool {
    use_environment().clamped_text_scale() > 1.
}

/// Diameter of the [`CenterAction`].
const CENTER_SIZE: f32 = 52.;

/// The round call-to-action in the middle of the [`TabBar`] and at the top
/// of the [`crate::NavRail`].
#[derive(Clone, PartialEq)]
pub(super) struct CenterAction {
    pub(super) name: Cow<'static, str>,
    pub(super) on_press: Action,
}

impl Component for CenterAction {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let press = use_press();
        let body = rect()
            .width(Size::px(CENTER_SIZE))
            .height(Size::px(CENTER_SIZE))
            .center()
            .corner_radius(CENTER_SIZE / 2.)
            .background(use_press_fill(if press.active() {
                palette.cta_pressed
            } else {
                palette.cta
            }))
            .border(press.focus_border(palette.accent, false))
            .child(
                Icon::new(IconName::Plus)
                    .size(26.)
                    .weight(2.4)
                    .color(palette.on_cta),
            )
            .a11y_alt(self.name.to_string());
        press.wire(body, AccessibilityRole::Button, true, Some(&self.on_press))
    }
}

/// Compact bar of secondary screens: back and title on the same row, an
/// optional trailing action ("Guardar", an icon button).
#[derive(Clone, PartialEq)]
pub struct NavBar {
    title: Cow<'static, str>,
    back_label: Cow<'static, str>,
    on_back: Option<Action>,
    trailing: Vec<Element>,
}

impl NavBar {
    /// Bar titled `title`.
    #[must_use]
    pub fn new(title: impl Into<Cow<'static, str>>) -> Self {
        Self {
            title: title.into(),
            back_label: Cow::Owned(istmo_i18n::t!("uikit-back")),
            on_back: None,
            trailing: Vec::new(),
        }
    }

    /// Shows the back button.
    #[must_use]
    pub fn on_back(mut self, on_back: impl Into<Action>) -> Self {
        self.on_back = Some(on_back.into());
        self
    }

    /// Accessible name of the back button (default: the kit's "Back").
    #[must_use]
    pub fn back_label(mut self, back_label: impl Into<Cow<'static, str>>) -> Self {
        self.back_label = back_label.into();
        self
    }

    /// Element at the end of the row (an icon button, a small button).
    /// Call again to add more.
    #[must_use]
    pub fn trailing(mut self, trailing: impl IntoElement) -> Self {
        self.trailing.push(trailing.into_element());
        self
    }
}

impl Component for NavBar {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let mut room = use_state(|| None::<f32>);
        let size = TextRole::Title2.style().size * use_environment().clamped_text_scale();
        // Words stay whole: the longest one fits beside the actions.
        let size = room().map_or(size, |room| {
            size.min(room / fit::longest_word(&self.title).max(1.))
        });
        rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::Center)
            .child(strut(Dimen::BUTTON))
            .child(
                rect()
                    .width(Size::flex(1.))
                    .horizontal()
                    .content(Content::flex())
                    .cross_align(Alignment::Center)
                    .spacing(Space::MD)
                    .maybe_child(self.on_back.clone().map(|on_press| {
                        IconButton::new(IconName::Back, self.back_label.clone()).on_press(on_press)
                    }))
                    .child(
                        label()
                            .width(Size::flex(1.))
                            .on_sized(move |e: Event<SizedEventData>| {
                                room.set_if_modified(Some(e.area.width()));
                            })
                            .text(self.title.clone())
                            .text_role(TextRole::Title2)
                            .font_size(size)
                            .line_height(TextRole::Title2.style().line_height)
                            .color(palette.ink)
                            .max_lines(fit::use_lines(2))
                            .text_overflow(TextOverflow::Ellipsis)
                            .a11y_role(AccessibilityRole::Heading),
                    )
                    .children(self.trailing.clone()),
            )
    }
}

/// Header of tab roots and desktop pages: an overline (the date), a big
/// title, an optional subtitle and trailing actions.
///
/// Compact width: 30/800 title, overline above. Wider: 28/800 page title
/// with the subtitle under it, the way the desktop boards set it.
#[derive(Clone, PartialEq)]
pub struct LargeTitle {
    title: Cow<'static, str>,
    overline: Option<Cow<'static, str>>,
    subtitle: Option<Cow<'static, str>>,
    trailing: Vec<Element>,
}

impl LargeTitle {
    /// Header reading `title`.
    #[must_use]
    pub fn new(title: impl Into<Cow<'static, str>>) -> Self {
        Self {
            title: title.into(),
            overline: None,
            subtitle: None,
            trailing: Vec::new(),
        }
    }

    /// Small line above the title ("MARTES 18 NOV"); shown in capitals.
    #[must_use]
    pub fn overline(mut self, overline: impl Into<Cow<'static, str>>) -> Self {
        self.overline = Some(overline.into());
        self
    }

    /// Line under the title ("42 activos · 5 necesitan atención").
    #[must_use]
    pub fn subtitle(mut self, subtitle: impl Into<Cow<'static, str>>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// Action at the end of the row. Call again to add more.
    #[must_use]
    pub fn trailing(mut self, trailing: impl IntoElement) -> Self {
        self.trailing.push(trailing.into_element());
        self
    }
}

impl Component for LargeTitle {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let compact = use_width_class() == WidthClass::Compact;
        let title_role = if compact {
            TextRole::Title1
        } else {
            TextRole::PageTitle
        };
        let overline = self.overline.as_ref().map(|text| {
            label()
                .text(text.to_uppercase())
                .text_role(TextRole::Caption)
                .font_weight(700)
                .letter_spacing(0.6)
                .color(palette.ink_subtle)
                .max_lines(1)
        });
        let subtitle = self.subtitle.as_ref().map(|text| {
            label()
                .text(text.clone())
                .text_role(TextRole::Body)
                .color(palette.ink_subtle)
                .max_lines(fit::use_lines(3))
                .text_overflow(TextOverflow::Ellipsis)
        });
        // Large text on a phone: the actions go under the title, which
        // would break inside its words beside them.
        let scale = use_environment().clamped_text_scale();
        // Width of the actions, measured while they are beside the title.
        let mut actions = use_state(|| 0_f32);
        let word = fit::longest_word(&self.title) * title_role.style().size * scale;
        let stacked = compact
            && !self.trailing.is_empty()
            && (scale >= fit::STACKED_FROM || word + *actions.read() > fit::use_row());
        let heading = rect()
            .width(if stacked {
                Size::fill()
            } else {
                Size::flex(1.)
            })
            .spacing(if compact { Space::XS } else { 2. })
            .maybe_child(overline)
            .child(
                label()
                    .width(Size::fill())
                    .text(self.title.clone())
                    .text_role(title_role)
                    .line_height(title_role.style().line_height)
                    .color(palette.ink)
                    .max_lines(fit::use_lines(2))
                    .text_overflow(TextOverflow::Ellipsis)
                    .a11y_role(AccessibilityRole::Heading),
            )
            .maybe_child(subtitle);
        if stacked {
            return rect()
                .width(Size::fill())
                .spacing(Space::MD)
                .child(heading)
                .child(
                    rect()
                        .width(Size::fill())
                        .horizontal()
                        .content(Content::wrap_spacing(Space::SM))
                        .spacing(Space::MD)
                        .children(self.trailing.clone()),
                );
        }
        rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::Center)
            .spacing(Space::MD)
            .child(heading)
            .child(
                rect()
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .spacing(Space::MD)
                    .on_sized(move |e: Event<SizedEventData>| {
                        actions.set_if_modified(e.area.width());
                    })
                    .children(self.trailing.clone()),
            )
    }
}
