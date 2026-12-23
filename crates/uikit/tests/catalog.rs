//! The kit's messages exist in every language it ships, and every id the
//! components look up is defined.

use myos_uikit as ui;

#[test]
fn the_catalogs_pass_their_checks() {
    let catalog = ui::catalog();
    assert!(catalog.languages().len() >= 2, "en and es");
    let report = catalog.check();
    assert!(report.is_clean(), "{report:?}");
}

#[test]
fn every_id_the_kit_uses_exists_in_every_language() {
    let sources = [
        include_str!("../src/components/nav.rs"),
        include_str!("../src/components/inputs.rs"),
        include_str!("../src/components/pickers.rs"),
        include_str!("../src/components/cycle_calendar.rs"),
        include_str!("../src/components/overlay.rs"),
        include_str!("../src/components/suggestion_card.rs"),
        include_str!("../src/components/sync_banner.rs"),
        include_str!("../src/components/theme_card.rs"),
    ];
    let catalog = ui::catalog();
    for source in sources {
        for id in source
            .split("i18n::t!(\"")
            .skip(1)
            .filter_map(|rest| rest.split('"').next())
        {
            for language in catalog.languages() {
                assert!(
                    catalog.has(&language, id),
                    "{id} is missing in {language:?}"
                );
            }
        }
    }
}
