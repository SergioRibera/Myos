//! Charts drawn the proposal's way: one accent series on quiet grids,
//! labels in 11 px overline type, estimates as dashed lines inside a band.
//!
//! - [`LineChart`]: a trend (estimated 1RM, body weight), with highlighted
//!   records, shaded spans (deload weeks), a value tooltip, and an optional
//!   projection band (N5 "Proyección").
//! - [`BarChart`]: one value per period (sets per week of a muscle).
//! - [`RangeBars`]: volume per muscle against its range (M5).
//! - [`Heatmap`]: a grid of intensities (retention cohorts, training
//!   calendar).
//!
//! Every chart takes an accessible summary: screen readers get the
//! sentence, not the pixels.

use std::borrow::Cow;

use freya::engine::prelude::{
    Paint, PaintCap, PaintStyle, PathBuilder, PathEffect, Rect as SkRect,
};
use freya::prelude::*;

use super::badge::Signal;
use crate::environment::use_environment;
use crate::responsive::{WidthClass, use_width_class};
use crate::theme::use_theme;
use crate::tokens::{Space, Stroke, TextRole, TextRoleExt};

/// Projected value at one future step: the likely value and the band
/// around it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Projected {
    /// Low edge of the band.
    pub low: f32,
    /// Most likely value.
    pub mid: f32,
    /// High edge of the band.
    pub high: f32,
}

/// A shaded span of the timeline ("descarga").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    /// First index covered.
    pub from: usize,
    /// Last index covered.
    pub to: usize,
    /// Label at the top of the span.
    pub label: Cow<'static, str>,
}

