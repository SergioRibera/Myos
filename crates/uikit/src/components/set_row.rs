use std::borrow::Cow;

use freya::prelude::*;

use super::Action;
use super::press::use_press;
use crate::environment::use_environment;
use crate::icon::{Icon, IconName};
use crate::theme::use_theme;
use crate::tokens::{Palette, Radius, Space, Stroke, TextRole, TextRoleExt};

/// Progress of one set in the live session (Penpot property `Estado`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SetState {
    /// Not reached yet.
    #[default]
    Pending,
    /// The set being performed now.
    Active,
    /// Logged.
    Done,
}

/// Column widths of the set table at the default text size (Penpot
/// `tabla-series`, 390 px wide screen): every column is left aligned and
/// starts where the previous one ends.
struct Columns;

impl Columns {
    /// Inset of the first column from the row's leading edge.
    const LEADING: f32 = 8.;
    /// Inset of the check from the row's trailing edge.
    const TRAILING: f32 = 10.;
    /// Set number.
    const NUMBER: f32 = 54.;
    /// Load, or the whole result of a set without reps.
    const LOAD: f32 = 52.;
    /// Reps.
    const REPS: f32 = 54.;
    /// RIR or RPE.
    const EFFORT: f32 = 48.;
    /// The done check.
    const CHECK: f32 = 28.;
    /// Width the "previous" column needs for its header: the widest
    /// shipped label ("PREVIOUS", "ANTERIOR") in the label role. Penpot
    /// gives it 80 px.
    const PREVIOUS_MIN: f32 = 72.;

    /// Width of the fixed columns at text `scale`.
    fn fixed(scale: f32) -> f32 {
        (Self::NUMBER + Self::LOAD + Self::REPS + Self::EFFORT)
            .mul_add(scale, Self::LEADING + Self::TRAILING + Self::CHECK)
    }

    /// Whether a row `width` px wide holds the columns at text `scale`.
    fn fit(width: f32, scale: f32) -> bool {
        width - Self::fixed(scale) >= Self::PREVIOUS_MIN * scale
    }
}

/// How a [`SetTable`] lays its rows out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Arrangement {
    /// Penpot's columns under a header row.
    #[default]
    Columns,
    /// Each row reads as lines of labelled values, no header: the columns
    /// do not fit at the user's text size.
    Stacked,
}

/// Header labels of a [`SetTable`] ("SERIE", "ANTERIOR", "KG", "REPS",
/// "RPE"), shown in capitals.
#[derive(Clone, PartialEq, Eq)]
pub struct SetColumns {
    set: Cow<'static, str>,
    previous: Cow<'static, str>,
    load: Cow<'static, str>,
    reps: Option<Cow<'static, str>>,
    effort: Cow<'static, str>,
}

impl SetColumns {
    /// Labels of a set without reps: `result` heads one column that spans
    /// the load and reps columns (cardio, swimming).
    #[must_use]
    pub fn new(
        set: impl Into<Cow<'static, str>>,
        previous: impl Into<Cow<'static, str>>,
        result: impl Into<Cow<'static, str>>,
        effort: impl Into<Cow<'static, str>>,
    ) -> Self {
        Self {
            set: set.into(),
            previous: previous.into(),
            load: result.into(),
            reps: None,
            effort: effort.into(),
        }
    }

    /// Splits the result into load (the label given to [`Self::new`]) and
    /// `reps`.
    #[must_use]
    pub fn reps(mut self, reps: impl Into<Cow<'static, str>>) -> Self {
        self.reps = Some(reps.into());
        self
    }
}

/// The set table of the live session: header and [`SetRow`]s on a card
/// (Penpot `tabla-series`).
///
/// At the default text size on a 390 px phone it is Penpot's table. The
/// fixed columns grow with the user's text size; when the "previous" column
/// would be narrower than its header, the table drops the header and every
/// row stacks its values as labelled lines that wrap between words, so no
/// label or value is ever cut.
#[derive(Clone, PartialEq)]
pub struct SetTable {
    columns: SetColumns,
    rows: Vec<SetRow>,
}

