//! Checks and embeds the kit's Fluent catalogs under `locales/`.

fn main() {
    istmo_i18n::build::emit();
}