/// Trend line over time.
#[derive(Clone, PartialEq)]
pub struct LineChart {
    values: Vec<f32>,
    projection: Vec<Projected>,
    highlights: Vec<usize>,
    spans: Vec<Span>,
    x_labels: Vec<(usize, Cow<'static, str>)>,
    tooltip: Option<(usize, Cow<'static, str>)>,
    summary: Cow<'static, str>,
    height: f32,
}

/// Room above the plot for the tooltip, and below it for the x labels.
const PLOT_TOP: f32 = 40.;
const PLOT_BOTTOM: f32 = 30.;
const PLOT_SIDE: f32 = 14.;

impl LineChart {
    /// Chart of `values` (oldest first), summarized for screen readers by
    /// `summary` ("1RM estimado de sentadilla: de 104 a 112 kg en 8
    /// semanas").
    #[must_use]
    pub fn new(values: Vec<f32>, summary: impl Into<Cow<'static, str>>) -> Self {
        Self {
            values,
            projection: Vec::new(),
            highlights: Vec::new(),
            spans: Vec::new(),
            x_labels: Vec::new(),
            tooltip: None,
            summary: summary.into(),
            height: 196.,
        }
    }

    /// Future steps after the last value: drawn dashed in a band, and the
    /// history line turns ink so the estimate reads as the accent.
    #[must_use]
    pub fn projection(mut self, projection: Vec<Projected>) -> Self {
        self.projection = projection;
        self
    }

    /// Indexes drawn as open rings (records).
    #[must_use]
    pub fn highlights(mut self, highlights: Vec<usize>) -> Self {
        self.highlights = highlights;
        self
    }

    /// Shaded spans.
    #[must_use]
    pub fn spans(mut self, spans: Vec<Span>) -> Self {
        self.spans = spans;
        self
    }

    /// Labels under the timeline at the given indexes ("sep", "oct",
    /// "hoy").
    #[must_use]
    pub fn x_labels(mut self, labels: Vec<(usize, Cow<'static, str>)>) -> Self {
        self.x_labels = labels;
        self
    }

    /// Value pill above the point at `index` ("112 kg · hoy").
    #[must_use]
    pub fn tooltip(mut self, index: usize, text: impl Into<Cow<'static, str>>) -> Self {
        self.tooltip = Some((index, text.into()));
        self
    }

    /// Total height (default 196).
    #[must_use]
    pub const fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    /// Lowest and highest value drawn, padded so lines do not touch the
    /// plot edges.
    fn y_range(&self) -> (f32, f32) {
        let all = self.values.iter().copied().chain(
            self.projection
                .iter()
                .flat_map(|step| [step.low, step.mid, step.high]),
        );
        let (low, high) = all
            .filter(|value| value.is_finite())
            .fold((f32::MAX, f32::MIN), |(low, high), value| {
                (low.min(value), high.max(value))
            });
        if low > high {
            return (0., 1.);
        }
        let pad = ((high - low) * 0.12).max(0.5);
        (low - pad, high + pad)
    }
}

/// Maps timeline indexes and values to points of the plot area.
#[derive(Debug, Clone, Copy)]
struct Plot {
    width: f32,
    height: f32,
    steps: usize,
    low: f32,
    high: f32,
}

impl Plot {
    #[expect(
        clippy::cast_precision_loss,
        reason = "a chart has a few hundred points at most"
    )]
    fn x(&self, index: usize) -> f32 {
        let inner = PLOT_SIDE.mul_add(-2., self.width);
        let steps = self.steps.saturating_sub(1).max(1) as f32;
        (index as f32 / steps).mul_add(inner, PLOT_SIDE)
    }

    fn y(&self, value: f32) -> f32 {
        let inner = self.height - PLOT_TOP - PLOT_BOTTOM;
        let t = (value - self.low) / (self.high - self.low).max(f32::EPSILON);
        (1. - t).mul_add(inner, PLOT_TOP)
    }
}

/// Colors of a [`LineChart`] drawing.
#[derive(Debug, Clone, Copy)]
struct LineColors {
    grid: Color,
    line: Color,
    accent: Color,
    ground: Color,
    shade: Color,
}

/// Paint spans, grid, projection band, line and points of a [`LineChart`].
fn draw_line_chart(
    canvas: &freya::engine::prelude::Canvas,
    plot: Plot,
    values: &[f32],
    projection: &[Projected],
    highlights: &[usize],
    spans: &[(usize, usize)],
    colors: LineColors,
) {
    let LineColors {
        grid,
        line,
        accent,
        ground,
        shade,
    } = colors;
    let projecting = !projection.is_empty();
    let mut paint = Paint::default();
    paint.set_anti_alias(true);

    paint.set_style(PaintStyle::Fill);
    paint.set_color(shade);
    for (from, to) in spans {
        let rect = SkRect::new(
            plot.x(*from),
            PLOT_TOP - 8.,
            plot.x(*to),
            plot.height - PLOT_BOTTOM,
        );
        canvas.draw_rect(rect, &paint);
    }

    paint.set_style(PaintStyle::Stroke);
    paint.set_stroke_width(Stroke::HAIRLINE);
    paint.set_color(grid);
    for step in 1..=3u8 {
        let y = (plot.height - PLOT_TOP - PLOT_BOTTOM).mul_add(f32::from(step) / 4., PLOT_TOP);
        canvas.draw_line((PLOT_SIDE, y), (plot.width - PLOT_SIDE, y), &paint);
    }

    let last = values.len().saturating_sub(1);
    if projecting && let Some(last_value) = values.last().copied() {
        paint.set_color(grid);
        canvas.draw_line(
            (plot.x(last), PLOT_TOP - 8.),
            (plot.x(last), plot.height - PLOT_BOTTOM),
            &paint,
        );
        let mut band = PathBuilder::new();
        band.move_to((plot.x(last), plot.y(last_value)));
        for (offset, step) in projection.iter().enumerate() {
            band.line_to((plot.x(last + offset + 1), plot.y(step.high)));
        }
        for (offset, step) in projection.iter().enumerate().rev() {
            band.line_to((plot.x(last + offset + 1), plot.y(step.low)));
        }
        band.close();
        paint.set_style(PaintStyle::Fill);
        paint.set_color(accent.with_a(41));
        canvas.draw_path(&band.detach(), &paint);

        let mut mid = PathBuilder::new();
        mid.move_to((plot.x(last), plot.y(last_value)));
        for (offset, step) in projection.iter().enumerate() {
            mid.line_to((plot.x(last + offset + 1), plot.y(step.mid)));
        }
        paint.set_style(PaintStyle::Stroke);
        paint.set_stroke_width(Stroke::STRONG);
        paint.set_color(accent);
        paint.set_path_effect(PathEffect::dash(&[6., 5.], 0.));
        canvas.draw_path(&mid.detach(), &paint);
        paint.set_path_effect(None);
    }

    if let Some(first) = values.first() {
        let mut path = PathBuilder::new();
        path.move_to((plot.x(0), plot.y(*first)));
        for (index, value) in values.iter().enumerate().skip(1) {
            path.line_to((plot.x(index), plot.y(*value)));
        }
        paint.set_style(PaintStyle::Stroke);
        paint.set_stroke_cap(PaintCap::Round);
        paint.set_stroke_width(if projecting { 2.5 } else { 3. });
        paint.set_color(line);
        canvas.draw_path(&path.detach(), &paint);
    }

    for (index, value) in values.iter().enumerate() {
        let center = (plot.x(index), plot.y(*value));
        if highlights.contains(&index) {
            paint.set_style(PaintStyle::Fill);
            paint.set_color(ground);
            canvas.draw_circle(center, 6., &paint);
            paint.set_style(PaintStyle::Stroke);
            paint.set_stroke_width(2.5);
            paint.set_color(accent);
            canvas.draw_circle(center, 6., &paint);
        } else if index == last && projecting {
            paint.set_style(PaintStyle::Fill);
            paint.set_color(accent);
            canvas.draw_circle(center, 5., &paint);
        } else if !projecting {
            paint.set_style(PaintStyle::Fill);
            paint.set_color(accent);
            canvas.draw_circle(center, 2.5, &paint);
        }
    }
}

impl LineChart {
    /// The value pill above the point at `index`, kept inside the chart.
    fn tooltip_pill(&self, plot: Plot, width: f32, index: usize, text: Cow<'static, str>) -> Rect {
        let palette = use_theme().palette;
        let value = self.values.get(index).copied().unwrap_or(plot.low);
        let x = plot.x(index).clamp(70., (width - 70.).max(70.));
        rect()
            .position(
                Position::new_absolute()
                    .top((plot.y(value) - 46.).max(2.))
                    .left(x - 70.),
            )
            .width(Size::px(140.))
            .center()
            .child(
                rect()
                    .height(Size::px(30.))
                    .padding((0., Space::MD))
                    .center()
                    .corner_radius(15.)
                    .background(palette.cta)
                    .child(
                        label()
                            .text(text)
                            .text_role(TextRole::Caption)
                            .font_weight(800)
                            .color(palette.on_cta)
                            .max_lines(1),
                    ),
            )
    }
}

impl Component for LineChart {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let mut size = use_state(|| Size2D::new(0., 0.));
        let (low, high) = self.y_range();
        let measured = *size.read();
        let plot = Plot {
            width: measured.width,
            height: self.height,
            steps: self.values.len() + self.projection.len(),
            low,
            high,
        };
        let values = self.values.clone();
        let projection = self.projection.clone();
        let highlights = self.highlights.clone();
        let spans: Vec<(usize, usize)> =
            self.spans.iter().map(|span| (span.from, span.to)).collect();
        let colors = LineColors {
            grid: palette.surface_sunken,
            line: if projection.is_empty() {
                palette.accent
            } else {
                palette.ink
            },
            accent: palette.accent,
            ground: palette.surface,
            shade: palette.surface_raised,
        };
        let painter = RenderCallback::new(move |ctx: &mut FillRenderContext| {
            if let RenderTarget::Background { canvas, .. } = &ctx.target {
                let plot = Plot {
                    width: ctx.size.width,
                    ..plot
                };
                draw_line_chart(
                    canvas,
                    plot,
                    &values,
                    &projection,
                    &highlights,
                    &spans,
                    colors,
                );
            }
        });
        let label_at = |index: usize, text: Cow<'static, str>, top: f32, color: Color| {
            // Centered on its point, kept inside the chart at both ends.
            let left = plot.x(index) - LABEL_WIDTH / 2.;
            let room = (measured.width - LABEL_WIDTH).max(0.);
            let align = if left < 0. {
                Alignment::Start
            } else if left > room {
                Alignment::End
            } else {
                Alignment::Center
            };
            rect()
                .position(Position::new_absolute().top(top).left(left.clamp(0., room)))
                .width(Size::px(LABEL_WIDTH))
                .cross_align(align)
                .child(
                    label()
                        .text(text)
                        .text_role(TextRole::Label)
                        .letter_spacing(0.)
                        .font_weight(700)
                        .color(color)
                        .max_lines(1),
                )
                .into_element()
        };
        let ready = measured.width > 0.;
        let x_labels = self.x_labels.iter().filter(|_| ready).map(|(index, text)| {
            label_at(*index, text.clone(), self.height - 22., palette.ink_subtle)
        });
        let span_labels = self.spans.iter().filter(|_| ready).map(|span| {
            label_at(
                usize::midpoint(span.from, span.to),
                span.label.clone(),
                PLOT_TOP - 6.,
                palette.deficit,
            )
        });
        let tooltip = self
            .tooltip
            .clone()
            .filter(|_| ready)
            .map(|(index, text)| self.tooltip_pill(plot, measured.width, index, text));
        rect()
            .width(Size::fill())
            .height(Size::px(self.height))
            .background(painter)
            .on_sized(move |e: Event<SizedEventData>| size.set_if_modified(e.area.size))
            .a11y_role(AccessibilityRole::Figure)
            .a11y_alt(self.summary.to_string())
            .children(span_labels)
            .children(x_labels)
            .maybe_child(tooltip)
    }
}

