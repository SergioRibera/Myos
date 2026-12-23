//! Alimentación on desktop (DB4): the day on the left; the meal being
//! logged, the plan's day types and where weight is heading on the right.

use freya::prelude::*;
use jiff::civil::Date;
use myos_app::Screen as Read;
use myos_app::diet::{DietDayView, MealRow, PlanView};
use myos_app::quantity::Units;
use myos_uikit::{self as ui, IconName};

use super::common::{self, failed};
use super::diet::{default_mode, new_meal, plan_owner_line, planned_meal};
use crate::context::{use_data, use_nav, use_shell};
use crate::nav::{Route, Sheet};

/// DB4.
#[derive(Clone, PartialEq)]
pub(super) struct Desk {
    /// The day shown.
    pub(super) day: Date,
    /// Today.
    pub(super) today: Date,
    /// The day's read.
    pub(super) view: Read<DietDayView>,
    /// The user's units.
    pub(super) units: Units,
}

/// "Plan de Ana López · Recomposición · 2.400 kcal" under the title.
fn subtitle(plan: Option<&PlanView>, units: Units) -> String {
    let Some(plan) = plan else {
        return common::t("diet-desk-no-plan");
    };
    let mut parts = vec![plan_owner_line(&plan.plan.owner)];
    if let Some(goal) = plan.goal {
        parts.push(super::suggestion::goal_name(goal));
    }
    let today = plan
        .today
        .and_then(|kind| plan.days.iter().find(|day| day.kind == kind))
        .or_else(|| plan.days.first());
    if let Some(kcal) = today.and_then(|day| day.targets.energy_kcal) {
        parts.push(crate::format::energy(units, kcal));
    }
    parts.join(" \u{00B7} ")
}

/// The plan's day types as Penpot's week pills: the day type and its
/// energy target ("Entreno · 2,4k").
fn week_card(plan: Option<&PlanView>, units: Units) -> Element {
    let mut nav = use_nav();
    let palette = ui::use_theme().palette;
    let card = ui::Card::new()
        .width(Size::fill())
        .on_press(move || nav.write().push(Route::NutritionPlan))
        .child(ui::Text::new(common::t("diet-desk-week")).role(ui::TextRole::Title2));
    let Some(plan) = plan else {
        return card
            .child(
                ui::Text::new(common::t("diet-desk-week-empty"))
                    .role(ui::TextRole::Body)
                    .tone(ui::Tone::Muted),
            )
            .into_element();
    };
    let pills = plan.days.iter().map(|day| {
        let today = plan.today == Some(day.kind);
        let energy = day.targets.energy_kcal.map_or_else(
            || common::t("diet-free"),
            |kcal| super::nutrition_plan::short_energy(units, kcal),
        );
        rect()
            .width(Size::flex(1.))
            .padding((ui::Space::MD, ui::Space::SM, ui::Space::MD, ui::Space::SM))
            .spacing(ui::Space::XS)
            .cross_align(Alignment::Center)
            .corner_radius(16.)
            .background(if today { palette.ink } else { palette.ground })
            .child(
                label()
                    .width(Size::fill())
                    .text_align(TextAlign::Center)
                    .text(super::diet::day_kind_name(day.kind))
                    .font_weight(800)
                    .color(if today {
                        palette.ground
                    } else {
                        palette.ink_muted
                    })
                    .max_lines(2),
            )
            .child(
                label()
                    .width(Size::fill())
                    .text_align(TextAlign::Center)
                    .text(energy)
                    .font_weight(700)
                    .color(if today {
                        palette.ground
                    } else {
                        palette.ink_subtle
                    }),
            )
            .into_element()
    });
    card.child(
        rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .spacing(ui::Space::SM)
            .children(pills),
    )
    .into_element()
}

