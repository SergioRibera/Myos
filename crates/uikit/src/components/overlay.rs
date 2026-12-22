//! Surfaces above the screen: bottom sheets, dialogs, toasts, and the
//! "¿por qué?" explanation sheet. No shadows: a 62 % scrim and a lighter
//! surface carry the elevation.

use std::borrow::Cow;

use freya::prelude::*;

use super::Action;
use super::button::{Button, ButtonKind, ButtonSize};
use super::chip::Chip;
use super::icon_button::{IconButton, IconButtonKind};
use crate::environment::use_environment;
use crate::icon::{Icon, IconName};
use crate::motion::use_fade_on_change;
use crate::responsive::{WidthClass, use_width_class};
use crate::theme::use_theme;
use crate::tokens::{Radius, Space, TextRole, TextRoleExt};

/// Where an overlay draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Presentation {
    /// Over the whole window, on the overlay layer.
    #[default]
    Overlay,
    /// Filling its parent: previews, galleries and tests.
    Inline,
}

/// Full-size layer under an overlay: dims the screen and closes on press.
fn scrim(presentation: Presentation, on_dismiss: Option<&Action>) -> Rect {
    let palette = use_theme().palette;
    let layer = match presentation {
        Presentation::Overlay => rect()
            .layer(Layer::Overlay)
            .position(Position::new_global().top(0.).left(0.))
            .width(Size::window_percent(100.))
            .height(Size::window_percent(100.)),
        Presentation::Inline => rect()
            .position(Position::new_absolute().top(0.).left(0.))
            .width(Size::percent(100.))
            .height(Size::percent(100.)),
    };
    let on_dismiss = on_dismiss.cloned();
    layer
        .background(palette.scrim)
        .maybe(on_dismiss.is_some(), |el| {
            el.on_press(move |e: Event<PressEventData>| {
                e.stop_propagation();
                if let Some(on_dismiss) = &on_dismiss {
                    on_dismiss.call();
                }
            })
        })
}

/// Panel that rises from the bottom on phones (top radius 32, drag
/// handle) and floats centered, 560 px wide, on wider screens. Escape and
/// a press on the scrim dismiss it.
#[derive(Clone, PartialEq)]
pub struct Sheet {
    title: Option<Cow<'static, str>>,
    subtitle: Option<Cow<'static, str>>,
    children: Vec<Element>,
    footer: Option<Element>,
    presentation: Presentation,
    close_label: Cow<'static, str>,
    on_dismiss: Option<Action>,
}

impl Default for Sheet {
    fn default() -> Self {
        Self {
            title: None,
            subtitle: None,
            children: Vec::new(),
            footer: None,
            presentation: Presentation::Overlay,
            close_label: Cow::Owned(istmo_i18n::t!("uikit-close")),
            on_dismiss: None,
        }
    }
}