/// A small trend without axes (Yo's weight card): the line in ink and the
/// last value as an accent dot.
#[derive(Clone, PartialEq)]
pub struct Sparkline {
    values: Vec<f32>,
    summary: Cow<'static, str>,
    height: f32,
}

impl Sparkline {
    /// Line through `values` (oldest first), summarized for screen readers
    /// by `summary`.
    #[must_use]
    pub fn new(values: Vec<f32>, summary: impl Into<Cow<'static, str>>) -> Self {
        Self {
            values,
            summary: summary.into(),
            height: 62.,
        }
    }

    /// Height (default 62, Penpot's weight card).
    #[must_use]
    pub const fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }
}

impl Component for Sparkline {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let values: Vec<f32> = self
            .values
            .iter()
            .copied()
            .filter(|value| value.is_finite())
            .collect();
        let (low, high) = values
            .iter()
            .fold((f32::MAX, f32::MIN), |(low, high), value| {
                (low.min(*value), high.max(*value))
            });
        let line = palette.ink;
        let dot = palette.accent;
        let painter = RenderCallback::new(move |ctx: &mut FillRenderContext| {
            let RenderTarget::Background { canvas, .. } = &ctx.target else {
                return;
            };
            if values.len() < 2 {
                return;
            }
            let radius = 4.;
            let width = 2f32.mul_add(-radius, ctx.size.width).max(1.);
            let height = 2f32.mul_add(-radius, ctx.size.height).max(1.);
            let span = (high - low).max(f32::EPSILON);
            #[expect(clippy::cast_precision_loss, reason = "a handful of points")]
            let step = width / (values.len() - 1) as f32;
            let point = |index: usize, value: f32| {
                #[expect(clippy::cast_precision_loss, reason = "a handful of points")]
                let x = (index as f32).mul_add(step, radius);
                let y = height.mul_add(1. - (value - low) / span, radius);
                (x, y)
            };
            let mut path = PathBuilder::new();
            for (index, value) in values.iter().enumerate() {
                let (x, y) = point(index, *value);
                if index == 0 {
                    path.move_to((x, y));
                } else {
                    path.line_to((x, y));
                }
            }
            let mut stroke = Paint::default();
            stroke.set_anti_alias(true);
            stroke.set_style(PaintStyle::Stroke);
            stroke.set_stroke_width(2.);
            stroke.set_stroke_cap(PaintCap::Round);
            stroke.set_color(line);
            canvas.draw_path(&path.detach(), &stroke);
            if let Some(value) = values.last() {
                let (x, y) = point(values.len() - 1, *value);
                stroke.set_style(PaintStyle::Fill);
                stroke.set_color(dot);
                canvas.draw_circle((x, y), radius, &stroke);
            }
        });
        rect()
            .width(Size::fill())
            .height(Size::px(self.height))
            .background(painter)
            .a11y_role(AccessibilityRole::Figure)
            .a11y_alt(self.summary.to_string())
    }
}

