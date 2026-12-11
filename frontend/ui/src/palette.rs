// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{borrow::Cow, rc::Rc};

use crate::{ActiveTheme, App, Hsla, kit, palette_colors, rgb, tokens};
use gpui_kit::component::{Theme, ThemeConfig, ThemeMode, ThemeRegistry};

// Linux installations may have no CJK fonts available to the text system.
#[cfg(target_os = "linux")]
const BUNDLED_UI_FONT: Option<(&str, &[u8])> =
    Some(("Noto Sans SC", include_bytes!("../assets/NotoSansSC.ttf")));
#[cfg(not(target_os = "linux"))]
const BUNDLED_UI_FONT: Option<(&str, &[u8])> = None;

/// Axolotl's desktop appearance modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Palette {
    Dark,
    Light,
}

impl Palette {
    pub fn mode(self) -> ThemeMode {
        match self {
            Self::Dark => ThemeMode::Dark,
            Self::Light => ThemeMode::Light,
        }
    }

    /// Initialises every kit layer and installs this palette before rendering.
    pub fn install(self, cx: &mut App) {
        kit::init(cx);
        if let Some((_, bytes)) = BUNDLED_UI_FONT
            && let Err(error) = cx.text_system().add_fonts(vec![Cow::Borrowed(bytes)])
        {
            tracing::warn!(%error, "failed to register the bundled UI font");
        }
        self.apply(cx);
    }

    /// Applies this palette and refreshes existing windows without replacing their state.
    pub fn apply(self, cx: &mut App) {
        let registry = ThemeRegistry::global(cx);
        let base = match self {
            Self::Dark => registry.default_dark_theme(),
            Self::Light => registry.default_light_theme(),
        };
        let config = Rc::new(self.configure(base));
        Theme::update(cx, |theme| {
            theme.apply_config(&config);
            theme.notification.width = tokens::TOAST_WIDTH;
        });
    }

    pub(super) fn current(cx: &App) -> Self {
        if cx.theme().is_dark() {
            Self::Dark
        } else {
            Self::Light
        }
    }

    pub(super) fn colors(self) -> &'static palette_colors::Colors {
        match self {
            Self::Dark => &palette_colors::DARK,
            Self::Light => &palette_colors::LIGHT,
        }
    }

    pub(super) fn list_colors(self) -> &'static tokens::list::ListColors {
        match self {
            Self::Dark => &tokens::list::DARK,
            Self::Light => &tokens::list::LIGHT,
        }
    }

    fn configure(self, base: &ThemeConfig) -> ThemeConfig {
        let mut config = base.clone();
        config.name = match self {
            Self::Dark => "Axolotl Dark",
            Self::Light => "Axolotl Light",
        }
        .into();
        if let Some((family, _)) = BUNDLED_UI_FONT {
            config.font_family = Some(family.into());
        }
        let colors = self.colors();
        config.colors.background = Some(colors.selected_tab.into());
        config.colors.title_bar = Some(colors.chrome().into());
        config.colors.sidebar = Some(colors.chrome().into());
        config.colors.foreground = Some(colors.foreground.into());
        config.colors.muted_foreground = Some(colors.muted_text.into());
        config.colors.primary = Some(colors.primary.into());
        config.colors.primary_foreground = Some(colors.on_primary.into());
        config.colors.button_primary = None;
        config.colors.button_primary_foreground = None;
        config.colors.button_primary_hover = None;
        config.colors.button_primary_active = None;
        config.colors.primary_hover = None;
        config.colors.primary_active = None;
        config.colors.secondary = Some(colors.secondary.into());
        // Buttons built straight from Kit take the Quiet secondary surface.
        config.colors.button = Some(colors.secondary.into());
        config.colors.button_foreground = Some(colors.foreground.into());
        config.colors.button_hover = Some(colors.secondary_hover.into());
        config.colors.button_active = None;
        config.colors.input = Some(colors.control_border.into());
        config.colors.secondary_foreground = Some(colors.foreground.into());
        config.colors.button_secondary = None;
        config.colors.button_secondary_foreground = None;
        config.colors.button_secondary_hover = Some(colors.secondary_hover.into());
        config.colors.button_secondary_active = None;
        config.colors.secondary_hover = None;
        config.colors.secondary_active = None;
        config.colors.ring = Some(colors.focus.into());
        config.colors.tab_active = Some(colors.selected_tab.into());
        config.colors.tab_active_foreground = Some(colors.foreground.into());
        config.colors.tab_foreground = Some(colors.muted_text.into());
        config.colors.tab_bar_segmented = Some(colors.field().into());
        config.colors.switch = Some(colors.switch_track.into());
        config.colors.switch_thumb = Some(tokens::SWITCH_ON_THUMB.into());
        config.colors.popover = Some(colors.menu.into());
        config.colors.popover_foreground = Some(colors.foreground.into());
        config.colors.accent = Some(colors.menu_highlight.into());
        config.colors.accent_foreground = Some(colors.foreground.into());
        config
    }
}

pub(crate) fn overlay_surface(cx: &App) -> Hsla {
    rgb(Palette::current(cx).colors().surface).into()
}

pub(crate) fn overlay_border(cx: &App) -> Hsla {
    let ink = if cx.theme().is_dark() {
        0xFFFFFF
    } else {
        0x000000
    };
    Hsla::from(rgb(ink)).opacity(0.12)
}

#[cfg(test)]
#[path = "../../../tests/frontend/ui/src/palette.rs"]
mod tests;