impl Sheet {
    /// Empty sheet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Heading (24/800).
    #[must_use]
    pub fn title(mut self, title: impl Into<Cow<'static, str>>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Line under the heading.
    #[must_use]
    pub fn subtitle(mut self, subtitle: impl Into<Cow<'static, str>>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// Pinned bottom content: the sheet's main action.
    #[must_use]
    pub fn footer(mut self, footer: impl IntoElement) -> Self {
        self.footer = Some(footer.into_element());
        self
    }

    /// Where it draws.
    #[must_use]
    pub const fn presentation(mut self, presentation: Presentation) -> Self {
        self.presentation = presentation;
        self
    }

    /// Called by Escape, the scrim and the close button.
    #[must_use]
    pub fn on_dismiss(mut self, on_dismiss: impl Into<Action>) -> Self {
        self.on_dismiss = Some(on_dismiss.into());
        self
    }
}

impl ChildrenExt for Sheet {
    fn children_mut(&mut self) -> &mut Vec<Element> {
        &mut self.children
    }
}

impl Sheet {
    /// Title, subtitle and, off phones, the close button.
    fn header(&self, compact: bool) -> Rect {
        let palette = use_theme().palette;
        rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::Start)
            .spacing(Space::MD)
            .child(
                rect()
                    .width(Size::flex(1.))
                    .spacing(Space::XS)
                    .maybe_child(self.title.clone().map(|title| {
                        label()
                            .width(Size::fill())
                            .text(title)
                            .text_role(TextRole::Headline)
                            .line_height(TextRole::Headline.style().line_height)
                            .color(palette.ink)
                            .a11y_role(AccessibilityRole::Heading)
                    }))
                    .maybe_child(self.subtitle.clone().map(|subtitle| {
                        label()
                            .width(Size::fill())
                            .text(subtitle)
                            .text_role(TextRole::Detail)
                            .line_height(TextRole::Detail.style().line_height)
                            .color(palette.ink_subtle)
                    })),
            )
            .maybe_child(
                (!compact)
                    .then(|| self.on_dismiss.clone())
                    .flatten()
                    .map(|on_press| {
                        IconButton::new(IconName::Close, self.close_label.clone())
                            .kind(IconButtonKind::Raised)
                            .size(36.)
                            .on_press(on_press)
                    }),
            )
    }
}

impl Component for Sheet {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let compact = use_width_class() == WidthClass::Compact;
        let bottom = use_environment().safe_area.bottom;
        let opacity = use_fade_on_change(&(), 0.);
        let on_dismiss = self.on_dismiss.clone();
        let header = self.header(compact);
        let handle = compact.then(|| {
            rect()
                .width(Size::fill())
                .center()
                .padding((10., 0., 0., 0.))
                .child(
                    rect()
                        .width(Size::px(40.))
                        .height(Size::px(5.))
                        .corner_radius(2.5)
                        .background(palette.surface_sunken),
                )
        });
        let panel = rect()
            .width(if compact {
                Size::fill()
            } else {
                Size::px(560.)
            })
            .max_height(Size::percent(92.))
            .corner_radius(if compact {
                CornerRadius::new_symmetric(Radius::SHEET, 0.)
            } else {
                CornerRadius::new_all(Radius::CARD)
            })
            .background(palette.surface)
            .color(palette.ink)
            .a11y_role(AccessibilityRole::Dialog)
            .on_press(|e: Event<PressEventData>| e.stop_propagation())
            .on_global_key_down(move |e: Event<KeyboardEventData>| {
                if e.key == Key::Named(NamedKey::Escape)
                    && let Some(on_dismiss) = &on_dismiss
                {
                    on_dismiss.call();
                }
            })
            .maybe_child(handle)
            .child(
                rect()
                    .width(Size::fill())
                    .padding((
                        if compact { 16. } else { Space::XXL },
                        Space::XL,
                        if compact {
                            bottom.max(Space::XL)
                        } else {
                            Space::XXL
                        },
                        Space::XL,
                    ))
                    .spacing(Space::LG)
                    .child(header)
                    .children(self.children.clone())
                    .maybe_child(self.footer.clone()),
            );
        scrim(self.presentation, self.on_dismiss.as_ref())
            .opacity(opacity)
            .content(Content::flex())
            .main_align(if compact {
                Alignment::End
            } else {
                Alignment::Center
            })
            .cross_align(Alignment::Center)
            .child(panel)
    }
}

/// One block of a [`WhySheet`]: what the suggestion is based on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reason {
    /// Block heading ("Tu registro").
    pub label: Cow<'static, str>,
    /// What it says ("2 series en 14 días").
    pub text: Cow<'static, str>,
}

/// "¿Por qué esta sugerencia?" (S1): the data behind a suggestion, the
/// "not medical advice" line, the reasons to dismiss it, and one button to
/// close.
#[derive(Clone, PartialEq)]
pub struct WhySheet {
    title: Cow<'static, str>,
    reasons: Vec<Reason>,
    disclaimer: Cow<'static, str>,
    dismiss_heading: Option<Cow<'static, str>>,
    dismissals: Vec<(Cow<'static, str>, Action)>,
    confirm: Cow<'static, str>,
    presentation: Presentation,
    on_close: Option<Action>,
}

impl WhySheet {
    /// Sheet titled `title`, closed by `confirm` ("Entendido").
    #[must_use]
    pub fn new(
        title: impl Into<Cow<'static, str>>,
        disclaimer: impl Into<Cow<'static, str>>,
        confirm: impl Into<Cow<'static, str>>,
    ) -> Self {
        Self {
            title: title.into(),
            reasons: Vec::new(),
            disclaimer: disclaimer.into(),
            dismiss_heading: None,
            dismissals: Vec::new(),
            confirm: confirm.into(),
            presentation: Presentation::Overlay,
            on_close: None,
        }
    }