/// One bar of a [`BarChart`].
#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    /// Value; bars scale to the largest.
    pub value: f32,
    /// Color meaning.
    pub signal: Signal,
    /// Label under the bar ("S1"), or empty.
    pub label: Cow<'static, str>,
}

/// One bar per period (MD1 "Últimas 8 semanas"), optionally against a
/// target band.
#[derive(Clone, PartialEq)]
pub struct BarChart {
    bars: Vec<Bar>,
    band: Option<(f32, f32)>,
    summary: Cow<'static, str>,
    height: f32,
}

impl BarChart {
    /// Chart of `bars`, oldest first, summarized by `summary`.
    #[must_use]
    pub fn new(bars: Vec<Bar>, summary: impl Into<Cow<'static, str>>) -> Self {
        Self {
            bars,
            band: None,
            summary: summary.into(),
            height: 56.,
        }
    }

    /// Target range drawn as a dashed band behind the bars.
    #[must_use]
    pub const fn band(mut self, low: f32, high: f32) -> Self {
        self.band = Some((low, high));
        self
    }

    /// Height of the tallest bar (default 56).
    #[must_use]
    pub const fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }
}

impl Component for BarChart {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let top = self
            .bars
            .iter()
            .map(|bar| bar.value)
            .chain(self.band.map(|(_, high)| high))
            .fold(0_f32, f32::max)
            .max(f32::EPSILON);
        let height = self.height;
        let labelled = self.bars.iter().any(|bar| !bar.label.is_empty());
        let band = self.band.map(|(low, high)| {
            let line = palette.ink_subtle;
            let painter = RenderCallback::new(move |ctx: &mut FillRenderContext| {
                if let RenderTarget::Background { canvas, .. } = &ctx.target {
                    let mut paint = Paint::default();
                    paint.set_anti_alias(true);
                    paint.set_style(PaintStyle::Stroke);
                    paint.set_stroke_width(Stroke::HAIRLINE);
                    paint.set_color(line);
                    paint.set_path_effect(PathEffect::dash(&[4., 4.], 0.));
                    for value in <[f32; 2]>::from((low, high)) {
                        let y = height - height * value / top;
                        canvas.draw_line((0., y), (ctx.size.width, y), &paint);
                    }
                }
            });
            rect()
                .position(Position::new_absolute().top(0.).left(0.))
                .width(Size::fill())
                .height(Size::px(height))
                .background(painter)
        });
        let bars = self.bars.iter().map(|bar| {
            let value = if bar.value.is_finite() {
                bar.value.max(0.)
            } else {
                0.
            };
            let color = match bar.signal {
                Signal::Neutral => palette.ink_subtle,
                Signal::Positive | Signal::Deficit | Signal::Excess => bar.signal.ink(palette),
            };
            rect()
                .width(Size::flex(1.))
                .cross_align(Alignment::Center)
                .spacing(Space::XS)
                .child(
                    rect()
                        .width(Size::fill())
                        .height(Size::px(height))
                        .main_align(Alignment::End)
                        .child(
                            rect()
                                .width(Size::fill())
                                .height(Size::px((height * value / top).max(4.)))
                                .corner_radius(6.)
                                .background(color),
                        ),
                )
                .maybe_child(labelled.then(|| {
                    label()
                        .text(bar.label.clone())
                        .text_role(TextRole::Label)
                        .letter_spacing(0.)
                        .color(palette.ink_subtle)
                        .max_lines(1)
                }))
                .into_element()
        });
        rect()
            .width(Size::fill())
            .a11y_role(AccessibilityRole::Figure)
            .a11y_alt(self.summary.to_string())
            .maybe_child(band)
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .spacing(Space::MD)
                    .children(bars),
            )
    }
}

