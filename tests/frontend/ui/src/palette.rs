// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{Rgba, rgb};
use gpui_kit::component::try_parse_color;

#[test]
fn config_applies_the_platform_font_and_palette_in_both_modes() {
    for (palette, primary, secondary, selected_tab) in [
        (Palette::Dark, 0xF066A4, 0x3F4259, 0x1F212E),
        (Palette::Light, 0xD6538C, 0xFFFFFF, 0xE3E6EA),
    ] {
        let mut base = ThemeConfig::default();
        base.mode = palette.mode();
        let mut theme = Theme::default();
        theme.apply_config(&Rc::new(palette.configure(&base)));
        assert_eq!(theme.is_dark(), palette == Palette::Dark);
        let expected_font = if cfg!(target_os = "linux") {
            "Noto Sans SC"
        } else {
            ".SystemUIFont"
        };
        assert_eq!(theme.font_family.as_str(), expected_font);
        assert_eq!(theme.tokens.primary.color, rgb(primary).into());
        assert_eq!(
            theme.tokens.button_primary.color,
            theme.tokens.primary.color
        );
        assert_eq!(theme.tokens.button_secondary.color, rgb(secondary).into());
        assert_eq!(theme.tokens.button.color, rgb(secondary).into());
        assert_eq!(theme.tokens.tab_active.color, rgb(selected_tab).into());
        assert_ne!(theme.tokens.switch.color, theme.tokens.primary.color);
        assert_eq!(theme.tokens.switch_thumb.color, rgb(0xFFFFFF).into());
    }
}

#[test]
fn normal_control_text_has_readable_contrast() {
    for palette in [Palette::Dark, Palette::Light] {
        let colors = palette.colors();
        let color = |value| try_parse_color(value).expect("valid design color");
        assert!(
            contrast(
                color(colors.primary).into(),
                color(colors.on_primary).into()
            ) >= 4.5
        );
        assert!(contrast(colors.recessed().into(), color(colors.muted_text).into()) >= 4.5);
        assert!(
            contrast(
                color(colors.secondary).into(),
                color(colors.foreground).into()
            ) >= 4.5
        );
        assert!(
            contrast(
                color(colors.switch_track).into(),
                rgb(colors.switch_off_thumb)
            ) >= 3.
        );
        assert!(contrast(rgb(colors.accent_soft), rgb(colors.accent_text)) >= 4.5);
    }
}

fn contrast(a: Rgba, b: Rgba) -> f32 {
    let a = luminance(a);
    let b = luminance(b);
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn luminance(color: Rgba) -> f32 {
    fn linear(channel: f32) -> f32 {
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
}

#[test]
fn light_secondary_buttons_trace_their_edge() {
    let light = Palette::Light.colors().secondary_elevation();
    assert!(
        light
            .iter()
            .any(|shadow| !shadow.inset && shadow.spread_radius == crate::px(1.))
    );
    let dark = Palette::Dark.colors().secondary_elevation();
    assert!(
        dark.iter()
            .all(|shadow| shadow.spread_radius == crate::px(0.))
    );
}
