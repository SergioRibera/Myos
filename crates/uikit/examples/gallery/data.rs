//! Progress, charts, the body map and sharing.

#![allow(
    clippy::too_many_lines,
    reason = "each section lists its samples flat, in reading order"
)]
#![expect(
    unreachable_pub,
    reason = "gallery modules are shared by the example and the render test through #[path]"
)]

use freya::prelude::*;
use myos_uikit::{self as ui, IconName};

use crate::view::{caption, column, row, t};

/// Rings, bars, step progress and the week strip.
pub fn progress() -> Element {
    let days = [
        ("L", ui::DayState::Done),
        ("M", ui::DayState::Partial(0.35)),
        ("M", ui::DayState::Empty),
        ("J", ui::DayState::Planned),
        ("V", ui::DayState::Rest),
        ("S", ui::DayState::Planned),
        ("D", ui::DayState::Empty),
    ]
    .into_iter()
    .map(|(label, state)| ui::WeekDay {
        label: label.into(),
        state,
        description: label.into(),
    })
    .collect();
    column()
        .child(caption(
            "WeekStrip · done · partial · empty · planned · rest · today",
        ))
        .child(ui::WeekStrip::new(days).today(1).on_select(|_| {}))
        .child(caption("ProgressRing · 64 · 120 · meters"))
        .child(
            row()
                .child(ui::ProgressRing::new(0.62, t("gallery-week-muscles")).center("62%"))
                .child(
                    ui::ProgressRing::new(0.62, t("gallery-calories"))
                        .size(120.)
                        .center("1.490")
                        .caption(t("gallery-of-kcal")),
                )
                .child(
                    rect()
                        .spacing(ui::Space::SM)
                        .child(
                            row()
                                .child(
                                    ui::ProgressRing::new(0.82, t("gallery-protein"))
                                        .size(48.)
                                        .center("82"),
                                )
                                .child(
                                    ui::ProgressRing::new(0.73, t("gallery-carbs"))
                                        .size(48.)
                                        .meter(ui::Meter::Ink)
                                        .center("73"),
                                ),
                        )
                        .child(
                            row()
                                .child(
                                    ui::ProgressRing::new(0.64, t("gallery-fat"))
                                        .size(48.)
                                        .meter(ui::Meter::Muted)
                                        .center("64"),
                                )
                                .child(
                                    ui::ProgressRing::new(0.25, t("gallery-rest"))
                                        .size(48.)
                                        .meter(ui::Meter::Deficit)
                                        .center("1:24"),
                                ),
                        ),
                ),
        )
        .child(caption("ProgressBar · macros"))
        .child(ui::ProgressBar::new(0.7).labels(t("gallery-protein"), "112 / 160 g"))
        .child(
            ui::ProgressBar::new(0.58)
                .meter(ui::Meter::Ink)
                .labels(t("gallery-carbs"), "150 / 260 g"),
        )
        .child(
            ui::ProgressBar::new(0.55)
                .meter(ui::Meter::Muted)
                .labels(t("gallery-fat"), "41 / 75 g"),
        )
        .child(
            ui::ProgressBar::new(1.)
                .meter(ui::Meter::Excess)
                .labels(t("gallery-lower-back"), "12 / 9"),
        )
        .child(caption("StepProgress · session · onboarding"))
        .child(ui::StepProgress::new(5, 1, t("gallery-exercise-of")))
        .child(ui::StepProgress::new(6, 0, t("gallery-step-of")))
        .into_element()
}