/// One column of [`StackedBars`]: its parts bottom first, and its label.
#[derive(Debug, Clone, PartialEq)]
pub struct Stack {
    /// Parts, bottom first: value and color.
    pub parts: Vec<(f32, Color)>,
    /// Label under the column ("S1"), or empty.
    pub label: Cow<'static, str>,
}

/// Columns of stacked parts scaled to the tallest column (D1 "Series por
/// semana": push, pull and legs per week).
#[derive(Clone, PartialEq)]
pub struct StackedBars {
    stacks: Vec<Stack>,
    summary: Cow<'static, str>,
    height: f32,
}

impl StackedBars {
    /// Chart of `stacks`, oldest first, summarized by `summary`.
    #[must_use]
    pub fn new(stacks: Vec<Stack>, summary: impl Into<Cow<'static, str>>) -> Self {
        Self {
            stacks,
            summary: summary.into(),
            height: 150.,
        }
    }

    /// Height of the tallest column (default 150).
    #[must_use]
    pub const fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }
}

impl Component for StackedBars {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let total = |stack: &Stack| -> f32 {
            stack
                .parts
                .iter()
                .map(|(value, _)| if value.is_finite() { value.max(0.) } else { 0. })
                .sum()
        };
        let top = self
            .stacks
            .iter()
            .map(total)
            .fold(0_f32, f32::max)
            .max(f32::EPSILON);
        let height = self.height;
        let columns = self.stacks.iter().map(|stack| {
            // Parts are drawn top first in a column that ends at the
            // baseline; a 2 px gap separates them as in the board.
            let parts = stack.parts.iter().rev().filter_map(|(value, color)| {
                let value = if value.is_finite() { value.max(0.) } else { 0. };
                (value > 0.).then(|| {
                    rect()
                        .width(Size::fill())
                        .height(Size::px((height * value / top - 2.).max(2.)))
                        .corner_radius(4.)
                        .background(*color)
                        .into_element()
                })
            });
            rect()
                .width(Size::flex(1.))
                .cross_align(Alignment::Center)
                .spacing(Space::SM)
                .child(
                    rect()
                        .width(Size::fill())
                        .max_width(Size::px(36.))
                        .height(Size::px(height))
                        .main_align(Alignment::End)
                        .spacing(2.)
                        .children(parts),
                )
                .child(
                    label()
                        .text(stack.label.clone())
                        .text_role(TextRole::Label)
                        .letter_spacing(0.)
                        .color(palette.ink_subtle)
                        .max_lines(1),
                )
                .into_element()
        });
        rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .spacing(Space::MD)
            .a11y_role(AccessibilityRole::Figure)
            .a11y_alt(self.summary.to_string())
            .children(columns)
    }
}