    /// Add a block of evidence.
    #[must_use]
    pub fn reason(
        mut self,
        label: impl Into<Cow<'static, str>>,
        text: impl Into<Cow<'static, str>>,
    ) -> Self {
        self.reasons.push(Reason {
            label: label.into(),
            text: text.into(),
        });
        self
    }

    /// Heading of the dismiss reasons ("¿No aplica a ti?").
    #[must_use]
    pub fn dismiss_heading(mut self, heading: impl Into<Cow<'static, str>>) -> Self {
        self.dismiss_heading = Some(heading.into());
        self
    }

    /// A reason to dismiss the suggestion ("Tengo una lesión").
    #[must_use]
    pub fn dismissal(
        mut self,
        label: impl Into<Cow<'static, str>>,
        on_press: impl Into<Action>,
    ) -> Self {
        self.dismissals.push((label.into(), on_press.into()));
        self
    }

    /// Where it draws.
    #[must_use]
    pub const fn presentation(mut self, presentation: Presentation) -> Self {
        self.presentation = presentation;
        self
    }

    /// Called by the confirm button, Escape and the scrim.
    #[must_use]
    pub fn on_close(mut self, on_close: impl Into<Action>) -> Self {
        self.on_close = Some(on_close.into());
        self
    }
}

impl Component for WhySheet {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let blocks = self.reasons.iter().map(|reason| {
            rect()
                .width(Size::fill())
                .padding((Space::MD, 14.))
                .spacing(Space::XS)
                .corner_radius(Radius::ROW)
                .background(palette.surface_raised)
                .child(
                    label()
                        .text(reason.label.clone())
                        .text_role(TextRole::Caption)
                        .font_weight(700)
                        .color(palette.ink_subtle),
                )
                .child(
                    label()
                        .width(Size::fill())
                        .text(reason.text.clone())
                        .text_role(TextRole::Body)
                        .font_weight(600)
                        .line_height(TextRole::Body.style().line_height)
                        .color(palette.ink),
                )
                .into_element()
        });
        let dismissals = (!self.dismissals.is_empty()).then(|| {
            rect()
                .width(Size::fill())
                .spacing(Space::SM)
                .maybe_child(self.dismiss_heading.clone().map(|heading| {
                    label()
                        .text(heading.to_uppercase())
                        .text_role(TextRole::Label)
                        .color(palette.ink_subtle)
                }))
                .child(
                    rect()
                        .width(Size::fill())
                        .horizontal()
                        .content(Content::wrap_spacing(Space::SM))
                        .spacing(Space::SM)
                        .children(self.dismissals.iter().map(|(text, on_press)| {
                            Chip::new(text.clone())
                                .outlined()
                                .on_press(on_press.clone())
                                .into_element()
                        })),
                )
        });
        let confirm = Button::new(ButtonKind::Primary, self.confirm.clone())
            .size(ButtonSize::Large)
            .expanded();
        let confirm = match &self.on_close {
            Some(on_close) => confirm.on_press(on_close.clone()),
            None => confirm,
        };
        let sheet = Sheet::new()
            .title(self.title.clone())
            .presentation(self.presentation)
            .children(blocks)
            .child(
                label()
                    .width(Size::fill())
                    .text(self.disclaimer.clone())
                    .text_role(TextRole::Caption)
                    .font_weight(500)
                    .line_height(TextRole::Caption.style().line_height)
                    .color(palette.ink_subtle),
            )
            .maybe_child(dismissals)
            .footer(confirm);
        match &self.on_close {
            Some(on_close) => sheet.on_dismiss(on_close.clone()),
            None => sheet,
        }
    }
}