/// Trend, projection, bars, range bars and heat maps.
pub fn charts() -> Element {
    let trend = vec![
        96., 97., 99., 98., 101., 102., 102., 104., 106., 105., 108., 110.,
    ];
    let weight = vec![
        80.2, 80.0, 79.9, 79.6, 79.5, 79.3, 79.4, 79.0, 78.8, 78.6, 78.4,
    ];
    let projection = (1..=8_u8)
        .map(|step| {
            let step = f32::from(step);
            let mid = step.mul_add(-0.19, 78.4);
            ui::Projected {
                low: step.mul_add(-0.06, mid),
                mid,
                high: step.mul_add(0.06, mid),
            }
        })
        .collect();
    let bars = [5., 6., 5., 3.5, 3., 2.5, 1.5, 1.5]
        .into_iter()
        .enumerate()
        .map(|(index, value)| ui::Bar {
            value,
            signal: ui::Signal::Deficit,
            label: format!("S{}", index + 1).into(),
        })
        .collect();
    let rows = vec![
        ui::RangeRow {
            name: t("gallery-chest"),
            value: 14.,
            value_text: "14".into(),
            range: (10., 18.),
            signal: ui::Signal::Positive,
            status: t("gallery-in-range"),
        },
        ui::RangeRow {
            name: t("gallery-quads"),
            value: 16.,
            value_text: "16".into(),
            range: (10., 18.),
            signal: ui::Signal::Positive,
            status: t("gallery-in-range"),
        },
        ui::RangeRow {
            name: t("gallery-lats"),
            value: 6.,
            value_text: "6".into(),
            range: (12., 20.),
            signal: ui::Signal::Deficit,
            status: "−6".into(),
        },
        ui::RangeRow {
            name: t("gallery-hamstrings"),
            value: 2.,
            value_text: "2".into(),
            range: (10., 18.),
            signal: ui::Signal::Deficit,
            status: "−8".into(),
        },
        ui::RangeRow {
            name: t("gallery-lower-back"),
            value: 12.,
            value_text: "12".into(),
            range: (4., 9.),
            signal: ui::Signal::Excess,
            status: "+3".into(),
        },
    ];
    let cell = |level: f32, text: &str| {
        Some(ui::HeatCell {
            level,
            text: text.to_owned().into(),
        })
    };
    let months = vec![
        t("gallery-month-0"),
        t("gallery-month-1"),
        t("gallery-month-2"),
        t("gallery-month-3"),
    ];
    let cohorts = ui::Heatmap::new(months, t("gallery-retention"))
        .row(
            t("gallery-jun"),
            vec![
                cell(1., "100 %"),
                cell(0.7, "86 %"),
                cell(0.55, "78 %"),
                cell(0.4, "71 %"),
            ],
        )
        .row(
            t("gallery-jul"),
            vec![
                cell(1., "100 %"),
                cell(0.75, "88 %"),
                cell(0.6, "80 %"),
                cell(0.45, "74 %"),
            ],
        )
        .row(
            t("gallery-aug"),
            vec![
                cell(1., "100 %"),
                cell(0.8, "90 %"),
                cell(0.66, "83 %"),
                None,
            ],
        )
        .row(
            t("gallery-sep"),
            vec![cell(1., "100 %"), cell(0.82, "91 %"), None, None],
        );
    let calendar = (0..5).fold(
        ui::Heatmap::new(
            ["L", "M", "M", "J", "V", "S", "D"]
                .into_iter()
                .map(Into::into)
                .collect(),
            t("gallery-calendar"),
        )
        .compact(),
        |map, week| {
            map.row(
                format!("S{}", week + 1),
                (0..7_u8)
                    .map(|day| {
                        let level = f32::from((day * 3 + week * 5) % 7) / 6.;
                        (day % 3 != 2).then(|| ui::HeatCell {
                            level,
                            text: "".into(),
                        })
                    })
                    .collect(),
            )
        },
    );
    column()
        .child(caption("LineChart · records · tooltip · deload span"))
        .child(
            ui::Card::new().padding(0.).child(
                ui::LineChart::new(trend, t("gallery-chart-1rm"))
                    .highlights(vec![4, 8, 11])
                    .spans(vec![ui::Span {
                        from: 6,
                        to: 7,
                        label: t("gallery-deload"),
                    }])
                    .x_labels(vec![
                        (0, t("gallery-sep")),
                        (5, t("gallery-oct")),
                        (10, t("gallery-nov")),
                    ])
                    .tooltip(11, t("gallery-tooltip")),
            ),
        )
        .child(caption("LineChart · projection band"))
        .child(
            ui::Card::new().padding(0.).child(
                ui::LineChart::new(weight, t("gallery-chart-projection"))
                    .projection(projection)
                    .x_labels(vec![
                        (0, t("gallery-oct")),
                        (10, t("gallery-today")),
                        (18, t("gallery-jan")),
                    ])
                    .height(200.),
            ),
        )
        .child(caption("BarChart · range band"))
        .child(
            ui::Card::new().child(ui::BarChart::new(bars, t("gallery-chart-weeks")).band(4., 6.)),
        )
        .child(caption("RangeBars"))
        .child(ui::Card::new().child(ui::RangeBars::new(rows)))
        .child(caption("Heatmap · cohorts · calendar"))
        .child(ui::Card::new().child(cohorts))
        .child(ui::Card::new().child(calendar))
        .into_element()
}