/// One muscle of [`RangeBars`].
#[derive(Debug, Clone, PartialEq)]
pub struct RangeRow {
    /// Muscle name.
    pub name: Cow<'static, str>,
    /// Sets this period.
    pub value: f32,
    /// Value text ("14").
    pub value_text: Cow<'static, str>,
    /// Target range, low and high.
    pub range: (f32, f32),
    /// Status against the range.
    pub signal: Signal,
    /// Status text ("en rango", "−6", "+3").
    pub status: Cow<'static, str>,
}

/// Room of a label under or over a point of a line chart.
const LABEL_WIDTH: f32 = 80.;

/// Text scale from which a muscle's name takes a line of its own.
const LARGE_TEXT: f32 = 1.3;

/// Volume per muscle against its range (M5): name, a bar with the range
/// outlined on it, the value and the status.
#[derive(Clone, PartialEq)]
pub struct RangeBars {
    rows: Vec<RangeRow>,
    scale: Option<f32>,
}

impl RangeBars {
    /// Bars for `rows`.
    #[must_use]
    pub const fn new(rows: Vec<RangeRow>) -> Self {
        Self { rows, scale: None }
    }

    /// Value at the right end of every bar (default: the largest value or
    /// range end, plus a fifth).
    #[must_use]
    pub const fn scale(mut self, scale: f32) -> Self {
        self.scale = Some(scale);
        self
    }
}