/// Importance of a [`Dialog`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DialogKind {
    /// A plain question.
    #[default]
    Neutral,
    /// Irreversible: the icon and the confirm button turn excess.
    Destructive,
}

/// Modal question with up to two actions: "Revocar acceso", "¿Descartar
/// cambios?". Stacked full-width buttons on phones, a right-aligned row on
/// wider screens.
#[derive(Clone, PartialEq)]
pub struct Dialog {
    kind: DialogKind,
    icon: Option<IconName>,
    title: Cow<'static, str>,
    body: Cow<'static, str>,
    confirm: (Cow<'static, str>, Option<Action>),
    cancel: Option<(Cow<'static, str>, Action)>,
    extra: Vec<Element>,
    presentation: Presentation,
}

impl Dialog {
    /// Dialog asking `title`, explaining `body`, confirmed by `confirm`.
    #[must_use]
    pub fn new(
        title: impl Into<Cow<'static, str>>,
        body: impl Into<Cow<'static, str>>,
        confirm: impl Into<Cow<'static, str>>,
    ) -> Self {
        Self {
            kind: DialogKind::Neutral,
            icon: None,
            title: title.into(),
            body: body.into(),
            confirm: (confirm.into(), None),
            cancel: None,
            extra: Vec::new(),
            presentation: Presentation::Overlay,
        }
    }

    /// Importance.
    #[must_use]
    pub const fn kind(mut self, kind: DialogKind) -> Self {
        self.kind = kind;
        self
    }

    /// Icon tile above the title.
    #[must_use]
    pub const fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Called by the confirm button.
    #[must_use]
    pub fn on_confirm(mut self, on_confirm: impl Into<Action>) -> Self {
        self.confirm.1 = Some(on_confirm.into());
        self
    }

    /// The cancel button, also called by Escape and the scrim.
    #[must_use]
    pub fn cancel(
        mut self,
        label: impl Into<Cow<'static, str>>,
        on_cancel: impl Into<Action>,
    ) -> Self {
        self.cancel = Some((label.into(), on_cancel.into()));
        self
    }

    /// Extra content between the text and the buttons (a confirmation
    /// field).
    #[must_use]
    pub fn content(mut self, content: impl IntoElement) -> Self {
        self.extra.push(content.into_element());
        self
    }

    /// Where it draws.
    #[must_use]
    pub const fn presentation(mut self, presentation: Presentation) -> Self {
        self.presentation = presentation;
        self
    }
}

impl Component for Dialog {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let compact = use_width_class() == WidthClass::Compact;
        let opacity = use_fade_on_change(&(), 0.);
        let destructive = self.kind == DialogKind::Destructive;
        let (tile, tint) = if destructive {
            (palette.excess_surface, palette.excess)
        } else {
            (palette.surface_raised, palette.ink)
        };
        let confirm_kind = if destructive {
            ButtonKind::Destructive
        } else {
            ButtonKind::Primary
        };
        let confirm = Button::new(confirm_kind, self.confirm.0.clone());
        let confirm = match &self.confirm.1 {
            Some(on_press) => confirm.on_press(on_press.clone()),
            None => confirm,
        };
        let cancel = self
            .cancel
            .clone()
            .map(|(text, on_press)| Button::ghost(text).on_press(on_press));
        let actions = if compact {
            rect()
                .width(Size::fill())
                .spacing(Space::SM)
                .child(confirm.expanded())
                .maybe_child(cancel.map(Button::expanded))
        } else {
            rect()
                .width(Size::fill())
                .horizontal()
                .main_align(Alignment::End)
                .spacing(Space::SM)
                .maybe_child(cancel)
                .child(confirm)
        };
        let on_cancel = self.cancel.as_ref().map(|(_, action)| action.clone());
        let on_escape = on_cancel.clone();
        let panel = rect()
            .width(if compact {
                Size::fill_minimum()
            } else {
                Size::px(440.)
            })
            .max_width(Size::px(440.))
            .margin((0., Space::XL))
            .padding(Space::XXL)
            .spacing(Space::LG)
            .corner_radius(Radius::CARD)
            .background(palette.surface)
            .color(palette.ink)
            .a11y_role(AccessibilityRole::AlertDialog)
            .on_press(|e: Event<PressEventData>| e.stop_propagation())
            .on_global_key_down(move |e: Event<KeyboardEventData>| {
                if e.key == Key::Named(NamedKey::Escape)
                    && let Some(on_cancel) = &on_escape
                {
                    on_cancel.call();
                }
            })
            .maybe_child(self.icon.map(|icon| {
                rect()
                    .width(Size::px(56.))
                    .height(Size::px(56.))
                    .center()
                    .corner_radius(28.)
                    .background(tile)
                    .child(Icon::new(icon).size(26.).color(tint))
            }))
            .child(
                label()
                    .width(Size::fill())
                    .text(self.title.clone())
                    .text_role(TextRole::Title2)
                    .line_height(TextRole::Title2.style().line_height)
                    .color(palette.ink)
                    .a11y_role(AccessibilityRole::Heading),
            )
            .child(
                label()
                    .width(Size::fill())
                    .text(self.body.clone())
                    .text_role(TextRole::Body)
                    .line_height(TextRole::Body.style().line_height)
                    .color(palette.ink_muted),
            )
            .children(self.extra.clone())
            .child(actions);
        scrim(self.presentation, on_cancel.as_ref())
            .opacity(opacity)
            .center()
            .child(panel)
    }
}

/// Short confirmation at the bottom ("Serie guardada", "Sugerencia
/// descartada · Deshacer"). The caller decides when it goes away; four
/// seconds is the norm, longer when it carries an action.
#[derive(Clone, PartialEq)]
pub struct Toast {
    message: Cow<'static, str>,
    icon: Option<IconName>,
    action: Option<(Cow<'static, str>, Action)>,
}

impl Toast {
    /// Toast saying `message`.
    #[must_use]
    pub fn new(message: impl Into<Cow<'static, str>>) -> Self {
        Self {
            message: message.into(),
            icon: None,
            action: None,
        }
    }