impl SetTable {
    /// Table headed by `columns`.
    #[must_use]
    pub const fn new(columns: SetColumns) -> Self {
        Self {
            columns,
            rows: Vec::new(),
        }
    }

    /// Add a row.
    #[must_use]
    pub fn row(mut self, row: SetRow) -> Self {
        self.rows.push(row);
        self
    }

    /// Add rows.
    #[must_use]
    pub fn rows(mut self, rows: impl IntoIterator<Item = SetRow>) -> Self {
        self.rows.extend(rows);
        self
    }
}

impl Component for SetTable {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let scale = use_environment().clamped_text_scale();
        let mut width = use_state(|| None::<f32>);
        // Rows fill the card inside its 8 px padding.
        let arrangement = match width() {
            Some(card) if !Columns::fit(2f32.mul_add(-Space::SM, card), scale) => {
                Arrangement::Stacked
            }
            Some(_) | None => Arrangement::Columns,
        };
        let header = (arrangement == Arrangement::Columns).then(|| {
            let columns = &self.columns;
            let cell = |text: &Cow<'static, str>, width: Size| {
                label()
                    .width(width)
                    .text(text.to_uppercase())
                    .text_role(TextRole::Label)
                    .line_height(TextRole::Label.style().line_height)
                    .color(palette.ink_subtle)
                    .max_lines(1)
            };
            rect()
                .width(Size::fill())
                .padding((Space::SM, Columns::TRAILING, 6.8, Columns::LEADING))
                .horizontal()
                .content(Content::flex())
                .child(cell(&columns.set, Size::px(Columns::NUMBER * scale)))
                .child(cell(&columns.previous, Size::flex(1.)))
                .child(cell(
                    &columns.load,
                    load_width(columns.reps.is_some(), scale),
                ))
                .maybe_child(
                    columns
                        .reps
                        .as_ref()
                        .map(|reps| cell(reps, Size::px(Columns::REPS * scale))),
                )
                .child(cell(&columns.effort, Size::px(Columns::EFFORT * scale)))
                .child(rect().width(Size::px(Columns::CHECK)))
        });
        rect()
            .width(Size::fill())
            .padding(Space::SM)
            .spacing(Space::XS)
            .corner_radius(Radius::CARD)
            .background(palette.surface)
            .on_sized(move |e: Event<SizedEventData>| {
                width.set_if_modified(Some(e.area.width()));
            })
            .maybe_child(header)
            .children(self.rows.iter().cloned().map(|row| {
                SetRow {
                    arrangement,
                    labels: Some(self.columns.clone()),
                    ..row
                }
                .into_element()
            }))
    }
}

/// Width of the load column; it takes the reps column too when there are
/// no reps.
fn load_width(reps: bool, scale: f32) -> Size {
    if reps {
        Size::px(Columns::LOAD * scale)
    } else {
        Size::px((Columns::LOAD + Columns::REPS) * scale)
    }
}

/// One row of the set table (Penpot component `Fila de serie`).
///
/// Number, previous result, load, reps, effort and the done check. Values
/// come formatted; the row only lays them out. Put rows in a [`SetTable`],
/// which heads them and picks their arrangement.
#[derive(Clone, PartialEq)]
pub struct SetRow {
    number: u16,
    previous: Option<Cow<'static, str>>,
    load: Cow<'static, str>,
    reps: Option<Cow<'static, str>>,
    effort: Option<Cow<'static, str>>,
    state: SetState,
    on_toggle: Option<Action>,
    arrangement: Arrangement,
    labels: Option<SetColumns>,
}

impl SetRow {
    /// Row `number` with its target or logged result: the load of a
    /// strength set (add [`Self::reps`]) or the whole result of a set
    /// without reps ("5,2 km · 25:00").
    #[must_use]
    pub fn new(number: u16, result: impl Into<Cow<'static, str>>) -> Self {
        Self {
            number,
            previous: None,
            load: result.into(),
            reps: None,
            effort: None,
            state: SetState::Pending,
            on_toggle: None,
            arrangement: Arrangement::Columns,
            labels: None,
        }
    }