/// "Si sigues así": the projection in one line.
fn projection_card(units: Units) -> Element {
    let mut nav = use_nav();
    let weight = use_data(|core| core.body().weight());
    let line = match &*weight.read() {
        Read::Ready(view) => super::projection::headline(view, units),
        Read::Empty(_) | Read::Failed(_) => None,
    };
    let (title, detail) = line.unwrap_or_else(|| {
        (
            common::t("projection-not-enough"),
            common::t("diet-desk-projection-empty"),
        )
    });
    ui::Card::new()
        .width(Size::fill())
        .on_press(move || nav.write().push(Route::Projection))
        .child(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .cross_align(Alignment::Center)
                .child(
                    rect().width(Size::flex(1.)).child(
                        ui::Text::new(common::t("projection-if")).role(ui::TextRole::Title2),
                    ),
                )
                .child(ui::Tag::new(ui::Signal::Neutral, common::t("estimate-tag"))),
        )
        .child(ui::Text::new(title).role(ui::TextRole::Headline))
        .child(
            ui::Text::new(detail)
                .role(ui::TextRole::Detail)
                .tone(ui::Tone::Muted),
        )
        .into_element()
}

impl Component for Desk {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let plan = use_data(|core| core.diet().plan_view());
        let plan = plan.read().data().cloned();
        let day = self.day;
        // The right card always holds a meal: the next planned one, else a
        // new one in the user's mode.
        let next = match &self.view {
            Read::Ready(view) => view.rows.iter().find_map(|row| match row {
                MealRow::Planned(row) => Some(row.clone()),
                MealRow::Logged(_) => None,
            }),
            Read::Empty(_) | Read::Failed(_) => None,
        };
        use_side_effect({
            let shell = shell.clone();
            move || {
                let missing = nav.read().meal().is_none_or(|draft| draft.day != day);
                if missing {
                    let draft = next.as_ref().map_or_else(
                        || new_meal(&shell, day, default_mode(&shell)),
                        |row| planned_meal(&shell, day, row),
                    );
                    nav.write().adopt_meal(draft);
                }
            }
        });
        let header = ui::LargeTitle::new(common::t("diet-title"))
            .subtitle(subtitle(plan.as_ref(), self.units))
            .trailing(
                ui::Button::primary(common::t("diet-log-meal"))
                    .icon(IconName::Plus)
                    .size(ui::ButtonSize::Medium)
                    .on_press({
                        let shell = shell.clone();
                        move || {
                            let draft = new_meal(&shell, day, default_mode(&shell));
                            nav.write().adopt_meal(draft);
                        }
                    }),
            );
        let title = if day == self.today {
            common::t("diet-today")
        } else {
            crate::format::day_long(day)
        };
        let mut left = vec![
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .cross_align(Alignment::Center)
                .child(
                    rect()
                        .width(Size::flex(1.))
                        .child(ui::Text::new(title).role(ui::TextRole::Title2)),
                )
                .child(
                    ui::IconButton::new(IconName::Calendar, common::t("diet-pick-day"))
                        .on_press(move || nav.write().open(Sheet::DietDay(day))),
                )
                .into_element(),
        ];
        match &self.view {
            Read::Ready(view) => {
                left.extend(super::diet::column_for_desk(&shell, view, self.units, nav));
            }
            Read::Empty(_) => left.extend(super::diet::empty_for_desk(&shell, day, nav)),
            Read::Failed(error) => left.push(failed(error, None)),
        }
        let right = vec![
            ui::Card::new()
                .width(Size::fill())
                .child(super::meal::MealEditor { inline: true })
                .into_element(),
            week_card(plan.as_ref(), self.units),
            projection_card(self.units),
        ];
        let stacked = ui::use_environment().clamped_text_scale() > super::today::LARGE_TEXT;
        let columns = if stacked {
            rect()
                .width(Size::fill())
                .spacing(ui::Space::LG)
                .children(left)
                .children(right)
                .into_element()
        } else {
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .spacing(ui::Space::LG)
                .child(
                    // DB4: the day is one card holding the totals and the
                    // meals.
                    rect().width(Size::flex(1.)).child(
                        ui::Card::new().width(Size::fill()).child(
                            ui::OnSurface::new()
                                .width(Size::fill())
                                .spacing(ui::Space::MD)
                                .children(left),
                        ),
                    ),
                )
                .child(
                    rect()
                        .width(Size::flex(1.))
                        .spacing(ui::Space::LG)
                        .children(right),
                )
                .into_element()
        };
        super::diet::desk_page(vec![header.into_element()], vec![columns])
    }
}
