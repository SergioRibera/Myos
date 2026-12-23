//! Controls on the narrowest phones and at the largest text size: every
//! word they show can be read whole.

mod support;

use std::cell::Cell;

use freya::prelude::*;
use myos_uikit::{self as ui, IconName, ThemeMode};
use support::cut::cut_texts;

thread_local! {
    static SCALE: Cell<f32> = const { Cell::new(1.) };
}

fn slot(control: impl IntoElement) -> Element {
    rect().width(Size::fill()).child(control).into_element()
}

fn app() -> Element {
    let options = |labels: &[&'static str]| labels.iter().map(|l| (*l).into()).collect::<Vec<_>>();
    ui::use_provide_environment(ui::Environment {
        text_scale: SCALE.with(Cell::get),
        ..ui::Environment::default()
    });
    ui::ThemeScope::new(ThemeMode::Dark)
        .expanded()
        .padding((0., 20.))
        .spacing(12.)
        .child(slot(
            ui::NavBar::new("Biblioteca de ejercicios")
                .on_back(|| {})
                .trailing(ui::Button::primary("Guardar").size(ui::ButtonSize::Medium)),
        ))
        .child(slot(
            ui::LargeTitle::new("Clientes")
                .subtitle("42 activos · 5 necesitan atención")
                .trailing(
                    ui::Button::primary("Invitar cliente")
                        .size(ui::ButtonSize::Medium)
                        .icon(IconName::Plus),
                ),
        ))
        .child(slot(ui::Stepper::new("112.5 kg").width(Size::px(170.))))
        .child(slot(ui::SegmentedControl::new(
            options(&["Resumen", "Entrenamiento", "Cuerpo", "Ciclo", "Notas"]),
            0,
        )))
        .child(slot(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::wrap_spacing(8.))
                .spacing(8.)
                .child(ui::Chip::new("Mancuernas"))
                .child(ui::Chip::new("Barra de dominadas"))
                .child(ui::Chip::new("Bandas elásticas")),
        ))
        .child(slot(ui::Tag::new(
            ui::Signal::Neutral,
            "Comparte entrenamiento, alimentación y cuerpo",
        )))
        .child(slot(
            ui::ListRow::new("Reducir movimiento")
                .subtitle("Se cambia en los ajustes de tu sistema")
                .value("Del sistema · Desactivado"),
        ))
        .child(slot(
            ui::PickerField::new(IconName::Calendar, "Miércoles 13 de enero").hint("en 8 semanas"),
        ))
        .child(slot(
            ui::Button::secondary("Ver ejercicios sugeridos").expanded(),
        ))
        .child(slot(
            ui::ProgressRing::new(0.4, "Descanso")
                .size(64.)
                .center("12:34")
                .caption("restan"),
        ))
        .into_element()
}

fn assert_whole(width: f32, scale: f32) {
    SCALE.with(|cell| cell.set(scale));
    let mut test = support::runner(app, (width, 1800.));
    test.poll_n(std::time::Duration::from_millis(16), 10);
    test.sync_and_update();
    let cut = cut_texts(&test);
    assert!(
        cut.is_empty(),
        "cut at {width} px, {scale}x text:\n{}",
        cut.join("\n")
    );
}

#[test]
fn labels_read_whole_on_narrow_phones() {
    assert_whole(320., 1.);
    assert_whole(360., 1.);
}

#[test]
fn labels_read_whole_at_the_largest_text_size() {
    assert_whole(360., 2.);
}
