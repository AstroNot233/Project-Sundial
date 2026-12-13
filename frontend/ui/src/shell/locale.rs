use gpui_kit::component::set_locale;

use crate::{App, Global};

struct InterfaceLocale(&'static str);

impl Global for InterfaceLocale {}

/// The active language tag for the launcher and its tools.
pub fn interface_locale(cx: &App) -> Option<&'static str> {
    cx.try_global::<InterfaceLocale>().map(|active| active.0)
}

/// Changes the launcher language and refreshes all windows.
pub fn set_interface_locale(locale: &'static str, cx: &mut App) {
    if interface_locale(cx) == Some(locale) {
        return;
    }
    set_locale(if locale == "en-US" { "en" } else { locale });
    cx.set_global(InterfaceLocale(locale));
    cx.refresh_windows();
}