/// Body map: front, back, empty, and the lateral deltoids on their own.
pub fn map() -> Element {
    let mode_dark = ui::use_theme().appearance == ui::Appearance::Dark;
    let palette = if mode_dark {
        &ui::Palette::DARK
    } else {
        &ui::Palette::LIGHT
    };
    let week = ui::MuscleMapState::default()
        .with(ui::BodyRegion::Chest, ui::RegionState::Load(3))
        .with(ui::BodyRegion::FrontDeltoids, ui::RegionState::Load(2))
        .with(ui::BodyRegion::LateralDeltoids, ui::RegionState::Load(1))
        .with(ui::BodyRegion::BackDeltoids, ui::RegionState::Deficit(0))
        .with(ui::BodyRegion::Biceps, ui::RegionState::Load(2))
        .with(ui::BodyRegion::Abs, ui::RegionState::Load(1))
        .with(ui::BodyRegion::Quadriceps, ui::RegionState::Load(3))
        .with(ui::BodyRegion::Trapezius, ui::RegionState::Load(1))
        .with(ui::BodyRegion::UpperBack, ui::RegionState::Deficit(1))
        .with(ui::BodyRegion::LowerBack, ui::RegionState::Excess)
        .with(ui::BodyRegion::Glutes, ui::RegionState::Load(2))
        .with(ui::BodyRegion::Hamstrings, ui::RegionState::Deficit(0))
        .with_side(
            ui::BodyRegion::Calves,
            ui::Side::Left,
            ui::RegionState::Load(3),
        )
        .with_side(
            ui::BodyRegion::Calves,
            ui::Side::Right,
            ui::RegionState::Load(1),
        )
        .with(ui::BodyRegion::Triceps, ui::RegionState::Load(3));
    let laterals = ui::MuscleMapState::default().with(
        ui::BodyRegion::LateralDeltoids,
        ui::RegionState::Custom(palette.accent),
    );
    let view = |view: ui::BodyView, state: ui::MuscleMapState| {
        ui::MuscleMap::new(view)
            .state(state)
            .width(Size::px(170.))
            .height(Size::px(325.))
    };
    column()
        .child(caption("Front · back"))
        .child(
            row()
                .child(view(ui::BodyView::Front, week))
                .child(view(ui::BodyView::Back, week)),
        )
        .child(caption("Empty · lateral deltoids"))
        .child(
            row()
                .child(view(ui::BodyView::Front, ui::MuscleMapState::default()))
                .child(view(ui::BodyView::Front, laterals)),
        )
        .child(row().child(view(ui::BodyView::Back, laterals)))
        .into_element()
}

/// QR code of a share link.
pub fn share() -> Element {
    column()
        .cross_align(Alignment::Center)
        .child(
            ui::QrCode::new("https://myos.sergioribera.rs/r/8KQ2-TPL", t("gallery-qr"))
                .caption(t("gallery-qr-caption")),
        )
        .child(
            row()
                .child(ui::Icon::new(IconName::Link).color(ui::use_theme().palette.ink_muted))
                .child(
                    ui::Text::new("myos.sergioribera.rs/r/8KQ2-TPL").role(ui::TextRole::BodyStrong),
                ),
        )
        .into_element()
}