    /// Reps of a strength set.
    #[must_use]
    pub fn reps(mut self, reps: impl Into<Cow<'static, str>>) -> Self {
        self.reps = Some(reps.into());
        self
    }

    /// Last session's result for this set ("22 × 9").
    #[must_use]
    pub fn previous(mut self, previous: impl Into<Cow<'static, str>>) -> Self {
        self.previous = Some(previous.into());
        self
    }

    /// RIR or RPE once logged; shows "·" while empty.
    #[must_use]
    pub fn effort(mut self, effort: impl Into<Cow<'static, str>>) -> Self {
        self.effort = Some(effort.into());
        self
    }

    /// Progress.
    #[must_use]
    pub const fn state(mut self, state: SetState) -> Self {
        self.state = state;
        self
    }

    /// Called by the check; mark done or undo here.
    #[must_use]
    pub fn on_toggle(mut self, on_toggle: impl Into<Action>) -> Self {
        self.on_toggle = Some(on_toggle.into());
        self
    }
}

struct RowColors {
    fill: Color,
    outline: Option<Color>,
    number: Color,
    value: Color,
}

impl SetState {
    const fn colors(self, palette: &Palette) -> RowColors {
        match self {
            Self::Pending => RowColors {
                fill: palette.surface,
                outline: None,
                number: palette.ink_subtle,
                value: palette.ink_subtle,
            },
            Self::Active => RowColors {
                fill: palette.surface_raised,
                outline: Some(palette.ink),
                number: palette.accent,
                value: palette.ink,
            },
            Self::Done => RowColors {
                fill: palette.surface,
                outline: None,
                number: palette.ink,
                value: palette.ink,
            },
        }
    }
}

fn cell(text: Cow<'static, str>, width: Size, role: TextRole, color: Color) -> Label {
    label()
        .width(width)
        .text(text)
        .text_role(role)
        .line_height(1.2)
        .font_tabular()
        .color(color)
        .max_lines(1)
}

impl Component for SetRow {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let scale = use_environment().clamped_text_scale();
        let colors = self.state.colors(palette);
        let effort = self.effort.clone().unwrap_or(Cow::Borrowed("·"));
        let effort_color = if self.effort.is_some() {
            colors.value
        } else {
            palette.ink_subtle
        };
        let row = rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::Center)
            .corner_radius(Radius::ROW)
            .background(colors.fill)
            .border(colors.outline.map(|fill| {
                Border::new()
                    .fill(fill)
                    .width(Stroke::REGULAR)
                    .alignment(BorderAlignment::Inner)
            }));
        let check = DoneCheck {
            state: self.state,
            on_toggle: self.on_toggle.clone(),
        };
        let previous = self.previous.clone().unwrap_or(Cow::Borrowed("—"));
        match self.arrangement {
            Arrangement::Columns => row
                .height(Size::px(TextRole::BodyStrong.control_height(44.)))
                .padding((0., Columns::TRAILING, 0., Columns::LEADING))
                .child(cell(
                    self.number.to_string().into(),
                    Size::px(Columns::NUMBER * scale),
                    TextRole::BodyStrong,
                    colors.number,
                ))
                .child(cell(
                    previous,
                    Size::flex(1.),
                    TextRole::Detail,
                    palette.ink_subtle,
                ))
                .child(cell(
                    self.load.clone(),
                    load_width(self.reps.is_some(), scale),
                    TextRole::BodyStrong,
                    colors.value,
                ))
                .maybe_child(self.reps.clone().map(|reps| {
                    cell(
                        reps,
                        Size::px(Columns::REPS * scale),
                        TextRole::BodyStrong,
                        colors.value,
                    )
                }))
                .child(cell(
                    effort,
                    Size::px(Columns::EFFORT * scale),
                    TextRole::BodyStrong,
                    effort_color,
                ))
                .child(check),
            Arrangement::Stacked => row
                .padding((Space::SM, Columns::TRAILING, Space::SM, Space::MD))
                .spacing(Space::SM)
                .child(self.stacked_lines(palette, scale, &colors, previous))
                .child(check),
        }
    }
}

