//! `cargo run -p myos-uikit --example gallery`: every component and
//! variant, with switches for appearance, language, text size, reduced
//! motion and pointer, the inputs istmo feeds a real app.

mod basics;
mod data;
mod feedback;
mod inputs;
mod navigation;
mod view;

use freya::prelude::*;
use istmo_i18n::{I18n, Language};
use myos_uikit::{self as ui, LaunchConfigExt, ThemeMode};

fn main() {
    launch(
        LaunchConfig::new().with_myos_fonts().with_window(
            WindowConfig::new(app)
                .with_title("Myos UI kit")
                .with_size(1000., 1000.),
        ),
    );
}

fn app() -> impl IntoElement {
    // 0: both appearances side by side, then System, Light, Dark.
    let mut shown = use_state(|| 0usize);
    let mut env = ui::use_provide_environment(ui::Environment {
        pointer: ui::Pointer::Fine,
        ..ui::Environment::default()
    });
    let mut language = use_state(|| 0usize);
    let languages = ["en", "es"];
    let current = env();
    let toolbar = rect()
        .width(Size::fill())
        .padding(ui::Space::LG)
        .horizontal()
        .spacing(ui::Space::LG)
        .cross_align(Alignment::Center)
        .child(
            ui::SegmentedControl::new(
                vec![
                    view::t("gallery-both-themes"),
                    view::t("uikit-theme-system"),
                    view::t("uikit-theme-light"),
                    view::t("uikit-theme-dark"),
                ],
                shown(),
            )
            .width(Size::px(420.))
            .on_select(move |index: usize| shown.set(index)),
        )
        .child(
            ui::SegmentedControl::new(
                languages.iter().map(|tag| (*tag).into()).collect(),
                language(),
            )
            .width(Size::px(120.))
            .on_select(move |index: usize| {
                let tag = languages.get(index).copied().unwrap_or("en");
                I18n::global().set_language(tag.parse::<Language>().ok());
                language.set(index);
            }),
        )
        .child(
            ui::SegmentedControl::new(
                vec!["100 %".into(), "130 %".into(), "200 %".into()],
                if current.text_scale > 1.5 {
                    2
                } else {
                    usize::from(current.text_scale > 1.1)
                },
            )
            .width(Size::px(220.))
            .on_select(move |index: usize| {
                env.write().text_scale = [1., 1.3, 2.][index.min(2)];
            }),
        )
        .child(ui::Switch::new(current.reduced_motion).on_toggle(move || {
            let reduced = env.read().reduced_motion;
            env.write().reduced_motion = !reduced;
        }));
    ui::Screen::new().child(toolbar).child(
        ScrollView::new().key(language()).child(
            rect()
                .padding(ui::Space::LG)
                .spacing(ui::Space::XXL)
                .children(view::SECTIONS.iter().map(|section| {
                    let content = match shown() {
                        1 => view::section_in(*section, ThemeMode::System),
                        2 => view::section_in(*section, ThemeMode::Light),
                        3 => view::section_in(*section, ThemeMode::Dark),
                        _ => view::section_pair(*section),
                    };
                    rect()
                        .key(section.id)
                        .height(Size::px(section.height))
                        .corner_radius(24.)
                        .overflow(Overflow::Clip)
                        .child(content)
                        .into_element()
                })),
        ),
    )
}