    /// Icon before the message.
    #[must_use]
    pub const fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// One action ("Deshacer").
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

impl Component for Toast {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let opacity = use_fade_on_change(&self.message, 0.);
        let action = self.action.clone().map(|(text, on_press)| ToastAction {
            label: text,
            on_press,
        });
        rect()
            .max_width(Size::px(480.))
            .min_height(Size::px(48.))
            .padding((Space::SM, Space::SM, Space::SM, Space::LG))
            .horizontal()
            .cross_align(Alignment::Center)
            .spacing(Space::MD)
            .corner_radius(24.)
            .background(palette.cta)
            .opacity(opacity)
            .a11y_role(AccessibilityRole::Status)
            .maybe_child(
                self.icon
                    .map(|icon| Icon::new(icon).size(20.).color(palette.on_cta)),
            )
            .child(
                label()
                    .text(self.message.clone())
                    .text_role(TextRole::Detail)
                    .font_weight(600)
                    .color(palette.on_cta)
                    .max_lines(2)
                    .text_overflow(TextOverflow::Ellipsis),
            )
            .maybe_child(action)
    }
}

#[derive(Clone, PartialEq)]
struct ToastAction {
    label: Cow<'static, str>,
    on_press: Action,
}

impl Component for ToastAction {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let press = super::press::use_press();
        let body = rect()
            .height(Size::px(32.))
            .padding((0., Space::MD))
            .center()
            .corner_radius(16.)
            .background(crate::motion::use_press_fill(if press.active() {
                palette.on_cta.with_a(40)
            } else {
                palette.on_cta.with_a(0)
            }))
            .border(press.focus_border(palette.accent, true))
            .child(
                label()
                    .text(self.label.clone())
                    .text_role(TextRole::Detail)
                    .font_weight(800)
                    .color(palette.on_cta),
            );
        press.wire(body, AccessibilityRole::Button, true, Some(&self.on_press))
    }
}