/// One muscle line of [`RangeBars`]: beside its bar, or over it when
/// `stacked` (with whether the text is large: the name then takes a line of
/// its own).
fn range_row(
    row: &RangeRow,
    scale: f32,
    stacked: Option<bool>,
    palette: &crate::tokens::Palette,
) -> Element {
    let share = |value: f32| (value / scale).clamp(0., 1.);
    let fill = match row.signal {
        Signal::Neutral => palette.ink_subtle,
        Signal::Positive | Signal::Deficit | Signal::Excess => row.signal.ink(palette),
    };
    let (low, high) = (share(row.range.0), share(row.range.1));
    let track = rect()
        .width(if stacked.is_some() {
            Size::fill()
        } else {
            Size::flex(1.)
        })
        .height(Size::px(14.))
        .main_align(Alignment::Center)
        .child(
            rect()
                .width(Size::fill())
                .height(Size::px(6.))
                .corner_radius(3.)
                .background(palette.surface_raised)
                .child(
                    rect()
                        .width(Size::percent(share(row.value) * 100.))
                        .height(Size::fill())
                        .corner_radius(3.)
                        .background(fill),
                ),
        )
        .child(
            rect()
                .position(Position::new_absolute().top(0.).left(0.))
                .width(Size::fill())
                .height(Size::px(14.))
                .horizontal()
                .content(Content::flex())
                .child(rect().width(Size::flex(low.max(0.0001))))
                .child(
                    rect()
                        .width(Size::flex((high - low).max(0.0001)))
                        .height(Size::fill())
                        .corner_radius(7.)
                        .border(
                            Border::new()
                                .fill(palette.ink_muted.with_a(204))
                                .width(Stroke::REGULAR)
                                .alignment(BorderAlignment::Inner),
                        ),
                )
                .child(rect().width(Size::flex((1. - high).max(0.0001)))),
        );
    let name = |width: Size| {
        label()
            .width(width)
            .text(row.name.clone())
            .text_role(TextRole::Detail)
            .font_weight(600)
            .color(palette.ink)
    };
    let value = label()
        .text(row.value_text.clone())
        .text_role(TextRole::Detail)
        .font_weight(800)
        .font_tabular()
        .text_align(TextAlign::End)
        .color(palette.ink);
    let status = label()
        .text(row.status.clone())
        .text_role(TextRole::Detail)
        .font_weight(800)
        .text_align(TextAlign::End)
        .color(fill);
    let line = rect()
        .width(Size::fill())
        .horizontal()
        .content(Content::flex())
        .cross_align(Alignment::Center)
        .spacing(Space::MD);
    let body = if let Some(large_text) = stacked {
        let column = rect().width(Size::fill()).spacing(Space::XS);
        let column = if large_text {
            column
                .child(name(Size::fill()))
                .child(line.child(value).child(status))
        } else {
            column.child(line.child(name(Size::flex(1.))).child(value).child(status))
        };
        column.child(track)
    } else {
        line.min_height(Size::px(26.))
            .child(name(Size::px(150.)))
            .child(track)
            .child(value.width(Size::px(36.)))
            .child(status.width(Size::px(80.)))
    };
    body.a11y_role(AccessibilityRole::Row)
        .a11y_alt(format!("{} {} {}", row.name, row.value_text, row.status))
        .into_element()
}

impl Component for RangeBars {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let scale = self.scale.unwrap_or_else(|| {
            self.rows
                .iter()
                .flat_map(|row| [row.value, row.range.1])
                .fold(0_f32, f32::max)
                * 1.2
        });
        let scale = scale.max(f32::EPSILON);
        // A phone has no room for the name, the bar and the status in line.
        let large_text = use_environment().clamped_text_scale() > LARGE_TEXT;
        let stacked = (use_width_class() == WidthClass::Compact).then_some(large_text);
        let rows = self
            .rows
            .iter()
            .map(|row| range_row(row, scale, stacked, palette));
        rect()
            .width(Size::fill())
            .spacing(if stacked.is_some() {
                Space::MD
            } else {
                Space::XS
            })
            .a11y_role(AccessibilityRole::Table)
            .children(rows)
    }
}

