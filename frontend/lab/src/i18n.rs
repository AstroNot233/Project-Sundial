use axlauncher_i18n::SOURCE_LOCALE;
use axlauncher_ui::{App, interface_locale};

pub(crate) fn tr(cx: &App, key: &'static str) -> &'static str {
    axlauncher_i18n::text(language(cx), key)
}

pub(crate) fn language(cx: &App) -> &'static str {
    interface_locale(cx).unwrap_or(SOURCE_LOCALE)
}
