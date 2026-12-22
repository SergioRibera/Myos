/// Build-time settings `src/config.rs` reads with `option_env!`.
const CONFIG_ENV: &[&str] = &[
    "MYOS_PUBLIC_HOST",
    "MYOS_SERVER_URL",
    "MYOS_GOOGLE_SERVER_CLIENT_ID",
    "MYOS_GOOGLE_BROWSER_CLIENT_ID",
    "MYOS_APPLE_SERVICES_ID",
];

fn main() {
    istmo_build::emit();
    istmo_i18n::build::emit();
    for name in CONFIG_ENV {
        println!("cargo::rerun-if-env-changed={name}");
    }
}