/// One cell of a [`Heatmap`].
#[derive(Debug, Clone, PartialEq)]
pub struct HeatCell {
    /// Intensity, `0.0..=1.0`.
    pub level: f32,
    /// Text inside the cell ("86 %"), or empty.
    pub text: Cow<'static, str>,
}

/// Grid of intensities in the accent ramp: cohort retention (DP5) with
/// text in the cells, or a compact training calendar without.
#[derive(Clone, PartialEq)]
pub struct Heatmap {
    columns: Vec<Cow<'static, str>>,
    rows: Vec<(Cow<'static, str>, Vec<Option<HeatCell>>)>,
    compact: bool,
    summary: Cow<'static, str>,
}

impl Heatmap {
    /// Grid with `columns` headers, summarized by `summary`.
    #[must_use]
    pub fn new(columns: Vec<Cow<'static, str>>, summary: impl Into<Cow<'static, str>>) -> Self {
        Self {
            columns,
            rows: Vec::new(),
            compact: false,
            summary: summary.into(),
        }
    }

    /// A row named `label`; `None` cells are empty (cohort not old
    /// enough).
    #[must_use]
    pub fn row(
        mut self,
        label: impl Into<Cow<'static, str>>,
        cells: Vec<Option<HeatCell>>,
    ) -> Self {
        self.rows.push((label.into(), cells));
        self
    }

    /// Small square cells without text (calendar).
    #[must_use]
    pub const fn compact(mut self) -> Self {
        self.compact = true;
        self
    }
}

/// One cell of a [`Heatmap`]: an empty slot, or the accent at 35–90 %
/// with its text.
fn heat_cell(
    cell: Option<HeatCell>,
    palette: &crate::tokens::Palette,
    (height, radius): (f32, f32),
    compact: bool,
) -> Element {
    let Some(cell) = cell else {
        return rect()
            .width(Size::flex(1.))
            .height(Size::px(height))
            .into_element();
    };
    let level = if cell.level.is_finite() {
        cell.level.clamp(0., 1.)
    } else {
        0.
    };
    let alpha = level.mul_add(0.55, 0.35);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "alpha is in 0..=255"
    )]
    let fill = palette.accent.with_a((alpha * 255.).round() as u8);
    let ink = if alpha > 0.6 {
        palette.on_cta
    } else {
        palette.ink
    };
    rect()
        .width(Size::flex(1.))
        .height(Size::px(height))
        .center()
        .corner_radius(radius)
        .background(fill)
        .maybe_child((!compact && !cell.text.is_empty()).then(|| {
            label()
                .text(cell.text.clone())
                .text_role(TextRole::Caption)
                .font_weight(800)
                .color(ink)
                .max_lines(1)
        }))
        .into_element()
}

impl Component for Heatmap {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let (cell_height, radius, gap, label_width) = if self.compact {
            (16., 4., 4., 28.)
        } else {
            (42., 8., 10., 72.)
        };
        let header = rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .spacing(gap)
            .child(rect().width(Size::px(label_width)))
            .children(self.columns.iter().map(|column| {
                label()
                    .width(Size::flex(1.))
                    .text(column.clone())
                    .text_role(TextRole::Label)
                    .letter_spacing(0.)
                    .text_align(TextAlign::Center)
                    .color(palette.ink_subtle)
                    .max_lines(1)
                    .into_element()
            }));
        let columns = self.columns.len();
        let rows = self.rows.iter().map(|(name, cells)| {
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .cross_align(Alignment::Center)
                .spacing(gap)
                .child(
                    label()
                        .width(Size::px(label_width))
                        .text(name.clone())
                        .text_role(TextRole::Caption)
                        .font_weight(700)
                        .color(palette.ink)
                        .max_lines(1),
                )
                .children((0..columns).map(|index| {
                    heat_cell(
                        cells.get(index).cloned().flatten(),
                        palette,
                        (cell_height, radius),
                        self.compact,
                    )
                }))
                .into_element()
        });
        rect()
            .width(Size::fill())
            .spacing(gap)
            .a11y_role(AccessibilityRole::Figure)
            .a11y_alt(self.summary.to_string())
            .child(header)
            .children(rows)
    }
}