impl SetRow {
    /// The values as labelled lines that wrap between words: "SERIE 3",
    /// "KG 24 REPS 10 RPE 7", "ANTERIOR 22 × 9".
    fn stacked_lines(
        &self,
        palette: &Palette,
        scale: f32,
        colors: &RowColors,
        previous: Cow<'static, str>,
    ) -> Rect {
        let effort = self.effort.clone().unwrap_or(Cow::Borrowed("·"));
        let effort_color = if self.effort.is_some() {
            colors.value
        } else {
            palette.ink_subtle
        };
        let labels = self.labels.clone();
        let caption = |text: &Cow<'static, str>| {
            Span::new(format!("{}\u{a0}", text.to_uppercase()))
                .font_size(TextRole::Label.style().size * scale)
                .font_weight(TextRole::Label.style().weight)
                .letter_spacing(TextRole::Label.style().letter_spacing)
                .color(palette.ink_subtle)
        };
        let value = |text: Cow<'static, str>, color: Color| {
            Span::new(text.into_owned())
                .font_size(TextRole::BodyStrong.style().size * scale)
                .font_weight(TextRole::BodyStrong.style().weight)
                .color(color)
        };
        let gap = || Span::new("   ");
        let mut values = paragraph()
            .width(Size::fill())
            .font_family(crate::tokens::FONT_FAMILY)
            .line_height(1.3);
        if let Some(labels) = &labels {
            values = values.span(caption(&labels.load));
        }
        values = values.span(value(self.load.clone(), colors.value));
        if let Some(reps) = self.reps.clone() {
            values = values.span(gap());
            if let Some(label) = labels.as_ref().and_then(|l| l.reps.as_ref()) {
                values = values.span(caption(label));
            }
            values = values.span(value(reps, colors.value));
        }
        values = values.span(gap());
        if let Some(labels) = &labels {
            values = values.span(caption(&labels.effort));
        }
        values = values.span(value(effort, effort_color));
        let mut heading = paragraph()
            .width(Size::fill())
            .font_family(crate::tokens::FONT_FAMILY)
            .line_height(1.3);
        if let Some(labels) = &labels {
            heading = heading.span(caption(&labels.set));
        }
        heading = heading.span(value(self.number.to_string().into(), colors.number));
        let mut before = paragraph()
            .width(Size::fill())
            .font_family(crate::tokens::FONT_FAMILY)
            .line_height(1.3);
        if let Some(labels) = &labels {
            before = before.span(caption(&labels.previous));
        }
        before = before.span(
            Span::new(previous.into_owned())
                .font_size(TextRole::Detail.style().size * scale)
                .font_weight(TextRole::Detail.style().weight)
                .color(palette.ink_subtle),
        );
        rect()
            .width(Size::flex(1.))
            .spacing(2.)
            .child(heading)
            .child(values)
            .child(before)
    }
}

/// The 28 px circle at the end of a [`SetRow`].
#[derive(Clone, PartialEq)]
struct DoneCheck {
    state: SetState,
    on_toggle: Option<Action>,
}

impl Component for DoneCheck {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let press = use_press();
        let base = rect()
            .width(Size::px(28.))
            .height(Size::px(28.))
            .center()
            .corner_radius(14.);
        let ring = match self.state {
            SetState::Done => None,
            SetState::Active => Some(palette.ink_muted),
            SetState::Pending if press.active() => Some(palette.ink_muted),
            SetState::Pending => Some(palette.surface_sunken),
        };
        let border = press.focus_border(palette.accent, false).or_else(|| {
            ring.map(|fill| {
                Border::new()
                    .fill(fill)
                    .width(Stroke::REGULAR)
                    .alignment(BorderAlignment::Inner)
            })
        });
        let body = base
            .border(border)
            .maybe(self.state == SetState::Done, |el| {
                el.background(palette.ground).child(
                    Icon::new(IconName::Check)
                        .size(18.)
                        .weight(2.6)
                        .color(palette.accent),
                )
            })
            .a11y_builder({
                let done = self.state == SetState::Done;
                move |node| node.set_toggled(done.into())
            });
        press.wire(
            body,
            AccessibilityRole::CheckBox,
            true,
            self.on_toggle.as_ref(),
        )
    }
}
